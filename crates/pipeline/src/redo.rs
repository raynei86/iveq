//! Translates a few passages, or some words in one, again (design 3.21). Nothing is
//! saved: a person compares the new text with the old one and chooses.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Outcome, Run, Stop, new_id},
    lore::is_cjk,
    prompt::{Item, RedoInput, RedoReply, lore_line, parse_reply, readings, redo_schema, redoer},
    qa::{Problem, check_text, needs_no_translation},
    review::{AGAIN, surroundings},
    tidy::tidy,
    translate::{read_only, request},
};
use iveq_llm::client::LlmError;
use iveq_store::{
    StoreError,
    repo::{self, ParagraphRow},
};
use iveq_types::*;
use std::{collections::BTreeMap, ops::Range};

/// Shorter text around the marked words can also begin or end the new ones by chance.
const REPEATED_CHARS: usize = 8;

impl Engine {
    /// New texts for whole passages, in the order asked for. Passages without a
    /// usable or different text are left out. Works while a job is running.
    pub async fn redo_passages(
        &self,
        passages: &[String],
        wish: &str,
    ) -> Result<Result<Vec<NewText>, Outcome>, StoreError> {
        let work = async { whole(self, &self.facts(None)?, passages, wish).await };
        outcome(work.await)
    }

    /// A new text for a passage in which only the marked words differ. `None` when the
    /// model gave nothing usable or the same words.
    pub async fn redo_words(
        &self,
        passage: &str,
        marked: &MarkedWords,
        wish: &str,
    ) -> Result<Result<Option<NewText>, Outcome>, StoreError> {
        let work = async { words(self, &self.facts(None)?, passage, marked, wish).await };
        outcome(work.await)
    }
}

fn outcome<T>(done: Result<T, Stop>) -> Result<Result<T, Outcome>, StoreError> {
    match done {
        Ok(t) => Ok(Ok(t)),
        Err(Stop::Store(e)) => Err(e),
        Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
        Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
    }
}

fn failed(e: LlmError) -> Stop {
    let code = if matches!(e, LlmError::Refused) { ErrorCode::ProviderRefusal } else { ErrorCode::Internal };
    Stop::Pause(PauseReason::RepeatedFailures, Some(code))
}

async fn whole(e: &Engine, run: &Run, passages: &[String], wish: &str) -> Result<Vec<NewText>, Stop> {
    let all = e.store.read(repo::all_paragraphs)?;
    let mut by_chunk: BTreeMap<&str, Vec<&ParagraphRow>> = BTreeMap::new();
    for p in all.iter().filter(|p| passages.contains(&p.id) && !needs_no_translation(&p.source_text)) {
        if let Some(chunk) = &p.chunk_id {
            by_chunk.entry(chunk).or_default().push(p);
        }
    }
    let mut found: BTreeMap<String, NewText> = BTreeMap::new();
    for (chunk, asked) in by_chunk {
        let rows: Vec<ParagraphRow> = all.iter().filter(|p| p.chunk_id.as_deref() == Some(chunk)).cloned().collect();
        let mut ctx = surroundings(e, run, chunk, &rows)?;
        let rest = rows.iter().filter(|p| !asked.iter().any(|a| a.id == p.id));
        ctx.read_only.extend(rest.filter_map(|p| read_only(run, p)));
        let mut left: Vec<(ParagraphRow, Vec<Problem>)> = asked.into_iter().map(|p| (p.clone(), vec![])).collect();
        let attempt = new_id("redo");
        for last in [false, true] {
            let items = left.iter().map(|(p, problems)| Item {
                id: p.id.clone(),
                text: run.wire.encode(&p.source_text),
                readings: readings(&p.token_map),
                previous: p.translated.as_deref().map(|t| run.wire.encode(t)),
                problems: problems.iter().map(Problem::explain).collect(),
                reviewer_comments: vec![format!("{AGAIN} {wish}").trim().into()],
            });
            let items = items.collect();
            let rows: Vec<ParagraphRow> = left.iter().map(|(p, _)| p.clone()).collect();
            let (mut good, mut bad) = request(e, run, chunk, &attempt, &ctx, &rows, items).await?.map_err(failed)?;
            left.retain_mut(|(p, problems)| {
                // A person looks at the text anyway, so a doubtful one is better than none.
                let doubtful = bad.remove(&p.id).and_then(|(found, text)| {
                    let usable = last && !found.iter().any(Problem::is_hard);
                    *problems = found;
                    text.filter(|_| usable)
                });
                let Some(text) = good.remove(&p.id).or(doubtful) else { return true };
                if p.translated.as_ref() != Some(&text) {
                    found.insert(p.id.clone(), NewText { paragraph_id: p.id.clone(), revision: p.revision, text });
                }
                false
            });
            if left.is_empty() {
                break;
            }
        }
    }
    Ok(passages.iter().filter_map(|id| found.remove(id)).collect())
}

