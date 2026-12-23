//! Summaries, remarks and glossary notes in the language of the interface (design
//! 3.18). They are written in the language of the book, because the model reads them
//! again; a translation is only shown.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Outcome, Run, Stop, new_id},
    prompt::{NoteReplies, NoteText, NotesInput, note_translator, notes_schema, parse_reply},
};
use iveq_ingest::book::hash_hex;
use iveq_store::{StoreError, repo};
use iveq_types::*;

const BATCH_NOTES: usize = 20;
const BATCH_TOKENS: u32 = 2_000;
const NAMES: usize = 80;

impl Engine {
    /// In the order of `notes`. `None` means that the model gave no usable answer.
    /// Works while a job is running, and pays for each text only once.
    pub async fn translate_notes(
        &self,
        notes: &[String],
        into: TargetLang,
    ) -> Result<Result<Vec<Option<String>>, Outcome>, StoreError> {
        match self.notes(notes, into).await {
            Ok(done) => Ok(Ok(done)),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }

    async fn notes(&self, notes: &[String], into: TargetLang) -> Result<Vec<Option<String>>, Stop> {
        let hashes: Vec<String> = notes.iter().map(|n| hash_hex(n.as_bytes())).collect();
        let known = |e: &Self| {
            e.store.read(|db| hashes.iter().map(|h| repo::note_translation(db, h, into)).collect::<Result<Vec<_>, _>>())
        };
        let mut left: Vec<usize> =
            (known(self)?.iter().enumerate()).filter(|(_, k)| k.is_none()).map(|(i, _)| i).collect();
        left.sort_by_key(|i| &hashes[*i]);
        left.dedup_by_key(|i| &hashes[*i]);
        left.sort_unstable();
        if !left.is_empty() {
            let run = self.facts(None)?;
            for batch in batches(notes, &left) {
                self.batch(&run, notes, &hashes, &batch, into).await?;
            }
        }
        Ok(known(self)?)
    }

    async fn batch(
        &self,
        run: &Run,
        notes: &[String],
        hashes: &[String],
        batch: &[usize],
        into: TargetLang,
    ) -> Result<(), Stop> {
        let texts: Vec<NoteText> =
            batch.iter().enumerate().map(|(n, i)| NoteText { id: n as u32 + 1, text: notes[*i].clone() }).collect();
        // Older notes about a book in this language may spell its names in another one.
        let every = run.target == into;
        let names = (self.store.read(repo::lore)?.into_iter())
            .filter(|l| l.status != LoreStatus::Rejected && l.entry_type != LoreType::StyleRule)
            .filter_map(|l| l.target_term)
            .filter(|name| every || texts.iter().any(|t| t.text.contains(name)))
            .take(NAMES)
            .collect();
        let size: u32 = texts.iter().map(|t| estimate_tokens(&t.text)).sum();
        let input = NotesInput { names, notes: texts };
        let schema = ("translated_notes", notes_schema());
        let reply = self
            .call(run, Stage::Extractor, None, &new_id("note"), &note_translator(into), &input, 1000 + size * 3, schema)
            .await?;
        let Some(reply) = reply.ok().and_then(|r| parse_reply::<NoteReplies>(&r.text)) else { return Ok(()) };
        let done: Vec<(String, String)> = (reply.notes.into_iter())
            .filter_map(|n| {
                Some((hashes[*batch.get((n.id as usize).checked_sub(1)?)?].clone(), n.text.trim().to_string()))
            })
            .filter(|(_, text)| !text.is_empty())
            .collect();
        self.store
            .write(move |tx| done.iter().try_for_each(|(hash, text)| repo::save_note_translation(tx, hash, into, text)))
            .await?;
        Ok(())
    }
}

fn batches(notes: &[String], left: &[usize]) -> Vec<Vec<usize>> {
    let (mut out, mut size) = (vec![vec![]], 0);
    for &i in left {
        let tokens = estimate_tokens(&notes[i]);
        let last: &mut Vec<usize> = out.last_mut().expect("never empty");
        if !last.is_empty() && (last.len() == BATCH_NOTES || size + tokens > BATCH_TOKENS) {
            out.push(vec![i]);
            size = tokens;
        } else {
            last.push(i);
            size += tokens;
        }
    }
    out
}
