use crate::{
    Result,
    sandbox::{self, Process},
    tools::{self, Call},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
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

struct Rpc {
    _process: Process,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    lsp: bool,
    id: u64,
    ready: Option<bool>,
}
impl Rpc {
    fn launch(root: &Path, argv: &[String], writable: bool, lsp: bool) -> Result<Self> {
        let mut process = sandbox::spawn(sandbox::command(root, argv, writable, false)?)?;
        let input = process
            .child
            .stdin
            .take()
            .ok_or("stdin RPC tidak tersedia")?;
        let output = BufReader::new(
            process
                .child
                .stdout
                .take()
                .ok_or("stdout RPC tidak tersedia")?,
        );
        Ok(Self {
            _process: process,
            input,
            output,
            lsp,
            id: 0,
            ready: None,
        })
    }
    async fn send(&mut self, value: Value) -> Result<()> {
        let body = serde_json::to_vec(&value)?;
        if body.len() > 1024 * 1024 {
            return Err("Pesan RPC terlalu besar".into());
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
            return Err("RPC terputus atau melebihi batas pesan".into());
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
                    return Err("Header LSP terlalu besar".into());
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
                .ok_or("Content-Length LSP tidak valid")?;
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
                    return value.get("result").cloned().ok_or_else(||"RPC tanpa result".into());
                }
                if let Some(id)=value.get("id") {
                    if value.get("method").and_then(Value::as_str)==Some("workspace/configuration") {
                        let result=value.pointer("/params/items").and_then(Value::as_array).map(|a|vec![Value::Null;a.len()]).unwrap_or_default();
                        self.send(json!({"jsonrpc":"2.0","id":id,"result":result})).await?;
                    } else {self.send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Client method unsupported"}})).await?;}
                }
            }
            Err("Terlalu banyak notifikasi RPC".into())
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
            Err("Batas notifikasi saat menunggu LSP".into())
        })
        .await
        .map_err(|_| "LSP belum selesai memuat workspace")?
    }
}

pub async fn mcp(root: &Path, argv: &[String], call: Option<(&str, Value)>) -> Result<String> {
    if argv.is_empty() {
        return Err("Konfigurasi perintah MCP belum diisi".into());
    }
    let mut rpc = Rpc::launch(root, argv, call.is_some(), false)?;
    let init=rpc.request("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"Qyroq","version":env!("CARGO_PKG_VERSION")}})).await?;
    if !matches!(
        init.get("protocolVersion").and_then(Value::as_str),
        Some("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")
    ) {
        return Err("Versi protokol MCP tidak didukung".into());
    }
    rpc.notify("notifications/initialized", json!({})).await?;
    let result = if let Some((name, args)) = call {
        rpc.request("tools/call", json!({"name":name,"arguments":args}))
            .await?
    } else {
        rpc.request("tools/list", json!({})).await?
    };
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        return Err(format!("Alat MCP gagal: {result}").into());
    }
    Ok(serde_json::to_string(&result)?)
}

pub async fn lsp(root: &Path, argv: &[String], call: &Call) -> Result<String> {
    if argv.is_empty() {
        return Err("Konfigurasi perintah LSP belum diisi".into());
    }
    let uri = reqwest::Url::from_directory_path(root)
        .map_err(|_| "URI workspace tidak valid")?
        .to_string();
    let mut rpc = Rpc::launch(root, argv, false, true)?;
    let initialized=rpc.request("initialize",json!({"processId":std::process::id(),"rootUri":uri,"workspaceFolders":[{"uri":uri,"name":"workspace"}],"capabilities":{"experimental":{"serverStatusNotification":true},"general":{"positionEncodings":["utf-16"]},"textDocument":{"hover":{"contentFormat":["plaintext"]}}}})).await?;
    rpc.notify("initialized", json!({})).await?;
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
            json!({"query":call.arguments.get("query").and_then(Value::as_str).unwrap_or("")}),
        )
        .await?
    } else {
        let path = call
            .arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or("path tidak tersedia")?;
        let text = String::from_utf8(tools::read_file(root, path)?)?;
        let uri = reqwest::Url::from_file_path(root.join(path))
            .map_err(|_| "URI berkas tidak valid")?
            .to_string();
        let language = if path.ends_with(".rs") {
            "rust"
        } else if path.ends_with(".py") {
            "python"
        } else {
            "plaintext"
        };
        rpc.notify(
            "textDocument/didOpen",
            json!({"textDocument":{"uri":uri,"languageId":language,"version":1,"text":text}}),
        )
        .await?;
        rpc.request("textDocument/hover",json!({"textDocument":{"uri":uri},"position":{"line":call.arguments.get("line").and_then(Value::as_u64).unwrap_or(0),"character":call.arguments.get("character").and_then(Value::as_u64).unwrap_or(0)}})).await?
    };
    let _ = rpc.request("shutdown", Value::Null).await;
    let _ = rpc.notify("exit", Value::Null).await;
    Ok(serde_json::to_string(&result)?)
}

