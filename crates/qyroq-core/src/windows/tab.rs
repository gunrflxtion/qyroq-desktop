use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    io::{Read, Write},
    os::windows::io::AsRawHandle,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    time::timeout,
};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
};
const PIPE: &str = r"\\.\pipe\io.qyroq.Tab.v1";
type Socket = Arc<tokio::sync::Mutex<NamedPipeServer>>;
pub fn local_read(session: crate::integrations::BrowserSession, prompt: &str) -> bool {
    matches!(session, crate::integrations::BrowserSession::Shared(_))
        && matches!(
            prompt.trim().to_lowercase().as_str(),
            "baca tab aktif" | "read shared tab"
        )
}

pub const ORIGIN: &str = "chrome-extension://fbeidmbnnfknjoaancdhcghnnkmolakl/";
const MAX: usize = 65536;
static NEXT: AtomicU64 = AtomicU64::new(1);
static ACTIVE: Mutex<Option<Link>> = Mutex::new(None);
static PAIRING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
struct Link {
    key: u64,
    origin: String,
    tab: u64,
    socket: Socket,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    origin: String,
    tab: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: u64,
    text: Option<String>,
    error: Option<String>,
}
fn verify(pipe: &impl AsRawHandle, server: bool) -> Result<()> {
    let mut pid = 0;
    // Both endpoints must belong to this installation of Qyroq.
    unsafe {
        let ok = if server {
            GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut pid)
        } else {
            GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid)
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err("Invalid peer".into());
        }
        let mut path = vec![0u16; 32768];
        let mut len = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0
            || std::fs::canonicalize(String::from_utf16(&path[..len as usize])?)?
                != std::env::current_exe()?.canonicalize()?
        {
            return Err("Wrong Qyroq installation".into());
        }
    }
    Ok(())
}
fn read<T: serde::de::DeserializeOwned>(mut stream: impl Read) -> Result<T> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let n = u32::from_ne_bytes(size) as usize;
    if !(1..=MAX).contains(&n) {
        return Err("Invalid frame length".into());
    }
    let mut data = vec![0; n];
    stream.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn write(mut stream: impl Write, value: impl Serialize) -> Result<()> {
    let data = serde_json::to_vec(&value)?;
    if data.len() > MAX {
        return Err("Frame too large".into());
    }
    stream.write_all(&(data.len() as u32).to_ne_bytes())?;
    stream.write_all(&data)?;
    stream.flush()?;
    Ok(())
}

/// Entry point invoked exclusively by the registered extension.
pub fn host() -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut socket = std::fs::File::options()
        .read(true)
        .write(true)
        .security_qos_flags(0x100000)
        .open(PIPE)?;
    verify(&socket, false)?;
    let mut output = socket.try_clone()?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut output);
        std::process::exit(0)
    });
    let mut stdout = std::io::stdout().lock();
    while let Ok(v) = read::<serde_json::Value>(&mut socket) {
        write(&mut stdout, v)?
    }
    Ok(())
}
async fn receive<T: serde::de::DeserializeOwned>(pipe: &mut NamedPipeServer) -> Result<T> {
    let n = pipe.read_u32_le().await? as usize;
    if !(1..=MAX).contains(&n) {
        return Err("Invalid frame size".into());
    }
    let mut bytes = vec![0; n];
    pipe.read_exact(&mut bytes).await?;
    Ok(serde_json::from_slice(&bytes)?)
}
async fn send(pipe: &mut NamedPipeServer, msg: serde_json::Value) -> Result<()> {
    let bytes = serde_json::to_vec(&msg)?;
    pipe.write_u32_le(bytes.len() as u32).await?;
    pipe.write_all(&bytes).await?;
    Ok(())
}
pub async fn pair() -> Result<(u64, String)> {
    let _guard = PAIRING.try_lock().map_err(|_| "Already pairing")?;
    let mut pipe = ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(PIPE)?;
    timeout(Duration::from_secs(60), pipe.connect()).await??;
    verify(&pipe, true)?;
    let hello: Hello = timeout(Duration::from_secs(5), receive(&mut pipe)).await??;
    let url = crate::integrations::Browser::web_url(&hello.origin)?;
    if url.origin().ascii_serialization() != hello.origin || hello.origin.len() > 512 {
        return Err("Invalid origin".into());
    }
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    timeout(
        Duration::from_secs(5),
        send(&mut pipe, json!({"paired":true})),
    )
    .await??;
    let label = format!("{} · tab {}", hello.origin, hello.tab);
    *ACTIVE.lock().map_err(|_| "Tab busy")? = Some(Link {
        key,
        origin: hello.origin,
        tab: hello.tab,
        socket: Arc::new(tokio::sync::Mutex::new(pipe)),
    });
    Ok((key, label))
}
pub fn revoke(key: u64) {
    if let Ok(mut slot) = ACTIVE.lock()
        && slot.as_ref().is_some_and(|link| link.key == key)
    {
        *slot = None;
    }
}
pub fn target(key: u64) -> Result<serde_json::Value> {
    let slot = ACTIVE.try_lock().map_err(|_| "Tab busy")?;
    let link = slot
        .as_ref()
        .filter(|link| link.key == key)
        .ok_or("Pair the tab again.")?;
    Ok(json!({"origin":link.origin,"tab":link.tab}))
}
pub async fn request(key: u64, op: &str) -> Result<String> {
    let operation = match op {
        "browser.text" => "text",
        "browser.network" => "network",
        "check" => "check",
        _ => return Err("Shared tabs allow reading and local timing checks only.".into()),
    };
    let socket = ACTIVE
        .lock()
        .map_err(|_| "Tab busy")?
        .as_ref()
        .filter(|l| l.key == key)
        .ok_or("Reconnect tab")?
        .socket
        .clone();
    let mut pipe = socket.try_lock().map_err(|_| "Tab busy")?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let response = timeout(Duration::from_secs(5), async {
        send(&mut pipe, json!({"id":id,"op":operation})).await?;
        receive::<Reply>(&mut pipe).await
    })
    .await;
    target(key)?;
    match response {
        Ok(Ok(Reply {
            id: r,
            text: Some(t),
            error: None,
        })) if r == id && t.len() <= 32768 => Ok(t),
        Ok(Ok(Reply {
            id: r,
            text: None,
            error: Some(_),
        })) if r == id => Err("Tab blocked. Check sign-in and localhost scope.".into()),
        _ => {
            revoke(key);
            Err("Tab disconnected. Reconnect.".into())
        }
    }
}
