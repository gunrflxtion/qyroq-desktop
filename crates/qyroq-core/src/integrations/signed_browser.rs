use super::{Browser, BrowserProtocol, Result, json};
use std::{path::PathBuf, time::Duration};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrowserSession {
    #[default]
    Temporary,
    Persistent(u128),
    Shared(u64),
    Chrome,
    Chromium,
    Edge,
    Firefox(u16),
}

impl BrowserSession {
    pub fn preferred() -> Self {
        Self::Temporary
    }

    pub(crate) const DEFAULT_FIREFOX_PORT: u16 = 9223;

    pub(crate) fn requested(prompt: &str, configured: Self) -> Option<Self> {
        let words = prompt
            .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.'))
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .take(5)
            .collect::<Vec<_>>();
        let mut words = words.iter().map(String::as_str);
        if !matches!(words.next()?, "buka" | "open" | "launch" | "use" | "pakai") {
            return None;
        }
        let browser = words.next()?;
        let browser = if matches!(browser, "my" | "the" | "google" | "mozilla") {
            words.next()?
        } else {
            browser
        };
        match browser {
            "firefox" => Some(match configured {
                Self::Firefox(_) => configured,
                _ => Self::Firefox(Self::DEFAULT_FIREFOX_PORT),
            }),
            "chrome" => Some(Self::Chrome),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Persistent(_) => "Persistent · Qyroq",
            Self::Temporary => "Isolated · Qyroq",
            Self::Shared(_) => "Shared tab · read only",
            Self::Chrome => "Imported Chrome",
            Self::Chromium => "Imported Chromium",
            Self::Edge => "Imported Edge",
            Self::Firefox(_) => "Imported Firefox",
        }
    }
}

impl Browser {
    pub async fn open(session: BrowserSession, desktop: bool) -> Result<Self> {
        match session {
            BrowserSession::Shared(_) => {
                Err("Use the shared tab directly. Disconnect it before opening other sites.".into())
            }
            BrowserSession::Temporary => Self::launch(desktop).await,
            BrowserSession::Persistent(key) => Self::launch_profile(Some(key)).await,
            BrowserSession::Chrome | BrowserSession::Chromium | BrowserSession::Edge => {
                Self::chrome_tab(Self::chrome_endpoint(session).await?).await
            }
            BrowserSession::Firefox(port) => Self::attach_firefox(port).await,
        }
    }

    pub async fn check_import(session: BrowserSession) -> Result<()> {
        match session {
            BrowserSession::Shared(key) => {
                crate::shared_tab::request(key, "check").await?;
            }
            BrowserSession::Temporary | BrowserSession::Persistent(_) => (),
            BrowserSession::Chrome | BrowserSession::Chromium | BrowserSession::Edge => {
                Self::chrome_endpoint(session)
                    .await?
                    .call("Browser.getVersion", json!({}))
                    .await?;
            }
            BrowserSession::Firefox(port) => Self::firefox_endpoint(port).await?.disconnect().await,
        }
        Ok(())
    }

