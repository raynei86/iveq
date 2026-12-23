//! What stands beside words of the translation: readings above them, and the notes a
//! person adds for the reader.

use crate::{
    StoreError,
    editor::in_order,
    repo::{ParagraphRow, now},
};
use iveq_types::*;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, StoreError>;

pub struct NewReading {
    pub paragraph: String,
    pub source: String,
    pub words: String,
    pub reading: String,
}

/// Translated passages, in order, whose present text has not been looked at. A
/// person's edit does not count as new text: the readings that still fit stay.
pub fn unchecked(db: &Connection) -> Result<Vec<ParagraphRow>> {
    let mut q = db.prepare("SELECT paragraph_id, revision FROM readings_checked")?;
    let seen: BTreeMap<String, u32> =
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut rows = in_order(db)?;
    rows.retain(|p| p.translated.is_some() && seen.get(&p.id).is_none_or(|r| *r != p.revision && !p.human_edited));
    Ok(rows)
}

/// Saves what was found in `checked` passages, given with the revision that was read.
/// Those that changed meanwhile are left for the next time.
pub fn save(tx: &Transaction, checked: &[(String, u32)], found: &[NewReading]) -> Result<()> {
    for (id, revision) in checked {
        let now_at: Option<u32> =
            tx.query_row("SELECT revision FROM paragraphs WHERE id=?1", [id], |r| r.get(0)).optional()?;
        if now_at != Some(*revision) {
            continue;
        }
        tx.execute(
            "DELETE FROM annotations WHERE paragraph_id=?1 AND kind='ruby' AND origin='llm' AND removed=0",
            [id],
        )?;
        for f in found.iter().filter(|f| f.paragraph == *id) {
            // One that a person changed or removed stays as they left it.
            tx.execute(
                "INSERT INTO annotations(paragraph_id,kind,source,words,body,origin,created_at)
                 SELECT ?1,'ruby',?2,?3,?4,'llm',?5
                 WHERE NOT EXISTS(SELECT 1 FROM annotations WHERE paragraph_id=?1 AND kind='ruby' AND source=?2)",
                params![id, f.source, f.words, f.reading, now()],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO readings_checked(paragraph_id,revision) VALUES(?1,?2)",
            params![id, revision],
        )?;
    }
    Ok(())
}

/// The readings of the whole book, or of one chapter.
pub fn readings(db: &Connection, chapter: Option<&str>) -> Result<BTreeMap<String, Vec<Reading>>> {
    let mut q = db.prepare(
        "SELECT a.paragraph_id,a.id,a.words,a.body,coalesce(p.translated_text,'')
         FROM annotations a JOIN paragraphs p ON p.id=a.paragraph_id
         WHERE a.kind='ruby' AND a.removed=0 AND (?1 IS NULL OR p.chapter_id=?1) ORDER BY a.id",
    )?;
    let rows = q.query_map([chapter], |r| {
        let words: String = r.get(2)?;
        let placed = find_words(&r.get::<_, String>(4)?, &words).is_some();
        Ok((r.get::<_, String>(0)?, Reading { id: r.get(1)?, words, reading: r.get(3)?, placed }))
    })?;
    let mut out: BTreeMap<String, Vec<Reading>> = BTreeMap::new();
    for row in rows {
        let (paragraph, reading) = row?;
        out.entry(paragraph).or_default().push(reading);
    }
    Ok(out)
}

pub fn change(tx: &Transaction, id: u32, reading: &str) -> Result<()> {
    let n =
        tx.execute("UPDATE annotations SET body=?2, origin='human' WHERE id=?1 AND removed=0", params![id, reading])?;
    if n == 0 { Err(StoreError::NotFound("This reading".into())) } else { Ok(()) }
}

pub fn remove(tx: &Transaction, id: u32) -> Result<()> {
    tx.execute("UPDATE annotations SET removed=1 WHERE id=?1", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- translator's notes

const NOTE: &str = "SELECT n.paragraph_id,n.id,n.words,n.body,coalesce(p.translated_text,'')
  FROM translator_notes n JOIN paragraphs p ON p.id=n.paragraph_id";

fn note_row(r: &rusqlite::Row) -> rusqlite::Result<(String, TranslatorNote)> {
    let words: String = r.get(2)?;
    let placed = find_words(&r.get::<_, String>(4)?, &words).is_some();
    Ok((r.get(0)?, TranslatorNote { id: r.get(1)?, words, body: r.get(3)?, placed }))
}

/// The notes of the whole book, or of one chapter.
pub fn notes(db: &Connection, chapter: Option<&str>) -> Result<BTreeMap<String, Vec<TranslatorNote>>> {
    let mut q = db.prepare(&format!("{NOTE} WHERE ?1 IS NULL OR p.chapter_id=?1 ORDER BY n.id"))?;
    let mut out: BTreeMap<String, Vec<TranslatorNote>> = BTreeMap::new();
    for row in q.query_map([chapter], note_row)? {
        let (paragraph, note) = row?;
        out.entry(paragraph).or_default().push(note);
    }
    Ok(out)
}

/// `None` if the words do not stand together in the translation.
pub fn add_note(tx: &Transaction, paragraph: &str, words: &str, body: &str) -> Result<Option<TranslatorNote>> {
    let text: Option<Option<String>> =
        tx.query_row("SELECT translated_text FROM paragraphs WHERE id=?1", [paragraph], |r| r.get(0)).optional()?;
    let text = text.ok_or_else(|| StoreError::NotFound("this passage".into()))?.unwrap_or_default();
    if find_words(&text, words).is_none() {
        return Ok(None);
    }
    tx.execute(
        "INSERT INTO translator_notes(paragraph_id,words,body,created_at) VALUES(?1,?2,?3,?4)",
        params![paragraph, words, body, now()],
    )?;
    Ok(Some(tx.query_row(&format!("{NOTE} WHERE n.id=?1"), [tx.last_insert_rowid()], note_row)?.1))
}

pub fn change_note(tx: &Transaction, id: u32, body: &str) -> Result<()> {
    let n = tx.execute("UPDATE translator_notes SET body=?2 WHERE id=?1", params![id, body])?;
    if n == 0 { Err(StoreError::NotFound("this note".into())) } else { Ok(()) }
}

pub fn remove_note(tx: &Transaction, id: u32) -> Result<()> {
    tx.execute("DELETE FROM translator_notes WHERE id=?1", [id])?;
    Ok(())
}
