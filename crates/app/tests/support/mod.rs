//! Small loopback servers for tests and the developer bridge. Never shipped.

use iveq_app::catalog::{Catalog, Download, Model};
use iveq_llm::client::ChatRequest;
use iveq_pipeline::mock;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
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
        if r.head.starts_with("GET /release") {
            return respond(&mut s, 200, "", br#"{"tag_name": "v99.0.1", "body": "New."}"#).await;
        }
        if r.head.starts_with("GET") {
            let list = json!({"data": [{"id": "mock-model"}, {"id": "other-model"}, {"id": "deepseek-flash"}]});
            return respond(&mut s, 200, "", list.to_string().as_bytes()).await;
        }
        if has("bad") || has("broke") {
            let status = if has("bad") { 401 } else { 402 };
            return respond(&mut s, status, "", br#"{"error":{"message":"no"}}"#).await;
        }
        tokio::time::sleep(delay).await;
        respond(&mut s, 200, "", chat_reply(&r.body).to_string().as_bytes()).await;
    })
    .await;
    address + "/v1"
}

const SCHEMAS: [&str; 14] = [
    "translation",
    "review",
    "chapter_notes",
    "passage_answer",
    "translated_notes",
    "readings",
    "note_draft",
    "new_words",
    "series_read",
    "series_recap",
    "series_voice",
    "series_scan",
    "series_guess",
    "series_match",
];

/// Answers a chat request the way an OpenAI-style provider would.
pub fn chat_reply(body: &[u8]) -> Value {
    let v: Value = serde_json::from_slice(body).unwrap();
    let name = v["response_format"]["json_schema"]["name"].as_str().unwrap_or("translation");
    let request = ChatRequest {
        model: String::new(),
        system: v["messages"][0]["content"].as_str().unwrap_or_default().into(),
        user: v["messages"][1]["content"].as_str().unwrap().into(),
        temperature: None,
        thinking: false,
        max_tokens: 0,
        estimated_input: 0,
        schema_name: SCHEMAS.into_iter().find(|n| *n == name).expect("a known kind of request"),
        schema: Value::Null,
    };
    let text = mock::answer(&request, true).to_string();
    json!({"choices": [{"message": {"content": text}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 1000, "completion_tokens": 300}})
}

/// A stand-in engine and two small models, served like the real downloads. The
/// first request for the engine is cut off halfway; `damaged` has a wrong checksum.
pub async fn local_catalog(port: u16) -> Catalog {
    // Tests and examples sit in target/debug/deps and target/debug/examples.
    let mut at = std::env::current_exe().unwrap();
    at.pop();
    at.set_file_name("examples");
    let program = at.join(format!("fake-engine{}", std::env::consts::EXE_SUFFIX));
    let zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    let mut tar = tar::Builder::new(zip);
    let name = format!("llama-test/llama-server{}", std::env::consts::EXE_SUFFIX);
    tar.append_path_with_name(&program, name).expect("the fake-engine example is built with the tests");
    let engine = tar.into_inner().unwrap().finish().unwrap();
    let model = [b"GGUF".to_vec(), vec![7; 3_000_000]].concat();
    let sha = |b: &[u8]| Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let sums = (sha(&engine), sha(&model));
    let (engine_size, model_size) = (engine.len() as u64, model.len() as u64);
    let files = Arc::new((engine, model, AtomicBool::new(true)));
    let url = serve(port, move |mut s| {
        let files = files.clone();
        async move {
            let Some(r) = read(&mut s).await else { return };
            let engine = r.head.contains("/engine");
            let all = if engine { &files.0 } else { &files.1 };
            let from = r
                .head
                .lines()
                .find_map(|l| l.to_lowercase().strip_prefix("range: bytes=")?.strip_suffix('-')?.parse().ok());
            let body = &all[from.unwrap_or(0)..];
            let head = format!(
                "HTTP/1.1 {} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                if from.is_some() { 206 } else { 200 },
                body.len()
            );
            let _ = s.write_all(head.as_bytes()).await;
            let cut = engine && files.2.swap(false, Ordering::Relaxed);
            let body = if cut { &body[..body.len() / 2] } else { body };
            for piece in body.chunks(200_000) {
                if s.write_all(piece).await.is_err() {
                    return;
                }
                if !engine {
                    tokio::time::sleep(Duration::from_millis(40)).await;
                }
            }
        }
    })
    .await;
    let file = |name: &str, size, sha256: String| Download { url: format!("{url}/{name}"), sha256, size };
    let model = |id: &str, name: &str, needs_mib, light, sha256: String| Model {
        id: id.into(),
        name: name.into(),
        about: "For tests.".into(),
        file: file("model", model_size, sha256),
        needs_mib,
        light,
    };
    Catalog {
        engine_version: "test".into(),
        engine: Some(file("engine.tar.gz", engine_size, sums.0)),
        models: vec![
            model("damaged", "Damaged", 1, false, "0".repeat(64)),
            model("small", "Test Small", 2, false, sums.1.clone()),
            model("medium", "Test Medium", 9_000, false, sums.1.clone()),
            model("large", "Test Large", 90_000, false, sums.1),
        ],
    }
}
