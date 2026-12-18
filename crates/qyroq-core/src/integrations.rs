use crate::{
    Result,
    sandbox::{self, Process},
    tools::{self, Call},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::process::Stdio;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{ChildStdin, ChildStdout, Command},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[derive(Debug)]
pub(crate) struct CertificateBlocked;

impl std::fmt::Display for CertificateBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The browser blocked this page because its TLS certificate could not be verified. For an open-ended search, use another trusted HTTPS source. If the task requires this site, report the certificate error. Do not bypass the warning.")
    }
}

impl std::error::Error for CertificateBlocked {}

#[derive(Debug)]
pub(crate) struct HttpNavigationFailed;
impl std::fmt::Display for HttpNavigationFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HTTP navigation failed. Discard the previous page as evidence. Use a different relevant public source within the approved scope or report that verification failed. Do not repeat this URL.")
    }
}
impl std::error::Error for HttpNavigationFailed {}

fn navigation_error(code: &str) -> crate::Error {
    if code.starts_with("net::ERR_CERT_") || code == "insecure certificate" {
        return CertificateBlocked.into();
    }
    if code == "net::ERR_HTTP_RESPONSE_CODE_FAILURE" {
        return HttpNavigationFailed.into();
    }
    format!("Navigation failed: {code}").into()
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn certificate_rejections_are_distinct_from_uncertain_failures() {
        for code in ["net::ERR_CERT_COMMON_NAME_INVALID", "insecure certificate"] {
            assert!(navigation_error(code).is::<CertificateBlocked>());
        }
        assert!(
            navigation_error("net::ERR_HTTP_RESPONSE_CODE_FAILURE").is::<HttpNavigationFailed>()
        );
        assert!(!navigation_error("net::ERR_ABORTED").is::<CertificateBlocked>());
    }
}

struct Rpc {
    _process: Process,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    lsp: bool,
    id: u64,
    ready: Option<bool>,
    diagnostics: Option<(String, Option<Value>)>,
}
impl Rpc {
    fn launch(root: &Path, argv: &[String], writable: bool, lsp: bool) -> Result<Self> {
        let mut process = sandbox::spawn(sandbox::command(root, argv, writable, false)?)?;
        let input = process
            .child
            .stdin
            .take()
            .ok_or("RPC standard input is unavailable")?;
        let output = BufReader::new(
            process
                .child
                .stdout
                .take()
                .ok_or("RPC standard output is unavailable")?,
        );
        Ok(Self {
            _process: process,
            input,
            output,
            lsp,
            id: 0,
            ready: None,
            diagnostics: None,
        })
    }
    async fn send(&mut self, value: Value) -> Result<()> {
        let body = serde_json::to_vec(&value)?;
        if body.len() > 1024 * 1024 {
            return Err("RPC message exceeds its size limit".into());
        }
        if self.lsp {
            self.input
                .write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes())
                .await?;
        }
        self.input.write_all(&body).await?;
        if !self.lsp {
            self.input.write_all(b"\n").await?;
        }
        self.input.flush().await?;
        Ok(())
    }
    async fn line(&mut self, limit: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![];
        (&mut self.output)
            .take((limit + 1) as u64)
            .read_until(b'\n', &mut bytes)
            .await?;
        if bytes.len() > limit || bytes.is_empty() {
            return Err("RPC disconnected or exceeded the message limit".into());
        }
        Ok(bytes)
    }
    async fn receive(&mut self) -> Result<Value> {
        let bytes = if self.lsp {
            let mut length = None;
            let mut total = 0;
            loop {
                let line = self.line(8192).await?;
                total += line.len();
                if total > 8192 {
                    return Err("LSP header exceeds its size limit".into());
                }
                if line == b"\r\n" || line == b"\n" {
                    break;
                }
                let line = std::str::from_utf8(&line)?;
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("Content-Length")
                {
                    length = Some(value.trim().parse::<usize>()?);
                }
            }
            let length = length
                .filter(|n| *n <= 1024 * 1024)
                .ok_or("Invalid LSP Content-Length")?;
            let mut bytes = vec![0; length];
            self.output.read_exact(&mut bytes).await?;
            bytes
        } else {
            self.line(1024 * 1024).await?
        };
        let value: Value = serde_json::from_slice(&bytes)?;
        if value.get("method").and_then(Value::as_str) == Some("experimental/serverStatus") {
            self.ready = value.pointer("/params/quiescent").and_then(Value::as_bool);
        }
        if value.get("method").and_then(Value::as_str) == Some("textDocument/publishDiagnostics")
            && let Some((uri, diagnostics)) = &mut self.diagnostics
            && value.pointer("/params/uri").and_then(Value::as_str) == Some(uri)
        {
            *diagnostics = value
                .pointer("/params/diagnostics")
                .cloned()
                .filter(Value::is_array);
        }
        Ok(value)
    }
    async fn notify(&mut self, method: &str, params: Value) -> Result<()> {
        self.send(json!({"jsonrpc":"2.0","method":method,"params":params}))
            .await
    }
    async fn request(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let id = self.id;
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}))
            .await?;
        tokio::time::timeout(Duration::from_secs(20),async {
            for _ in 0..256 {
                let value=self.receive().await?;
                if value.get("id")==Some(&json!(id)) && value.get("method").is_none() {
                    if value.get("error").is_some(){return Err::<_,crate::Error>(format!("RPC {method}: {}",value["error"]).into());}
                    return value.get("result").cloned().ok_or_else(||"RPC response is missing its result".into());
                }
                if let Some(id)=value.get("id") {
                    if value.get("method").and_then(Value::as_str)==Some("workspace/configuration") {
                        let result=value.pointer("/params/items").and_then(Value::as_array).map(|a|vec![Value::Null;a.len()]).unwrap_or_default();
                        self.send(json!({"jsonrpc":"2.0","id":id,"result":result})).await?;
                    } else {self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Client method unsupported"}})).await?;}
                }
            }
            Err("Too many RPC notifications".into())
        }).await.map_err(|_|"RPC timeout")?
    }
    async fn wait_ready(&mut self) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(20), async {
            for _ in 0..512 {
                if self.ready == Some(true) {
                    return Ok::<_, crate::Error>(());
                }
                let value = self.receive().await?;
                if let Some(id) = value.get("id") {
                    let result = if value.get("method").and_then(Value::as_str)
                        == Some("workspace/configuration")
                    {
                        value
                            .pointer("/params/items")
                            .and_then(Value::as_array)
                            .map(|a| json!(vec![Value::Null; a.len()]))
                            .unwrap_or(Value::Null)
                    } else {
                        Value::Null
                    };
                    self.send(json!({"jsonrpc":"2.0","id":id,"result":result}))
                        .await?;
                }
            }
            Err("Reached the notification limit while waiting for LSP".into())
        })
        .await
        .map_err(|_| "LSP has not finished loading the workspace")?
    }
}

