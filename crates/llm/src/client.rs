//! HTTP access to LLM providers. Keys never appear in errors or debug output.

use crate::cost::Usage;
use iveq_types::{ErrorCode, ProviderKind, StructuredOutput};
use serde_json::{Value, json};
use std::{
    future::Future,
    hash::{BuildHasher, Hasher, RandomState},
    pin::Pin,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub model: String,
    pub system: String,
    pub user: String,
    pub temperature: Option<f32>,
    pub thinking: bool,
    pub max_tokens: u32,
    /// Our own size estimate, used to notice silently cut prompts.
    pub estimated_input: u32,
    pub schema_name: &'static str,
    pub schema: Value,
}

#[derive(Debug, Clone)]
pub struct ChatReply {
    pub text: String,
    pub usage: Usage,
    /// The output limit cut the reply short.
    pub truncated: bool,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LlmError {
    #[error("the provider did not accept the API key")]
    KeyInvalid,
    #[error("the provider account is out of credit, or a spending limit set there was reached")]
    NoCredit,
    #[error("the provider is busy")]
    RateLimited(Option<Duration>),
    #[error("the provider could not be reached: {0}")]
    Unreachable(String),
    #[error("the model declined this text")]
    Refused,
    #[error("the text did not fit the model's context length")]
    ContextTruncated,
    #[error("the provider rejected the request: {0}")]
    BadRequest(String),
}

impl LlmError {
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::KeyInvalid => ErrorCode::KeyInvalid,
            Self::NoCredit => ErrorCode::NoCredit,
            Self::RateLimited(_) => ErrorCode::RateLimited,
            Self::Unreachable(_) => ErrorCode::ProviderUnreachable,
            Self::Refused => ErrorCode::ProviderRefusal,
            Self::ContextTruncated => ErrorCode::ContextTruncated,
            Self::BadRequest(_) => ErrorCode::InvalidInput,
        }
    }

    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::RateLimited(_) | Self::Unreachable(_))
    }
}

pub type ChatFuture<'a> = Pin<Box<dyn Future<Output = Result<ChatReply, LlmError>> + Send + 'a>>;

pub trait Chat: Send + Sync {
    fn chat<'a>(&'a self, request: &'a ChatRequest) -> ChatFuture<'a>;
}

pub struct HttpChat {
    kind: ProviderKind,
    base_url: String,
    key: Option<String>,
    http: reqwest::Client,
    /// The strongest reply format this provider has accepted.
    format: Mutex<StructuredOutput>,
    /// Whether optional settings such as thinking are accepted.
    extras: AtomicBool,
    /// Random, and the same for all requests of one run.
    session: String,
}

impl HttpChat {
    pub fn new(kind: ProviderKind, base_url: &str, key: Option<String>) -> Result<Self, LlmError> {
        let (http, base_url) = connection(base_url)?;
        let session = format!("{:016x}", RandomState::new().build_hasher().finish());
        let format = Mutex::new(StructuredOutput::JsonSchema);
        Ok(Self { kind, base_url, key, http, format, extras: true.into(), session })
    }