    async fn chrome_endpoint(session: BrowserSession) -> Result<Self> {
        let profile = match session {
            BrowserSession::Chrome => "google-chrome",
            BrowserSession::Chromium => "chromium",
            BrowserSession::Edge => "microsoft-edge",
            _ => return Err("Choose a Chromium browser.".into()),
        };
        #[cfg(windows)]
        let directory = PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?,
        )
        .join(match profile {
            "google-chrome" => "Google/Chrome/User Data",
            "microsoft-edge" => "Microsoft/Edge/User Data",
            _ => "Chromium/User Data",
        });
        #[cfg(unix)]
        let directory = std::env::var_os("CHROME_CONFIG_HOME")
            .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .ok_or("Chrome’s configuration folder is unavailable")?
            .join(profile);
        let file = directory.join("DevToolsActivePort");
        let metadata = tokio::fs::symlink_metadata(&file).await.map_err(|_| {
            "Enable local debugging in the selected running browser. Its DevToolsActivePort must be available."
        })?;
        if !metadata.is_file() || metadata.len() > 1024 {
            return Err("Chrome’s remote debugging endpoint file is invalid.".into());
        }
        let endpoint = tokio::fs::read_to_string(file).await?;
        Self::chrome_socket(&endpoint).await
    }

    async fn chrome_socket(endpoint: &str) -> Result<Self> {
        let mut lines = endpoint.lines();
        let port = lines
            .next()
            .and_then(|line| line.parse::<u16>().ok())
            .filter(|port| *port != 0)
            .ok_or("Chrome’s remote debugging port is invalid.")?;
        let path = lines
            .next()
            .and_then(|line| line.strip_prefix("/devtools/browser/"))
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            .ok_or("Chrome’s remote debugging path is invalid.")?;
        Self::connect(
            &format!("ws://127.0.0.1:{port}/devtools/browser/{path}"),
            BrowserProtocol::Chrome { session: None },
        ).await.map_err(|_| "Could not connect to Chrome. Enable remote debugging and approve Qyroq’s connection in Chrome.".into())
    }
    async fn chrome_tab(mut browser: Self) -> Result<Self> {
        let target = browser
            .call(
                "Target.createTarget",
                json!({"url":"about:blank","background":true}),
            )
            .await?;
        let id = target["targetId"]
            .as_str()
            .ok_or("Chrome did not create a tab")?;
        let attached = browser
            .call(
                "Target.attachToTarget",
                json!({"targetId":id,"flatten":true}),
            )
            .await?;
        let session = attached["sessionId"]
            .as_str()
            .ok_or("Chrome did not attach to the tab")?;
        browser.protocol = BrowserProtocol::Chrome {
            session: Some(session.to_owned()),
        };
        Ok(browser)
    }

    async fn firefox_endpoint(port: u16) -> Result<Self> {
        if port < 1024 {
            return Err("Enter Firefox’s local remote debugging port.".into());
        }
        let mut browser = Self::connect(
            &format!("ws://127.0.0.1:{port}/session"),
            BrowserProtocol::Firefox { context: None },
        )
        .await
        .map_err(
            |_| "Could not connect to Firefox. Start Firefox with remote debugging enabled.",
        )?;
        browser
            .call(
                "session.new",
                json!({"capabilities":{"alwaysMatch":{"browserName":"firefox"}}}),
            )
            .await?;
        Ok(browser)
    }
    async fn attach_firefox(port: u16) -> Result<Self> {
        let mut browser = Self::firefox_endpoint(port).await?;
        let tab = browser
            .call(
                "browsingContext.create",
                json!({"type":"tab","background":true}),
            )
            .await
            .and_then(|tab| {
                tab["context"]
                    .as_str()
                    .map(str::to_owned)
                    .ok_or("Firefox did not create a tab".into())
            });
        match tab {
            Ok(context) => {
                browser.protocol = BrowserProtocol::Firefox {
                    context: Some(context),
                };
                Ok(browser)
            }
            Err(error) => {
                browser.disconnect().await;
                Err(error)
            }
        }
    }

    pub async fn disconnect(&mut self) {
        if matches!(self._temporary, Some((_, None, _))) {
            let _ = tokio::time::timeout(
                Duration::from_secs(2),
                self.call("Browser.close", json!({})),
            )
            .await;
            if let Some((process, _, _)) = &mut self._temporary {
                let _ = tokio::time::timeout(Duration::from_secs(5), process.child.wait()).await;
            }
        }
        if matches!(self.protocol, BrowserProtocol::Firefox { .. }) {
            let _ =
                tokio::time::timeout(Duration::from_secs(2), self.call("session.end", json!({})))
                    .await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, agent, provider, store::Store, tools::Call};
    use std::{path::Path, process::Stdio};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

    async fn fixture_site() -> Result<(String, tokio::task::JoinHandle<()>)> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}", listener.local_addr()?);
        let site = url.clone();
        let server = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let site = site.clone();
                tokio::spawn(async move {
                    let mut io = BufReader::new(socket);
                    let mut request = String::new();
                    let _ = io.read_line(&mut request).await;
                    let mut authenticated = false;
                    let mut content_length = 0;
                    loop {
                        let mut line = String::new();
                        if io.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        let header = line.to_ascii_lowercase();
                        authenticated |= header.starts_with("cookie:")
                            && line.contains("fixture_session=active");
                        if let Some(length) = header.strip_prefix("content-length:") {
                            content_length =
                                length.trim().parse::<usize>().unwrap_or(0).min(64 * 1024);
                        }
                    }
                    let seed = request.starts_with("GET /seed ");
                    let label = if authenticated {
                        "Signed-in fixture"
                    } else {
                        "Anonymous fixture"
                    };
                    let (content_type, body) = if request.starts_with("POST /api/chat ") {
                        let mut bytes = vec![0; content_length];
                        io.read_exact(&mut bytes).await.unwrap();
                        let request: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                        let messages = request["messages"].as_array().unwrap();
                        let instructions = messages[0]["content"].as_str().unwrap();
                        assert!(instructions.contains("Imported Firefox"));
                        assert!(instructions.contains("The user named a browser for this task."));
                        let last = messages.last().unwrap()["content"].as_str().unwrap();
                        let answer = if last.contains("Latest airdrop: TestNet") {
                            json!({"kind":"done","summary":"Latest airdrop: TestNet","success":true})
                        } else if last.contains("Imported Firefox tab is active") {
                            json!({"kind":"tool","name":"browser.text","arguments":{"selector":"#results"}})
                        } else {
                            assert_eq!(last, "buka firefox, masuk ke x, lalu cari airdrop terbaru");
                            json!({"kind":"tool","name":"browser.navigate","arguments":{"url":format!("{site}/search?q=airdrop&f=live")}})
                        };
                        (
                            "application/json",
                            json!({"message":{"content":answer.to_string()}}).to_string(),
                        )
                    } else if request.starts_with("GET /search?q=airdrop&f=live ") {
                        let body = if authenticated {
                            "<div id='results'></div><script>setTimeout(()=>document.querySelector('#results').textContent='Latest airdrop: TestNet',600)</script>"
                        } else {
                            "<p>Sign in required</p>"
                        };
                        ("text/html", body.into())
                    } else {
                        (
                            "text/html",
                            format!(
                                "<!doctype html><body>{label}<input id='secret' type='password'><input id='entry'><button id='save' onclick=\"document.getElementById('out').textContent=document.getElementById('entry').value\">Save</button><div id='out'></div></body>"
                            ),
                        )
                    };
                    let cookie = if seed {
                        "Set-Cookie: fixture_session=active; Max-Age=3600; Path=/; HttpOnly\r\n"
                    } else {
                        ""
                    };
                    let _ = io.write_all(format!("HTTP/1.1 200 OK\r\n{cookie}Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        Ok((url, server))
    }

    async fn action(
        browser: &mut Browser,
        root: &Path,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<String> {
        browser
            .execute(
                &Call {
                    name: format!("browser.{name}"),
                    arguments,
                },
                root,
            )
            .await
    }

    async fn search_with_signed_in_firefox(root: &Path, url: &str, port: u16) -> Result<()> {
        let database = root.join("search.sqlite");
        let store = Store::open(&database)?;
        let goal = "buka firefox, masuk ke x, lalu cari airdrop terbaru";
        let run = store.begin_run(store.create_session()?, goal)?;
        let (events, receiver) = std::sync::mpsc::channel();
        let (_cancel, watch) = tokio::sync::watch::channel(false);
        let approve = async {
            for expected in ["browser.navigate"] {
                let (tool, response) = tokio::time::timeout(Duration::from_secs(15), async {
                    loop {
                        if let Ok(agent::Event::Permission { tool, response, .. }) =
                            receiver.try_recv()
                        {
                            break (tool, response);
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await?;
                assert_eq!(tool, expected);
                response.send(agent::Approval::Allow).unwrap();
            }
            Ok::<_, crate::Error>(())
        };
        let invoke = agent::run(
            provider::Config {
                provider: provider::Provider::Ollama,
                endpoint: url.into(),
                model: "fixture".into(),
                output_limit: 1024,
            },
            vec![Message {
                role: "user".into(),
                content: goal.into(),
            }],
            agent::Options {
                workspace: root.to_owned(),
                desktop_browser: true,
                browser_session: BrowserSession::Firefox(port),
                conversational: true,
                full_access: true,
                ..Default::default()
            },
            database,
            run,
            watch,
            events,
        );
        let (reply, _) = tokio::try_join!(invoke, approve)?;
        assert_eq!(reply.content, "Latest airdrop: TestNet");
        assert_eq!(store.action_count(run)?, 2);
        Ok(())
    }

    #[tokio::test]
    async fn unavailable_signed_in_browser_falls_back_for_navigation() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("qyroq-browser-fallback-{}", std::process::id()));
        let workspace = root.join("workspace");
        std::fs::create_dir_all(&workspace)?;
        let _cleanup = super::super::Profile(root.clone());
        let database = root.join("state.db");
        let store = crate::store::Store::open(&database)?;
        let session = store.create_session()?;
        let run = store.begin_run(session, "Browser fallback fixture")?;
        let mut context = crate::tools::Context::new(&workspace, &database, run, vec![], vec![])?;
        let unused = std::net::TcpListener::bind("127.0.0.1:0")?;
        context.browser_session = BrowserSession::Firefox(unused.local_addr()?.port());
        drop(unused);
        let (url, server) = fixture_site().await?;
        context.desktop_browser = true;
        let navigation = Call {
            name: "browser.navigate".into(),
            arguments: json!({"url":url}),
        };
        assert!(context.execute(&navigation, 0).await.is_err());
        assert!(context.browser.is_none());

        context.desktop_browser = false;
        let nav = context
            .execute(
                &Call {
                    name: "browser.navigate".into(),
                    arguments: json!({"url":url}),
                },
                0,
            )
            .await?;
        assert!(nav.contains("Temporary profile in use"), "{nav}");
        let text = context
            .execute(
                &Call {
                    name: "browser.text".into(),
                    arguments: json!({}),
                },
                0,
            )
            .await?;
        assert!(text.contains("Anonymous fixture"), "{text}");
        let browser = context.browser.as_mut().unwrap();
        assert!(browser.preview_jpeg().await.is_none());
        browser.execute(&Call{name:"browser.navigate".into(),arguments:json!({"url":format!("{}/search?q=airdrop&f=live",url.trim_end_matches('/'))})}, &workspace).await?;
        let frame = browser.preview_jpeg().await;
        assert!(frame.is_some_and(|s| s.starts_with("/9j/")));
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn local_profile_reuses_login_after_process_restart() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("qyroq-persistent-test-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let _cleanup = super::super::Profile(root.clone());
        let (url, server) = fixture_site().await?;
        let folder = root.join("agent-a");
        let mut first = Browser::launch_at(folder.clone(), true).await?;
        assert!(Browser::launch_at(folder.clone(), true).await.is_err());
        action(
            &mut first,
            &root,
            "navigate",
            json!({"url":format!("{url}/seed")}),
        )
        .await?;
        first.disconnect().await;
        drop(first);
        for (dir, expected) in [
            (folder, "Signed-in fixture"),
            (root.join("agent-b"), "Anonymous fixture"),
        ] {
            let mut browser = Browser::launch_at(dir, true).await?;
            action(&mut browser, &root, "navigate", json!({"url":url})).await?;
            assert!(
                action(&mut browser, &root, "text", json!({}))
                    .await?
                    .contains(expected)
            );
            let timings = action(&mut browser, &root, "network", json!({})).await?;
            assert!(!timings.contains(&url));
            assert!(timings.contains("duration_ms"));
            let report: serde_json::Value = serde_json::from_str(&timings)?;
            assert_eq!(report["entries"][0][0], 200);
            browser.disconnect().await;
        }
        server.abort();
        Ok(())
    }

    #[tokio::test]
    async fn signed_in_tabs_reuse_browser_cookies_and_keep_browser_running() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("qyroq-signed-browser-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let _cleanup = super::super::Profile(root.clone());
        let (url, server) = fixture_site().await?;
        for (executable, is_firefox) in [
            ("/usr/bin/firefox", true),
            ("/usr/bin/google-chrome", false),
            ("/usr/bin/chromium", false),
        ] {
            if !Path::new(executable).is_file() {
                continue;
            }
            let profile = root.join(Path::new(executable).file_name().unwrap());
            std::fs::create_dir(&profile)?;
            let launch = || async {
                let mut command = tokio::process::Command::new(executable);
                command
                    .arg("--remote-debugging-port=0")
                    .kill_on_drop(true)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::piped());
                if is_firefox {
                    command
                        .args(["--headless", "--new-instance", "--profile"])
                        .arg(&profile);
                } else {
                    command
                        .args([
                            "--headless=new",
                            "--no-first-run",
                            "--no-default-browser-check",
                        ])
                        .args(super::super::chrome_root_args())
                        .arg(format!("--user-data-dir={}", profile.display()));
                }
                let mut process = command.spawn()?;
                let mut stderr =
                    BufReader::new(process.stderr.take().ok_or("Missing browser stderr")?).lines();
                let port_file = profile.join("DevToolsActivePort");
                let endpoint = tokio::time::timeout(Duration::from_secs(20), async {
                    loop {
                        if is_firefox {
                            let line = stderr
                                .next_line()
                                .await?
                                .ok_or("Firefox exited before enabling BiDi")?;
                            if let Some(port) =
                                line.strip_prefix("WebDriver BiDi listening on ws://127.0.0.1:")
                            {
                                return Ok::<_, crate::Error>(port.to_owned());
                            }
                        } else if let Ok(endpoint) = tokio::fs::read_to_string(&port_file).await {
                            if endpoint.lines().count() >= 2 {
                                return Ok(endpoint);
                            }
                        } else {
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                })
                .await??;
                Ok::<_, crate::Error>((process, endpoint))
            };
            let (mut process, endpoint) = launch().await?;
            let connect = async |endpoint: &str| {
                if is_firefox {
                    Browser::attach_firefox(endpoint.parse()?).await
                } else {
                    Browser::chrome_tab(Browser::chrome_socket(endpoint).await?).await
                }
            };
            let mut seed = connect(&endpoint).await?;
            assert!(seed.preview_jpeg().await.is_none());
            action(
                &mut seed,
                &root,
                "navigate",
                json!({"url":format!("{url}/seed")}),
            )
            .await?;
            let close = if is_firefox {
                "browser.close"
            } else {
                "Browser.close"
            };
            let _ = tokio::time::timeout(Duration::from_secs(5), seed.call(close, json!({}))).await;
            drop(seed);
            tokio::time::timeout(Duration::from_secs(10), process.wait()).await??;
            if !is_firefox {
                let file = profile.join("DevToolsActivePort");
                if file.exists() {
                    std::fs::remove_file(file)?;
                }
            }
            let (mut process, endpoint) = launch().await?;

            if is_firefox {
                search_with_signed_in_firefox(&root, &url, endpoint.parse()?).await?;
            }

            let mut browser = connect(&endpoint).await?;
            action(&mut browser, &root, "navigate", json!({"url":url})).await?;
            assert!(
                action(&mut browser, &root, "text", json!({}))
                    .await?
                    .contains("Signed-in fixture"),
                "{executable}"
            );
            let refusal = action(
                &mut browser,
                &root,
                "type",
                json!({"selector":"#secret","text":"blocked"}),
            )
            .await?;
            assert!(
                refusal.starts_with("TOOL FAILED:"),
                "{executable}: {refusal}"
            );
            assert_eq!(
                browser
                    .evaluate("document.querySelector('#secret').value.length === 0")
                    .await?,
                true
            );
            action(
                &mut browser,
                &root,
                "type",
                json!({"selector":"#entry","text":"fixture input"}),
            )
            .await?;
            action(&mut browser, &root, "click", json!({"selector":"#save"})).await?;
            assert!(
                action(&mut browser, &root, "text", json!({}))
                    .await?
                    .contains("fixture input"),
                "{executable}"
            );
            let screenshot = if is_firefox {
                "firefox.png"
            } else {
                "chrome.png"
            };
            action(
                &mut browser,
                &root,
                "screenshot",
                json!({"path":screenshot}),
            )
            .await?;
            assert!(
                std::fs::read(root.join(screenshot))?.starts_with(b"\x89PNG\r\n\x1a\n"),
                "{executable}"
            );
            browser.disconnect().await;
            drop(browser);
            assert!(
                process.try_wait()?.is_none(),
                "{executable} closed on detach"
            );
            process.kill().await?;
        }
        server.abort();
        Ok(())
    }
}
