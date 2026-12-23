//! Questions a person asks about one passage (design 3.17). Answers change nothing
//! in the text; at most they carry a new version to accept.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Outcome, Run, Stop, new_id},
    lore::Matcher,
    prompt::{AskInput, AskReply, Asked, Turn, ask_schema, asker, lore_line, parse_reply, readings},
    translate::read_only,
};
use iveq_llm::client::LlmError;
use iveq_store::{
    StoreError,
    editor::{self, NewAnswer},
    repo::{self, ParagraphRow},
};
use iveq_types::*;

/// Original text on each side, enough to see who is speaking to whom.
const AROUND_TOKENS: u32 = 900;
/// Older turns rarely matter, and every one is paid for again.
const TURNS: u32 = 6;
const STORY_CHARS: usize = 2500;

pub struct Question {
    pub paragraph: String,
    /// The words pointed at, in either language.
    pub marked: Option<String>,
    pub question: String,
    /// Other places with the marked words.
    pub elsewhere: Vec<ParagraphRow>,
}

impl Engine {
    /// Answers and keeps the answer with the book. `None` means that the model gave
    /// no usable answer. Works while a job is running.
    pub async fn ask(&self, q: Question) -> Result<Result<Option<PassageQuestion>, Outcome>, StoreError> {
        let work = async {
            let run = self.facts(None)?;
            answer(self, &run, q).await
        };
        match work.await {
            Ok(a) => Ok(Ok(a)),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }
}

async fn answer(e: &Engine, run: &Run, q: Question) -> Result<Option<PassageQuestion>, Stop> {
    let chapter = q.paragraph.split('_').next().unwrap_or_default();
    let (rows, memory, lore, style, earlier) = e.store.read(|db| {
        let ordinal = db.query_row("SELECT ordinal FROM chapters WHERE id=?1", [chapter], |r| r.get(0))?;
        let rows = repo::chapter_paragraphs(db, chapter)?;
        let earlier = editor::answers(db, &q.paragraph, TURNS)?;
        Ok((rows, repo::memory(db, ordinal, 3)?, repo::lore(db)?, repo::book(db)?.style, earlier))
    })?;
    let at = rows.iter().position(|p| p.id == q.paragraph);
    let at = at.ok_or_else(|| StoreError::NotFound("this passage".into()))?;
    let p = &rows[at];
    let lore = Matcher::new(lore).find(&[&p.source_text], 40);
    let before = near(rows[..at].iter().rev());
    let input = AskInput {
        style: style.unwrap_or_else(|| crate::prompt::default_style(run.lang, run.target)),
        story_so_far: memory.story.map(|(_, s)| s.chars().take(STORY_CHARS).collect()),
        recent_chapters: memory.digests,
        glossary: lore.approved.iter().map(|l| lore_line(l, run.target)).collect(),
        before: before.into_iter().rev().filter_map(|p| read_only(run, p)).collect(),
        after: near(rows[at + 1..].iter()).into_iter().filter_map(|p| read_only(run, p)).collect(),
        elsewhere: q.elsewhere.iter().filter_map(|p| read_only(run, p)).collect(),
        passage: Asked {
            source: run.wire.encode(&p.source_text),
            translation: p.translated.as_deref().map(|t| run.wire.encode(t)),
            readings: readings(&p.token_map),
        },
        earlier_questions: (earlier.into_iter())
            .map(|t| Turn { marked: t.marked, question: t.question, answer: t.answer, outdated: !t.current })
            .collect(),
        marked: q.marked.clone(),
        question: q.question.clone(),
    };
    let attempt = new_id("ask");
    let output = 1500 + estimate_tokens(&p.source_text) * 3;
    for _ in 0..2 {
        let schema = ("passage_answer", ask_schema());
        let system = asker(run.target);
        let reply = e.call(run, Stage::Critic, p.chunk_id.as_deref(), &attempt, &system, &input, output, schema);
        let reply = match reply.await? {
            Ok(r) => r.text,
            Err(LlmError::Refused) => {
                return Err(Stop::Pause(PauseReason::RepeatedFailures, Some(ErrorCode::ProviderRefusal)));
            }
            Err(_) => return Ok(None),
        };
        let reply = match parse_reply::<AskReply>(&reply) {
            Some(r) => r,
            // Without a reply format, some models just talk. That is still an answer.
            None if !reply.trim_start().starts_with(['{', '`']) => AskReply { answer: reply, suggested_revision: None },
            None => continue,
        };
        let text = plain_text(&run.wire.decode(&reply.answer)).trim().to_string();
        if text.is_empty() {
            continue;
        }
        // A version that would lose formatting cannot be offered.
        let suggestion = (reply.suggested_revision)
            .map(|s| run.wire.decode(s.trim()))
            .filter(|s| p.translated.as_ref().is_some_and(|t| t != s))
            .filter(|s| !plain_text(s).trim().is_empty() && validate(&p.source_text, s).is_empty());
        let kept = NewAnswer {
            paragraph: q.paragraph,
            marked: q.marked,
            question: q.question,
            answer: text,
            suggestion,
            translation: p.translated.clone(),
        };
        return Ok(Some(e.store.write(move |tx| editor::add_answer(tx, &kept)).await?));
    }
    Ok(None)
}

/// The nearest passages, as many as fit.
pub(crate) fn near<'a>(rows: impl Iterator<Item = &'a ParagraphRow>) -> Vec<&'a ParagraphRow> {
    let mut left = AROUND_TOKENS;
    let fits = |p: &&ParagraphRow| {
        let size = estimate_tokens(&p.source_text);
        let fits = size <= left;
        left = left.saturating_sub(size);
        fits
    };
    rows.take_while(fits).collect()
}
