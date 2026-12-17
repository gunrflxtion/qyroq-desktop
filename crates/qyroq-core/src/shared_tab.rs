//! Single opt-in Linux native messaging bridge. No network listener.
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    io::{Read, Write},
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixStream,
    },
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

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
    socket: UnixStream,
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

fn path() -> Result<PathBuf> {
    let file = crate::store::data_path()?.with_file_name("tab.sock");
    let parent = file
        .parent()
        .ok_or("Missing data directory")?
        .symlink_metadata()?;
    if !parent.is_dir() || parent.mode() & 0o077 != 0 || parent.uid() != unsafe { libc::geteuid() }
    {
        return Err("Qyroq data directory must be private.".into());
    }
    Ok(file)
}
fn verify(socket: &UnixStream) -> Result<()> {
    use std::os::fd::AsRawFd;
    let mut peer = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut length = std::mem::size_of_val(&peer) as libc::socklen_t;
    // SAFETY: peer and length are writable for the full getsockopt call.
    if unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut peer as *mut libc::ucred).cast(),
            &mut length,
        )
    } != 0
        || peer.uid != unsafe { libc::geteuid() }
    {
        return Err("Native peer rejected".into());
    }
    let other = std::fs::metadata(format!("/proc/{}/exe", peer.pid))?;
    let this = std::fs::metadata("/proc/self/exe")?;
    if other.dev() != this.dev() || other.ino() != this.ino() {
        return Err("Register the running Qyroq executable.".into());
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
    let socket = UnixStream::connect(path()?)?;
    verify(&socket)?;
    let mut output = socket.try_clone()?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut output);
        let _ = output.shutdown(std::net::Shutdown::Both);
    });
    let mut input = socket;
    let mut stdout = std::io::stdout().lock();
    while let Ok(value) = read::<serde_json::Value>(&mut input) {
        write(&mut stdout, value)?
    }
    Ok(())
}
struct Cleanup(PathBuf);
impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub async fn pair() -> Result<(u64, String)> {
    let _guard = PAIRING
        .try_lock()
        .map_err(|_| "Pairing already in progress")?;
    let path = path()?;
    if let Ok(m) = path.symlink_metadata() {
        if !m.file_type().is_socket()
            || !matches!(UnixStream::connect(&path), Err(e) if e.kind()==std::io::ErrorKind::ConnectionRefused)
        {
            return Err("Another pairing listener is active.".into());
        }
        std::fs::remove_file(&path)?;
    }
    let listener = tokio::net::UnixListener::bind(&path)?;
    let _cleanup = Cleanup(path);
    let (peer, _) = tokio::time::timeout(Duration::from_secs(60), listener.accept())
        .await
        .map_err(|_| "Pairing expired. Click Connect tab and then the extension.")??;
    let socket = peer.into_std()?;
    verify(&socket)?;
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(5)))?;
    socket.set_write_timeout(Some(Duration::from_secs(5)))?;
    tokio::task::spawn_blocking(move || {
        let hello: Hello = read(&socket)?;
        let url = crate::integrations::Browser::web_url(&hello.origin)?;
        if url.origin().ascii_serialization() != hello.origin || hello.origin.len() > 512 {
            return Err("Invalid tab origin".into());
        }
        let key = NEXT.fetch_add(1, Ordering::Relaxed);
        write(&socket, json!({"paired":true}))?;
        let label = format!("{} · tab {}", hello.origin, hello.tab);
        *ACTIVE.lock().map_err(|_| "Shared tab unavailable")? = Some(Link {
            key,
            origin: hello.origin,
            tab: hello.tab,
            socket,
        });
        Ok((key, label))
    })
    .await?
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
    tokio::task::spawn_blocking(move || {
        let mut slot = ACTIVE.try_lock().map_err(|_| "Shared tab busy")?;
        let link = slot
            .as_mut()
            .filter(|link| link.key == key)
            .ok_or("Pair the tab again.")?;
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let response = write(&link.socket, json!({"id":id,"op":operation}))
            .and_then(|_| read::<Reply>(&link.socket));
        match response {
            Ok(Reply {
                id: reply,
                text: Some(text),
                error: None,
            }) if id == reply && text.len() <= 32768 => Ok(text),
            Ok(Reply {
                id: reply,
                error: Some(_),
                text: None,
            }) if id == reply => Err("Tab blocked. Check sign-in and localhost scope.".into()),
            _ => {
                *slot = None;
                Err("Tab disconnected or changed. Pair again.".into())
            }
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_frames() {
        assert!(read::<Hello>(&u32::MAX.to_ne_bytes()[..]).is_err());
        let mut data = vec![];
        write(
            &mut data,
            json!({"origin":"https://example.org","tab":1,"command":"unexpected"}),
        )
        .unwrap();
        assert!(read::<Hello>(&data[..]).is_err());
    }
    #[tokio::test]
    async fn wrong_pair_and_revocation_fail_closed() {
        let (a, b) = UnixStream::pair().unwrap();
        verify(&a).unwrap();
        let key = 901;
        *ACTIVE.lock().unwrap() = Some(Link {
            socket: a,
            key,
            origin: "http://localhost".into(),
            tab: 8,
        });
        assert!(request(902, "browser.text").await.is_err());
        assert!(request(key, "browser.type").await.is_err());
        let task = std::thread::spawn(move || {
            let msg: serde_json::Value = read(&b).unwrap();
            write(&b, json!({"id":msg["id"],"text":"fixture"})).unwrap();
        });
        assert_eq!(request(key, "browser.text").await.unwrap(), "fixture");
        task.join().unwrap();
        revoke(key);
        assert!(target(key).is_err());
    }
}
