//! What a person does in the Editor view: approve, answer remarks, comment, and
//! keep the glossary and summaries. Nothing here is called by the pipeline.

use crate::{
    StoreError,
    repo::{self, keep_version, now, paragraph, parse, settle, unapprove_for},
};
use iveq_types::*;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, StoreError>;

fn missing(what: impl Into<String>) -> StoreError {
    StoreError::NotFound(what.into())
}

// ---------------------------------------------------------------- reading

fn badges(map: &TokenMap) -> Vec<TokenBadge> {
    let badge = |(id, def): (&String, &TokenDef)| match def {
        TokenDef::Pair { open, .. } => {
            let name = open.trim_start_matches('<').split([' ', '>', '/']).next().unwrap_or_default();
            let label = match name {
                "em" | "i" => "italic",
                "strong" | "b" => "bold",
                "a" => "link",
                "sup" => "raised",
                "sub" => "lowered",
                _ => "style",
            };
            Some(TokenBadge { token: id.clone(), label: label.into(), paired: true })
        }
        TokenDef::Void { label, .. } => Some(TokenBadge { token: id.clone(), label: label.clone(), paired: false }),
        TokenDef::Ruby { .. } => None,
    };
    map.iter().filter_map(badge).collect()
}

/// Every passage from the first page to the last.
pub fn in_order(db: &Connection) -> Result<Vec<repo::ParagraphRow>> {
    let order = "ORDER BY (SELECT c.ordinal FROM chapters c WHERE c.id=chapter_id), ordinal";
    let mut q = db.prepare(&format!("{} {order}", repo::PARAGRAPH))?;
    Ok(q.query_map([], paragraph)?.collect::<rusqlite::Result<_>>()?)
}