async fn words(e: &Engine, run: &Run, id: &str, marked: &MarkedWords, wish: &str) -> Result<Option<NewText>, Stop> {
    let chapter = id.split('_').next().unwrap_or_default();
    let (rows, style) = e.store.read(|db| Ok((repo::chapter_paragraphs(db, chapter)?, repo::book(db)?.style)))?;
    let gone = || StoreError::NotFound("this passage".into());
    let p = rows.iter().find(|p| p.id == id).ok_or_else(gone)?;
    let (old, chunk) = (p.translated.as_deref().ok_or_else(gone)?, p.chunk_id.as_deref().ok_or_else(gone)?);
    let Some(at) = place(old, marked.start as usize..marked.end as usize) else { return Ok(None) };
    let mine: Vec<ParagraphRow> = rows.iter().filter(|r| r.chunk_id.as_deref() == Some(chunk)).cloned().collect();
    let ctx = surroundings(e, run, chunk, &mine)?;
    let near = |r: &&ParagraphRow| r.id != p.id && r.ordinal.abs_diff(p.ordinal) <= AROUND;
    let (before, after): (Vec<_>, Vec<_>) = rows.iter().filter(near).partition(|r| r.ordinal < p.ordinal);
    let show = |list: Vec<&ParagraphRow>| list.into_iter().filter_map(|r| read_only(run, r)).collect();
    let input = RedoInput {
        style: style.unwrap_or_else(|| crate::prompt::default_style(run.lang, run.target)),
        story_so_far: ctx.story,
        glossary: ctx.lore.approved.iter().map(|l| lore_line(l, run.target)).collect(),
        before: show(before),
        after: show(after),
        source: run.wire.encode(&p.source_text),
        readings: readings(&p.token_map),
        translation_before: run.wire.encode(&old[..at.start]),
        marked: run.wire.encode(&old[at.clone()]),
        translation_after: run.wire.encode(&old[at.end..]),
        editor_wish: Some(wish.to_string()).filter(|w| !w.is_empty()),
        problem: None,
    };
    let allowed: Vec<String> = ctx.lore.approved.iter().filter_map(|l| l.target_term.clone()).collect();
    let check = |text: &str| check_text(run.lang, run.target, &p.source_text, text, &allowed);
    let known = check(old).len();
    let (mut input, attempt, system) = (input, new_id("redo"), redoer(run.target));
    let output = 500 + estimate_tokens(&p.source_text) * 3;
    for last in [false, true] {
        let schema = ("new_words", redo_schema());
        let reply = e.call(run, Stage::Translator, Some(chunk), &attempt, &system, &input, output, schema).await?;
        let Some(r) = parse_reply::<RedoReply>(&reply.map_err(failed)?.text) else { continue };
        let new = tidy(run.target, "", &run.wire.decode(&r.replacement));
        let new = only_marked(new.trim(), &old[..at.start], &old[at.end..]);
        if plain_text(new).trim().is_empty() {
            continue;
        }
        let text = format!("{}{new}{}", &old[..at.start], &old[at.end..]);
        let damaged = validate(&p.source_text, &text);
        let problems = if damaged.is_empty() { check(&text) } else { vec![Problem::Tokens(damaged)] };
        // Faults the rest of the passage already had are not about these words.
        let fine = problems.len() <= known && !matches!(problems.first(), Some(Problem::Tokens(_)));
        if fine || last && !problems.iter().any(Problem::is_hard) {
            return Ok((text != old).then(|| NewText { paragraph_id: id.into(), revision: p.revision, text }));
        }
        input.problem = problems.first().map(Problem::explain);
    }
    Ok(None)
}

/// Passages on each side that show who is speaking and how the sentence goes on.
const AROUND: u32 = 6;

