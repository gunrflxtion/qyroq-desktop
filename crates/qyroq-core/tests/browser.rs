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
                    let body=b"<!doctype html><title>Qyroq test</title><input id='value'><button id='go' onclick=\"document.getElementById('result').textContent=document.getElementById('value').value\">Go</button><p id='result'>Waiting</p>";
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
        let mut browser =
            Browser::launch(std::env::var_os("QYROQ_TEST_WINDOWED_BROWSER").is_some()).await?;
        browser
            .execute(
                &Call {
                    name: "browser.navigate".into(),
                    arguments: json!({"url":url}),
                },
                &root,
            )
            .await?;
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
