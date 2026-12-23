//! The inline-markup token grammar.
//!
//! ```text
//! pair   [[TAG_01]] ... [[/TAG_01]]
//! void   [[TAG_02/]]
//! ```
//! Numbers have at least two digits, restart in each paragraph, and are unique in it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(export)]
pub enum TokenDef {
    Pair {
        open: String,
        close: String,
    },
    Void {
        raw: String,
        label: String,
    },
    /// Reading aid removed from the text. Never appears as a token.
    Ruby {
        base: String,
        reading: String,
        raw: String,
    },
}

pub type TokenMap = BTreeMap<String, TokenDef>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece<'a> {
    Text(&'a str),
    Open(&'a str),
    Close(&'a str),
    Void(&'a str),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "problem", rename_all = "snake_case")]
#[ts(export)]
pub enum TokenIssue {
    Missing {
        token: String,
    },
    Duplicate {
        token: String,
    },
    Unknown {
        token: String,
    },
    /// Closed in the wrong order, never opened, or never closed.
    Unbalanced {
        token: String,
    },
    /// Moved into or out of another token.
    WrongParent {
        token: String,
    },
}

/// Splits text into tokens and plain text. Never fails: anything that is not
/// exactly a token is plain text.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let (mut plain, mut at) = (0, 0);
    while let Some(i) = text[at..].find("[[").map(|i| i + at) {
        match token_at(&text[i..]) {
            Some((piece, len)) => {
                if plain < i {
                    out.push(Piece::Text(&text[plain..i]));
                }
                out.push(piece);
                at = i + len;
                plain = at;
            }
            None => at = i + 1,
        }
    }
    if plain < text.len() {
        out.push(Piece::Text(&text[plain..]));
    }
    out
}

fn token_at(s: &str) -> Option<(Piece<'_>, usize)> {
    let rest = s.strip_prefix("[[")?;
    let (closing, rest) = match rest.strip_prefix('/') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let rest = rest.strip_prefix("TAG_")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if digits < 2 {
        return None;
    }
    let (id, tail) = rest.split_at(digits);
    let head = if closing { 7 } else { 6 };
    if !closing && tail.starts_with("/]]") {
        return Some((Piece::Void(id), head + digits + 3));
    }
    if !tail.starts_with("]]") {
        return None;
    }
    Some((if closing { Piece::Close(id) } else { Piece::Open(id) }, head + digits + 2))
}

/// The text with all tokens removed.
pub fn plain_text(text: &str) -> String {
    pieces(text).iter().filter_map(|p| if let Piece::Text(t) = p { Some(*t) } else { None }).collect()
}

/// Where `words` first stand in the text without a token in between.
pub fn find_words(text: &str, words: &str) -> Option<std::ops::Range<usize>> {
    let start = text.as_ptr() as usize;
    pieces(text).into_iter().find_map(|p| {
        let Piece::Text(t) = p else { return None };
        let at = t.as_ptr() as usize - start + t.find(words).filter(|_| !words.is_empty())?;
        Some(at..at + words.len())
    })
}

type Seen<'a> = BTreeMap<(bool, &'a str), Option<&'a str>>;

/// Returns each token's parent, plus any structural problems.
fn structure(text: &str) -> (Seen<'_>, Vec<TokenIssue>) {
    let (mut seen, mut issues, mut stack) = (Seen::new(), Vec::new(), Vec::new());
    for p in pieces(text) {
        match p {
            Piece::Text(_) => {}
            Piece::Open(id) | Piece::Void(id) => {
                let void = matches!(p, Piece::Void(_));
                if seen.insert((void, id), stack.last().copied()).is_some() {
                    issues.push(TokenIssue::Duplicate { token: id.into() });
                }
                if !void {
                    stack.push(id);
                }
            }
            Piece::Close(id) => {
                if stack.last() == Some(&id) {
                    stack.pop();
                } else {
                    issues.push(TokenIssue::Unbalanced { token: id.into() });
                    stack.retain(|s| *s != id);
                }
            }
        }
    }
    issues.extend(stack.into_iter().map(|id| TokenIssue::Unbalanced { token: id.into() }));
    (seen, issues)
}

/// Checks a translation against its source: same tokens, each once, correctly
/// nested, each inside the same parent. Sibling order is free.
pub fn validate(source: &str, translated: &str) -> Vec<TokenIssue> {
    let (want, _) = structure(source);
    let (got, mut issues) = structure(translated);
    for (key, parent) in &want {
        match got.get(key) {
            None => issues.push(TokenIssue::Missing { token: key.1.into() }),
            Some(p) if p != parent => issues.push(TokenIssue::WrongParent { token: key.1.into() }),
            _ => {}
        }
    }
    issues.extend(got.keys().filter(|k| !want.contains_key(*k)).map(|k| TokenIssue::Unknown { token: k.1.into() }));
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "[[TAG_01]]待て[[TAG_02/]][[/TAG_01]]、と[[TAG_03]]彼[[/TAG_03]]は言った。";

    #[test]
    fn siblings_may_swap() {
        assert_eq!(validate(SRC, "[[TAG_03]]He[[/TAG_03]] said, [[TAG_01]]wait[[TAG_02/]][[/TAG_01]]."), []);
    }

    #[test]
    fn each_kind_of_damage_is_reported() {
        let has = |t: &str, i: TokenIssue| assert!(validate(SRC, t).contains(&i), "{t}: {:?}", validate(SRC, t));
        let t = |s: &str| s.to_string();
        has("[[TAG_01]]wait[[TAG_02/]][[/TAG_01]] he said", TokenIssue::Missing { token: t("03") });
        has("[[TAG_01]]a[[TAG_02/]][[TAG_03]]b[[/TAG_01]]c[[/TAG_03]]", TokenIssue::Unbalanced { token: t("01") });
        has("[[TAG_01]]a[[/TAG_01]][[TAG_02/]][[TAG_03]]b[[/TAG_03]]", TokenIssue::WrongParent { token: t("02") });
        has(
            "[[TAG_01]]a[[TAG_02/]][[TAG_02/]][[/TAG_01]][[TAG_03]]b[[/TAG_03]]",
            TokenIssue::Duplicate { token: t("02") },
        );
        has("[[TAG_09/]]", TokenIssue::Unknown { token: t("09") });
        // a pair collapsed into a void token is damage too
        has("[[TAG_01]]a[[TAG_02/]][[/TAG_01]][[TAG_03/]]", TokenIssue::Missing { token: t("03") });
    }

    #[test]
    fn words_are_found_between_tokens() {
        let text = "[[TAG_01]]他是[[/TAG_01]]单人玩家";
        assert_eq!(&text[find_words(text, "单人").unwrap()], "单人");
        assert_eq!((find_words(text, "是单人"), find_words(text, "TAG"), find_words(text, "")), (None, None, None));
    }

    #[test]
    fn near_misses_are_plain_text() {
        for s in ["[[TAG_1]]", "[[tag_01]]", "[[TAG_01]", "[[/TAG_01/]]", "[[[", "[["] {
            assert_eq!(plain_text(s), s);
        }
        assert_eq!(pieces("[[[TAG_01/]]"), [Piece::Text("["), Piece::Void("01")]);
    }
}
