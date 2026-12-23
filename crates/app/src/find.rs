//! Finds a line everywhere in the open book, to compare how it was translated.

use crate::{App, Fail};
use iveq_pipeline::lore::{is_cjk, normalize};
use iveq_store::{editor, repo::ParagraphRow};
use iveq_types::*;
use std::ops::Range;

/// More than anyone compares by hand. The window says when there are more.
const MOST: usize = 100;

/// Text reduced to what has to match, and where each character came from. A
/// repeated line often has other quotation marks, pauses or line breaks, so only
/// letters and digits count, with a single space between words.
pub(crate) fn fold(text: &str) -> Vec<(char, Range<usize>)> {
    let mut out: Vec<(char, Range<usize>)> = Vec::new();
    let mut gap = false;
    for (i, c) in text.char_indices() {
        let at = i..i + c.len_utf8();
        // Most of a book: characters that are already in their simplest form.
        if matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}') {
            gap = false;
            out.push((c, at));
            continue;
        }
        for f in normalize(c.encode_utf8(&mut [0; 4])).chars() {
            if !f.is_alphanumeric() {
                gap = true;
                continue;
            }
            if gap && !is_cjk(f) && out.last().is_some_and(|(l, _)| !is_cjk(*l)) {
                out.push((' ', i..i));
            }
            gap = false;
            out.push((f, at.clone()));
        }
    }
    out
}

pub(crate) fn folded(text: &str) -> String {
    fold(text).into_iter().map(|(c, _)| c).collect()
}

/// The text cut into what matches and what lies between, or `None` without a match.
fn cut(text: &str, query: &[char]) -> Option<Vec<FoundPiece>> {
    let folded = fold(text);
    let (mut out, mut done, mut i) = (Vec::new(), 0, 0);
    let mut push = |text: &str, found| {
        if !text.is_empty() {
            out.push(FoundPiece { text: text.into(), found });
        }
    };
    while !query.is_empty() && i + query.len() <= folded.len() {
        let here = &folded[i..i + query.len()];
        if !here.iter().map(|(c, _)| c).eq(query) {
            i += 1;
            continue;
        }
        // One character can fold into several, so a match may start inside the last one.
        let (from, to) = (here[0].1.start.max(done), here[query.len() - 1].1.end);
        push(&text[done..from], false);
        push(&text[from..to], true);
        done = to;
        i += query.len();
    }
    if done == 0 {
        return None;
    }
    push(&text[done..], false);
    Some(out)
}

/// Up to `most` other passages with these words. A single letter is everywhere.
pub(crate) fn elsewhere(rows: Vec<ParagraphRow>, words: &str, not: &str, most: usize) -> Vec<ParagraphRow> {
    let query: Vec<char> = fold(words).into_iter().map(|(c, _)| c).collect();
    if query.len() < 2 {
        return vec![];
    }
    let has = |text: &str| cut(&plain_text(text), &query).is_some();
    let found = |p: &ParagraphRow| p.id != not && (has(&p.source_text) || p.translated.as_deref().is_some_and(has));
    rows.into_iter().filter(found).take(most).collect()
}

impl App {
    /// Every passage with this text in the original or the translation, in book order.
    pub(crate) fn text_find(&self, query: String) -> Result<TextHits, Fail> {
        let query: Vec<char> = fold(&query).into_iter().map(|(c, _)| c).collect();
        let mut found = TextHits { hits: Vec::new(), total: 0 };
        if query.is_empty() {
            return Ok(found);
        }
        for p in self.current()?.store.read(editor::in_order)? {
            let source = plain_text(&p.source_text);
            let translation = p.translated.as_deref().map(plain_text);
            let (a, b) = (cut(&source, &query), translation.as_deref().and_then(|t| cut(t, &query)));
            if a.is_none() && b.is_none() {
                continue;
            }
            found.total += 1;
            if found.hits.len() < MOST {
                let whole = |text| vec![FoundPiece { text, found: false }];
                found.hits.push(TextHit {
                    paragraph_id: p.id,
                    source: a.unwrap_or_else(|| whole(source)),
                    translation: b.or_else(|| translation.map(whole)),
                });
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text with every match in angle brackets.
    fn show(text: &str, query: &str) -> Option<String> {
        let query: Vec<char> = fold(query).into_iter().map(|(c, _)| c).collect();
        let mark = |p: FoundPiece| if p.found { format!("<{}>", p.text) } else { p.text };
        cut(text, &query).map(|pieces| pieces.into_iter().map(mark).collect())
    }

    #[test]
    fn a_repeated_line_is_found_however_it_is_punctuated() {
        let line = "「必ず、戻る……！」";
        assert_eq!(show("彼は『必ず戻る』と言った。", line).unwrap(), "彼は『<必ず戻る>』と言った。");
        assert_eq!(show("必ず　戻る。必ず戻ると。", line).unwrap(), "<必ず　戻る>。<必ず戻る>と。");
        assert_eq!(show("“I’ll be back,” he said.", "I'll be BACK").unwrap(), "“<I’ll be back>,” he said.");
        assert_eq!(show("第１２話", "12").unwrap(), "第<１２>話");
        assert_eq!(show("必ず帰る。", line), None);
    }

    #[test]
    fn words_stay_apart_and_punctuation_alone_finds_nothing() {
        assert_eq!(show("the rapist", "therapist"), None);
        assert_eq!(show("「……」", "……"), None);
        assert_eq!(show("", "a"), None);
        // One character that folds into several.
        assert_eq!(show("a㌔b", "ロ").unwrap(), "a<㌔>b");
        assert_eq!(show("ﬀ", "f").unwrap(), "<ﬀ>");
    }
}