/// One chapter as rows to review. Before the first run a chapter is not divided
/// yet; it then comes back as a single pending part with the chapter's own ID.
pub fn chapter_view(db: &Connection, chapter: &str) -> Result<Vec<ChunkView>> {
    let mut issues: BTreeMap<String, Vec<QaIssue>> = BTreeMap::new();
    let mut q = db.prepare(
        "SELECT i.id,i.paragraph_id,i.category,i.severity,i.explanation,i.suggested_revision,
           i.suggested_revision IS NOT NULL AND i.based_on_revision=p.revision, i.resolution
         FROM paragraphs p JOIN qa_issues i ON i.paragraph_id=p.id
         WHERE p.chapter_id=?1 AND i.resolution='open' ORDER BY i.severity, i.id",
    )?;
    let rows = q.query_map([chapter], |r| {
        Ok(QaIssue {
            id: r.get(0)?,
            paragraph_id: r.get(1)?,
            category: r.get(2)?,
            severity: parse(&r.get::<_, String>(3)?)?,
            explanation: r.get(4)?,
            suggested_revision: r.get(5)?,
            can_accept: r.get(6)?,
            resolution: parse(&r.get::<_, String>(7)?)?,
        })
    })?;
    for i in rows {
        let i = i?;
        issues.entry(i.paragraph_id.clone().unwrap_or_default()).or_default().push(i);
    }
    let mut comments: BTreeMap<String, Vec<ReviewComment>> = BTreeMap::new();
    let mut q = db.prepare(
        "SELECT r.id,r.paragraph_id,r.category,r.body,r.state FROM review_comments r JOIN paragraphs p ON p.id=r.paragraph_id
         WHERE p.chapter_id=?1 AND r.state='open' ORDER BY r.id",
    )?;
    for c in q.query_map([chapter], comment_row)? {
        let c = c?;
        comments.entry(c.paragraph_id.clone()).or_default().push(c);
    }
    let mut asked: BTreeMap<String, Vec<PassageQuestion>> = BTreeMap::new();
    let mut q = db.prepare(&format!("{QUESTION} WHERE p.chapter_id=?1 ORDER BY q.id"))?;
    for a in q.query_map([chapter], question_row)? {
        let a = a?;
        asked.entry(a.paragraph_id.clone()).or_default().push(a);
    }
    let mut q =
        db.prepare("SELECT p.id FROM bookmarks b JOIN paragraphs p ON p.id=b.paragraph_id WHERE p.chapter_id=?1")?;
    let bookmarks: BTreeSet<String> = q.query_map([chapter], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut readings = crate::annotations::readings(db, Some(chapter))?;
    let mut notes = crate::annotations::notes(db, Some(chapter))?;
    let mut parts: BTreeMap<Option<String>, Vec<ParagraphView>> = BTreeMap::new();
    for p in repo::chapter_paragraphs(db, chapter)? {
        parts.entry(p.chunk_id.clone()).or_default().push(ParagraphView {
            kind: p.kind,
            tokens: badges(&p.token_map),
            source_text: p.source_text,
            translated_text: p.translated,
            human_edited: p.human_edited,
            revision: p.revision,
            issues: issues.remove(&p.id).unwrap_or_default(),
            comments: comments.remove(&p.id).unwrap_or_default(),
            repeats: vec![],
            readings: readings.remove(&p.id).unwrap_or_default(),
            notes: notes.remove(&p.id).unwrap_or_default(),
            bookmarked: bookmarks.contains(&p.id),
            questions: asked.remove(&p.id).unwrap_or_default(),
            id: p.id,
        });
    }
    let mut q = db.prepare(
        "SELECT id,status,critic_state,stale_reason,last_error_code FROM chunks WHERE chapter_id=?1 ORDER BY ordinal",
    )?;
    let rows = q.query_map([chapter], |r| {
        let id: String = r.get(0)?;
        Ok(ChunkView {
            chapter_id: chapter.into(),
            status: parse(&r.get::<_, String>(1)?)?,
            critic_state: parse(&r.get::<_, String>(2)?)?,
            stale_reason: r.get(3)?,
            last_error: r.get::<_, Option<String>>(4)?.map(|e| parse(&e)).transpose()?,
            paragraphs: parts.remove(&Some(id.clone())).unwrap_or_default(),
            id,
        })
    })?;
    let mut out = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if let Some(paragraphs) = parts.remove(&None) {
        out.push(ChunkView {
            id: chapter.into(),
            chapter_id: chapter.into(),
            status: ChunkStatus::Pending,
            critic_state: CriticState::NotRun,
            stale_reason: None,
            last_error: None,
            paragraphs,
        });
    }
    if out.is_empty() { Err(missing(chapter)) } else { Ok(out) }
}

// ---------------------------------------------------------------- approval

/// Parts nobody needs to look at twice: finished, checked, up to date, and with no
/// remark or comment waiting. Titles and contents labels are never reviewed for
/// meaning, so for them passing the other checks is enough.
pub fn clean(db: &Connection, chapter: Option<&str>) -> Result<Vec<String>> {
    let mut q = db.prepare(
        "SELECT c.id FROM chunks c JOIN chapters h ON h.id=c.chapter_id
         WHERE c.status='translated' AND (c.critic_state='passed' OR h.ordinal=0) AND c.stale_reason IS NULL
           AND (?1 IS NULL OR c.chapter_id=?1)
           AND NOT EXISTS(SELECT 1 FROM paragraphs p WHERE p.chunk_id=c.id AND (p.translated_text IS NULL
             OR EXISTS(SELECT 1 FROM qa_issues i WHERE i.paragraph_id=p.id AND i.resolution='open')))
           AND NOT EXISTS(SELECT 1 FROM review_comments r WHERE r.chunk_id=c.id AND r.state='open')
         ORDER BY h.ordinal, c.ordinal",
    )?;
    Ok(q.query_map([chapter], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

/// Records a person's approval. Text that is missing or failed its checks is refused.
pub fn approve(tx: &Transaction, chunks: &[String], via: ApprovedVia) -> Result<()> {
    for id in chunks {
        repo::set_status(tx, id, ChunkStatus::Approved)?;
        // Whoever approves an outdated passage has decided it is fine as it is.
        tx.execute(
            "UPDATE chunks SET approved_at=?1, approved_via=?2, stale_reason=NULL WHERE id=?3",
            params![now(), via.as_str(), id],
        )?;
    }
    Ok(())
}

pub fn unapprove(tx: &Transaction, chunk: &str) -> Result<()> {
    tx.execute(
        "UPDATE chunks SET status='translated', approved_at=NULL, approved_via=NULL WHERE id=?1 AND status='approved'",
        [chunk],
    )?;
    settle(tx, chunk)
}

// ---------------------------------------------------------------- remarks and comments

fn chunk_of(tx: &Transaction, paragraph: &str) -> Result<Option<String>> {
    tx.query_row("SELECT chunk_id FROM paragraphs WHERE id=?1", [paragraph], |r| r.get(0))
        .optional()?
        .ok_or_else(|| missing(paragraph))
}

/// Takes over a suggested text. It is a person's decision, so the paragraph is
/// locked like an edit. Returns `None` if the text has changed since the remark.
pub fn accept_issue(tx: &Transaction, issue: u32) -> Result<Option<String>> {
    let found: Option<(String, String, u32)> = tx
        .query_row(
            "SELECT paragraph_id,suggested_revision,based_on_revision FROM qa_issues
             WHERE id=?1 AND resolution='open' AND paragraph_id IS NOT NULL
               AND suggested_revision IS NOT NULL AND based_on_revision IS NOT NULL",
            [issue],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (id, text, revision) = found.ok_or_else(|| missing("this suggestion"))?;
    let n = tx.execute(
        "UPDATE paragraphs SET translated_text=?1, text_origin='suggestion', human_edited=1, revision=revision+1, updated_at=?2
         WHERE id=?3 AND revision=?4",
        params![text, now(), id, revision],
    )?;
    if n == 0 {
        return Ok(None);
    }
    keep_version(tx, &id, &text, TextOrigin::Suggestion, None)?;
    // Other remarks stay open: this suggestion may not have dealt with them.
    tx.execute("UPDATE qa_issues SET resolution='accepted' WHERE id=?1", [issue])?;
    changed(tx, &id)?;
    Ok(Some(id))
}

/// Returns the paragraph the remark was about. A missing translation cannot be
/// waved through, only written or translated again.
pub fn dismiss_issue(tx: &Transaction, issue: u32) -> Result<String> {
    let id: Option<String> = tx
        .query_row(
            "SELECT p.id FROM qa_issues i JOIN paragraphs p ON p.id=i.paragraph_id
             WHERE i.id=?1 AND i.resolution='open' AND p.translated_text IS NOT NULL",
            [issue],
            |r| r.get(0),
        )
        .optional()?;
    let id = id.ok_or_else(|| missing("this remark"))?;
    tx.execute("UPDATE qa_issues SET resolution='dismissed' WHERE id=?1", [issue])?;
    if let Some(chunk) = chunk_of(tx, &id)? {
        settle(tx, &chunk)?;
    }
    Ok(id)
}

fn changed(tx: &Transaction, paragraph: &str) -> Result<()> {
    unapprove_for(tx, paragraph)?;
    match chunk_of(tx, paragraph)? {
        Some(chunk) => settle(tx, &chunk),
        None => Ok(()),
    }
}

fn comment_row(r: &rusqlite::Row) -> rusqlite::Result<ReviewComment> {
    Ok(ReviewComment {
        id: r.get(0)?,
        paragraph_id: r.get(1)?,
        category: parse(&r.get::<_, String>(2)?)?,
        body: r.get(3)?,
        state: parse(&r.get::<_, String>(4)?)?,
    })
}

pub fn add_comment(tx: &Transaction, paragraph: &str, category: NoteCategory, body: &str) -> Result<ReviewComment> {
    let n = tx.execute(
        "INSERT INTO review_comments(chunk_id,paragraph_id,category,body,created_at)
         SELECT chunk_id,id,?1,?2,?3 FROM paragraphs WHERE id=?4 AND chunk_id IS NOT NULL",
        params![category.as_str(), body, now(), paragraph],
    )?;
    if n == 0 {
        return Err(missing(paragraph));
    }
    // Asking for a change means the text is not approved after all.
    changed(tx, paragraph)?;
    Ok(tx.query_row(
        "SELECT id,paragraph_id,category,body,state FROM review_comments WHERE id=?1",
        [tx.last_insert_rowid()],
        comment_row,
    )?)
}

pub fn update_comment(tx: &Transaction, id: u32, body: &str) -> Result<()> {
    match tx.execute("UPDATE review_comments SET body=?1 WHERE id=?2 AND state='open'", params![body, id])? {
        0 => Err(missing("this comment")),
        _ => Ok(()),
    }
}

pub fn delete_comment(tx: &Transaction, id: u32) -> Result<()> {
    tx.execute("DELETE FROM review_comments WHERE id=?1 AND state='open'", [id])?;
    Ok(())
}

// ---------------------------------------------------------------- bookmarks

pub fn set_bookmark(tx: &Transaction, paragraph: &str, on: bool) -> Result<()> {
    chunk_of(tx, paragraph)?;
    let sql = if on {
        "INSERT OR IGNORE INTO bookmarks(paragraph_id,created_at) VALUES(?1,?2)"
    } else {
        "DELETE FROM bookmarks WHERE paragraph_id=?1 AND ?2<>''"
    };
    tx.execute(sql, params![paragraph, now()])?;
    Ok(())
}

/// In book order, to go through them one by one.
pub fn bookmarks(db: &Connection) -> Result<Vec<Bookmark>> {
    let mut q = db.prepare(
        "SELECT p.id,p.source_text,p.translated_text FROM bookmarks b JOIN paragraphs p ON p.id=b.paragraph_id
           JOIN chapters c ON c.id=p.chapter_id ORDER BY c.ordinal, p.ordinal",
    )?;
    let rows = q.query_map([], |r| {
        Ok(Bookmark {
            paragraph_id: r.get(0)?,
            source: plain_text(&r.get::<_, String>(1)?),
            translation: r.get::<_, Option<String>>(2)?.map(|t| plain_text(&t)),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- questions

/// An answer is current while the passage still has the text it was about, or the
/// one it suggested: then it says why the text is what it is.
const QUESTION: &str = "SELECT q.id,q.paragraph_id,q.marked,q.question,q.answer,q.suggestion,
    q.translation IS p.translated_text OR coalesce(q.suggestion=p.translated_text,0)
  FROM passage_questions q JOIN paragraphs p ON p.id=q.paragraph_id";

fn question_row(r: &rusqlite::Row) -> rusqlite::Result<PassageQuestion> {
    Ok(PassageQuestion {
        id: r.get(0)?,
        paragraph_id: r.get(1)?,
        marked: r.get(2)?,
        question: r.get(3)?,
        answer: r.get(4)?,
        suggestion: r.get(5)?,
        current: r.get(6)?,
    })
}

pub struct NewAnswer {
    pub paragraph: String,
    pub marked: Option<String>,
    pub question: String,
    pub answer: String,
    pub suggestion: Option<String>,
    /// The text that was sent, which may have changed while the model was thinking.
    pub translation: Option<String>,
}

/// Keeps an answer. It never changes the text, its approval or what is left to check.
pub fn add_answer(tx: &Transaction, a: &NewAnswer) -> Result<PassageQuestion> {
    tx.execute(
        "INSERT INTO passage_questions(paragraph_id,marked,question,answer,suggestion,translation,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![a.paragraph, a.marked, a.question, a.answer, a.suggestion, a.translation, now()],
    )?;
    Ok(tx.query_row(&format!("{QUESTION} WHERE q.id=?1"), [tx.last_insert_rowid()], question_row)?)
}

/// The last questions about one passage, oldest first.
pub fn answers(db: &Connection, paragraph: &str, most: u32) -> Result<Vec<PassageQuestion>> {
    let mut q = db.prepare(&format!("{QUESTION} WHERE q.paragraph_id=?1 ORDER BY q.id DESC LIMIT ?2"))?;
    let mut list = q.query_map(params![paragraph, most], question_row)?.collect::<rusqlite::Result<Vec<_>>>()?;
    list.reverse();
    Ok(list)
}

/// Returns the paragraph it was about.
pub fn delete_answer(tx: &Transaction, id: u32) -> Result<String> {
    tx.query_row("DELETE FROM passage_questions WHERE id=?1 RETURNING paragraph_id", [id], |r| r.get(0))
        .optional()?
        .ok_or_else(|| missing("this question"))
}

// ---------------------------------------------------------------- glossary

/// Marks finished text that a changed term may have made wrong.
pub fn mark_stale(tx: &Transaction, chunks: &[String]) -> Result<()> {
    for id in chunks {
        tx.execute("UPDATE chunks SET stale_reason='lore_changed' WHERE id=?1 AND status<>'pending'", [id])?;
    }
    Ok(())
}

/// Adds an entry, or replaces one that is still at `expected`. Returns `false` if
/// it has changed meanwhile.
pub fn save_lore(tx: &Transaction, e: &LoreEntry, expected: Option<u32>) -> Result<bool> {
    let Some(expected) = expected else { return repo::add_lore(tx, e).map(|()| true) };
    let n = tx.execute(
        "UPDATE lorebook_entries SET type=?1,source_term=?2,target_term=?3,pronouns=?4,speech_style=?5,notes=?6,
           match_mode=?7,status=?8,revision=revision+1,updated_at=?9 WHERE id=?10 AND revision=?11",
        params![
            e.entry_type.as_str(),
            e.source_term,
            e.target_term,
            e.pronouns,
            e.speech_style,
            e.notes,
            e.match_mode.as_str(),
            e.status.as_str(),
            now(),
            e.id,
            expected
        ],
    )?;
    if n == 1 {
        tx.execute("DELETE FROM lorebook_aliases WHERE entry_id=?1", [&e.id])?;
        repo::add_aliases(tx, e)?;
        if e.status != LoreStatus::PendingReview {
            close_questions(tx, &e.id)?;
        }
    }
    Ok(n == 1)
}

/// A decision in the glossary also settles what readers would have been asked.
pub fn close_questions(tx: &Transaction, entry: &str) -> Result<()> {
    tx.execute("UPDATE reader_questions SET state='dismissed' WHERE entry_id=?1 AND state='open'", [entry])?;
    Ok(())
}

pub fn delete_lore(tx: &Transaction, id: &str) -> Result<()> {
    tx.execute(
        "UPDATE chunks SET stale_reason='lore_changed' WHERE status<>'pending'
         AND EXISTS (SELECT 1 FROM json_each(injected_lore_ids) WHERE value=?1)",
        [id],
    )?;
    match tx.execute("DELETE FROM lorebook_entries WHERE id=?1", [id])? {
        0 => Err(missing("this term")),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------- summaries

pub fn summary(db: &Connection, chapter: &str) -> Result<SummaryView> {
    let mut out =
        SummaryView { chapter_id: chapter.into(), chapter_digest: None, story_so_far: None, human_edited: false };
    let mut q = db.prepare("SELECT kind,body,human_edited FROM summaries WHERE chapter_id=?1 AND is_current=1")?;
    let rows = q.query_map([chapter], |r| Ok((parse(&r.get::<_, String>(0)?)?, r.get(1)?, r.get::<_, bool>(2)?)))?;
    for row in rows {
        let (kind, body, human) = row?;
        match kind {
            SummaryKind::ChapterDigest => out.chapter_digest = Some(body),
            SummaryKind::StorySoFar => out.story_so_far = Some(body),
        }
        out.human_edited |= human;
    }
    Ok(out)
}

// ---------------------------------------------------------------- translating again

/// What is known about a part that a person wants redone.
pub struct Redo {
    pub chapter: String,
    pub status: ChunkStatus,
    pub stale: bool,
    /// Comments still waiting: (comment, paragraph, text).
    pub comments: Vec<(u32, String, String)>,
    /// Paragraphs that failed a check but have usable text, with the reason.
    pub doubtful: Vec<(String, String)>,
    pub paragraphs: Vec<repo::ParagraphRow>,
}

pub fn redo(db: &Connection, chunk: &str) -> Result<Redo> {
    let (chapter, status, stale): (String, String, bool) = db
        .query_row("SELECT chapter_id,status,stale_reason IS NOT NULL FROM chunks WHERE id=?1", [chunk], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?
        .ok_or_else(|| missing(chunk))?;
    let mut q = db.prepare(
        "SELECT id,paragraph_id,category,body FROM review_comments WHERE chunk_id=?1 AND state='open' ORDER BY id",
    )?;
    let comments = q
        .query_map([chunk], |r| {
            let category: NoteCategory = parse(&r.get::<_, String>(2)?)?;
            Ok((r.get(0)?, r.get(1)?, format!("{} {}", category.instruction(), r.get::<_, String>(3)?).trim().into()))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut q = db.prepare(
        "SELECT i.paragraph_id,i.explanation FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
         JOIN paragraphs p ON p.id=i.paragraph_id
         WHERE r.chunk_id=?1 AND r.pass='deterministic' AND i.resolution='open' AND p.translated_text IS NOT NULL",
    )?;
    let doubtful = q.query_map([chunk], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut q = db.prepare(&format!("{} WHERE chunk_id=?1 ORDER BY ordinal", repo::PARAGRAPH))?;
    let paragraphs = q.query_map([chunk], paragraph)?.collect::<rusqlite::Result<_>>()?;
    Ok(Redo { chapter, status: parse(&status)?, stale, comments, doubtful, paragraphs })
}

pub fn comments_applied(tx: &Transaction, ids: &[u32]) -> Result<()> {
    for id in ids {
        tx.execute(
            "UPDATE review_comments SET state='applied',
               applied_attempt_id=(SELECT attempt_id FROM chunks WHERE id=chunk_id) WHERE id=?1 AND state='open'",
            [id],
        )?;
    }
    Ok(())
}