/// Where characters of the visible text stand in the stored text. Grows to whole
/// words, and around the other half of a marker when only text lies between.
fn place(text: &str, chars: Range<usize>) -> Option<Range<usize>> {
    let begin = text.as_ptr() as usize;
    let visible: Vec<(usize, char)> = (pieces(text).into_iter())
        .filter_map(|p| if let Piece::Text(t) = p { Some(t) } else { None })
        .flat_map(|t| t.char_indices().map(move |(i, c)| (t.as_ptr() as usize - begin + i, c)))
        .collect();
    let (mut from, mut to) = (chars.start, chars.end.min(visible.len()));
    while from < to && visible[from].1.is_whitespace() {
        from += 1;
    }
    while from < to && visible[to - 1].1.is_whitespace() {
        to -= 1;
    }
    if from >= to {
        return None;
    }
    // Chinese has no spaces, so there the marked characters are taken as they are.
    let joined = |i: usize| [visible[i - 1].1, visible[i].1].iter().all(|c| c.is_alphanumeric() && !is_cjk(*c));
    while from > 0 && joined(from) {
        from -= 1;
    }
    while to < visible.len() && joined(to) {
        to += 1;
    }
    let (last, c) = visible[to - 1];
    let mut at = visible[from].0..last + c.len_utf8();
    loop {
        let inside = &text[at.clone()];
        let half = |id: &str, open: bool| {
            let has = |p: &Piece| match p {
                Piece::Open(i) => open && *i == id,
                Piece::Close(i) => !open && *i == id,
                _ => false,
            };
            pieces(inside).iter().any(has)
        };
        let next = pieces(&text[at.end..]).into_iter().next();
        let previous = pieces(&text[..at.start]).pop();
        match (previous, next) {
            (_, Some(Piece::Close(id))) if half(id, true) => at.end += format!("[[/TAG_{id}]]").len(),
            (Some(Piece::Open(id)), _) if half(id, false) => at.start -= format!("[[TAG_{id}]]").len(),
            _ => return Some(at),
        }
    }
}

/// Models sometimes repeat what stands around the marked words.
fn only_marked<'a>(new: &'a str, before: &str, after: &str) -> &'a str {
    let (before, after) = (before.trim(), after.trim());
    let long = |s: &str| plain_text(s).chars().count() >= REPEATED_CHARS;
    let new = new.strip_prefix(before).filter(|_| long(before)).unwrap_or(new);
    let marks = !after.is_empty() && !plain_text(after).chars().any(char::is_alphanumeric);
    new.strip_suffix(after).filter(|_| marks || long(after)).unwrap_or(new).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, words: &str) -> String {
        let plain = plain_text(text);
        let start = plain[..plain.find(words).unwrap()].chars().count();
        text[place(text, start..start + words.chars().count()).unwrap()].into()
    }

    #[test]
    fn marked_words_are_found_in_the_stored_text() {
        let text = "“He [[TAG_01]]waited[[/TAG_01]] at the[[TAG_02/]] gate,” she said.";
        assert_eq!(found(text, "ait"), "waited", "whole words, and the italics stay outside");
        assert_eq!(found(text, " at the gate"), "at the[[TAG_02/]] gate");
        assert_eq!(found(text, "He waited"), "He [[TAG_01]]waited[[/TAG_01]]");
        assert_eq!(found(text, "waited at"), "[[TAG_01]]waited[[/TAG_01]] at");
        assert_eq!(found("他在门下等着。", "门下"), "门下", "no spaces to go by");
        assert_eq!(place(text, 3..4), None, "only a space");
        assert_eq!(place(text, 500..600), None);
        let twice = "the rain and the wind";
        assert_eq!(place(twice, 13..16), Some(13..16), "the second one");
    }

    #[test]
    fn repeated_surroundings_are_left_out() {
        let (before, after) = ("He stood in the rain and ", ", waiting.");
        assert_eq!(only_marked("He stood in the rain and hummed, waiting.", before, after), "hummed");
        assert_eq!(only_marked("another day", "a", "."), "another day", "too short to tell");
        assert_eq!(only_marked("came back.", "He ", ".”"), "came back.");
        assert_eq!(only_marked("came back.", "He ", "."), "came back");
        assert_eq!(only_marked("came back", "", ""), "came back");
    }
}
