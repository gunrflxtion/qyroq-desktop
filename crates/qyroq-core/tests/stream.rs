use qyroq_core::{
    Message,
    agent::Event,
    provider::{self, Config, Provider},
};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::mpsc,
    time::Duration,
};

async fn invoke(body: &str, kind: &str) -> (qyroq_core::Result<provider::Reply>, Vec<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let body = body.as_bytes().to_vec();
    let kind = kind.to_string();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut header = vec![];
        while !header.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            header.push(byte[0]);
        }
        let text = String::from_utf8_lossy(&header);
        let size = text
            .lines()
            .find_map(|line| {
                line.split_once(':')
                    .filter(|(key, _)| key.eq_ignore_ascii_case("content-length"))
                    .map(|(_, n)| n.trim().parse::<usize>().unwrap())
            })
            .unwrap();
        let mut request = vec![0; size];
        stream.read_exact(&mut request).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&request).unwrap()["stream"],
            true
        );
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
        for chunk in body.chunks(3) {
            stream.write_all(chunk).unwrap();
            stream.flush().unwrap();
        }
    });
    let (send, receive) = mpsc::channel();
    let result = provider::stream(
        Config {
            provider: Provider::Ollama,
            endpoint,
            model: "test".into(),
            output_limit: 128,
        },
        vec![Message {
            role: "user".into(),
            content: "stream".into(),
        }],
        send,
    )
    .await;
    server.join().unwrap();
    let chunks = receive
        .try_iter()
        .filter_map(|event| {
            if let Event::Delta(text) = event {
                Some(text)
            } else {
                None
            }
        })
        .collect();
    (result, chunks)
}

#[tokio::test(flavor = "current_thread")]
async fn fragmented_utf8_ndjson_and_sse_stream_to_events_and_report_usage() {
    let packets = [
        serde_json::json!({"message":{"content":"Hello 世界 "},"done":false}),
        serde_json::json!({"message":{"content":"completed"},"done":true,"prompt_eval_count":8,"eval_count":4}),
    ];
    for sse in [false, true] {
        let body = packets
            .iter()
            .map(|p| {
                if sse {
                    format!("data: {p}\r\n\r\n")
                } else {
                    format!("{p}\n")
                }
            })
            .collect::<String>();
        let (reply, chunks) = invoke(
            &body,
            if sse {
                "text/event-stream"
            } else {
                "application/x-ndjson"
            },
        )
        .await;
        let reply = reply.unwrap();
        assert_eq!(reply.content, "Hello 世界 completed");
        assert_eq!(chunks.join(""), reply.content);
        assert_eq!(reply.output_tokens, 4);
        assert!(reply.metered);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn incomplete_or_error_stream_is_not_success() {
    for body in [
        "data: {\"message\":{\"content\":\"partial\"}}\n\n",
        "data: {\"message\":{\"content\":\"partial\"}}\n\ndata: {\"error\":\"provider failed\"}\n\n",
    ] {
        let (result, _) = invoke(body, "text/event-stream").await;
        assert!(result.is_err());
    }
}
