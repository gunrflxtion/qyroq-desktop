use qyroq_core::{integrations::Browser, tools::Call};
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[tokio::test(flavor = "current_thread")]
async fn real_chrome_navigates_types_clicks_and_saves_png() {
    let root = std::env::temp_dir().join(format!("qyroq-browser-test-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    listener.set_nonblocking(true).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let signal = stop.clone();
    let server = std::thread::spawn(move || {
        while !signal.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(1)))
                        .unwrap();
                    let mut header = vec![];
                    while !header.ends_with(b"\r\n\r\n") {
                        let mut byte = [0];
                        if stream.read_exact(&mut byte).is_err() {
                            break;
                        }
                        header.push(byte[0]);
                        if header.len() > 8192 {
                            break;
                        }
                    }
                    let body=br#"<!doctype html><title>Qyroq test</title><label>City<select><option>A</option><option value='b'>Bandung</option></select></label><input type='checkbox'><input type='password'><textarea oninput='this.value=this.value.toUpperCase()'></textarea><input type='radio'><input type='date'><input id='value'><button id='go' onclick="document.getElementById('result').textContent=document.getElementById('value').value">Go</button><p id='result'>Waiting</p>
                    <div data-testid="tweetTextarea_0"><div id="editor" role="textbox" contenteditable="true"></div></div>
                    <button data-testid="tweetButton" id="publish" disabled>Post</button>
                    <script>
                    editor.onpaste = event => {
                        event.preventDefault();
                        const draft = event.clipboardData.getData('text/plain');
                        setTimeout(() => {
                            editor.innerText = draft;
                            publish.disabled = false;
                        }, 30);
                    };
                    publish.onclick = () => document.querySelector('#result').innerText = editor.innerText;
                    </script>"#;
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(body);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(_) => break,
            }
        }
    });
    let result = async {
        let mut browser = Browser::launch(true).await?;
        browser
            .execute(
                &Call {
                    name: "browser.navigate".into(),
                    arguments: json!({"url":url}),
                },
                &root,
            )
            .await?;
        assert!(browser.preview_jpeg().await.is_none());
        let fields = browser
            .execute(
                &Call {
                    name: "browser.fields".into(),
                    arguments: json!({}),
                },
                &root,
            )
            .await?;
        assert!(!fields.contains("password"));
        let fields: serde_json::Value = serde_json::from_str(&fields)?;
        assert_eq!(fields[0]["label"], "City");
        for (index, value) in ["Bandung", "true", "example", "true", "2026-10-01"]
            .iter()
            .enumerate()
        {
            let result = browser
                .execute(
                    &Call {
                        name: "browser.type".into(),
                        arguments: json!({"selector":fields[index]["selector"],"text":value}),
                    },
                    &root,
                )
                .await?;
            assert_eq!(result.starts_with("TOOL FAILED"), index == 2, "{result}");
        }
        browser
            .execute(
                &Call {
                    name: "browser.type".into(),
                    arguments: json!({"selector":"#value","text":"Qyroq integrated"}),
                },
                &root,
            )
            .await?;
        browser
            .execute(
                &Call {
                    name: "browser.click".into(),
                    arguments: json!({"selector":"#go"}),
                },
                &root,
            )
            .await?;
        let text = browser
            .execute(
                &Call {
                    name: "browser.text".into(),
                    arguments: json!({}),
                },
                &root,
            )
            .await?;
        assert!(text.contains("Qyroq integrated"));
        let draft = "BTC update\nDraf contoh #Bitcoin";
        let mut action = Call {
            name: "browser.type".into(),
            arguments: json!({"selector":"[data-testid=tweetTextarea_0]", "text": draft}),
        };
        assert_eq!(
            browser.execute(&action, &root).await?,
            "Field value verified"
        );
        action.name = "browser.text".into();
        action.arguments = json!({"selector":"#result"});
        assert_eq!(browser.execute(&action, &root).await?, "Qyroq integrated");
        browser
            .execute(
                &Call {
                    name: "browser.click".into(),
                    arguments: json!({"selector":"[data-testid=tweetButton]"}),
                },
                &root,
            )
            .await?;
        assert_eq!(browser.execute(&action, &root).await?, draft);
        browser
            .execute(
                &Call {
                    name: "browser.screenshot".into(),
                    arguments: json!({"path":"capture.png"}),
                },
                &root,
            )
            .await?;
        assert!(std::fs::read(root.join("capture.png"))?.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(
            browser
                .execute(
                    &Call {
                        name: "browser.screenshot".into(),
                        arguments: json!({"path":"capture.png"})
                    },
                    &root
                )
                .await
                .is_err()
        );
        assert!(
            browser
                .execute(
                    &Call {
                        name: "browser.navigate".into(),
                        arguments: json!({"url":"file:///etc/passwd"})
                    },
                    &root
                )
                .await
                .is_err()
        );
        Ok::<_, qyroq_core::Error>(())
    }
    .await;
    stop.store(true, Ordering::SeqCst);
    server.join().unwrap();
    let _ = std::fs::remove_dir_all(&root);
    result.unwrap();
}
