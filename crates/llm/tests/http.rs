//! The provider client against a tiny local server.

use iveq_llm::client::{Chat, ChatRequest, HttpChat, LlmError};
use iveq_types::ProviderKind;
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    time::Duration,
};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// Answers each request with `f(body, number)`: status, extra headers and body.
fn serve(f: impl Fn(&Value, usize) -> (u16, &'static str, String) + Send + 'static) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1/", listener.local_addr().unwrap());
    let seen = Seen::default();
    let log = seen.clone();
    std::thread::spawn(move || {
        for (n, s) in listener.incoming().enumerate() {
            let (mut s, mut data, mut buf) = (s.unwrap(), Vec::new(), [0; 4096]);
            let (head, body) = loop {
                let got = s.read(&mut buf).unwrap();
                data.extend_from_slice(&buf[..got]);
                let text = String::from_utf8_lossy(&data);
                let Some((h, b)) = text.split_once("\r\n\r\n") else { continue };
                let length = h.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
                if b.len() >= length.unwrap_or(0) {
                    break (h.to_string(), serde_json::from_str::<Value>(b).unwrap());
                }
            };
            let (status, extra, reply) = f(&body, n);
            log.lock().unwrap().push((head, body));
            let head = format!("content-length: {}\r\nconnection: close\r\n{extra}", reply.len());
            write!(s, "HTTP/1.1 {status} X\r\n{head}\r\n{reply}").unwrap();
        }
    });
    (url, seen)
}

fn ask() -> ChatRequest {
    ChatRequest {
        model: "m".into(),
        system: "s".into(),
        user: "u".into(),
        temperature: Some(0.3),
        thinking: false,
        max_tokens: 100,
        estimated_input: 3000,
        schema_name: "translation",
        schema: json!({"type": "object"}),
    }
}

fn good() -> String {
    let usage = json!({"prompt_tokens": 10, "completion_tokens": 2, "prompt_cache_hit_tokens": 4});
    json!({"choices": [{"message": {"content": "hi"}, "finish_reason": "stop"}], "usage": usage}).to_string()
}

#[tokio::test]
async fn steps_down_to_a_supported_reply_format_and_remembers_it() {
    let (url, seen) = serve(|b, _| match b["response_format"]["type"].as_str() {
        Some("json_schema") => (400, "", json!({"error": {"message": "response_format is not supported"}}).to_string()),
        _ => (200, "", good()),
    });
    let c = HttpChat::new(ProviderKind::OpenaiCompatible, &url, Some("k".into())).unwrap();
    let r = c.chat(&ask()).await.unwrap();
    assert_eq!((r.text.as_str(), r.usage.cached, r.truncated), ("hi", 4, false));
    c.chat(&ask()).await.unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 3);
    assert!(seen[0].0.starts_with("POST /v1/chat/completions ") && seen[0].0.contains("Bearer k"));
    assert!(seen[0].1["thinking"].is_null(), "only DeepSeek understands this setting");
}

#[tokio::test]
async fn provider_specific_settings() {
    let (url, seen) = serve(|_, _| (200, "", good()));
    HttpChat::new(ProviderKind::Deepseek, &url, None).unwrap().chat(&ask()).await.unwrap();
    assert_eq!(seen.lock().unwrap()[0].1["thinking"]["type"], "disabled");

    let (url, seen) = serve(|_, n| {
        let read = if n == 0 { 2800 } else { 500 };
        let reply = json!({"message": {"content": "hi"}, "done_reason": "length", "prompt_eval_count": read});
        (200, "", reply.to_string())
    });
    let c = HttpChat::new(ProviderKind::Ollama, &url, None).unwrap();
    assert!(c.chat(&ask()).await.unwrap().truncated);
    let body = seen.lock().unwrap()[0].1.clone();
    assert!(body["options"]["num_ctx"].as_u64().unwrap() > 3000);
    assert_eq!(c.chat(&ask()).await.unwrap_err(), LlmError::ContextTruncated);
}

#[tokio::test]
async fn errors_are_sorted_and_never_contain_the_key() {
    let (url, _) = serve(|_, n| match n {
        0 => (429, "retry-after: 7\r\n", "{}".into()),
        1 => (302, "location: http://127.0.0.1:1/steal\r\n", String::new()),
        2 => (200, "", "<html>maintenance</html>".into()),
        3 => (402, "", json!({"error": {"message": "Project has reached its monthly spending limit"}}).to_string()),
        _ => (401, "", json!({"error": {"message": "bad key sk-secret"}}).to_string()),
    });
    let c = HttpChat::new(ProviderKind::OpenaiCompatible, &url, Some("sk-secret".into())).unwrap();
    assert_eq!(c.chat(&ask()).await.unwrap_err(), LlmError::RateLimited(Some(Duration::from_secs(7))));
    let redirected = c.chat(&ask()).await.unwrap_err();
    assert!(matches!(redirected, LlmError::BadRequest(_)), "redirects are not followed: {redirected:?}");
    assert!(c.chat(&ask()).await.unwrap_err().is_temporary());
    assert_eq!(c.chat(&ask()).await.unwrap_err(), LlmError::NoCredit);
    let e = c.chat(&ask()).await.unwrap_err();
    assert_eq!(e, LlmError::KeyInvalid);
    assert!(!format!("{e} {e:?}").contains("secret"));
}

#[tokio::test]
async fn opencode_go_gets_one_session_id_for_a_whole_run() {
    let (url, seen) = serve(|_, _| (200, "", good()));
    let c = HttpChat::new(ProviderKind::OpencodeGo, &url, Some("k".into())).unwrap();
    c.chat(&ask()).await.unwrap();
    c.chat(&ask()).await.unwrap();
    HttpChat::new(ProviderKind::Opencode, &url, None).unwrap().chat(&ask()).await.unwrap();
    let seen = seen.lock().unwrap();
    let id = |n: usize| {
        let head = seen[n].0.to_lowercase();
        head.lines().find_map(|l| l.strip_prefix("x-opencode-session: ").map(str::to_string))
    };
    assert!(id(0).is_some_and(|s| s.len() == 16) && id(0) == id(1));
    assert_eq!(id(2), None);
}