    async fn send(&self, r: &ChatRequest, format: StructuredOutput) -> Result<ChatReply, LlmError> {
        let ollama = self.kind == ProviderKind::Ollama;
        let messages = json!([{"role": "system", "content": r.system}, {"role": "user", "content": r.user}]);
        let mut body = json!({"model": r.model, "messages": messages});
        let path = if ollama {
            body["stream"] = false.into();
            body["format"] = r.schema.clone();
            body["think"] = r.thinking.into();
            // Ollama's default context is too small and cuts prompts silently.
            body["options"] = json!({"num_ctx": r.estimated_input + r.estimated_input / 4 + r.max_tokens, "num_predict": r.max_tokens});
            if let Some(t) = r.temperature {
                body["options"]["temperature"] = t.into();
            }
            "/api/chat"
        } else {
            // Elsewhere, models may think whether asked to or not, and that counts as output.
            let known = matches!(self.kind, ProviderKind::Deepseek | ProviderKind::Local);
            let spare = if known || r.thinking { 0 } else { 8000 };
            body["max_tokens"] = (r.max_tokens + spare).into();
            if self.kind == ProviderKind::Local {
                body["chat_template_kwargs"] = json!({"enable_thinking": r.thinking});
            }
            if self.extras.load(Ordering::Relaxed) {
                if let Some(t) = r.temperature {
                    body["temperature"] = t.into();
                }
                let deepseek = self.kind == ProviderKind::Deepseek
                    || matches!(self.kind, ProviderKind::Opencode | ProviderKind::OpencodeGo)
                        && r.model.starts_with("deepseek");
                if deepseek {
                    // Thinking is on unless told otherwise, and then ignores temperature.
                    body["thinking"] = json!({"type": if r.thinking { "enabled" } else { "disabled" }});
                }
                if r.thinking {
                    body["reasoning_effort"] = "low".into();
                }
            }
            match format {
                StructuredOutput::JsonSchema => {
                    body["response_format"] = json!({"type": "json_schema", "json_schema": {"name": r.schema_name, "strict": true, "schema": r.schema}})
                }
                StructuredOutput::JsonMode => body["response_format"] = json!({"type": "json_object"}),
                _ => {}
            }
            "/chat/completions"
        };
        let mut post = self.http.post(format!("{}{path}", self.base_url)).json(&body);
        if self.kind == ProviderKind::Local {
            // Without a graphics card, one answer can take a very long time.
            post = post.timeout(Duration::from_secs(3600));
        }
        if self.kind == ProviderKind::OpencodeGo {
            // OpenCode asks other apps for this. It is random and says nothing about the person.
            post = post.header("x-opencode-session", &self.session);
        }
        if let Some(k) = &self.key {
            post = post.bearer_auth(k);
        }
        let start = Instant::now();
        let gone = |e: reqwest::Error| LlmError::Unreachable(e.without_url().to_string());
        let res = post.send().await.map_err(gone)?;
        let status = res.status().as_u16();
        let wait =
            res.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse().ok()).map(Duration::from_secs);
        let text = res.text().await.map_err(gone)?;
        if status != 200 {
            return Err(classify(status, &text, wait));
        }
        let v: Value =
            serde_json::from_str(text.trim()).map_err(|_| LlmError::Unreachable("the reply was not JSON".into()))?;
        let reply = read_reply(&v, ollama, start.elapsed().as_millis() as u64)?;
        // Ollama cuts long prompts silently; hosted providers return an error instead.
        if ollama && !reply.usage.estimated && reply.usage.input * 3 < u64::from(r.estimated_input) {
            return Err(LlmError::ContextTruncated);
        }
        Ok(reply)
    }
}

impl HttpChat {
    /// The reply format in use after the first successful request.
    pub fn reply_format(&self) -> StructuredOutput {
        *self.format.lock().unwrap()
    }
}

impl Chat for HttpChat {
    fn chat<'a>(&'a self, request: &'a ChatRequest) -> ChatFuture<'a> {
        Box::pin(async move {
            loop {
                let format = *self.format.lock().unwrap();
                match self.send(request, format).await {
                    // Step down once per unsupported format, then remember it.
                    Err(LlmError::BadRequest(m)) if mentions_format(&m) && format != StructuredOutput::PlainText => {
                        let next = match format {
                            StructuredOutput::JsonSchema => StructuredOutput::JsonMode,
                            _ => StructuredOutput::PlainText,
                        };
                        *self.format.lock().unwrap() = next;
                    }
                    Err(LlmError::BadRequest(m)) if mentions_extras(&m) && self.extras.load(Ordering::Relaxed) => {
                        self.extras.store(false, Ordering::Relaxed);
                    }
                    other => return other,
                }
            }
        })
    }
}

