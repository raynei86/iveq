//! Earlier volumes of a series: their translated text, the answers received so far,
//! and how each proposed name was matched.

use crate::{
    StoreError,
    repo::{self, now},
};
use iveq_types::*;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::Value;

type Result<T> = std::result::Result<T, StoreError>;

/// The step that marks everything as finished.
const DONE: &str = "done";

#[derive(Debug, Clone, PartialEq)]
pub struct Volume {
    pub title: String,
    pub parts: Vec<String>,
}

/// Replaces the earlier volumes. What was learned from the old ones is forgotten,
/// except for names a person has already decided on.
pub fn set_volumes(tx: &Transaction, volumes: &[Volume]) -> Result<()> {
    tx.execute("DELETE FROM series_steps", [])?;
    tx.execute(
        "DELETE FROM lorebook_entries WHERE status='pending_review' AND id IN (SELECT entry_id FROM series_matches)",
        [],
    )?;
    tx.execute("DELETE FROM series_volumes", [])?;
    tx.execute("DELETE FROM summaries WHERE chapter_id=?1 AND human_edited=0", [chapter_id(0)])?;
    for (v, volume) in (1u32..).zip(volumes) {
        tx.execute("INSERT INTO series_volumes(ordinal,title) VALUES(?1,?2)", params![v, volume.title])?;
        for (n, body) in (0u32..).zip(&volume.parts) {
            tx.execute("INSERT INTO series_parts(volume,ordinal,body) VALUES(?1,?2,?3)", params![v, n, body])?;
        }
    }
    Ok(())
}

pub fn volumes(db: &Connection) -> Result<Vec<Volume>> {
    let mut q = db.prepare("SELECT body FROM series_parts WHERE volume=?1 ORDER BY ordinal")?;
    let mut list = db.prepare("SELECT ordinal,title FROM series_volumes ORDER BY ordinal")?;
    let rows = list.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get(1)?)))?;
    rows.map(|row| {
        let (id, title) = row?;
        let parts = q.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        Ok(Volume { title, parts })
    })
    .collect()
}

/// Whether there are earlier volumes that have not been fully used yet.
pub fn waiting(db: &Connection) -> Result<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM series_volumes) AND NOT EXISTS(SELECT 1 FROM series_steps WHERE step=?1)";
    Ok(db.query_row(sql, [DONE], |r| r.get(0))?)
}

pub fn step(db: &Connection, step: &str) -> Result<Option<Value>> {
    let found: Option<String> =
        db.query_row("SELECT reply FROM series_steps WHERE step=?1", [step], |r| r.get(0)).optional()?;
    found.map(|s| serde_json::from_str(&s).map_err(|e| StoreError::Corrupt(e.to_string()))).transpose()
}

pub fn save_step(tx: &Transaction, step: &str, reply: &Value) -> Result<()> {
    tx.execute("INSERT OR REPLACE INTO series_steps(step,reply) VALUES(?1,?2)", params![step, reply.to_string()])?;
    Ok(())
}

/// Stores the proposed names and the recap. Every name waits for a person.
pub fn finish(tx: &Transaction, found: &[(LoreEntry, SeriesMatch)], recap: Option<&str>) -> Result<()> {
    for (entry, m) in found {
        repo::add_lore(tx, &LoreEntry { status: LoreStatus::PendingReview, ..entry.clone() })?;
        let options = serde_json::to_string(&m.options).expect("plain data serializes");
        tx.execute(
            "INSERT INTO series_matches(entry_id,sure,options) VALUES(?1,?2,?3)",
            params![entry.id, m.sure, options],
        )?;
    }
    if let Some(recap) = recap {
        // Chapter 0 comes before the story, so its summary is what came before it.
        repo::save_summary(tx, &chapter_id(0), SummaryKind::StorySoFar, recap, false)?;
    }
    save_step(tx, DONE, &Value::String(now()))
}

/// How each name was matched, by glossary entry.
pub fn matches(db: &Connection) -> Result<Vec<SeriesMatch>> {
    let mut q = db.prepare("SELECT entry_id,sure,options FROM series_matches ORDER BY entry_id")?;
    let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?)))?;
    rows.map(|row| {
        let (entry_id, sure, options) = row?;
        let options = serde_json::from_str(&options).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        Ok(SeriesMatch { entry_id, sure, options })
    })
    .collect()
}

/// The story of the earlier volumes.
pub fn recap(db: &Connection) -> Result<Option<String>> {
    Ok(repo::memory(db, 1, 0)?.story.map(|s| s.1))
}
