//! Queries. Functions that change data take a transaction from `Store::write`.

use crate::StoreError;
use iveq_types::*;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use std::collections::BTreeMap;
use std::ops::Range;

type Result<T> = std::result::Result<T, StoreError>;

pub fn now() -> String {
    format!("{:.3}", jiff::Timestamp::now())
}

pub(crate) fn parse<T: std::str::FromStr<Err = String>>(s: &str) -> rusqlite::Result<T> {
    s.parse().map_err(|e: String| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()))
}

fn json<T: serde::de::DeserializeOwned>(s: &str) -> rusqlite::Result<T> {
    serde_json::from_str(s)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into()))
}

fn text(v: &impl serde::Serialize) -> String {
    serde_json::to_string(v).expect("plain data serializes")
}

// ---------------------------------------------------------------- book

pub struct NewBook {
    pub id: String,
    pub title: String,
    pub source_lang: SourceLang,
    pub target_lang: TargetLang,
    pub format: SourceFormat,
    pub container: Vec<u8>,
    pub repaired: BTreeMap<String, String>,
    pub chapters: Vec<NewChapter>,
}

pub struct NewChapter {
    pub title: Option<String>,
    pub paragraphs: Vec<NewParagraph>,
    /// Kept to read, but not translated.
    pub left_out: Option<LeftOut>,
}

pub struct NewParagraph {
    pub kind: ParagraphKind,
    pub source_text: String,
    pub source_hash: String,
    pub token_map: TokenMap,
    pub doc_path: String,
    pub span: Range<usize>,
}

/// Chapters are numbered from 0; chapter 0 holds titles and contents labels.
pub fn create_book(tx: &Transaction, b: &NewBook) -> Result<()> {
    let t = now();
    tx.execute(
        "INSERT INTO projects(id,title,source_lang,target_lang,source_format,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
        params![b.id, b.title, b.source_lang.as_str(), b.target_lang.as_str(), b.format.as_str(), t],
    )?;
    let mut file = tx.prepare("INSERT INTO source_files(project_id,role,path,sha256,bytes) VALUES(?1,?2,?3,'',?4)")?;
    file.execute(params![b.id, "original", "book.epub", b.container])?;
    for (path, doc) in &b.repaired {
        file.execute(params![b.id, "canonical_doc", path, doc.as_bytes()])?;
    }
    for (n, c) in b.chapters.iter().enumerate() {
        insert_chapter(tx, &b.id, n as u32, c)?;
    }
    Ok(())
}

fn insert_chapter(tx: &Transaction, book: &str, n: u32, c: &NewChapter) -> Result<()> {
    tx.execute(
        "INSERT INTO chapters(id,project_id,ordinal,source_title,extract_state,left_out) VALUES(?1,?2,?3,?4,?5,?6)",
        params![
            chapter_id(n),
            book,
            n,
            c.title,
            if n == 0 { "skipped" } else { "pending" },
            c.left_out.map(LeftOut::as_str)
        ],
    )?;
    insert_paragraphs(tx, n, 1, &c.paragraphs)
}

fn insert_paragraphs(tx: &Transaction, chapter: u32, from: u32, list: &[NewParagraph]) -> Result<()> {
    let t = now();
    let mut paragraph = tx.prepare(
        "INSERT INTO paragraphs(id,chapter_id,ordinal,kind,source_text,source_hash,token_map,doc_path,byte_start,byte_end,updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
    )?;
    for (i, p) in (from..).zip(list) {
        paragraph.execute(params![
            paragraph_id(chapter, i),
            chapter_id(chapter),
            i,
            p.kind.as_str(),
            p.source_text,
            p.source_hash,
            text(&p.token_map),
            p.doc_path,
            p.span.start as i64,
            p.span.end as i64,
            t
        ])?;
    }
    Ok(())
}

/// Chapters for the end of the book, with the book file they are already part of.
pub struct MoreChapters {
    pub container: Vec<u8>,
    pub repaired: BTreeMap<String, String>,
    /// (document, position, length) of text put into existing documents.
    pub shifts: Vec<(String, usize, usize)>,
    pub labels: Vec<NewParagraph>,
    pub chapters: Vec<NewChapter>,
}

/// Returns the numbers of the new chapters.
pub fn append_chapters(tx: &Transaction, more: &MoreChapters) -> Result<Range<u32>> {
    let book: String = tx.query_row("SELECT id FROM projects", [], |r| r.get(0))?;
    tx.execute("UPDATE source_files SET bytes=?1 WHERE role='original'", [&more.container])?;
    for (path, doc) in &more.repaired {
        tx.execute(
            "INSERT INTO source_files(project_id,role,path,sha256,bytes) VALUES(?1,'canonical_doc',?2,'',?3)
             ON CONFLICT(project_id,role,path) DO UPDATE SET bytes=excluded.bytes",
            params![book, path, doc.as_bytes()],
        )?;
    }
    // From the last to the first, so that no shift moves the place of another.
    let mut shifts: Vec<_> = more.shifts.iter().collect();
    shifts.sort_by_key(|s| std::cmp::Reverse(s.1));
    for (path, at, by) in shifts {
        tx.execute(
            "UPDATE paragraphs SET byte_start=byte_start+?3, byte_end=byte_end+?3 WHERE doc_path=?1 AND byte_start>=?2",
            params![path, *at as i64, *by as i64],
        )?;
    }
    let count = |sql: &str| -> Result<u32> { Ok(tx.query_row(sql, [], |r| r.get(0))?) };
    if !more.labels.is_empty() {
        let next = count("SELECT coalesce(max(ordinal),0)+1 FROM paragraphs WHERE chapter_id='ch00'")?;
        insert_paragraphs(tx, 0, next, &more.labels)?;
        // Once the contents have been divided, new lines need a part of their own.
        let parts = count("SELECT coalesce(max(ordinal)+1,0) FROM chunks WHERE chapter_id='ch00'")?;
        if parts > 0 {
            let ids: Vec<String> = (next..).take(more.labels.len()).map(|i| paragraph_id(0, i)).collect();
            insert_chunk(tx, 0, parts, &ids)?;
        }
    }
    let first = count("SELECT max(ordinal)+1 FROM chapters")?;
    for (n, c) in (first..).zip(&more.chapters) {
        insert_chapter(tx, &book, n, c)?;
    }
    // A finished book goes on waiting for its reader.
    tx.execute(
        "UPDATE jobs SET state='paused', pause_reason='read_ahead', updated_at=?1 WHERE state='succeeded'
           AND id=(SELECT id FROM jobs WHERE kind='translate' ORDER BY created_at DESC LIMIT 1)",
        [now()],
    )?;
    Ok(first..first + more.chapters.len() as u32)
}

