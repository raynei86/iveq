//! A provider that needs no network, for tests and UI development. Replies depend
//! only on the text sent, so two runs over the same book give the same result.

use crate::qa::needs_no_translation;
use iveq_ingest::book::hash_hex;
use iveq_llm::{
    client::{Chat, ChatFuture, ChatReply, ChatRequest, LlmError},
    cost::Usage,
    wire::Wire,
};
use iveq_types::{Piece, pieces};
use serde_json::{Value, json};
use std::{sync::Mutex, time::Duration};

type Hook = Box<dyn Fn(&ChatRequest, usize) -> Option<Result<ChatReply, LlmError>> + Send + Sync>;

#[derive(Default)]
pub struct Mock {
    pub delay: Duration,
    /// Makes some first answers wrong, so retries and automatic fixes happen.
    pub imperfect: bool,
    /// Given the request and its number, may answer instead.
    pub hook: Option<Hook>,
    pub seen: Mutex<Vec<ChatRequest>>,
}

impl Mock {
    /// Requests of one kind: `translation`, `review` or `chapter_notes`.
    pub fn requests(&self, kind: &str) -> Vec<Value> {
        let seen = self.seen.lock().unwrap();
        seen.iter().filter(|r| r.schema_name == kind).map(|r| serde_json::from_str(&r.user).unwrap()).collect()
    }
}

impl Chat for Mock {
    fn chat<'a>(&'a self, r: &'a ChatRequest) -> ChatFuture<'a> {
        Box::pin(async move {
            let number = {
                let mut seen = self.seen.lock().unwrap();
                seen.push(r.clone());
                seen.len()
            };
            tokio::time::sleep(self.delay).await;
            match self.hook.as_ref().and_then(|h| h(r, number)) {
                Some(answer) => answer,
                None => Ok(reply(answer(r, self.imperfect).to_string())),
            }
        })
    }
}

pub fn reply(text: String) -> ChatReply {
    let usage = Usage { input: 1000, cached: 0, output: 500, estimated: false };
    ChatReply { text, usage, truncated: false, latency_ms: 1 }
}

/// A good answer to any request, or a deliberately flawed one.
pub fn answer(r: &ChatRequest, imperfect: bool) -> Value {
    let input: Value = serde_json::from_str(&r.user).expect("requests are JSON");
    let list = |key: &str| input[key].as_array().cloned().unwrap_or_default();
    match r.schema_name {
        "translation" => {
            let paragraphs: Vec<Value> = (list("translate").iter())
                .filter_map(|p| {
                    let source = p["text"].as_str()?;
                    let mut text = pseudo(source);
                    if !p["reviewer_comments"].is_null() {
                        text = format!("Revised. {text}");
                    }
                    if imperfect && p["problems"].is_null() && dice(source).is_multiple_of(11) {
                        match dice(source) % 3 {
                            0 => return None,
                            1 => text += "<t99/>",
                            _ => text += "漢字",
                        }
                    }
                    Some(json!({"id": p["id"], "text": text}))
                })
                .collect();
            json!({"paragraphs": paragraphs})
        }
        "review" => {
            let issues: Vec<Value> = (list("paragraphs").iter())
                .filter(|p| {
                    let revised = p["translation"].as_str().unwrap_or("").starts_with("Revised.");
                    let n = dice(p["source"].as_str().unwrap_or(""));
                    // Some remarks survive the fix and stay as uncertain passages.
                    imperfect && (n.is_multiple_of(7) && !revised || n.is_multiple_of(29))
                })
                .map(|p| {
                    let better = p["translation"].as_str().filter(|_| (dice(p["source"].as_str().unwrap_or("")) / 7).is_multiple_of(2));
                    json!({"paragraph_id": p["id"], "category": "mistranslation", "severity": "major", "explanation": "The meaning is reversed.",
                        "suggested_revision": better.map(|t| format!("Suggested. {t}"))})
                })
                .collect();
            json!({"issues": issues})
        }
        _ => {
            let first = list("chapter").first().cloned().unwrap_or_default();
            let chapter = list("chapter");
            let words = chapter.iter().filter_map(|p| p["source"].as_str());
            let mut words = words.flat_map(|s| s.split(|c: char| !c.is_alphabetic()));
            let term: String = words.find(|w| w.chars().count() > 1).unwrap_or("").chars().take(3).collect();
            json!({"chapter_digest": format!("Digest up to {}.", first["id"]), "story_so_far": format!("Story up to {}.", first["id"]),
                "entries": [{"type": "character", "source_term": term, "target_term": format!("Name{}", dice(&term) % 1000),
                    "aliases": [], "pronouns": null, "speech_style": null, "evidence_paragraph_id": first["id"], "reason": "Appears often."}]})
        }
    }
}

fn dice(s: &str) -> u32 {
    u32::from_str_radix(&hash_hex(s.as_bytes())[..7], 16).unwrap()
}

/// English-looking text about as long as a real translation, with markers kept.
fn pseudo(wire: &str) -> String {
    const WORDS: [&str; 12] =
        ["the", "rain", "fell", "on", "old", "stones", "while", "he", "waited", "for", "morning", "quietly"];
    let stored = Wire::Xml.decode(wire);
    let text: String = pieces(&stored)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) if needs_no_translation(t) => t.to_string(),
            Piece::Text(t) => {
                let (want, mut n, mut out) = (t.chars().count() * 3, dice(t) as usize, String::new());
                while out.len() < want {
                    out = out + WORDS[n % 12] + " ";
                    n = n / 5 + n % 97 + 7;
                }
                out.trim_end().into()
            }
            Piece::Open(id) => format!("[[TAG_{id}]]"),
            Piece::Close(id) => format!("[[/TAG_{id}]]"),
            Piece::Void(id) => format!("[[TAG_{id}/]]"),
        })
        .collect();
    Wire::Xml.encode(&text)
}