/// A client for one provider, and its address without a trailing slash.
pub(crate) fn connection(base_url: &str) -> Result<(reqwest::Client, String), LlmError> {
    let bad = |m: &str| LlmError::BadRequest(m.into());
    let url = reqwest::Url::parse(base_url).map_err(|_| bad("the address is not valid"))?;
    if url.scheme() != "https" && !(url.scheme() == "http" && is_private(&url)) {
        return Err(bad("addresses outside your own network must use https"));
    }
    let http = reqwest::Client::builder()
        .user_agent(concat!("iveq/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(600))
        // A redirect could carry the key to another server.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| LlmError::Unreachable(e.to_string()))?;
    let base_url = base_url.trim_end_matches('/').to_string();
    Ok((http, base_url))
}

fn mentions_format(message: &str) -> bool {
    let m = message.to_lowercase();
    ["response_format", "json_schema", "json schema", "json_object", "structured"].iter().any(|w| m.contains(w))
}

fn mentions_extras(message: &str) -> bool {
    let m = message.to_lowercase();
    ["thinking", "reasoning", "temperature"].iter().any(|w| m.contains(w))
}

fn is_private(url: &reqwest::Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']);
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Ok(std::net::IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => host == "localhost" || host.ends_with(".local"),
    }
}

pub(crate) fn classify(status: u16, body: &str, wait: Option<Duration>) -> LlmError {
    let v = serde_json::from_str::<Value>(body).unwrap_or_default();
    let kind = v["error"]["type"].as_str().unwrap_or_default();
    let message = (v["error"]["message"].as_str().or(v["error"].as_str()).map(str::to_string))
        .unwrap_or_else(|| format!("status {status}"));
    let low = message.to_lowercase();
    let used_up = ["quota", "balance", "credit", "usage limit"].iter().any(|w| low.contains(w));
    match status {
        // The key is right, but the account has no OpenCode Go subscription.
        403 if kind == "EntitlementError" => LlmError::NoCredit,
        401 | 403 => LlmError::KeyInvalid,
        402 => LlmError::NoCredit,
        429 if used_up || kind.ends_with("UsageLimitError") => LlmError::NoCredit,
        429 => LlmError::RateLimited(wait),
        408 | 500..=599 => LlmError::Unreachable(format!("status {status}")),
        _ if low.contains("content") && (low.contains("filter") || low.contains("policy") || low.contains("risk")) => {
            LlmError::Refused
        }
        _ if low.contains("context length") || low.contains("context size") || low.contains("maximum context") => {
            LlmError::ContextTruncated
        }
        _ => LlmError::BadRequest(message.chars().take(300).collect()),
    }
}

fn read_reply(v: &Value, ollama: bool, latency_ms: u64) -> Result<ChatReply, LlmError> {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let (text, finish, usage) = if ollama {
        let usage = Usage {
            input: n(&v["prompt_eval_count"]),
            cached: 0,
            output: n(&v["eval_count"]),
            estimated: v["prompt_eval_count"].is_null(),
        };
        (&v["message"]["content"], &v["done_reason"], usage)
    } else {
        let (c, u) = (&v["choices"][0], &v["usage"]);
        let cached = n(&u["prompt_tokens_details"]["cached_tokens"]).max(n(&u["prompt_cache_hit_tokens"]));
        let usage = Usage {
            input: n(&u["prompt_tokens"]),
            cached,
            output: n(&u["completion_tokens"]),
            estimated: u["prompt_tokens"].is_null(),
        };
        if c["message"]["refusal"].is_string() {
            return Err(LlmError::Refused);
        }
        (&c["message"]["content"], &c["finish_reason"], usage)
    };
    if finish == "content_filter" {
        return Err(LlmError::Refused);
    }
    Ok(ChatReply { text: text.as_str().unwrap_or("").to_string(), usage, truncated: finish == "length", latency_ms })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_become_actions() {
        let e = |s, m: &str| classify(s, &json!({"error": {"message": m}}).to_string(), None);
        assert_eq!(e(401, "x"), LlmError::KeyInvalid);
        assert_eq!(e(402, "Insufficient Balance"), LlmError::NoCredit);
        assert_eq!(e(429, "You exceeded your current quota"), LlmError::NoCredit);
        assert_eq!(e(429, "Go usage limit exceeded"), LlmError::NoCredit);
        assert_eq!(e(429, "slow down"), LlmError::RateLimited(None));
        assert_eq!(e(403, "x"), LlmError::KeyInvalid);
        let typed = |s, t: &str| classify(s, &json!({"error": {"type": t, "message": "x"}}).to_string(), None);
        assert_eq!(typed(403, "EntitlementError"), LlmError::NoCredit);
        assert_eq!(typed(429, "GoUsageLimitError"), LlmError::NoCredit);
        assert_eq!(e(400, "Content Exists Risk"), LlmError::Refused);
        assert!(e(503, "x").is_temporary());
        assert!(!e(400, "bad model").is_temporary());
    }

    #[test]
    fn keys_are_only_sent_over_safe_addresses() {
        let ok = |u: &str| HttpChat::new(ProviderKind::OpenaiCompatible, u, None).is_ok();
        assert!(ok("https://opencode.ai/inference/openai/v1"));
        assert!(ok("http://localhost:11434") && ok("http://192.168.1.5:1234/v1") && ok("http://[::1]:1234"));
        assert!(
            !ok("http://example.com/v1") && !ok("http://localhost.example.com") && !ok("ftp://x") && !ok("nonsense")
        );
    }
}