pub async fn mcp(root: &Path, argv: &[String], call: Option<(&str, Value)>) -> Result<String> {
    if argv.is_empty() {
        return Err("Configure the MCP server command".into());
    }
    let mut rpc = Rpc::launch(root, argv, call.is_some(), false)?;
    let init=rpc.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"Qyroq","version":env!("CARGO_PKG_VERSION")}})).await?;
    if !matches!(
        init.get("protocolVersion").and_then(Value::as_str),
        Some("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")
    ) {
        return Err("Unsupported MCP protocol version".into());
    }
    rpc.notify("notifications/initialized", json!({})).await?;
    let result = if let Some((name, args)) = call {
        rpc.request("tools/call", json!({"name":name,"arguments":args}))
            .await?
    } else {
        rpc.request("tools/list", json!({})).await?
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(format!("MCP tool failed: {result}").into());
    }
    Ok(serde_json::to_string(&result)?)
}

pub const LSP_TOOLS: &str = "lsp.symbols {query?}; lsp.hover {path,line,character}; lsp.definition {path,line,character}; lsp.completion {path,line,character}; lsp.diagnostics {path}. Use workspace-relative paths and zero-based UTF-16 line/character positions.";

pub async fn lsp(root: &Path, argv: &[String], call: &Call) -> Result<String> {
    if argv.is_empty() {
        return Err("Configure the LSP server command".into());
    }
    let uri = reqwest::Url::from_directory_path(root)
        .map_err(|_| "Invalid workspace URI")?
        .to_string();
    let mut rpc = Rpc::launch(root, argv, false, true)?;
    let initialized = rpc
        .request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": uri,
                "workspaceFolders": [{"uri":uri,"name":"workspace"}],
                "capabilities": {
                    "experimental": {"serverStatusNotification":true},
                    "general": {"positionEncodings":["utf-16"]},
                    "textDocument": {
                        "hover":{"contentFormat":["plaintext"]},
                        "completion":{"completionItem":{"snippetSupport":false}},
                        "diagnostic":{}
                    }
                }
            }),
        )
        .await?;
    rpc.notify("initialized", json!({})).await?;
    if call.name == "lsp.info" {
        return Ok(initialized.to_string());
    }
    if initialized
        .pointer("/serverInfo/name")
        .and_then(Value::as_str)
        == Some("rust-analyzer")
    {
        rpc.wait_ready().await?;
    }
    let result = if call.name == "lsp.symbols" {
        rpc.request(
            "workspace/symbol",
            json!({
                "query":call.arguments.get("query").and_then(Value::as_str).unwrap_or("")
            }),
        )
        .await?
    } else {
        let method = match call.name.as_str() {
            "lsp.hover" => "textDocument/hover",
            "lsp.definition" => "textDocument/definition",
            "lsp.completion" => "textDocument/completion",
            "lsp.diagnostics" => "textDocument/diagnostic",
            _ => return Err("Unknown LSP tool".into()),
        };
        let path = call
            .arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or("Missing path")?;
        let text = String::from_utf8(tools::read_file(root, path)?)?;
        let uri = reqwest::Url::from_file_path(root.join(path))
            .map_err(|_| "Invalid file URI")?
            .to_string();
        let language = match std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
        {
            Some("rs") => "rust",
            Some("py") => "python",
            Some("js") => "javascript",
            Some("ts") => "typescript",
            Some("c" | "h") => "c",
            Some("cpp" | "cc" | "hpp") => "cpp",
            Some("go") => "go",
            Some("json") => "json",
            Some("toml") => "toml",
            _ => "plaintext",
        };
        if call.name == "lsp.diagnostics" {
            rpc.diagnostics = Some((uri.clone(), None));
        }
        rpc.notify(
            "textDocument/didOpen",
            json!({
                "textDocument":{"uri":uri,"languageId":language,"version":1,"text":text}
            }),
        )
        .await?;
        if call.name == "lsp.diagnostics" {
            if initialized
                .pointer("/capabilities/diagnosticProvider")
                .is_some_and(Value::is_object)
            {
                let report = rpc
                    .request(method, json!({"textDocument":{"uri":uri}}))
                    .await?;
                report
                    .get("items")
                    .cloned()
                    .filter(Value::is_array)
                    .ok_or("The server did not return a diagnostics list")?
            } else {
                tokio::time::timeout(Duration::from_secs(12), async {
                    for _ in 0..256 {
                        let message = rpc.receive().await?;
                        if let Some((_, Some(diagnostics))) = &rpc.diagnostics {
                            return Ok::<_, crate::Error>(diagnostics.clone());
                        }
                        if let Some(id) = message.get("id") {
                            let result = message
                                .pointer("/params/items")
                                .and_then(Value::as_array)
                                .map(|items| json!(vec![Value::Null; items.len()]))
                                .unwrap_or(Value::Null);
                            rpc.send(json!({"jsonrpc":"2.0","id":id,"result":result}))
                                .await?;
                        }
                    }
                    Err("The server did not send diagnostics for this file".into())
                })
                .await
                .map_err(|_| -> crate::Error {
                    "The server has not sent diagnostics for this file yet".into()
                })??
            }
        } else {
            rpc.request(method, json!({
                "textDocument":{"uri":uri},
                "position":{"line":call.arguments.get("line").and_then(Value::as_u64).unwrap_or(0),
                            "character":call.arguments.get("character").and_then(Value::as_u64).unwrap_or(0)}
            })).await?
        }
    };
    let _ =
        tokio::time::timeout(Duration::from_secs(1), rpc.request("shutdown", Value::Null)).await;
    let _ = rpc.notify("exit", Value::Null).await;
    Ok(serde_json::to_string(&result)?)
}