fn insert_chunk(tx: &Transaction, chapter: u32, ordinal: u32, paragraphs: &[String]) -> Result<()> {
    let id = chunk_id(chapter, ordinal);
    tx.execute(
        "INSERT INTO chunks(id,chapter_id,ordinal,updated_at) VALUES(?1,?2,?3,?4)",
        params![id, chapter_id(chapter), ordinal, now()],
    )?;
    for p in paragraphs {
        tx.execute("UPDATE paragraphs SET chunk_id=?1 WHERE id=?2", params![id, p])?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct BookInfo {
    pub id: String,
    pub title: String,
    pub source_lang: SourceLang,
    pub target_lang: TargetLang,
    pub format: SourceFormat,
    pub style: Option<StyleBrief>,
}

pub fn book(db: &Connection) -> Result<BookInfo> {
    Ok(db.query_row("SELECT id,title,source_lang,source_format,style_brief,target_lang FROM projects", [], |r| {
        Ok(BookInfo {
            id: r.get(0)?,
            title: r.get(1)?,
            source_lang: parse(&r.get::<_, String>(2)?)?,
            target_lang: parse(&r.get::<_, String>(5)?)?,
            format: parse(&r.get::<_, String>(3)?)?,
            style: match r.get::<_, String>(4)?.as_str() {
                "{}" => None,
                s => Some(json(s)?),
            },
        })
    })?)
}

pub fn set_style(tx: &Transaction, s: &StyleBrief) -> Result<()> {
    tx.execute("UPDATE projects SET style_brief=?1, updated_at=?2", params![text(s), now()])?;
    Ok(())
}

pub fn source_files(db: &Connection) -> Result<(Vec<u8>, BTreeMap<String, String>)> {
    let original = db.query_row("SELECT bytes FROM source_files WHERE role='original'", [], |r| r.get(0))?;
    let mut q = db.prepare("SELECT path,bytes FROM source_files WHERE role='canonical_doc'")?;
    let docs = q.query_map([], |r| Ok((r.get(0)?, r.get::<_, Vec<u8>>(1)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let docs = docs
        .into_iter()
        .map(|(p, b)| String::from_utf8(b).map(|t| (p, t)).map_err(|e| StoreError::Corrupt(e.to_string())))
        .collect::<Result<_>>()?;
    Ok((original, docs))
}

#[derive(Debug, Clone)]
pub struct ChapterRow {
    pub id: String,
    pub ordinal: u32,
    pub title: Option<String>,
    pub extracted: bool,
}

/// Story chapters in reading order, then chapter 0, whose labels can often be
/// filled from headings that are already translated.
pub fn chapters_to_translate(db: &Connection) -> Result<Vec<ChapterRow>> {
    let mut q = db.prepare(
        "SELECT id,ordinal,source_title,extract_state FROM chapters WHERE left_out IS NULL ORDER BY ordinal=0, ordinal",
    )?;
    Ok(q.query_map([], chapter_row)?.collect::<rusqlite::Result<_>>()?)
}

fn chapter_row(r: &Row) -> rusqlite::Result<ChapterRow> {
    Ok(ChapterRow {
        id: r.get(0)?,
        ordinal: r.get(1)?,
        title: r.get(2)?,
        extracted: matches!(r.get::<_, String>(3)?.as_str(), "done" | "skipped"),
    })
}

/// One chapter, and why it is left out.
pub fn chapter(db: &Connection, id: &str) -> Result<(ChapterRow, Option<LeftOut>)> {
    db.query_row("SELECT id,ordinal,source_title,extract_state,left_out FROM chapters WHERE id=?1", [id], |r| {
        Ok((chapter_row(r)?, r.get::<_, Option<String>>(4)?.map(|l| parse(&l)).transpose()?))
    })
    .optional()?
    .ok_or_else(|| StoreError::NotFound(id.into()))
}

/// Makes a left-out page part of the book's translation once all of it is translated.
/// Until then it stays left out and keeps what it has, because a page with gaps would
/// stop the book from being saved. Only what a person left out can hold names to learn.
pub fn take_in(tx: &Transaction, id: &str) -> Result<bool> {
    let open = "SELECT count(*)=0 OR sum(status IN ('pending','translating','qa_failed_deterministic'))>0
        FROM chunks WHERE chapter_id=?1";
    if tx.query_row(open, [id], |r| r.get(0))? {
        return Ok(false);
    }
    tx.execute(
        "UPDATE chapters SET extract_state=iif(left_out='chosen',extract_state,'skipped'), left_out=NULL
         WHERE id=?1 AND left_out IS NOT NULL",
        [id],
    )?;
    Ok(true)
}

// ---------------------------------------------------------------- paragraphs

#[derive(Debug, Clone)]
pub struct ParagraphRow {
    pub id: String,
    pub chunk_id: Option<String>,
    pub ordinal: u32,
    pub kind: ParagraphKind,
    pub source_text: String,
    pub source_hash: String,
    pub token_map: TokenMap,
    pub doc_path: String,
    pub span: Range<usize>,
    pub translated: Option<String>,
    pub human_edited: bool,
    pub revision: u32,
}

pub(crate) const PARAGRAPH: &str = "SELECT id,chunk_id,ordinal,kind,source_text,source_hash,token_map,doc_path,byte_start,byte_end,translated_text,human_edited,revision FROM paragraphs";

pub(crate) fn paragraph(r: &Row) -> rusqlite::Result<ParagraphRow> {
    Ok(ParagraphRow {
        id: r.get(0)?,
        chunk_id: r.get(1)?,
        ordinal: r.get(2)?,
        kind: parse(&r.get::<_, String>(3)?)?,
        source_text: r.get(4)?,
        source_hash: r.get(5)?,
        token_map: json(&r.get::<_, String>(6)?)?,
        doc_path: r.get(7)?,
        span: r.get::<_, i64>(8)? as usize..r.get::<_, i64>(9)? as usize,
        translated: r.get(10)?,
        human_edited: r.get(11)?,
        revision: r.get(12)?,
    })
}

pub fn chapter_paragraphs(db: &Connection, chapter: &str) -> Result<Vec<ParagraphRow>> {
    let mut q = db.prepare(&format!("{PARAGRAPH} WHERE chapter_id=?1 ORDER BY ordinal"))?;
    Ok(q.query_map([chapter], paragraph)?.collect::<rusqlite::Result<_>>()?)
}

/// Holds for what is translated, and not for pages that are left out.
const TRANSLATED: &str = "chapter_id NOT IN (SELECT id FROM chapters WHERE left_out IS NOT NULL)";

/// The text that is translated.
pub fn all_paragraphs(db: &Connection) -> Result<Vec<ParagraphRow>> {
    let mut q = db.prepare(&format!("{PARAGRAPH} WHERE {TRANSLATED}"))?;
    Ok(q.query_map([], paragraph)?.collect::<rusqlite::Result<_>>()?)
}

/// The same with the pages that are left out.
pub fn every_paragraph(db: &Connection) -> Result<Vec<ParagraphRow>> {
    let mut q = db.prepare(PARAGRAPH)?;
    Ok(q.query_map([], paragraph)?.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn keep_version(
    tx: &Transaction,
    id: &str,
    text: &str,
    origin: TextOrigin,
    batch: Option<&str>,
) -> Result<()> {
    tx.execute(
        "INSERT INTO paragraph_versions(paragraph_id,text,origin,batch_id,created_at) VALUES(?1,?2,?3,?4,?5)",
        params![id, text, origin.as_str(), batch, now()],
    )?;
    Ok(())
}

pub struct MachineText {
    pub id: String,
    /// The revision the text was based on.
    pub revision: u32,
    pub text: String,
    pub origin: TextOrigin,
}

/// Saves machine text if this attempt is still current. A paragraph a person
/// changed meanwhile keeps their text; the machine's goes to history only.
/// Returns the IDs actually changed, or `None` if the attempt was superseded.
pub fn save_machine_text(
    tx: &Transaction,
    chunk: &str,
    attempt: &str,
    items: &[MachineText],
) -> Result<Option<Vec<String>>> {
    let current: Option<String> = tx.query_row("SELECT attempt_id FROM chunks WHERE id=?1", [chunk], |r| r.get(0))?;
    if current.as_deref() != Some(attempt) {
        return Ok(None);
    }
    let mut saved = Vec::new();
    for i in items {
        let n = tx.execute(
            "UPDATE paragraphs SET translated_text=?1, text_origin=?2, revision=revision+1, updated_at=?3
             WHERE id=?4 AND chunk_id=?5 AND revision=?6 AND human_edited=0",
            params![i.text, i.origin.as_str(), now(), i.id, chunk, i.revision],
        )?;
        keep_version(tx, &i.id, &i.text, i.origin, None)?;
        if n == 1 {
            saved.push(i.id.clone());
        }
    }
    Ok(Some(saved))
}

/// Saves a person's edit and locks the paragraph. The caller validates tokens.
pub fn save_human_text(tx: &Transaction, id: &str, text: &str, expected: u32) -> Result<bool> {
    let n = tx.execute(
        "UPDATE paragraphs SET translated_text=?1, text_origin='human', human_edited=1, revision=revision+1, updated_at=?2
         WHERE id=?3 AND revision=?4",
        params![text, now(), id, expected],
    )?;
    if n == 1 {
        keep_version(tx, id, text, TextOrigin::Human, None)?;
        // Remarks were about the text that has just been replaced.
        tx.execute("UPDATE qa_issues SET resolution='superseded' WHERE resolution='open' AND paragraph_id=?1", [id])?;
        unapprove_for(tx, id)?;
        let chunk: Option<String> = tx.query_row("SELECT chunk_id FROM paragraphs WHERE id=?1", [id], |r| r.get(0))?;
        if let Some(chunk) = chunk {
            settle(tx, &chunk)?;
        }
    }
    Ok(n == 1)
}

/// Approval covers exact text, so any change to it withdraws the approval.
pub(crate) fn unapprove_for(tx: &Transaction, paragraph: &str) -> Result<()> {
    tx.execute(
        "UPDATE chunks SET status='translated', approved_at=NULL, approved_via=NULL
         WHERE status='approved' AND id=(SELECT chunk_id FROM paragraphs WHERE id=?1)",
        [paragraph],
    )?;
    Ok(())
}

/// Applies one rename as a group. Locked or since-changed paragraphs are skipped.
/// Input is (paragraph, revision it was computed from, new text).
pub fn apply_rename(tx: &Transaction, batch: &str, changes: &[(String, u32, String)]) -> Result<usize> {
    let mut done = 0;
    for (id, revision, text) in changes {
        let n = tx.execute(
            "UPDATE paragraphs SET translated_text=?1, text_origin='rename', revision=revision+1, updated_at=?2
             WHERE id=?3 AND revision=?4 AND human_edited=0",
            params![text, now(), id, revision],
        )?;
        if n == 1 {
            keep_version(tx, id, text, TextOrigin::Rename, Some(batch))?;
            unapprove_for(tx, id)?;
            done += 1;
        }
    }
    Ok(done)
}

/// Restores the text from before a rename wherever nothing changed afterwards.
pub fn undo_rename(tx: &Transaction, batch: &str) -> Result<usize> {
    let mut q = tx.prepare(
        "SELECT p.id, (SELECT o.text FROM paragraph_versions o WHERE o.paragraph_id=p.id AND o.id<v.id ORDER BY o.id DESC LIMIT 1)
         FROM paragraph_versions v JOIN paragraphs p ON p.id=v.paragraph_id
         WHERE v.batch_id=?1 AND p.human_edited=0 AND p.translated_text=v.text",
    )?;
    let old = q
        .query_map([batch], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, Option<String>)>>>()?;
    let mut done = 0;
    for (id, text) in old {
        let Some(text) = text else { continue };
        tx.execute(
            "UPDATE paragraphs SET translated_text=?1, text_origin='rename', revision=revision+1, updated_at=?2 WHERE id=?3",
            params![text, now(), id],
        )?;
        keep_version(tx, &id, &text, TextOrigin::Rename, None)?;
        unapprove_for(tx, &id)?;
        done += 1;
    }
    Ok(done)
}

// ---------------------------------------------------------------- chunks

#[derive(Debug, Clone)]
pub struct ChunkRow {
    pub id: String,
    pub ordinal: u32,
    pub status: ChunkStatus,
    pub critic_state: CriticState,
    pub auto_fix_count: u32,
}

pub fn chunks(db: &Connection, chapter: &str) -> Result<Vec<ChunkRow>> {
    let mut q = db.prepare(
        "SELECT id,ordinal,status,critic_state,auto_fix_count FROM chunks WHERE chapter_id=?1 ORDER BY ordinal",
    )?;
    let rows = q.query_map([chapter], |r| {
        Ok(ChunkRow {
            id: r.get(0)?,
            ordinal: r.get(1)?,
            status: parse(&r.get::<_, String>(2)?)?,
            critic_state: parse(&r.get::<_, String>(3)?)?,
            auto_fix_count: r.get(4)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Status, review state and number of serious open remarks.
pub fn chunk_state(db: &Connection, chunk: &str) -> Result<(ChunkStatus, CriticState, u32)> {
    Ok(db.query_row(
        "SELECT status,critic_state,(SELECT count(*) FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
           WHERE r.chunk_id=c.id AND i.resolution='open' AND i.severity='major') FROM chunks c WHERE id=?1",
        [chunk],
        |r| Ok((parse(&r.get::<_, String>(0)?)?, parse(&r.get::<_, String>(1)?)?, r.get(2)?)),
    )?)
}

/// Divides a chapter. `groups` holds paragraph IDs. Once a chapter has any
/// translated text its chunks are frozen, and this does nothing.
pub fn create_chunks(tx: &Transaction, chapter: u32, groups: &[Vec<String>]) -> Result<()> {
    let ch = chapter_id(chapter);
    let started: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM chunks WHERE chapter_id=?1 AND status<>'pending')
             OR EXISTS(SELECT 1 FROM paragraphs WHERE chapter_id=?1 AND chunk_id IS NOT NULL AND translated_text IS NOT NULL)",
        [&ch],
        |r| r.get(0),
    )?;
    let mut current: Vec<Vec<String>> = Vec::new();
    for c in chunks(tx, &ch)? {
        let mut q = tx.prepare("SELECT id FROM paragraphs WHERE chunk_id=?1 ORDER BY ordinal")?;
        current.push(q.query_map([&c.id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?);
    }
    if started || current == groups {
        return Ok(());
    }
    tx.execute("DELETE FROM chunks WHERE chapter_id=?1", [&ch])?;
    for (i, ids) in groups.iter().enumerate() {
        insert_chunk(tx, chapter, i as u32, ids)?;
    }
    Ok(())
}

pub fn set_status(tx: &Transaction, chunk: &str, next: ChunkStatus) -> Result<()> {
    let now_is: String = tx
        .query_row("SELECT status FROM chunks WHERE id=?1", [chunk], |r| r.get(0))
        .optional()?
        .ok_or_else(|| StoreError::NotFound(chunk.into()))?;
    let from: ChunkStatus = parse(&now_is)?;
    if from != next && !from.can_become(next) {
        return Err(StoreError::IllegalTransition(from, next));
    }
    tx.execute("UPDATE chunks SET status=?1, updated_at=?2 WHERE id=?3", params![next.as_str(), now(), chunk])?;
    Ok(())
}

pub fn start_attempt(
    tx: &Transaction,
    chunk: &str,
    attempt: &str,
    overlap: &[String],
    lore: &[String],
    summary: Option<i64>,
) -> Result<()> {
    set_status(tx, chunk, ChunkStatus::Translating)?;
    tx.execute(
        "UPDATE chunks SET attempt_id=?1, overlap_paragraph_ids=?2, injected_lore_ids=?3, summary_id=?4,
           last_error_code=NULL, stale_reason=NULL, critic_state='not_run' WHERE id=?5",
        params![attempt, text(&overlap), text(&lore), summary, chunk],
    )?;
    Ok(())
}

pub fn count_retry(tx: &Transaction, chunk: &str) -> Result<()> {
    tx.execute("UPDATE chunks SET retry_count=retry_count+1 WHERE id=?1", [chunk])?;
    Ok(())
}

pub fn finish_chunk(tx: &Transaction, chunk: &str, failed: bool, error: Option<ErrorCode>) -> Result<()> {
    set_status(tx, chunk, if failed { ChunkStatus::QaFailedDeterministic } else { ChunkStatus::Translated })?;
    tx.execute("UPDATE chunks SET last_error_code=?1 WHERE id=?2", params![error.map(ErrorCode::as_str), chunk])?;
    Ok(())
}

pub fn set_critic(tx: &Transaction, chunk: &str, state: CriticState) -> Result<()> {
    tx.execute("UPDATE chunks SET critic_state=?1 WHERE id=?2", params![state.as_str(), chunk])?;
    Ok(())
}

/// Puts back anything a crash or a cancel left half done. A left-out page may be in
/// the middle of being translated on request, so it is not touched.
pub fn recover(tx: &Transaction) -> Result<usize> {
    let n = tx.execute(
        &format!("UPDATE chunks SET status='pending', attempt_id=NULL WHERE status='translating' AND {TRANSLATED}"),
        [],
    )?;
    tx.execute("UPDATE chapters SET extract_state='pending' WHERE extract_state='running'", [])?;
    tx.execute("UPDATE jobs SET state='interrupted', updated_at=?1 WHERE state='running'", [now()])?;
    Ok(n)
}

/// Lets parts of one chapter run again that failed or were cut off.
pub fn begin_again(tx: &Transaction, chapter: &str) -> Result<()> {
    tx.execute(
        "UPDATE chunks SET status='pending', attempt_id=NULL
         WHERE chapter_id=?1 AND status IN ('translating','qa_failed_deterministic')",
        [chapter],
    )?;
    Ok(())
}

/// Lets failed chunks run again, for example with another model.
pub fn reset_failed(tx: &Transaction) -> Result<usize> {
    Ok(tx.execute("UPDATE chunks SET status='pending' WHERE status='qa_failed_deterministic'", [])?)
}

/// How many parts need another try or a person.
pub fn failed(db: &Connection) -> Result<u32> {
    let sql = format!("SELECT count(*) FROM chunks WHERE status='qa_failed_deterministic' AND {TRANSLATED}");
    Ok(db.query_row(&sql, [], |r| r.get(0))?)
}

/// (finished or failed, total)
pub fn progress(db: &Connection) -> Result<(u32, u32)> {
    Ok(db.query_row(
        &format!(
            "SELECT coalesce(sum(status NOT IN ('pending','translating')),0), count(*) FROM chunks WHERE {TRANSLATED}"
        ),
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?)
}

// ---------------------------------------------------------------- quality reports

pub struct NewIssue {
    pub paragraph_id: Option<String>,
    pub category: String,
    pub severity: Severity,
    pub explanation: String,
    pub suggested_revision: Option<String>,
    pub based_on_revision: Option<u32>,
}

/// What a review decided about one chunk.
pub struct ReviewResult {
    pub issues: Vec<NewIssue>,
    /// Corrected paragraphs that turned out better than the text they replace.
    pub fixes: Vec<MachineText>,
    pub tried_fix: bool,
}

/// Stores a review in one step. It changes nothing if the chunk was retried or
/// approved meanwhile, and drops remarks about text a person has since changed.
pub fn apply_review(tx: &Transaction, chunk: &str, attempt: &str, r: ReviewResult) -> Result<Option<ChunkStatus>> {
    let (status, current): (String, Option<String>) =
        tx.query_row("SELECT status,attempt_id FROM chunks WHERE id=?1", [chunk], |r| Ok((r.get(0)?, r.get(1)?)))?;
    if status != ChunkStatus::Translated.as_str() || current.as_deref() != Some(attempt) {
        return Ok(None);
    }
    save_machine_text(tx, chunk, attempt, &r.fixes)?;
    let mut issues = Vec::new();
    for i in r.issues {
        let revision: Option<u32> = match &i.paragraph_id {
            Some(p) => Some(tx.query_row("SELECT revision FROM paragraphs WHERE id=?1", [p], |r| r.get(0))?),
            None => None,
        };
        if revision == i.based_on_revision {
            issues.push(i);
        }
    }
    let flagged = issues.iter().any(|i| i.severity == Severity::Major);
    add_review(tx, chunk, attempt, &issues)?;
    set_critic(tx, chunk, if flagged { CriticState::Flagged } else { CriticState::Passed })?;
    if r.tried_fix {
        tx.execute("UPDATE chunks SET auto_fix_count=auto_fix_count+1 WHERE id=?1", [chunk])?;
    }
    let status = if flagged { ChunkStatus::QaFlaggedLlm } else { ChunkStatus::Translated };
    set_status(tx, chunk, status)?;
    Ok(Some(status))
}

/// Saves text a person asked to have redone, with fresh remarks for just those
/// paragraphs. Returns what changed, with its new revision.
pub fn apply_revision(
    tx: &Transaction,
    chunk: &str,
    attempt: &str,
    fixes: &[MachineText],
    issues: Vec<NewIssue>,
) -> Result<Vec<(String, u32)>> {
    let saved = save_machine_text(tx, chunk, attempt, fixes)?.unwrap_or_default();
    if saved.is_empty() {
        return Ok(vec![]);
    }
    for id in &saved {
        tx.execute("UPDATE qa_issues SET resolution='superseded' WHERE resolution='open' AND paragraph_id=?1", [id])?;
        unapprove_for(tx, id)?;
    }
    let issues: Vec<NewIssue> =
        issues.into_iter().filter(|i| i.paragraph_id.as_ref().is_some_and(|p| saved.contains(p))).collect();
    insert_report(tx, chunk, attempt, "critic", &issues)?;
    settle(tx, chunk)?;
    Ok(fixes.iter().filter(|f| saved.contains(&f.id)).map(|f| (f.id.clone(), f.revision + 1)).collect())
}

/// Makes a finished chunk's status agree with its open remarks. A failed chunk is
/// finished once every paragraph has text and no failed check is left.
pub(crate) fn settle(tx: &Transaction, chunk: &str) -> Result<()> {
    tx.execute(
        "UPDATE chunks SET status='translated', last_error_code=NULL WHERE id=?1 AND status='qa_failed_deterministic'
           AND NOT EXISTS(SELECT 1 FROM paragraphs WHERE chunk_id=?1 AND translated_text IS NULL)
           AND NOT EXISTS(SELECT 1 FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
             WHERE r.chunk_id=?1 AND r.pass='deterministic' AND i.resolution='open')",
        [chunk],
    )?;
    tx.execute(
        "UPDATE chunks SET status=iif(EXISTS(SELECT 1 FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
             WHERE r.chunk_id=?1 AND i.resolution='open' AND i.severity='major'), 'qa_flagged_llm', 'translated')
         WHERE id=?1 AND status IN ('translated','qa_flagged_llm')",
        [chunk],
    )?;
    tx.execute(
        "UPDATE chunks SET critic_state=iif(status='qa_flagged_llm','flagged','passed')
         WHERE id=?1 AND critic_state IN ('flagged','passed')",
        [chunk],
    )?;
    Ok(())
}

pub fn stale(db: &Connection) -> Result<Vec<String>> {
    let mut q = db.prepare(&format!(
        "SELECT id FROM chunks WHERE stale_reason IS NOT NULL AND status<>'pending' AND {TRANSLATED} ORDER BY id"
    ))?;
    Ok(q.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

pub fn clear_stale(tx: &Transaction, chunk: &str) -> Result<()> {
    tx.execute("UPDATE chunks SET stale_reason=NULL WHERE id=?1", [chunk])?;
    Ok(())
}

/// Records a review. Open remarks from earlier reviews of this chunk are closed.
fn add_review(tx: &Transaction, chunk: &str, attempt: &str, issues: &[NewIssue]) -> Result<()> {
    tx.execute(
        "UPDATE qa_issues SET resolution='superseded' WHERE resolution='open'
         AND report_id IN (SELECT id FROM qa_reports WHERE chunk_id=?1 AND pass='critic')",
        [chunk],
    )?;
    insert_report(tx, chunk, attempt, "critic", issues)
}

/// Records how the built-in checks went and ends the attempt. Only paragraphs that
/// were `tried` are judged again; doubts about the others stay. With `strict`, any
/// doubt left makes the chunk wait for a person.
#[allow(clippy::too_many_arguments)]
pub fn finish_checks(
    tx: &Transaction,
    chunk: &str,
    attempt: &str,
    tried: &[String],
    issues: &[NewIssue],
    hard: bool,
    strict: bool,
    error: Option<ErrorCode>,
) -> Result<ChunkStatus> {
    tx.execute(
        "UPDATE qa_issues SET resolution='superseded' WHERE resolution='open'
         AND report_id IN (SELECT id FROM qa_reports WHERE chunk_id=?1 AND pass='deterministic')
         AND paragraph_id IN (SELECT value FROM json_each(?2))",
        params![chunk, text(&tried)],
    )?;
    insert_report(tx, chunk, attempt, "deterministic", issues)?;
    let doubts: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
           WHERE r.chunk_id=?1 AND r.pass='deterministic' AND i.resolution='open')",
        [chunk],
        |r| r.get(0),
    )?;
    let failed = hard || strict && doubts;
    finish_chunk(tx, chunk, failed, error)?;
    Ok(if failed { ChunkStatus::QaFailedDeterministic } else { ChunkStatus::Translated })
}

fn insert_report(tx: &Transaction, chunk: &str, attempt: &str, pass: &str, issues: &[NewIssue]) -> Result<()> {
    tx.execute(
        "INSERT INTO qa_reports(chunk_id,attempt_id,pass,ok,created_at) VALUES(?1,?2,?3,?4,?5)",
        params![chunk, attempt, pass, issues.is_empty(), now()],
    )?;
    let report = tx.last_insert_rowid();
    for i in issues {
        tx.execute(
            "INSERT INTO qa_issues(report_id,paragraph_id,category,severity,explanation,suggested_revision,based_on_revision) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![report, i.paragraph_id, i.category, i.severity.as_str(), i.explanation, i.suggested_revision, i.based_on_revision],
        )?;
    }
    Ok(())
}

/// Paragraphs with a serious open issue: what readers see as uncertain passages.
pub fn uncertain(db: &Connection) -> Result<Vec<(String, String)>> {
    let mut q = db.prepare(
        "SELECT p.id, i.explanation FROM qa_issues i JOIN paragraphs p ON p.id=i.paragraph_id JOIN chapters c ON c.id=p.chapter_id
         JOIN chunks k ON k.id=p.chunk_id
         WHERE i.resolution='open' AND i.severity='major' AND k.approved_via IS NOT 'reviewed' AND c.left_out IS NULL
         ORDER BY c.ordinal, p.ordinal",
    )?;
    Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}

// ---------------------------------------------------------------- lorebook

pub fn lore(db: &Connection) -> Result<Vec<LoreEntry>> {
    let mut aliases: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut q = db.prepare("SELECT entry_id,alias FROM lorebook_aliases ORDER BY alias")?;
    for row in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))? {
        let (id, alias): (String, String) = row?;
        aliases.entry(id).or_default().push(alias);
    }
    let mut q = db.prepare(
        "SELECT id,type,source_term,target_term,pronouns,speech_style,notes,match_mode,status,supersedes_id,origin,evidence_paragraph_id,revision
         FROM lorebook_entries ORDER BY id",
    )?;
    let rows = q.query_map([], |r| {
        let id: String = r.get(0)?;
        Ok(LoreEntry {
            aliases: aliases.remove(&id).unwrap_or_default(),
            id,
            entry_type: parse(&r.get::<_, String>(1)?)?,
            source_term: r.get(2)?,
            target_term: r.get(3)?,
            pronouns: r.get(4)?,
            speech_style: r.get(5)?,
            notes: r.get(6)?,
            match_mode: parse(&r.get::<_, String>(7)?)?,
            status: parse(&r.get::<_, String>(8)?)?,
            supersedes_id: r.get(9)?,
            origin: parse(&r.get::<_, String>(10)?)?,
            evidence_paragraph_id: r.get(11)?,
            revision: r.get(12)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn add_lore(tx: &Transaction, e: &LoreEntry) -> Result<()> {
    tx.execute(
        "INSERT INTO lorebook_entries(id,project_id,type,source_term,target_term,pronouns,speech_style,notes,match_mode,status,supersedes_id,origin,evidence_paragraph_id,updated_at)
         VALUES(?1,(SELECT id FROM projects),?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
        params![
            e.id, e.entry_type.as_str(), e.source_term, e.target_term, e.pronouns, e.speech_style, e.notes,
            e.match_mode.as_str(), e.status.as_str(), e.supersedes_id, e.origin.as_str(), e.evidence_paragraph_id, now()
        ],
    )?;
    add_aliases(tx, e)
}

pub(crate) fn add_aliases(tx: &Transaction, e: &LoreEntry) -> Result<()> {
    for a in &e.aliases {
        tx.execute(
            "INSERT OR IGNORE INTO lorebook_aliases(entry_id,alias,alias_norm) VALUES(?1,?2,?3)",
            params![e.id, a, a.to_lowercase()],
        )?;
    }
    Ok(())
}

/// A person's decision. Approving a proposed change replaces the entry it is for.
pub fn review_lore(tx: &Transaction, id: &str, approve: bool) -> Result<()> {
    let status = if approve { LoreStatus::Approved } else { LoreStatus::Rejected };
    let n = tx.execute(
        "UPDATE lorebook_entries SET status=?1, revision=revision+1, updated_at=?2 WHERE id=?3",
        params![status.as_str(), now(), id],
    )?;
    if n == 0 {
        return Err(StoreError::NotFound(id.into()));
    }
    let replaces: Option<String> =
        tx.query_row("SELECT supersedes_id FROM lorebook_entries WHERE id=?1", [id], |r| r.get(0))?;
    // Text already translated with this term, or with the one it replaces, may now be wrong.
    for used in [(!approve).then(|| id.to_string()), replaces.clone().filter(|_| approve)].into_iter().flatten() {
        tx.execute(
            "UPDATE chunks SET stale_reason='lore_changed' WHERE status<>'pending'
             AND EXISTS (SELECT 1 FROM json_each(injected_lore_ids) WHERE value=?1)",
            [used],
        )?;
    }
    if let (true, Some(old)) = (approve, replaces) {
        tx.execute("UPDATE lorebook_entries SET supersedes_id=NULL WHERE id=?1", [id])?;
        tx.execute("DELETE FROM lorebook_entries WHERE id=?1", [old])?;
    }
    Ok(())
}

// ---------------------------------------------------------------- summaries

#[derive(Debug, Clone, Default)]
pub struct Memory {
    pub story: Option<(i64, String)>,
    /// Most recent last.
    pub digests: Vec<String>,
}

/// What came before this chapter: the running story and the latest digests.
pub fn memory(db: &Connection, before: u32, digests: u32) -> Result<Memory> {
    let sql = "SELECT s.id,s.body FROM summaries s JOIN chapters c ON c.id=s.chapter_id
               WHERE s.kind=?1 AND s.is_current=1 AND c.ordinal BETWEEN 0 AND ?2 ORDER BY c.ordinal DESC LIMIT ?3";
    let Some(last) = before.checked_sub(1) else { return Ok(Memory::default()) };
    let mut q = db.prepare(sql)?;
    let story = q.query_row(params!["story_so_far", last, 1], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let mut list =
        q.query_map(params!["chapter_digest", last, digests], |r| r.get(1))?.collect::<rusqlite::Result<Vec<_>>>()?;
    list.reverse();
    Ok(Memory { story, digests: list })
}

/// Machine summaries never replace one a person wrote.
pub fn save_summary(tx: &Transaction, chapter: &str, kind: SummaryKind, body: &str, human: bool) -> Result<bool> {
    let locked: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM summaries WHERE chapter_id=?1 AND kind=?2 AND is_current=1 AND human_edited=1)",
        [chapter, kind.as_str()],
        |r| r.get(0),
    )?;
    if locked && !human {
        return Ok(false);
    }
    tx.execute("UPDATE summaries SET is_current=0 WHERE chapter_id=?1 AND kind=?2", [chapter, kind.as_str()])?;
    tx.execute(
        "INSERT INTO summaries(chapter_id,kind,body,human_edited,created_at) VALUES(?1,?2,?3,?4,?5)",
        params![chapter, kind.as_str(), body, human, now()],
    )?;
    Ok(true)
}

pub fn note_translation(db: &Connection, hash: &str, lang: TargetLang) -> Result<Option<String>> {
    let sql = "SELECT body FROM note_translations WHERE hash=?1 AND lang=?2";
    Ok(db.query_row(sql, [hash, lang.as_str()], |r| r.get(0)).optional()?)
}

pub fn save_note_translation(tx: &Transaction, hash: &str, lang: TargetLang, body: &str) -> Result<()> {
    let sql = "INSERT OR REPLACE INTO note_translations(hash,lang,body,created_at) VALUES(?1,?2,?3,?4)";
    tx.execute(sql, params![hash, lang.as_str(), body, now()])?;
    Ok(())
}

pub fn set_extract_state(tx: &Transaction, chapter: &str, state: &str) -> Result<()> {
    tx.execute("UPDATE chapters SET extract_state=?1 WHERE id=?2", [state, chapter])?;
    Ok(())
}

// ---------------------------------------------------------------- jobs

pub fn create_job(tx: &Transaction, id: &str, kind: JobKind, scope: &serde_json::Value) -> Result<()> {
    tx.execute(
        "INSERT INTO jobs(id,project_id,kind,scope,state,created_at,updated_at) VALUES(?1,(SELECT id FROM projects),?2,?3,'running',?4,?4)",
        params![id, kind.as_str(), scope.to_string(), now()],
    )?;
    Ok(())
}

pub fn set_job(
    tx: &Transaction,
    id: &str,
    state: JobState,
    pause: Option<PauseReason>,
    error: Option<ErrorCode>,
) -> Result<()> {
    let pause = pause.map(|p| serde_json::to_value(p).unwrap().as_str().unwrap().to_string());
    tx.execute(
        "UPDATE jobs SET state=?1, pause_reason=?2, error_code=?3, updated_at=?4 WHERE id=?5",
        params![state.as_str(), pause, error.map(ErrorCode::as_str), now(), id],
    )?;
    Ok(())
}

pub struct Call {
    pub job_id: Option<String>,
    pub chunk_id: Option<String>,
    pub attempt_id: String,
    pub stage: Stage,
    pub model: String,
    pub prompt_version: &'static str,
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub output_tokens: u64,
    pub estimated: bool,
    pub cost_micros: Option<i64>,
    pub latency_ms: u64,
    pub outcome: String,
    pub raw_response: Option<String>,
}

pub fn record_call(tx: &Transaction, c: &Call) -> Result<()> {
    tx.execute(
        "INSERT INTO llm_calls(job_id,chunk_id,attempt_id,stage,model,prompt_version,input_tokens,cached_tokens,output_tokens,usage_estimated,cost_micros,latency_ms,outcome,raw_response,created_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
        params![
            c.job_id, c.chunk_id, c.attempt_id, c.stage.as_str(), c.model, c.prompt_version, c.input_tokens as i64,
            c.cached_tokens as i64, c.output_tokens as i64, c.estimated, c.cost_micros, c.latency_ms as i64, c.outcome,
            c.raw_response, now()
        ],
    )?;
    Ok(())
}

/// Continues the book's unfinished translation job, or starts one.
pub fn open_job(tx: &Transaction, new_id: &str, scope: &serde_json::Value) -> Result<String> {
    let old: Option<String> = tx
        .query_row(
            "SELECT id FROM jobs WHERE kind='translate' AND state IN ('paused','interrupted') ORDER BY created_at DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match old {
        Some(id) => {
            set_job(tx, &id, JobState::Running, None, None)?;
            Ok(id)
        }
        None => create_job(tx, new_id, JobKind::Translate, scope).map(|()| new_id.to_string()),
    }
}

/// Total spent on this book so far, in millionths of a dollar.
pub fn spent(db: &Connection) -> Result<i64> {
    Ok(db.query_row("SELECT coalesce(sum(cost_micros),0) FROM llm_calls", [], |r| r.get(0))?)
}

// ---------------------------------------------------------------- questions

pub struct NewQuestion {
    pub entry_id: String,
    pub kind: QuestionKind,
    pub options: Vec<String>,
    pub best_guess: String,
}

pub fn add_question(tx: &Transaction, chapter: &str, q: &NewQuestion) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO reader_questions(chapter_id,entry_id,kind,options,best_guess,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![chapter, q.entry_id, q.kind.as_str(), text(&q.options), q.best_guess, now()],
    )?;
    Ok(())
}

pub fn open_questions(db: &Connection) -> Result<Vec<(i64, NewQuestion)>> {
    let mut q =
        db.prepare("SELECT id,entry_id,kind,options,best_guess FROM reader_questions WHERE state='open' ORDER BY id")?;
    let rows = q.query_map([], |r| {
        let kind = parse(&r.get::<_, String>(2)?)?;
        let options = json(&r.get::<_, String>(3)?)?;
        Ok((r.get(0)?, NewQuestion { entry_id: r.get(1)?, kind, options, best_guess: r.get(4)? }))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// An answer is a human decision, so it approves the entry it is about.
pub fn answer_question(tx: &Transaction, id: i64, answer: &str) -> Result<()> {
    let (entry, kind): (String, String) = tx
        .query_row("SELECT entry_id,kind FROM reader_questions WHERE id=?1 AND state='open'", [id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("question {id}")))?;
    let column = match parse::<QuestionKind>(&kind)? {
        QuestionKind::Pronouns => "pronouns",
        QuestionKind::SpeechStyle => "speech_style",
        QuestionKind::Spelling | QuestionKind::TermChoice => "target_term",
    };
    let changed = tx.execute(
        &format!("UPDATE lorebook_entries SET {column}=?1 WHERE id=?2 AND {column} IS NOT ?1"),
        [answer, &entry],
    )?;
    tx.execute("UPDATE reader_questions SET state='answered', answer=?1 WHERE id=?2", params![answer, id])?;
    // A new spelling is handled by renaming. Anything else needs a new translation
    // of the text that mentions this person.
    if changed == 1 && column != "target_term" {
        tx.execute(
            "UPDATE chunks SET stale_reason='lore_changed' WHERE status<>'pending' AND id IN (
               SELECT p.chunk_id FROM paragraphs p JOIN lorebook_entries l ON l.id=?1
               WHERE p.translated_text IS NOT NULL AND instr(p.source_text, l.source_term)>0)",
            [&entry],
        )?;
    }
    review_lore(tx, &entry, true)
}

// ---------------------------------------------------------------- views for the app

/// Choices kept with the book, such as the spending limit.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct BookSettings {
    pub view: Option<ViewMode>,
    pub spending_limit_micros: Option<i64>,
    /// Off: only stay a few chapters ahead of the person reading.
    pub whole_book: bool,
    /// Translate only while the provider is cheaper.
    pub off_peak: bool,
    /// Number of the furthest chapter the person has reached.
    pub place: u32,
    /// The passage at the top of the page when the person last read.
    pub at: Option<String>,
}

/// How many chapters are kept ready after the one being read.
pub const CHAPTERS_AHEAD: u32 = 2;

/// The last chapter to translate for now. `None` means up to the end of the book.
pub fn translate_through(db: &Connection) -> Result<Option<u32>> {
    let s = settings(db)?;
    if s.whole_book {
        return Ok(None);
    }
    let (through, last): (u32, u32) = db.query_row(
        "WITH story AS (SELECT ordinal FROM chapters WHERE ordinal>0 AND left_out IS NULL),
           here AS (SELECT max(?1, coalesce(min(ordinal),1)) AS place FROM story)
         SELECT coalesce((SELECT max(ordinal) FROM (SELECT ordinal FROM story WHERE ordinal>place ORDER BY ordinal LIMIT ?2)), place),
           coalesce((SELECT max(ordinal) FROM story), 0) FROM here",
        params![s.place, CHAPTERS_AHEAD],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok((through < last).then_some(through))
}

pub fn set_place(tx: &Transaction, paragraph: &str) -> Result<()> {
    find_paragraph(tx, paragraph)?;
    let mut s = settings(tx)?;
    s.at = Some(paragraph.into());
    save_settings(tx, &s)
}

/// The title of the chapter the person was reading.
pub fn reading(db: &Connection) -> Result<Option<String>> {
    let Some(at) = settings(db)?.at else { return Ok(None) };
    let found: Option<(u32, Option<String>, Option<String>)> = db
        .query_row(
            "SELECT c.ordinal,c.source_title,
               (SELECT translated_text FROM paragraphs h WHERE h.chapter_id=c.id AND h.kind='heading' ORDER BY h.ordinal LIMIT 1)
             FROM chapters c JOIN paragraphs p ON p.chapter_id=c.id WHERE p.id=?1",
            [at],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(found
        .map(|(n, original, english)| english.map(|t| plain_text(&t)).or(original).unwrap_or(format!("Section {n}"))))
}

pub struct ParagraphPlace {
    pub chapter: String,
    pub id: String,
    pub doc_path: String,
    pub span: Range<usize>,
    pub left_out: bool,
}

/// Where the text of the story sits in the book's pages, in reading order.
pub fn paragraph_places(db: &Connection) -> Result<Vec<ParagraphPlace>> {
    let mut q = db.prepare(
        "SELECT c.id,p.id,p.doc_path,p.byte_start,p.byte_end,c.left_out IS NOT NULL FROM paragraphs p JOIN chapters c ON c.id=p.chapter_id
         WHERE c.ordinal>0 ORDER BY c.ordinal,p.ordinal",
    )?;
    let rows = q.query_map([], |r| {
        let span = r.get::<_, i64>(3)? as usize..r.get::<_, i64>(4)? as usize;
        Ok(ParagraphPlace { chapter: r.get(0)?, id: r.get(1)?, doc_path: r.get(2)?, span, left_out: r.get(5)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether something is still to be translated from the start of the story to here.
fn pending_up_to(db: &Connection, ordinal: u32) -> Result<bool> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM chunks WHERE status='pending' AND {TRANSLATED}
           AND (SELECT ordinal FROM chapters WHERE id=chapter_id) BETWEEN 1 AND ?1)"
    );
    Ok(db.query_row(&sql, [ordinal], |r| r.get(0))?)
}

pub fn chapter_pending(db: &Connection, chapter: &str) -> Result<bool> {
    let sql = "SELECT EXISTS(SELECT 1 FROM chunks WHERE chapter_id=?1 AND status='pending')";
    Ok(db.query_row(sql, [chapter], |r| r.get(0))?)
}

/// Whether a run would find something to translate now.
pub fn pending_ahead(db: &Connection) -> Result<bool> {
    match translate_through(db)? {
        Some(through) => pending_up_to(db, through),
        None => {
            let sql = format!("SELECT EXISTS(SELECT 1 FROM chunks WHERE status='pending' AND {TRANSLATED})");
            Ok(db.query_row(&sql, [], |r| r.get(0))?)
        }
    }
}

/// Remembers that the person opened this chapter. Without `jump`, a chapter far
/// past the translated ones does not count, because everything up to it would be
/// translated. That it is translated itself says nothing: it may be a page from the
/// end of the book that they asked for. Returns whether they got further.
pub fn read_to(tx: &Transaction, chapter: &str, jump: bool) -> Result<bool> {
    let (ordinal, left_out): (u32, bool) =
        tx.query_row("SELECT ordinal,left_out IS NOT NULL FROM chapters WHERE id=?1", [chapter], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    // Somebody may look at the last page of a book long before they get there.
    if left_out {
        return Ok(false);
    }
    let mut s = settings(tx)?;
    let near = translate_through(tx)?.is_none_or(|t| ordinal <= t);
    if ordinal <= s.place.max(1) || !(jump || near || !pending_up_to(tx, ordinal)?) {
        return Ok(false);
    }
    s.place = ordinal;
    save_settings(tx, &s)?;
    Ok(true)
}

pub fn settings(db: &Connection) -> Result<BookSettings> {
    Ok(db.query_row("SELECT settings FROM projects", [], |r| json(&r.get::<_, String>(0)?))?)
}

pub fn save_settings(tx: &Transaction, s: &BookSettings) -> Result<()> {
    tx.execute("UPDATE projects SET settings=?1", [text(s)])?;
    Ok(())
}

/// The chapters a reader sees.
pub fn chapter_nodes(db: &Connection) -> Result<Vec<ChapterNode>> {
    let mut all = chapter_tree(db)?;
    all.retain(|c| c.ordinal > 0);
    Ok(all)
}

/// Every chapter with its parts. Chapter 0 holds the titles and contents labels.
pub fn chapter_tree(db: &Connection) -> Result<Vec<ChapterNode>> {
    let mut chunks: BTreeMap<String, Vec<ChunkNode>> = BTreeMap::new();
    let mut q = db.prepare(
        "SELECT c.chapter_id,c.id,c.ordinal,c.status,c.critic_state,c.stale_reason IS NOT NULL,
           coalesce(n.open,0)
         FROM chunks c LEFT JOIN (
           SELECT r.chunk_id, count(*) open FROM qa_issues i JOIN qa_reports r ON r.id=i.report_id
           WHERE i.resolution='open' AND i.severity='major' GROUP BY r.chunk_id) n ON n.chunk_id=c.id
         ORDER BY c.chapter_id,c.ordinal",
    )?;
    let rows = q.query_map([], |r| {
        let node = ChunkNode {
            id: r.get(1)?,
            ordinal: r.get(2)?,
            status: parse(&r.get::<_, String>(3)?)?,
            critic_state: parse(&r.get::<_, String>(4)?)?,
            stale: r.get(5)?,
            clean: false,
            open_issues: r.get(6)?,
        };
        Ok((r.get::<_, String>(0)?, node))
    })?;
    let clean: std::collections::BTreeSet<String> = crate::editor::clean(db, None)?.into_iter().collect();
    for row in rows {
        let (chapter, mut node) = row?;
        node.clean = clean.contains(&node.id);
        chunks.entry(chapter).or_default().push(node);
    }
    // Before version 8, chapters that a person excluded kept no text. They are not shown.
    let mut q = db.prepare(
        "SELECT id,ordinal,source_title,
           (SELECT translated_text FROM paragraphs p WHERE p.chapter_id=c.id AND kind='heading' ORDER BY ordinal LIMIT 1),
           left_out
         FROM chapters c WHERE EXISTS(SELECT 1 FROM paragraphs p WHERE p.chapter_id=c.id) ORDER BY ordinal",
    )?;
    let rows = q.query_map([], |r| {
        let id: String = r.get(0)?;
        let left_out: Option<LeftOut> = r.get::<_, Option<String>>(4)?.map(|l| parse(&l)).transpose()?;
        // A page that is being translated on request counts only once it is done.
        let chunks = chunks.remove(&id).filter(|_| left_out.is_none()).unwrap_or_default();
        Ok(ChapterNode {
            chunks,
            left_out,
            id,
            ordinal: r.get(1)?,
            title: r.get(2)?,
            translated_title: r.get::<_, Option<String>>(3)?.filter(|_| left_out.is_none()).map(|t| plain_text(&t)),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn find_paragraph(db: &Connection, id: &str) -> Result<ParagraphRow> {
    db.query_row(&format!("{PARAGRAPH} WHERE id=?1"), [id], paragraph)
        .optional()?
        .ok_or_else(|| StoreError::NotFound(id.into()))
}

pub type UnfinishedJob = (String, JobState, Option<PauseReason>, Option<ErrorCode>);

/// The most recent translation job, unless it finished.
pub fn unfinished_job(db: &Connection) -> Result<Option<UnfinishedJob>> {
    let row = db
        .query_row(
            "SELECT id,state,pause_reason,error_code FROM jobs WHERE kind='translate' ORDER BY created_at DESC LIMIT 1",
            [],
            |r| {
                let state: JobState = parse(&r.get::<_, String>(1)?)?;
                let pause = r.get::<_, Option<String>>(2)?.map(|p| json(&format!("\"{p}\""))).transpose()?;
                let error = r.get::<_, Option<String>>(3)?.map(|e| parse(&e)).transpose()?;
                Ok((r.get(0)?, state, pause, error))
            },
        )
        .optional()?;
    Ok(row.filter(|r| matches!(r.1, JobState::Running | JobState::Paused | JobState::Interrupted)))
}

/// Stores what a reader reported. Returns how often this kind was reported before.
pub fn add_note(tx: &Transaction, paragraph: &str, category: NoteCategory, body: &str) -> Result<()> {
    tx.execute(
        "INSERT INTO review_comments(chunk_id,paragraph_id,category,body,state,created_at)
         SELECT chunk_id,id,?1,?2,'applied',?3 FROM paragraphs WHERE id=?4 AND chunk_id IS NOT NULL",
        params![category.as_str(), body, now(), paragraph],
    )?;
    Ok(())
}

/// Versions of one paragraph, newest first.
pub fn history(db: &Connection, paragraph: &str) -> Result<Vec<ParagraphVersion>> {
    let mut q =
        db.prepare("SELECT id,text,origin,created_at FROM paragraph_versions WHERE paragraph_id=?1 ORDER BY id DESC")?;
    let rows = q.query_map([paragraph], |r| {
        Ok(ParagraphVersion {
            id: r.get(0)?,
            text: r.get(1)?,
            origin: parse(&r.get::<_, String>(2)?)?,
            created_at: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Going back to an earlier text is a person's decision, so it is locked like an edit.
pub fn restore_version(tx: &Transaction, version: u32) -> Result<String> {
    let (id, text, revision): (String, String, u32) = tx
        .query_row(
            "SELECT p.id,v.text,p.revision FROM paragraph_versions v JOIN paragraphs p ON p.id=v.paragraph_id WHERE v.id=?1",
            [version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("version {version}")))?;
    save_human_text(tx, &id, &text, revision)?;
    Ok(id)
}

/// Sets how a term is written from now on. Used after a rename.
pub fn set_target(tx: &Transaction, entry: &str, target: &str) -> Result<()> {
    tx.execute(
        "UPDATE lorebook_entries SET target_term=?1, status='approved', revision=revision+1, updated_at=?2 WHERE id=?3",
        params![target, now(), entry],
    )?;
    tx.execute(
        "UPDATE reader_questions SET state='answered', answer=?1 WHERE entry_id=?2 AND kind<>'pronouns' AND state='open'",
        [target, entry],
    )?;
    Ok(())
}

pub fn dismiss_question(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("UPDATE reader_questions SET state='dismissed' WHERE id=?1 AND state='open'", [id])?;
    Ok(())
}
