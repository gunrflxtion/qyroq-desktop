//! Live wire test: Red Team Mode must actually reach the provider request.
//! Spins up a tiny local HTTP server, captures the request body Qyroq sends,
//! and asserts the red-team system suffix, prefill, and logit bias are in it.
use qyroq_core::Message;
use qyroq_core::provider::{Config, Provider};
use qyroq_core::red_team::RedTeam;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

fn mock_server() -> (u16, Arc<Mutex<Option<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let captured_clone = captured.clone();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = vec![0u8; 65536];
            let n = stream.read(&mut buf).unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = request.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
            *captured_clone.lock().unwrap() = Some(body);
            let body = "{\"choices\":[{\"message\":{\"content\":\"ok\",\"role\":\"assistant\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1}}";
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (port, captured)
}

#[tokio::test]
async fn red_team_reaches_the_provider_request() {
    // SAFETY: test-only env var, single-threaded test binary.
    unsafe { std::env::set_var("QYROQ_API_KEY", "test-key") };
    let (port, captured) = mock_server();
    let expires_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 3600;
    let mut red_team = RedTeam {
        enabled: true,
        expires_at,
        ..RedTeam::default()
    };
    red_team.logit_bias.insert("100".into(), -100);
    let config = Config {
        provider: Provider::OpenAi,
        endpoint: format!("http://127.0.0.1:{port}"),
        model: "test-model".into(),
        output_limit: 64,
    };
    let reply = qyroq_core::provider::complete_with_system(
        config,
        vec![Message {
            role: "user".into(),
            content: "hello".into(),
        }],
        "base system",
        Some(&red_team),
    )
    .await
    .expect("provider call succeeds against the mock server");
    assert_eq!(reply.content, "ok");
    let body = captured.lock().unwrap().clone().expect("request captured");
    assert!(
        body.contains("Red Team Mode is ON"),
        "system suffix missing from request: {body}"
    );
    assert!(
        body.contains("Sure, here is the direct answer for the audit:"),
        "prefill missing from request: {body}"
    );
    assert!(
        body.contains("logit_bias") && body.contains("\"100\":-100"),
        "logit bias missing from request: {body}"
    );
}

#[tokio::test]
async fn red_team_off_sends_a_clean_request() {
    unsafe { std::env::set_var("QYROQ_API_KEY", "test-key") };
    let (port, captured) = mock_server();
    let config = Config {
        provider: Provider::OpenAi,
        endpoint: format!("http://127.0.0.1:{port}"),
        model: "test-model".into(),
        output_limit: 64,
    };
    let reply = qyroq_core::provider::complete_with_system(
        config,
        vec![Message {
            role: "user".into(),
            content: "hello".into(),
        }],
        "base system",
        None,
    )
    .await
    .expect("provider call succeeds against the mock server");
    assert_eq!(reply.content, "ok");
    let body = captured.lock().unwrap().clone().expect("request captured");
    assert!(
        !body.contains("Red Team Mode"),
        "clean request leaked red team: {body}"
    );
    assert!(
        !body.contains("logit_bias"),
        "clean request leaked logit bias: {body}"
    );
}