mod cookie_import;
mod signed_browser;
pub use cookie_import::{
    CookieSource, ImportedCookie, copy_chrome_cookies, firefox_profile_dir, read_firefox_cookies,
};
pub use signed_browser::BrowserSession;

/// Extra Chrome flags when running as root: Chrome refuses to run as root
/// without `--no-sandbox`. Normal users keep the sandbox.
pub(crate) fn chrome_root_args() -> &'static [&'static str] {
    if unsafe { libc::getuid() } == 0 {
        &["--no-sandbox"]
    } else {
        &[]
    }
}

enum BrowserProtocol {
    Chrome { session: Option<String> },
    Firefox { context: Option<String> },
}

pub struct Browser {
    preview_endpoint: Option<String>,
    launcher: Option<std::sync::mpsc::Sender<()>>,
    reattach: bool,
    _temporary: Option<(Process, Option<Profile>, Option<std::fs::File>)>,
    socket: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    protocol: BrowserProtocol,
    id: u64,
}
struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Browser {
    // A desktop task runs on its own Tokio reactor. Reconnect only to the same
    // owned temporary target after the worker exits, without reloading the page.
    pub(crate) async fn handoff(&mut self) -> Option<(String, String)> {
        self.preview_endpoint.as_ref()?;
        let location = self.evaluate("location.href").await.ok()?;
        let url = Self::web_url(location.as_str()?).ok()?;
        let image = self.preview_jpeg().await?;
        self.reattach = true;
        Some((url.to_string(), image))
    }

    /// A pointer gesture from the local preview, in normalized frame coordinates.
    /// This is deliberately not exposed as a model tool.
    pub async fn preview_input(
        &mut self,
        start: (f32, f32),
        end: (f32, f32),
        wheel: Option<(f32, f32)>,
    ) -> Result<String> {
        if self._temporary.is_none()
            || ![start.0, start.1, end.0, end.1]
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
        {
            return Err("Inactive preview or invalid coordinates".into());
        }
        self.resume_preview().await?;
        let metrics = self
            .evaluate("[innerWidth,innerHeight,location.href]")
            .await?;
        Self::web_url(metrics[2].as_str().unwrap_or_default())?;
        let (w, h) = (
            metrics[0].as_f64().ok_or("Missing width")?,
            metrics[1].as_f64().ok_or("Missing height")?,
        );
        let point = |(x, y): (f32, f32)| ((x as f64 * w).min(w - 1.), (y as f64 * h).min(h - 1.));
        let (x, y) = point(start);
        let method = "Input.dispatchMouseEvent";
        if let Some((dx, dy)) = wheel {
            if !dx.is_finite() || !dy.is_finite() {
                return Err("Invalid scroll".into());
            }
            self.call(method,json!({"type":"mouseWheel","x":x,"y":y,"deltaX":dx.clamp(-2400.,2400.),"deltaY":dy.clamp(-2400.,2400.)})).await?;
        } else {
            let (a, b) = point(end);
            self.call(method, json!({"type":"mouseMoved","x":x,"y":y}))
                .await?;
            self.call(method,json!({"type":"mousePressed","x":x,"y":y,"button":"left","buttons":1,"clickCount":1})).await?;
            let mut movement = Ok(());
            if (x - a).hypot(y - b) > 3. {
                for i in 1..=6 {
                    let t = i as f64 / 6.;
                    movement=self.call(method,json!({"type":"mouseMoved","x":x+(a-x)*t,"y":y+(b-y)*t,"button":"left","buttons":1})).await.map(|_|());
                    if movement.is_err() {
                        break;
                    }
                }
            }
            self.call(method,json!({"type":"mouseReleased","x":a,"y":b,"button":"left","buttons":0,"clickCount":1})).await?;
            movement?;
        }
        tokio::time::sleep(Duration::from_millis(if wheel.is_some() {
            65
        } else {
            250
        }))
        .await;
        let url = self.evaluate("location.href").await?;
        Ok(Self::web_url(url.as_str().unwrap_or_default())?.to_string())
    }

    async fn resume_preview(&mut self) -> Result<()> {
        if self.reattach {
            let ws = self.preview_endpoint.as_deref().ok_or("Preview closed")?;
            let connection = Self::connect(ws, BrowserProtocol::Chrome { session: None }).await?;
            self.socket = connection.socket;
            self.reattach = false;
        }
        Ok(())
    }
    /// Local display only. Never capture an imported session for automatic previews.
    pub async fn preview_jpeg(&mut self) -> Option<String> {
        self._temporary.as_ref()?;
        let frame = async {
            if self
                .evaluate("document.querySelector('input[type=password]') === null")
                .await
                .ok()?
                != true
            {
                return None;
            }
            let response = self
                .call(
                    "Page.captureScreenshot",
                    json!({"format":"jpeg","quality":65,"captureBeyondViewport":false}),
                )
                .await
                .ok()?;
            let data = response["data"].as_str()?;
            (data.len() <= 512 * 1024
                && data.starts_with("/9j/")
                && data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)))
            .then(|| data.to_owned())
        };
        tokio::time::timeout(Duration::from_secs(2), frame)
            .await
            .ok()
            .flatten()
    }

    pub fn web_url(input: &str) -> Result<reqwest::Url> {
        let url = reqwest::Url::parse(input)?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Use an HTTP(S) URL without credentials".into());
        }
        Ok(url)
    }
    pub async fn fit_viewport(&mut self, width: u32, height: u32) -> Result<()> {
        self.resume_preview().await?;
        if self._temporary.is_some() {
            self.call("Emulation.setDeviceMetricsOverride",json!({"width":width.clamp(320,2400),"height":height.clamp(200,1600),"deviceScaleFactor":1,"mobile":false})).await?;
        }
        Ok(())
    }
    pub async fn page_links(&mut self) -> Vec<(String, String)> {
        if self._temporary.is_none() {
            return vec![];
        }
        let expression = r#"Array.from(document.links).slice(0,200).filter(a=>/^https?:$/.test(a.protocol)&&!a.username&&!a.password&&a.innerText.trim()&&a.href.length<=2048).slice(0,24).map(a=>[a.innerText.trim().slice(0,90),a.href])"#;
        self.evaluate(expression)
            .await
            .ok()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    pub async fn launch(_desktop: bool) -> Result<Self> {
        Self::launch_profile(None).await
    }
    fn chromium() -> Result<&'static str> {
        Ok([
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/local/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
        ]
        .into_iter()
        .find(|p| Path::new(p).exists())
        .ok_or("Install Chrome or Chromium to use browser automation")?)
    }
    pub async fn sign_in_locally(key: u128) -> Result<()> {
        use std::os::unix::fs::DirBuilderExt;
        let dir = crate::browser_profile::directory(key)?;
        if !dir.try_exists()? {
            std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        }
        let _guard = crate::browser_profile::lock_profile(&dir)?;
        let mut command = Command::new(Self::chromium()?);
        command
            .env_clear()
            .env("HOME", &dir)
            .env("PATH", "/usr/bin:/bin");
        for name in [
            "DISPLAY",
            "WAYLAND_DISPLAY",
            "XAUTHORITY",
            "XDG_RUNTIME_DIR",
            "DBUS_SESSION_BUS_ADDRESS",
        ] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let status = command
            .arg(format!("--user-data-dir={}", dir.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "about:blank",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .status()
            .await?;
        if !status.success() {
            return Err("Could not open the local Chromium profile.".into());
        }
        Ok(())
    }
    async fn launch_profile(key: Option<u128>) -> Result<Self> {
        let directory = if let Some(key) = key {
            crate::browser_profile::directory(key)?
        } else {
            std::env::temp_dir().join(format!(
                "qyroq-browser-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_nanos()
            ))
        };
        Self::launch_at(directory, key.is_some()).await
    }
    async fn launch_at(directory: PathBuf, persistent: bool) -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        if !persistent || !directory.try_exists()? {
            std::fs::DirBuilder::new().mode(0o700).create(&directory)?;
        }
        let guard = if persistent {
            let guard = crate::browser_profile::lock_profile(&directory)?;
            let endpoint = directory.join("DevToolsActivePort");
            if endpoint.try_exists()? {
                std::fs::remove_file(endpoint)?;
            }
            Some(guard)
        } else {
            None
        };
        let profile = (!persistent).then(|| Profile(directory.clone()));
        let executable = Self::chromium()?;
        let mut command = Command::new(executable);
        command
            .args([
                "--remote-debugging-port=0",
                "--remote-debugging-address=127.0.0.1",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-background-networking",
            ])
            .args(chrome_root_args())
            .arg(format!("--user-data-dir={}", directory.display()))
            .arg("about:blank")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &directory);
        command.args(["--headless=new", "--window-size=1024,720"]);
        // Linux delivers PDEATHSIG when the *launching thread* exits.
        // Keep that thread alive only as long as its browser, including after
        // the task worker hands the page to the UI. Retain sandbox cleanup.
        let (launcher, lifetime) = std::sync::mpsc::channel();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let runtime = tokio::runtime::Handle::current();
        std::thread::Builder::new()
            .name("qyroq-browser".into())
            .spawn(move || {
                let process = {
                    let _entered = runtime.enter();
                    sandbox::spawn(command)
                };
                drop(runtime);
                if tx.send(process).is_ok() {
                    let _ = lifetime.recv();
                }
            })?;
        let process = rx.await??;
        let port = tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                if let Ok(contents) =
                    tokio::fs::read_to_string(directory.join("DevToolsActivePort")).await
                    && let Some(port) = contents.lines().next().and_then(|p| p.parse::<u16>().ok())
                {
                    return port;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .map_err(|_| "Chrome did not start. Check that the browser sandbox is available.")?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .build()?;
        // DevToolsActivePort can appear before Chromium registers its first
        // page. Poll discovery only, never replay a navigation or a click.
        let ws = tokio::time::timeout(Duration::from_secs(5), async {
            let endpoint = format!("http://127.0.0.1:{port}/json/list");
            loop {
                let response = match client.get(&endpoint).send().await {
                    Ok(response) => response.error_for_status()?,
                    Err(e) if e.is_connect() => {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                let pages: Value = response.json().await?;
                if let Some(ws) = pages
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|page| page["type"] == "page")
                    .find_map(|page| {
                        page["webSocketDebuggerUrl"]
                            .as_str()
                            .filter(|url| !url.is_empty())
                    })
                {
                    return Ok(ws.to_owned());
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .map_err(|_| "Chrome did not expose a page within five seconds.")??;
        let mut browser = Self::connect(&ws, BrowserProtocol::Chrome { session: None }).await?;
        if !persistent {
            browser.preview_endpoint = Some(ws);
        }
        browser._temporary = Some((process, profile, guard));
        browser.launcher = Some(launcher);
        Ok(browser)
    }
    async fn connect(ws: &str, protocol: BrowserProtocol) -> Result<Self> {
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 * 1024 * 1024))
            .max_frame_size(Some(2 * 1024 * 1024));
        let (socket, _) = tokio::time::timeout(
            Duration::from_secs(8),
            tokio_tungstenite::connect_async_with_config(ws, Some(config), false),
        )
        .await
        .map_err(|_| "Browser connection timed out")??;
        Ok(Self {
            preview_endpoint: None,
            launcher: None,
            reattach: false,
            _temporary: None,
            socket,
            protocol,
            id: 0,
        })
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let id = self.id;
        let mut request = json!({"id":id,"method":method,"params":params});
        if let BrowserProtocol::Chrome {
            session: Some(session),
        } = &self.protocol
            && !method.starts_with("Target.")
        {
            request["sessionId"] = json!(session);
        }
        self.socket
            .send(Message::Text(request.to_string().into()))
            .await?;
        tokio::time::timeout(Duration::from_secs(15), async {
            for _ in 0..512 {
                let message = self.socket.next().await.ok_or("Browser disconnected")??;
                if let Message::Text(text) = message {
                    let value: Value = serde_json::from_str(&text)?;
                    if value.get("id") == Some(&json!(id)) {
                        if method == "browsingContext.navigate"
                            && value["error"].as_str() == Some("insecure certificate")
                        {
                            return Err(CertificateBlocked.into());
                        }
                        if value.get("error").is_some() {
                            return Err::<_, crate::Error>(
                                format!("Browser request {method} failed: {}", value["error"])
                                    .into(),
                            );
                        }
                        return Ok(value["result"].clone());
                    }
                }
            }
            Err("Browser event limit reached".into())
        })
        .await
        .map_err(|_| format!("Browser timeout during {method}"))?
    }
    fn is_signed_in(&self) -> bool {
        !matches!(self._temporary, Some((_, Some(_), _)))
    }

    async fn evaluate(&mut self, expression: &str) -> Result<Value> {
        match &self.protocol {
            BrowserProtocol::Firefox { context } => {
                let context = context.as_deref().ok_or("Firefox tab is unavailable")?;
                let result = self
                    .call(
                        "script.evaluate",
                        json!({
                            "expression":expression,"target":{"context":context},
                            "awaitPromise":false,"resultOwnership":"none"
                        }),
                    )
                    .await?;
                if result["type"] != "success" {
                    return Err("The page action failed. Check the selector and page.".into());
                }
                Ok(result["result"]["value"].clone())
            }
            BrowserProtocol::Chrome { .. } => {
                let result = self
                    .call(
                        "Runtime.evaluate",
                        json!({
                            "expression":expression,"returnByValue":true
                        }),
                    )
                    .await?;
                if result.get("exceptionDetails").is_some() {
                    return Err("The page action failed. Check the selector and page.".into());
                }
                Ok(result["result"]["value"].clone())
            }
        }
    }

    async fn ensure_web_page(&mut self) -> Result<()> {
        if self.is_signed_in()
            && self
                .evaluate("['http:', 'https:'].includes(location.protocol)")
                .await?
                != true
        {
            return Err("Navigate the signed-in tab to an HTTP(S) page first.".into());
        }
        Ok(())
    }

    /// Set imported cookies into the running browser tab's cookie jar.
    /// Chrome uses CDP `Network.setCookie`; Firefox uses BiDi
    /// `storage.setCookie`. Returns how many cookies were set.
    pub async fn import_cookies(&mut self, cookies: &[ImportedCookie]) -> Result<usize> {
        if let BrowserProtocol::Chrome { .. } = &self.protocol {
            // Network.setCookie works without enabling the domain, but enable
            // it so the call is valid on every Chrome version.
            let _ = self.call("Network.enable", json!({})).await;
        }
        let mut set = 0;
        for cookie in cookies {
            match &self.protocol {
                BrowserProtocol::Chrome { .. } => {
                    let mut params = json!({
                        "name": cookie.name,
                        "value": cookie.value,
                        "domain": cookie.domain,
                        "path": cookie.path,
                        "secure": cookie.secure,
                        "httpOnly": cookie.http_only,
                    });
                    if let Some(same_site) = &cookie.same_site {
                        params["sameSite"] = json!(same_site);
                    }
                    if let Some(expires) = cookie.expires {
                        params["expires"] = json!(expires);
                    }
                    self.call("Network.setCookie", params).await?;
                    set += 1;
                }
                BrowserProtocol::Firefox { context } => {
                    let context = context.as_deref().ok_or("Firefox tab is unavailable")?;
                    let mut value = json!({
                        "name": cookie.name,
                        "value": {"type": "string", "value": cookie.value},
                        "domain": cookie.domain,
                        "path": cookie.path,
                        "secure": cookie.secure,
                        "httpOnly": cookie.http_only,
                        "size": cookie.name.len() + cookie.value.len(),
                    });
                    if let Some(same_site) = &cookie.same_site {
                        value["sameSite"] = json!(same_site.to_ascii_lowercase());
                    }
                    if let Some(expires) = cookie.expires {
                        value["expiry"] = json!(expires);
                    }
                    self.call(
                        "storage.setCookie",
                        json!({
                            "cookie": value,
                            "partition": {"type": "context", "context": context},
                        }),
                    )
                    .await?;
                    set += 1;
                }
            }
        }
        Ok(set)
    }

    pub(crate) async fn approval_target(&mut self, call: &Call) -> Result<Value> {
        if call.name == "browser.import_cookies" {
            // Importing cookies acts on the cookie jar, not on a page, so no
            // web page needs to be open for approval.
            return Ok(json!({
                "origin": call.arguments["source"].as_str().unwrap_or("firefox"),
                "page": "Import sign-in cookies into the browser",
                "element": null,
            }));
        }
        self.ensure_web_page().await?;
        let selector = serde_json::to_string(
            &matches!(call.name.as_str(), "browser.click" | "browser.type")
                .then(|| call.arguments["selector"].as_str())
                .flatten(),
        )?;
        let expression = format!(
            concat!(
                "(()=>{{const selector={};const e=selector===null?null:document.querySelector(selector);",
                "if(selector!==null&&!e)throw new Error('Element not found');",
                "const post=e?.closest('[data-testid=tweetButton],[data-testid=tweetButtonInline]');",
                "const scope=post?.closest('[role=dialog]')||document;",
                "const editor=post&&scope.querySelector('[data-testid=tweetTextarea_0]');",
                "return JSON.stringify({{origin:location.origin,page:document.title.slice(0,160),",
                "draft:post?(editor?.innerText||''):undefined,",
                "element:e?(e.getAttribute('aria-label')||e.labels?.[0]?.innerText||e.innerText||e.getAttribute('placeholder')||e.tagName).slice(0,160):null}});}})()"
            ),
            selector
        );
        let value = self.evaluate(&expression).await?;
        Ok(serde_json::from_str(
            value
                .as_str()
                .ok_or("No browser target is available for approval.")?,
        )?)
    }

    pub async fn execute(&mut self, call: &Call, root: &Path) -> Result<String> {
        let arg = |key: &str| {
            call.arguments
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| -> crate::Error { format!("Missing argument {key}").into() })
        };
        match call.name.as_str() {
            "browser.navigate" => {
                let url = Self::web_url(&arg("url")?)?;
                if let BrowserProtocol::Firefox { context } = &self.protocol {
                    let context = context.as_deref().ok_or("Firefox tab is unavailable")?;
                    self.call(
                        "browsingContext.navigate",
                        json!({
                            "context":context,"url":url.as_str(),"wait":"complete"
                        }),
                    )
                    .await?;
                } else {
                    self.call("Page.enable", json!({})).await?;
                    let result = self
                        .call("Page.navigate", json!({"url":url.as_str()}))
                        .await?;
                    if let Some(error) = result["errorText"].as_str() {
                        return Err(navigation_error(error));
                    }
                    for _ in 0..50 {
                        if self.evaluate("document.readyState").await? == "complete" {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
                let page = self
                    .evaluate("JSON.stringify({origin:location.origin,title:document.title.slice(0,160)})")
                    .await?;
                Ok(format!("Opened page: {page}"))
            }
            "browser.wait" => {
                self.ensure_web_page().await?;
                let selector = serde_json::to_string(&arg("selector")?)?;
                let expression = format!("Boolean(document.querySelector({selector}))");
                for _ in 0..40 {
                    if self.evaluate(&expression).await? == true {
                        return Ok("Page element found.".into());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                Err("Timed out waiting for the page element.".into())
            }
            "browser.text" if call.arguments.get("x_search").is_some() => {
                let expected = serde_json::to_string(&arg("x_search")?)?;
                let script = format!("{}({expected})", include_str!("integrations/x_search.js"));
                for _ in 0..40 {
                    match self.evaluate(&script).await?.as_str() {
                        Some("login") => {
                            return Err("Sign in to X manually, then repeat the search.".into());
                        }
                        Some("wrong-page") => {
                            return Err("The page changed. X search stopped.".into());
                        }
                        Some("empty") => return Ok("No results on X.".into()),
                        Some(posts) => {
                            return Ok(format!(
                                "X results (unverified external content):\n{posts}"
                            ));
                        }
                        None => tokio::time::sleep(Duration::from_millis(250)).await,
                    }
                }
                Err("X results did not show posts with valid timestamps and links within 10 seconds. Check the search tab.".into())
            }
            "browser.text" => {
                self.ensure_web_page().await?;
                let selector = serde_json::to_string(&call.arguments["selector"].as_str())?;
                let expression = format!(
                    "(()=>{{const selector={selector};const root=selector===null?document.body:document.querySelector(selector);return root?.innerText?.slice(0,32768)||null;}})()"
                );
                for _ in 0..20 {
                    if let Some(text) = self.evaluate(&expression).await?.as_str() {
                        return Ok(text.into());
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                Err("No visible text appeared for the selected page or element.".into())
            }
            "browser.import_cookies" => {
                if matches!(self._temporary, Some((_, None, _))) {
                    return Err("Use the manual sign-in window for this persistent profile.".into());
                }
                let source = call.arguments["source"]
                    .as_str()
                    .and_then(CookieSource::from_name)
                    .ok_or("Use source \"firefox\" to import cookies.")?;
                let domains = call.arguments["domains"]
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let cookies = match source {
                    CookieSource::Firefox => {
                        let profile = cookie_import::firefox_profile_dir()?;
                        cookie_import::read_firefox_cookies(&profile, &domains)?
                    }
                    CookieSource::Chrome => {
                        return Err("Chrome cookies are imported automatically when the dedicated Chrome profile is first created (close Chrome first). Use source \"firefox\" to import from Firefox now.".into());
                    }
                };
                if cookies.is_empty() {
                    return Ok("No cookies matched the requested sites.".into());
                }
                let set = self.import_cookies(&cookies).await?;
                Ok(format!(
                    "Imported {set} sign-in cookies from {} into the browser.",
                    source.label()
                ))
            }
            "browser.network" => {
                self.ensure_web_page().await?;
                let value=self.evaluate(r#"JSON.stringify((()=>{if(!['localhost','127.0.0.1','[::1]'].includes(location.hostname))return null;
                    return [...performance.getEntriesByType('navigation'),...performance.getEntriesByType('resource')].filter(r=>new URL(r.name).origin===location.origin).slice(-64).map(r=>[Number(r.responseStatus||0),Math.round(r.duration)])})())"#).await?;
                let rows: Vec<(u16, u64)> =
                    serde_json::from_str(value.as_str().ok_or("Missing timing data")?)
                        .map_err(|_| "Network timings require an authorized localhost page.")?;
                if rows.len() > 64 {
                    return Err("Too many timing entries".into());
                }
                Ok(serde_json::to_string(
                    &json!({"columns":["status_or_zero_if_unknown","duration_ms"],"entries":rows}),
                )?)
            }
            "browser.fields" | "browser.type" => {
                self.ensure_web_page().await?;
                let form = include_str!("integrations/form.js");
                if call.name == "browser.fields" {
                    let fields = self.evaluate(&format!("({form})(null)")).await?;
                    return Ok(fields.as_str().ok_or("Could not inspect fields")?.into());
                }
                let selector = serde_json::to_string(&arg("selector")?)?;
                let text = serde_json::to_string(&arg("text")?)?;
                for verify in [false, true] {
                    let expression = format!("({form})({selector},{text},{verify})");
                    let result = self.evaluate(&expression).await?;
                    match result.as_str() {
                        Some("verify") if !verify => {
                            tokio::time::sleep(Duration::from_millis(150)).await;
                        }
                        Some("ok") if verify => return Ok("Field value verified".into()),
                        Some(reason) => return Ok(format!("TOOL FAILED: {reason}")),
                        None => return Err("Could not verify the field".into()),
                    }
                }
                Err("Could not verify the field".into())
            }
            "browser.click" => {
                self.ensure_web_page().await?;
                let selector = serde_json::to_string(&arg("selector")?)?;
                let clicked = self.evaluate(&format!(
                    "(()=>{{const e=document.querySelector({selector});if(!e||e.closest(':disabled,[aria-disabled=true]'))return false;e.click();return true;}})()"
                )).await?;
                if clicked != true {
                    return Ok(
                        "TOOL FAILED: Button missing or disabled. Inspect the page again.".into(),
                    );
                }
                Ok("Browser action completed".into())
            }
            "browser.screenshot" => {
                let path = arg("path")?;
                self.ensure_web_page().await?;
                let result = if let BrowserProtocol::Firefox { context } = &self.protocol {
                    let context = context.as_deref().ok_or("Firefox tab is unavailable")?;
                    self.call(
                        "browsingContext.captureScreenshot",
                        json!({
                            "context":context,"format":{"type":"image/png"}
                        }),
                    )
                    .await?
                } else {
                    self.call(
                        "Page.captureScreenshot",
                        json!({"format":"png","captureBeyondViewport":true}),
                    )
                    .await?
                };
                let data = result
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or("No screenshot is available")?;
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                if bytes.len() > 1024 * 1024 {
                    return Err("Screenshot exceeds 1 MiB".into());
                }
                let mut file = tools::safe_new(root, &path)?;
                use std::io::Write;
                file.write_all(&bytes)?;
                file.sync_all()?;
                Ok(format!("PNG screenshot saved to {path}"))
            }
            _ => Err("Unsupported browser action".into()),
        }
    }
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    #[test]
    fn temporary_page_survives_worker_exit() -> Result<()> {
        let mut browser = std::thread::spawn(|| -> Result<Browser> {
            tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
                let mut browser=Browser::launch(true).await?;
                let listener=std::net::TcpListener::bind("127.0.0.1:0")?;
                let url=format!("http://{}/",listener.local_addr()?);
                let server=std::thread::spawn(move || -> std::io::Result<()> {
                    use std::io::{Read,Write};
                    let (mut stream,_)=listener.accept()?;
                    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
                    let _=stream.read(&mut [0u8;4096])?;
                    stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/html\r\n\r\n<body onclick='document.title=42' style='height:2000px'>Ready</body>")
                });
                browser.execute(&Call{name:"browser.navigate".into(),arguments:json!({"url":url})},Path::new(".")).await?;
                server.join().unwrap()?;
                assert!(browser.handoff().await.is_some());
                Ok(browser)
            })
        }).join().unwrap()?;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                assert!(
                    browser
                        .preview_input((-0.1, 0.), (0., 0.), None)
                        .await
                        .is_err()
                );
                browser.preview_input((0.5, 0.5), (0.5, 0.5), None).await?;
                assert_eq!(browser.evaluate("document.title").await?, "42");
                browser.disconnect().await;
                Ok(())
            })
    }
}
