//! A first text for a translator's note, for a person to correct. Nothing is saved.

use crate::{
    ask::near,
    engine::{Engine, Outcome, Run, Stop, new_id},
    lore::Matcher,
    prompt::{DraftInput, DraftReply, draft_schema, drafter, lore_line, parse_reply, readings},
    translate::read_only,
};
use iveq_store::{StoreError, repo};
use iveq_types::*;

impl Engine {
    /// `None` when the model has nothing certain to say about the words.
    pub async fn draft_note(
        &self,
        paragraph: &str,
        words: &str,
    ) -> Result<Result<Option<String>, Outcome>, StoreError> {
        let work = async { draft(self, &self.facts(None)?, paragraph, words).await };
        match work.await {
            Ok(d) => Ok(Ok(d)),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }
}

async fn draft(e: &Engine, run: &Run, id: &str, words: &str) -> Result<Option<String>, Stop> {
    let chapter = id.split('_').next().unwrap_or_default();
    let (rows, lore) = e.store.read(|db| Ok((repo::chapter_paragraphs(db, chapter)?, repo::lore(db)?)))?;
    let at = rows.iter().position(|p| p.id == id).ok_or_else(|| StoreError::NotFound("this passage".into()))?;
    let p = &rows[at];
    let lore = Matcher::new(lore).find(&[&p.source_text], 40);
    let input = DraftInput {
        words: words.into(),
        source: plain_text(&p.source_text),
        translation: plain_text(p.translated.as_deref().unwrap_or_default()),
        readings: readings(&p.token_map),
        glossary: lore.approved.iter().map(|l| lore_line(l, run.target)).collect(),
        before: near(rows[..at].iter().rev()).into_iter().rev().filter_map(|p| read_only(run, p)).collect(),
        after: near(rows[at + 1..].iter()).into_iter().filter_map(|p| read_only(run, p)).collect(),
    };
    for _ in 0..2 {
        let schema = ("note_draft", draft_schema());
        let system = drafter(run.target);
        let chunk = p.chunk_id.as_deref();
        let reply = e.call(run, Stage::Critic, chunk, &new_id("draft"), &system, &input, 800, schema).await?;
        let Ok(reply) = reply else { return Ok(None) };
        if let Some(r) = parse_reply::<DraftReply>(&reply.text) {
            let note = r.note.map(|n| plain_text(&run.wire.decode(&n)).trim().to_string());
            return Ok(note.filter(|n| !n.is_empty()));
        }
    }
    Ok(None)
}