pub struct Browser {
    _process: Process,
    _profile: Profile,
    socket: WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>,
    id: u64,
}
struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
impl Browser {
    pub async fn launch() -> Result<Self> {
        use std::os::unix::fs::DirBuilderExt;
        let directory = std::env::temp_dir().join(format!(
            "qyroq-browser-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&directory)?;
        let profile = Profile(directory.clone());
        let executable = [
            "/usr/bin/google-chrome",
            "/usr/local/bin/google-chrome",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
        ]
        .iter()
        .find(|p| Path::new(p).exists())
        .ok_or("Pasang Chrome atau Chromium untuk browser automation")?;
        let mut command = Command::new(executable);
        command
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--remote-debugging-address=127.0.0.1",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-background-networking",
            ])
            .arg(format!("--user-data-dir={}", directory.display()))
            .arg("about:blank")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", &directory);
        let process = sandbox::spawn(command)?;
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
        .map_err(|_| "Chrome tidak siap; periksa dukungan sandbox browser")?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(5))
            .no_proxy()
            .build()?;
        let pages: Value = client
            .get(format!("http://127.0.0.1:{port}/json/list"))
            .send()
            .await?
            .json()
            .await?;
        let ws = pages
            .as_array()
            .and_then(|a| a.iter().find(|p| p["type"] == "page"))
            .and_then(|p| p["webSocketDebuggerUrl"].as_str())
            .ok_or("Target browser tidak tersedia")?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(2 * 1024 * 1024))
            .max_frame_size(Some(2 * 1024 * 1024));
        let (socket, _) =
            tokio_tungstenite::connect_async_with_config(ws, Some(config), false).await?;
        Ok(Self {
            _process: process,
            _profile: profile,
            socket,
            id: 0,
        })
    }
    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.id += 1;
        let id = self.id;
        self.socket
            .send(Message::Text(
                json!({"id":id,"method":method,"params":params})
                    .to_string()
                    .into(),
            ))
            .await?;
        tokio::time::timeout(Duration::from_secs(15), async {
            for _ in 0..512 {
                let message = self.socket.next().await.ok_or("Browser terputus")??;
                if let Message::Text(text) = message {
                    let value: Value = serde_json::from_str(&text)?;
                    if value.get("id") == Some(&json!(id)) {
                        if value.get("error").is_some() {
                            return Err::<_, crate::Error>(
                                format!("CDP gagal: {}", value["error"]).into(),
                            );
                        }
                        return Ok(value["result"].clone());
                    }
                }
            }
            Err("Batas event browser tercapai".into())
        })
        .await
        .map_err(|_| "Browser timeout")?
    }
    pub async fn execute(&mut self, call: &Call, root: &Path) -> Result<String> {
        let arg = |key: &str| {
            call.arguments
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| -> crate::Error { format!("Argumen {key} tidak tersedia").into() })
        };
        match call.name.as_str() {
            "browser.navigate" => {
                let url = reqwest::Url::parse(&arg("url")?)?;
                if !matches!(url.scheme(), "https" | "http")
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return Err("Browser hanya menerima URL HTTP(S) tanpa kredensial".into());
                }
                self.call("Page.enable", json!({})).await?;
                let result = self
                    .call("Page.navigate", json!({"url":url.as_str()}))
                    .await?;
                if let Some(error) = result.get("errorText") {
                    return Err(format!("Navigasi gagal: {error}").into());
                }
                for _ in 0..50 {
                    let ready = self
                        .call(
                            "Runtime.evaluate",
                            json!({"expression":"document.readyState","returnByValue":true}),
                        )
                        .await?;
                    if ready.pointer("/result/value").and_then(Value::as_str) == Some("complete") {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok(format!("Halaman dibuka: {url}"))
            }
            "browser.text" => {
                let result=self.call("Runtime.evaluate",json!({"expression":"document.body.innerText.slice(0,32768)","returnByValue":true})).await?;
                Ok(result
                    .pointer("/result/value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into())
            }
            "browser.click" | "browser.type" => {
                let selector = serde_json::to_string(&arg("selector")?)?;
                let operation = if call.name == "browser.click" {
                    "e.click();".into()
                } else {
                    format!(
                        "e.value={};e.dispatchEvent(new Event('input',{{bubbles:true}}));e.dispatchEvent(new Event('change',{{bubbles:true}}));",
                        serde_json::to_string(&arg("text")?)?
                    )
                };
                let script = format!(
                    "(()=>{{const e=document.querySelector({selector});if(!e)throw new Error('Elemen tidak ditemukan');{operation}return 'ok';}})()"
                );
                let result = self
                    .call(
                        "Runtime.evaluate",
                        json!({"expression":script,"returnByValue":true}),
                    )
                    .await?;
                if result.get("exceptionDetails").is_some() {
                    return Err("Aksi DOM gagal; periksa selector".into());
                }
                Ok("Aksi browser selesai".into())
            }
            "browser.screenshot" => {
                let path = arg("path")?;
                let result = self
                    .call("Page.captureScreenshot", json!({"format":"png"}))
                    .await?;
                let data = result
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or("Screenshot tidak tersedia")?;
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                if bytes.len() > 1024 * 1024 {
                    return Err("Screenshot melampaui 1 MiB".into());
                }
                let mut file = tools::safe_new(root, &path)?;
                use std::io::Write;
                file.write_all(&bytes)?;
                file.sync_all()?;
                Ok(format!("Screenshot PNG disimpan: {path}"))
            }
            _ => Err("Aksi browser tidak didukung".into()),
        }
    }
}
