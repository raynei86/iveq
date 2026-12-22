//! Small loopback servers for tests and the developer bridge. Never shipped.

use iveq_llm::client::ChatRequest;
use iveq_pipeline::mock;
use serde_json::{Value, json};
use std::{future::Future, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

pub struct Request {
    pub head: String,
    pub body: Vec<u8>,
}

/// Reads one HTTP request; enough for our own clients.
pub async fn read(s: &mut TcpStream) -> Option<Request> {
    let (mut data, mut buf) = (Vec::new(), [0; 16384]);
    loop {
        if let Some(i) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..i]).into_owned();
            let length =
                head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
            if data.len() >= i + 4 + length.unwrap_or(0) {
                return Some(Request { head, body: data[i + 4..].to_vec() });
            }
        }
        match s.read(&mut buf).await {
            Ok(n) if n > 0 => data.extend_from_slice(&buf[..n]),
            _ => return None,
        }
    }
}

pub async fn respond(s: &mut TcpStream, status: u16, headers: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n{headers}\r\n", body.len());
    let _ = s.write_all(head.as_bytes()).await;
    let _ = s.write_all(body).await;
}

pub async fn serve<F, R>(port: u16, f: F) -> String
where
    F: Fn(TcpStream) -> R + Send + Sync + 'static,
    R: Future<Output = ()> + Send + 'static,
{
    let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((s, _)) = listener.accept().await {
            tokio::spawn(f(s));
        }
    });
    address
}

/// An OpenAI-style provider that makes some mistakes. The key `bad` is refused and
/// `broke` has no credit.
pub async fn provider(port: u16, delay: Duration) -> String {
    let address = serve(port, move |mut s| async move {
        let Some(r) = read(&mut s).await else { return };
        let has = |k: &str| r.head.contains(&format!("Bearer {k}"));
        if r.head.starts_with("GET") {
            let list = json!({"data": [{"id": "mock-model"}, {"id": "other-model"}]});
            return respond(&mut s, 200, "", list.to_string().as_bytes()).await;
        }
        if has("bad") || has("broke") {
            let status = if has("bad") { 401 } else { 402 };
            return respond(&mut s, status, "", br#"{"error":{"message":"no"}}"#).await;
        }
        tokio::time::sleep(delay).await;
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        let name = v["response_format"]["json_schema"]["name"].as_str().unwrap_or("translation");
        let request = ChatRequest {
            model: String::new(),
            system: String::new(),
            user: v["messages"][1]["content"].as_str().unwrap().into(),
            temperature: None,
            thinking: false,
            max_tokens: 0,
            estimated_input: 0,
            schema_name: ["translation", "review", "chapter_notes"].into_iter().find(|n| *n == name).unwrap(),
            schema: Value::Null,
        };
        let text = mock::answer(&request, true).to_string();
        let reply = json!({"choices": [{"message": {"content": text}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 1000, "completion_tokens": 300}});
        respond(&mut s, 200, "", reply.to_string().as_bytes()).await;
    })
    .await;
    address + "/v1"
}
