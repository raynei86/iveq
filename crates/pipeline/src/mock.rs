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
            let chinese = r.system.contains("Simplified Chinese");
            let paragraphs: Vec<Value> = (list("translate").iter())
                .filter_map(|p| {
                    let source = p["text"].as_str()?;
                    let mut text = pseudo(source, chinese);
                    if !p["reviewer_comments"].is_null() {
                        text = format!("Revised. {text}");
                    }
                    if imperfect && p["problems"].is_null() && dice(source).is_multiple_of(11) {
                        match dice(source) % 3 {
                            0 => return None,
                            1 => text += "<t99/>",
                            _ => text += if chinese { "カナ" } else { "漢字" },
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
        "passage_answer" => {
            let now = input["passage"]["translation"].as_str();
            let answer = format!(
                "Answer {} about “{}”.",
                list("earlier_questions").len() + 1,
                input["marked"].as_str().unwrap_or("all of it")
            );
            json!({"answer": answer, "suggested_revision": now.map(|t| format!("Reworded. {t}"))})
        }
        "readings" => {
            // Every reading is kept, above the first two letters.
            let mut readings = Vec::new();
            for p in list("paragraphs") {
                let words: String = p["translation"].as_str().unwrap_or("").chars().take(2).collect();
                for r in p["readings"].as_array().into_iter().flatten() {
                    readings.push(json!({"paragraph_id": p["id"], "n": r["n"], "words": words, "reading": "Solo"}));
                }
            }
            json!({"readings": readings})
        }
        "new_words" => json!({"replacement": format!("anew {}", input["marked"].as_str().unwrap_or(""))}),
        "note_draft" => json!({"note": format!("A note about {}.", input["words"].as_str().unwrap_or(""))}),
        "translated_notes" => {
            let chinese = r.system.contains("into Simplified Chinese");
            let notes: Vec<Value> = (list("notes").iter())
                .map(|n| {
                    let number = dice(n["text"].as_str().unwrap_or("")) % 1000;
                    json!({"id": n["id"], "text": if chinese { format!("译文第{number}号。") } else { format!("Note number {number}.") }})
                })
                .collect();
            json!({"notes": notes})
        }
        "series_read" => {
            // Every capitalized word that is not just the start of a sentence, or the known Chinese names.
            let text = input["text"].as_str().unwrap_or("");
            let words = text.split(|c: char| !c.is_alphanumeric());
            let mut names: std::collections::BTreeSet<&str> =
                words.filter(|w| w.len() > 3 && w.starts_with(|c: char| c.is_ascii_uppercase())).collect();
            names.extend(SERIES_NAMES.iter().map(|n| n.2).filter(|n| text.contains(n)));
            let entries: Vec<Value> = (names.iter())
                .map(|n| json!({"name": n, "type": "character", "same_as": null, "pronouns": null, "about": format!("{n} appears in the earlier volumes.")}))
                .collect();
            json!({"entries": entries, "part_summary": format!("{} names appeared.", names.len())})
        }
        "series_recap" => json!({"story_so_far": format!("Earlier, {} things happened.", list("volume").len())}),
        "series_voice" => json!({"voice": "First person, dry humor.", "passages": ["p1", "p2"]}),
        "series_scan" => {
            let text = input["text"].as_str().unwrap_or("");
            let names: Vec<Value> = (SERIES_NAMES.iter().filter(|n| n.3 && text.contains(n.0)))
                .map(|n| json!({"term": n.0, "reading": null, "type": "character", "about": "Appears often."}))
                .collect();
            json!({"names": names})
        }
        "series_guess" => {
            let names: Vec<Value> = (list("names").iter())
                .map(|k| {
                    let known = SERIES_NAMES.iter().filter(|n| k["name"] == n.1 || k["name"] == n.2).map(|n| n.0);
                    json!({"name": k["name"], "spellings": known.collect::<Vec<_>>()})
                })
                .collect();
            json!({"names": names})
        }
        "series_match" => {
            let earlier = list("earlier_names");
            let chinese = r.system.contains("into Simplified Chinese");
            let matches: Vec<Value> = (list("new_names").iter())
                .map(|t| {
                    let mut known = SERIES_NAMES.iter().filter(|n| t["term"] == n.0).flat_map(|n| [n.1, n.2]);
                    let mut known: Vec<&str> =
                        known.by_ref().filter(|k| earlier.iter().any(|e| e["name"] == *k)).collect();
                    let name = (!known.is_empty()).then(|| known.remove(0));
                    let certainty = if t["term"] == "朽木" { "unsure" } else { "sure" };
                    json!({"term": t["term"], (if chinese { "chinese" } else { "english" }): name, "also": known, "certainty": certainty, "reason": null})
                })
                .collect();
            json!({"matches": matches})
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

/// Original, English, Chinese, and whether the scan notices it. Words the tests use.
const SERIES_NAMES: [(&str, &str, &str, bool); 6] = [
    ("黒崎", "Kurosaki", "黑崎", true),
    ("朽木", "Kuchiki", "朽木", true),
    ("朽木", "Kutsuki", "久木", true),
    ("門", "Gate", "大门", false),
    ("雨", "Rainfall", "雨幕", false),
    ("空", "Heaven", "苍天", true),
];

fn dice(s: &str) -> u32 {
    u32::from_str_radix(&hash_hex(s.as_bytes())[..7], 16).unwrap()
}

/// English- or Chinese-looking text about as long as a real translation, with markers kept.
fn pseudo(wire: &str, chinese: bool) -> String {
    const CHINESE: [&str; 12] =
        ["他", "雨", "落在", "古老的", "石头", "上", "等着", "早晨", "静静地", "来了", "门下", "黑夜"];
    const WORDS: [&str; 12] =
        ["the", "rain", "fell", "on", "old", "stones", "while", "he", "waited", "for", "morning", "quietly"];
    let stored = Wire::Xml.decode(wire);
    let text: String = pieces(&stored)
        .into_iter()
        .map(|p| match p {
            Piece::Text(t) if needs_no_translation(t) => t.to_string(),
            Piece::Text(t) => {
                let (want, mut n, mut out) = (t.chars().count() * 3, dice(t) as usize, String::new());
                // Three bytes each, so about as many characters as the source.
                while chinese && out.len() < want {
                    out += CHINESE[n % 12];
                    n = n / 5 + n % 97 + 7;
                }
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
