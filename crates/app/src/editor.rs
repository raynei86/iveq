//! The Editor view: rows to check and correct, approval, glossary and summaries.

use crate::{App, Fail, Open, Pick, books, new_id};
use iveq_pipeline::{Engine, Outcome, lore};
use iveq_store::{Store, annotations, editor, repo};
use iveq_types::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const PAGE: usize = 100;
/// About as many as a part has.
const MOST_AGAIN: usize = 40;
const MAX_IMPORT: u64 = 5 * 1024 * 1024;
const MAX_ENTRIES: usize = 10_000;

/// The file format in design section 2.5.
#[derive(Serialize, Deserialize)]
struct LoreFile {
    format: String,
    version: u32,
    source_lang: String,
    target_lang: String,
    entries: Vec<LoreItem>,
}

#[derive(Serialize, Deserialize)]
struct LoreItem {
    #[serde(rename = "type")]
    entry_type: LoreType,
    source_term: String,
    target_term: Option<String>,
    #[serde(default)]
    aliases: Vec<String>,
    pronouns: Option<String>,
    speech_style: Option<String>,
    notes: Option<String>,
    match_mode: Option<MatchMode>,
    /// Written for the reader's information. Imported entries always need a review.
    #[serde(default = "pending")]
    status: LoreStatus,
}

fn pending() -> LoreStatus {
    LoreStatus::PendingReview
}

fn invalid(message: &str) -> Fail {
    Fail::new(ErrorCode::InvalidInput, message)
}
fn conflict() -> Fail {
    Fail::new(ErrorCode::RevisionConflict, "This was changed in the meantime.")
}

/// Emptied even if the window stops waiting for the answer.
struct Retrying(App);

impl Drop for Retrying {
    fn drop(&mut self) {
        *self.0.s.retrying.lock().unwrap() = None;
        self.0.s.ended.notify_waiters();
    }
}

fn not_now(outcome: Outcome) -> Fail {
    match outcome {
        Outcome::Paused(_, Some(ErrorCode::BudgetReached)) => {
            Fail::new(ErrorCode::BudgetReached, "Your spending limit for this book was reached.")
        }
        Outcome::Paused(_, code) => {
            Fail::new(code.unwrap_or(ErrorCode::Internal), "The provider could not do this right now.")
        }
        _ => Fail::new(ErrorCode::InvalidInput, "Stopped."),
    }
}

fn tidy(s: Option<String>) -> Option<String> {
    s.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|s| !s.is_empty())
}

/// Trims every field and refuses what could not be used.
fn check(mut e: LoreEntry) -> Result<LoreEntry, Fail> {
    e.source_term = tidy(Some(e.source_term)).unwrap_or_default();
    e.target_term = tidy(e.target_term);
    e.pronouns = tidy(e.pronouns);
    e.speech_style = tidy(e.speech_style);
    e.notes = tidy(e.notes);
    e.aliases = e.aliases.into_iter().filter_map(|a| tidy(Some(a))).filter(|a| *a != e.source_term).collect();
    e.aliases.sort();
    e.aliases.dedup();
    let fields = [&e.target_term, &e.pronouns, &e.speech_style, &e.notes];
    let all = || fields.iter().filter_map(|f| f.as_deref()).chain([e.source_term.as_str()]);
    if e.source_term.is_empty() {
        return Err(invalid("Please enter the original term."));
    }
    if all().chain(e.aliases.iter().map(String::as_str)).any(|s| s.chars().count() > 500) || e.aliases.len() > 50 {
        return Err(invalid("This text is too long."));
    }
    if all().any(|s| !pieces(s).iter().all(|p| matches!(p, Piece::Text(_)))) {
        return Err(invalid("Terms cannot contain formatting marks."));
    }
    if e.status == LoreStatus::Approved && e.target_term.is_none() && e.entry_type != LoreType::StyleRule {
        return Err(invalid("Please enter the translation."));
    }
    Ok(e)
}

/// An entry in use that covers the same term.
fn same_term<'a>(all: &'a [LoreEntry], e: &LoreEntry) -> Option<&'a LoreEntry> {
    let term = lore::normalize(&e.source_term);
    all.iter().find(|l| {
        l.id != e.id
            && l.status != LoreStatus::Rejected
            && l.supersedes_id.is_none()
            && l.entry_type != LoreType::StyleRule
            && e.entry_type != LoreType::StyleRule
            && lore::normalize(&l.source_term) == term
    })
}

impl App {
    pub(crate) fn touched(&self, book: &Open, paragraph: &str) -> Result<ParagraphView, Fail> {
        let row = book.store.read(|db| repo::find_paragraph(db, paragraph))?;
        let changed = AppEvent::ParagraphChanged { paragraph_id: paragraph.into(), revision: row.revision };
        self.emit(&book.id, changed);
        if let Some(chunk) = row.chunk_id {
            self.chunk_touched(book, &chunk)?;
        }
        let chapter = paragraph.split('_').next().unwrap_or_default();
        let parts = book.store.read(|db| editor::chapter_view(db, chapter))?;
        let found = parts.into_iter().flat_map(|c| c.paragraphs).find(|p| p.id == paragraph);
        found.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This passage does not exist."))
    }

    fn chunk_touched(&self, book: &Open, chunk: &str) -> Result<(), Fail> {
        let (status, critic_state, open_issues) = book.store.read(|db| repo::chunk_state(db, chunk))?;
        self.emit(&book.id, AppEvent::ChunkChanged { chunk_id: chunk.into(), status, critic_state, open_issues });
        Ok(())
    }

    pub(crate) fn lore_touched(&self, book: &Open) -> Result<(), Fail> {
        let (all, open) = book.store.read(|db| Ok((repo::lore(db)?, repo::open_questions(db)?.len())))?;
        let pending = all.iter().filter(|l| l.status == LoreStatus::PendingReview).count();
        self.emit(&book.id, AppEvent::LoreChanged { pending_count: pending as u32 });
        self.emit(&book.id, AppEvent::QuestionsChanged { open_count: open as u32 });
        Ok(())
    }

    // ------------------------------------------------------------ text

    pub(crate) fn chapter_tree(&self) -> Result<Vec<ChapterNode>, Fail> {
        Ok(self.current()?.store.read(repo::chapter_tree)?)
    }

    pub(crate) async fn bookmark_set(&self, id: String, on: bool) -> Result<(), Fail> {
        let book = self.current()?;
        let paragraph = id.clone();
        book.store.write(move |tx| editor::set_bookmark(tx, &paragraph, on)).await?;
        self.touched(&book, &id).map(|_| ())
    }

    pub(crate) fn bookmark_list(&self) -> Result<Vec<Bookmark>, Fail> {
        Ok(self.current()?.store.read(editor::bookmarks)?)
    }

    pub(crate) fn tokens_validate(&self, id: String, text: String) -> Result<Vec<TokenIssue>, Fail> {
        let p = self.current()?.store.read(|db| repo::find_paragraph(db, &id))?;
        Ok(validate(&p.source_text, &text))
    }

    pub(crate) async fn paragraph_save(&self, id: String, text: String, expected: u32) -> Result<ParagraphView, Fail> {
        let book = self.current()?;
        let p = book.store.read(|db| repo::find_paragraph(db, &id))?;
        // Control characters are not allowed in EPUB files.
        let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        if plain_text(&text).trim().is_empty() && !plain_text(&p.source_text).trim().is_empty() {
            return Err(invalid("A passage cannot be empty."));
        }
        let issues = validate(&p.source_text, &text);
        if !issues.is_empty() {
            let mut f = Fail::new(ErrorCode::TokensInvalid, "Some formatting is missing or damaged.");
            f.0.details = Some(serde_json::json!(issues));
            return Err(f);
        }
        let (paragraph, current) = (id.clone(), p.translated == Some(text.clone()));
        if p.revision != expected {
            return Err(conflict());
        }
        // Saving without a change must not lock the passage or undo its approval.
        if !current && !book.store.write(move |tx| repo::save_human_text(tx, &paragraph, &text, expected)).await? {
            return Err(conflict());
        }
        self.touched(&book, &id)
    }

    pub(crate) async fn issue_accept(&self, id: u32) -> Result<ParagraphView, Fail> {
        let book = self.current()?;
        match book.store.write(move |tx| editor::accept_issue(tx, id)).await? {
            Some(paragraph) => self.touched(&book, &paragraph),
            None => Err(conflict()),
        }
    }

    pub(crate) async fn issue_dismiss(&self, id: u32) -> Result<(), Fail> {
        let book = self.current()?;
        let paragraph = book.store.write(move |tx| editor::dismiss_issue(tx, id)).await?;
        self.touched(&book, &paragraph).map(|_| ())
    }

    fn comment_text(body: String) -> Result<String, Fail> {
        let body: String = body.trim().chars().take(1000).collect();
        if body.is_empty() { Err(invalid("Please write what should change.")) } else { Ok(body) }
    }

    pub(crate) async fn comment_add(
        &self,
        paragraph: String,
        category: NoteCategory,
        body: String,
    ) -> Result<ReviewComment, Fail> {
        let (book, body) = (self.current()?, Self::comment_text(body)?);
        let id = paragraph.clone();
        let c = book.store.write(move |tx| editor::add_comment(tx, &id, category, &body)).await?;
        self.touched(&book, &paragraph)?;
        Ok(c)
    }

    pub(crate) async fn comment_update(&self, id: u32, body: String) -> Result<(), Fail> {
        let body = Self::comment_text(body)?;
        Ok(self.current()?.store.write(move |tx| editor::update_comment(tx, id, &body)).await?)
    }

    pub(crate) async fn comment_delete(&self, id: u32) -> Result<(), Fail> {
        Ok(self.current()?.store.write(move |tx| editor::delete_comment(tx, id)).await?)
    }

    pub(crate) async fn reading_change(&self, id: u32, reading: String) -> Result<(), Fail> {
        let reading = reading.split_whitespace().collect::<Vec<_>>().join(" ");
        if reading.is_empty() || reading.chars().count() > 40 {
            return Err(invalid("A reading has 1 to 40 characters."));
        }
        Ok(self.current()?.store.write(move |tx| annotations::change(tx, id, &reading)).await?)
    }

    pub(crate) async fn reading_remove(&self, id: u32) -> Result<(), Fail> {
        Ok(self.current()?.store.write(move |tx| annotations::remove(tx, id)).await?)
    }

    fn note_text(body: &str) -> Result<String, Fail> {
        let body = body.trim();
        if body.is_empty() || body.chars().count() > 2000 {
            return Err(invalid("A note has 1 to 2,000 characters."));
        }
        Ok(body.into())
    }

    pub(crate) async fn note_add(
        &self,
        paragraph: String,
        words: String,
        body: String,
    ) -> Result<TranslatorNote, Fail> {
        let (body, words) = (Self::note_text(&body)?, words.trim().to_string());
        let added = self.current()?.store.write(move |tx| annotations::add_note(tx, &paragraph, &words, &body)).await?;
        added.ok_or_else(|| invalid("These words do not stand together in the translation."))
    }

    pub(crate) async fn note_change(&self, id: u32, body: String) -> Result<(), Fail> {
        let body = Self::note_text(&body)?;
        Ok(self.current()?.store.write(move |tx| annotations::change_note(tx, id, &body)).await?)
    }

    pub(crate) async fn note_remove(&self, id: u32) -> Result<(), Fail> {
        Ok(self.current()?.store.write(move |tx| annotations::remove_note(tx, id)).await?)
    }

    // ------------------------------------------------------------ parts

    /// Translates parts again, taking open comments into account. Each part is
    /// saved as soon as it is done. Returns how many passages changed.
    pub(crate) async fn chunk_retry(&self, chunks: Vec<String>) -> Result<u32, Fail> {
        let (_, engine, _slot) = self.retry_engine().await?;
        Ok(engine.retry(&chunks).await?.map_err(not_now)? as u32)
    }

    /// Translates a page that was left out. `false` if the person stopped it.
    pub(crate) async fn page_translate(&self, chapter: String) -> Result<bool, Fail> {
        if self.current()?.store.read(|db| repo::chapter(db, &chapter))?.1.is_none() {
            return Err(invalid("This page is already part of the translation."));
        }
        let (_, engine, _slot) = self.retry_engine().await?;
        match engine.translate_page(&chapter).await? {
            Ok(()) => Ok(true),
            Err(Outcome::Cancelled) => Ok(false),
            Err(Outcome::Finished { .. }) => {
                let text = "Some of this page could not be translated. Try again, or choose another model.";
                Err(Fail::new(ErrorCode::Internal, text))
            }
            Err(outcome) => Err(not_now(outcome)),
        }
    }

    /// New texts to compare and choose from, for whole passages or for some words in
    /// one. Passages without a new text are left out.
    pub(crate) async fn passage_redo(
        &self,
        passages: Vec<String>,
        marked: Option<MarkedWords>,
        wish: String,
    ) -> Result<Vec<NewText>, Fail> {
        if passages.len() > MOST_AGAIN {
            return Err(invalid("Please mark fewer passages at once."));
        }
        let wish: String = wish.trim().chars().take(1000).collect();
        let (book, engine, _slot) = self.retry_engine().await?;
        for id in &passages {
            let p = book.store.read(|db| repo::find_paragraph(db, id))?;
            // The words were counted in this version of the text.
            if marked.as_ref().is_some_and(|m| m.revision != p.revision) {
                return Err(conflict());
            }
            let waiting = |c: &String| book.store.read(|db| Ok(repo::chunk_state(db, c)?.0));
            let state = p.chunk_id.as_ref().map(waiting).transpose()?;
            if p.translated.is_none() && state != Some(ChunkStatus::QaFailedDeterministic) {
                return Err(Fail::new(ErrorCode::NotFound, "This passage has not been translated yet."));
            }
        }
        let done = match (&marked, passages.as_slice()) {
            (Some(m), [id]) => engine.redo_words(id, m, &wish).await?.map(|t| t.into_iter().collect()),
            (None, [_, ..]) => engine.redo_passages(&passages, &wish).await?,
            _ => return Err(invalid("Mark some words in the translation first.")),
        };
        done.map_err(not_now)
    }

    /// An engine for translating again on request, one at a time.
    async fn retry_engine(&self) -> Result<(Arc<Open>, Engine, Retrying), Fail> {
        let book = self.current()?;
        let settings = self.engine_settings(&book.store).await?;
        let stop = CancellationToken::new();
        {
            let mut slot = self.s.retrying.lock().unwrap();
            if slot.is_some() {
                return Err(Fail::new(ErrorCode::JobActive, "Another passage is still being translated again."));
            }
            *slot = Some(stop.clone());
        }
        let slot = Retrying(self.clone());
        let (app, name) = (self.clone(), book.id.clone());
        let engine = Engine::new(book.store.clone(), settings, stop, move |e| app.emit(&name, e));
        Ok((book, engine, slot))
    }

    pub(crate) fn chunk_retry_stop(&self) {
        if let Some(stop) = self.s.retrying.lock().unwrap().as_ref() {
            stop.cancel();
        }
    }

    /// Like `job_pause`, for passages being translated again.
    pub(crate) async fn chunk_retry_end(&self) {
        loop {
            let ended = self.s.ended.notified();
            tokio::pin!(ended);
            ended.as_mut().enable();
            match self.s.retrying.lock().unwrap().as_ref() {
                Some(stop) => stop.cancel(),
                None => return,
            }
            ended.await;
        }
    }

    pub(crate) async fn chunk_approve(&self, chunks: Vec<String>) -> Result<(), Fail> {
        let book = self.current()?;
        let ids = chunks.clone();
        book.store.write(move |tx| editor::approve(tx, &ids, ApprovedVia::Reviewed)).await?;
        chunks.iter().try_for_each(|id| self.chunk_touched(&book, id))
    }

    pub(crate) async fn chunk_unapprove(&self, chunk: String) -> Result<(), Fail> {
        let book = self.current()?;
        let id = chunk.clone();
        book.store.write(move |tx| editor::unapprove(tx, &id)).await?;
        self.chunk_touched(&book, &chunk)
    }

    /// Finding and approving happen in one step, so nothing can change in between.
    pub(crate) async fn chunk_approve_clean(&self, chapter: Option<String>) -> Result<u32, Fail> {
        let book = self.current()?;
        let done = book.store.write(move |tx| {
            let ids = editor::clean(tx, chapter.as_deref())?;
            editor::approve(tx, &ids, ApprovedVia::Bulk)?;
            Ok(ids)
        });
        let done = done.await?;
        // One message is enough for the window to look again.
        if let Some(id) = done.first() {
            self.chunk_touched(&book, id)?;
        }
        Ok(done.len() as u32)
    }

    // ------------------------------------------------------------ glossary

    pub(crate) fn lore_list(&self, f: LoreFilter) -> Result<LorePage, Fail> {
        let mut entries = self.current()?.store.read(repo::lore)?;
        let query = lore::normalize(f.query.as_deref().unwrap_or("").trim());
        entries.retain(|e| {
            let texts = [Some(&e.source_term), e.target_term.as_ref()].into_iter().flatten().chain(&e.aliases);
            f.status.is_none_or(|s| s == e.status)
                && f.entry_type.is_none_or(|t| t == e.entry_type)
                && (query.is_empty() || { texts }.any(|t| lore::normalize(t).contains(&query)))
        });
        // What needs a decision comes first.
        let rank = |s| [LoreStatus::PendingReview, LoreStatus::Approved].iter().position(|x| *x == s).unwrap_or(2);
        entries.sort_by_cached_key(|e| {
            (rank(e.status), e.target_term.as_deref().unwrap_or("").to_lowercase(), e.id.clone())
        });
        let total = entries.len() as u32;
        let entries = entries.into_iter().skip(f.page as usize * PAGE).take(PAGE).collect();
        Ok(LorePage { entries, total })
    }

    fn lore_entry(store: &Store, id: &str) -> Result<LoreEntry, Fail> {
        let found = store.read(repo::lore)?.into_iter().find(|l| l.id == id);
        found.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This term is no longer in the glossary."))
    }

    pub(crate) async fn lore_upsert(&self, entry: LoreEntry, expected: u32) -> Result<LoreEntry, Fail> {
        let book = self.current()?;
        let mut e = check(entry)?;
        let all = book.store.read(repo::lore)?;
        let old = if e.id.is_empty() {
            (e.id, e.origin, e.evidence_paragraph_id) = (new_id("lore"), LoreOrigin::Human, None);
            None
        } else {
            let old = Self::lore_entry(&book.store, &e.id)?;
            // These describe where the entry came from and cannot be edited.
            e.origin = old.origin;
            e.supersedes_id = old.supersedes_id.clone();
            Some(old)
        };
        if e.supersedes_id.is_none() && e.status != LoreStatus::Rejected && same_term(&all, &e).is_some() {
            return Err(invalid("This term is already in the glossary."));
        }
        if e.supersedes_id.is_some() && old.as_ref().is_some_and(|o| o.status != e.status) {
            return Err(invalid("Please approve or reject this suggestion."));
        }
        let rules = |x: &LoreEntry| {
            let used = x.status == LoreStatus::Approved;
            (used, x.source_term.clone(), x.target_term.clone(), x.pronouns.clone(), x.speech_style.clone())
        };
        let before = old.as_ref().map(rules);
        let mut outdated = vec![];
        if before.as_ref() != Some(&rules(&e)) && (e.status == LoreStatus::Approved || before.is_some_and(|b| b.0)) {
            outdated = lore::impact(&book.store, &e)?;
            if let Some(old) = &old {
                outdated.extend(lore::impact(&book.store, old)?);
            }
        }
        let (id, saved) = (e.id.clone(), e);
        let expected = old.map(|_| expected);
        let ok = book.store.write(move |tx| {
            let ok = editor::save_lore(tx, &saved, expected)?;
            if ok {
                editor::mark_stale(tx, &outdated)?;
            }
            Ok(ok)
        });
        if !ok.await? {
            return Err(conflict());
        }
        self.lore_touched(&book)?;
        Self::lore_entry(&book.store, &id)
    }

    pub(crate) async fn lore_review(&self, ids: Vec<String>, decision: String) -> Result<(), Fail> {
        let approve = match decision.as_str() {
            "approve" => true,
            "reject" => false,
            _ => return Err(invalid("Unknown decision.")),
        };
        let book = self.current()?;
        for id in &ids {
            let e = Self::lore_entry(&book.store, id)?;
            if approve {
                check(LoreEntry { status: LoreStatus::Approved, ..e })?;
            }
        }
        book.store
            .write(move |tx| {
                for id in &ids {
                    repo::review_lore(tx, id, approve)?;
                    editor::close_questions(tx, id)?;
                }
                Ok(())
            })
            .await?;
        self.lore_touched(&book)
    }

    pub(crate) async fn lore_delete(&self, id: String) -> Result<(), Fail> {
        let book = self.current()?;
        book.store.write(move |tx| editor::delete_lore(tx, &id)).await?;
        self.lore_touched(&book)
    }

    pub(crate) fn lore_impact(&self, id: String) -> Result<Vec<String>, Fail> {
        let book = self.current()?;
        Ok(lore::impact(&book.store, &Self::lore_entry(&book.store, &id)?)?)
    }

    pub(crate) async fn lore_import(&self) -> Result<Option<LoreImportPreview>, Fail> {
        let book = self.current()?;
        let Some(path) = self.s.host.pick_open(Pick::Glossary).await else { return Ok(None) };
        if std::fs::metadata(&path)?.len() > MAX_IMPORT {
            return Err(Fail::new(ErrorCode::UnsupportedFile, "This file is too large."));
        }
        let bytes = std::fs::read(&path)?;
        let wrong = || Fail::new(ErrorCode::UnsupportedFile, "This is not an iveq glossary.");
        let file: LoreFile = serde_json::from_slice(&bytes).map_err(|_| wrong())?;
        if file.format != "novel-lorebook" || file.entries.len() > MAX_ENTRIES {
            return Err(wrong());
        }
        if file.version > 1 {
            return Err(Fail::new(ErrorCode::ProjectTooNew, "This glossary was made by a newer version of iveq."));
        }
        let (info, known) = book.store.read(|db| Ok((repo::book(db)?, repo::lore(db)?)))?;
        let (mut entries, mut warnings, mut conflicts, mut skipped) = (Vec::new(), Vec::new(), 0, (0, 0));
        if file.source_lang != info.source_lang.as_str() {
            warnings.push("This glossary was made for a book in another language.".into());
        }
        if file.target_lang != info.target_lang.as_str() {
            let name = info.target_lang.name();
            warnings
                .push(format!("The translations in this glossary are not in {name}, like this book. Check each one."));
        }
        for i in file.entries {
            let e = LoreEntry {
                id: new_id("lore"),
                entry_type: i.entry_type,
                source_term: i.source_term,
                target_term: i.target_term,
                aliases: i.aliases,
                pronouns: i.pronouns,
                speech_style: i.speech_style,
                notes: i.notes,
                match_mode: i.match_mode.unwrap_or(MatchMode::Auto),
                status: LoreStatus::Approved,
                supersedes_id: None,
                origin: LoreOrigin::Import,
                evidence_paragraph_id: None,
                revision: 0,
            };
            // Checked as strictly as an approved entry, but it still needs a decision.
            let Ok(mut e) = check(e) else {
                skipped.0 += 1;
                continue;
            };
            e.status = LoreStatus::PendingReview;
            if i.status == LoreStatus::Rejected || same_term(&entries, &e).is_some() {
                skipped.1 += 1;
                continue;
            }
            if let Some(old) = same_term(&known, &e) {
                let same = |a: &LoreEntry| (a.target_term.clone(), a.pronouns.clone(), a.speech_style.clone());
                if same(old) == same(&e) || known.iter().any(|k| k.supersedes_id.as_ref() == Some(&old.id)) {
                    skipped.1 += 1;
                    continue;
                }
                e.supersedes_id = Some(old.id.clone());
                conflicts += 1;
            }
            entries.push(e);
        }
        if skipped.0 > 0 {
            warnings.push(format!("{} entries cannot be used and were left out.", skipped.0));
        }
        if skipped.1 > 0 {
            warnings.push(format!("{} entries are already here and were left out.", skipped.1));
        }
        let preview = LoreImportPreview { preview_id: new_id("terms"), entries, conflicts, warnings };
        *self.s.terms.lock().unwrap() = Some((book.id.clone(), preview.clone()));
        Ok(Some(preview))
    }

    pub(crate) async fn lore_import_commit(&self, preview: String, approve_all: bool) -> Result<u32, Fail> {
        let book = self.current()?;
        let held = self.s.terms.lock().unwrap().take().filter(|(b, p)| *b == book.id && p.preview_id == preview);
        let (_, p) = held.ok_or_else(|| Fail::new(ErrorCode::NotFound, "Please choose the file again."))?;
        let count = p.entries.len() as u32;
        let mut outdated = vec![];
        if approve_all {
            for e in &p.entries {
                outdated.extend(lore::impact(&book.store, e)?);
            }
        }
        book.store
            .write(move |tx| {
                for e in &p.entries {
                    repo::add_lore(tx, e)?;
                    if approve_all {
                        repo::review_lore(tx, &e.id, true)?;
                    }
                }
                editor::mark_stale(tx, &outdated)
            })
            .await?;
        self.lore_touched(&book)?;
        Ok(count)
    }

    pub(crate) async fn lore_export(&self) -> Result<Option<String>, Fail> {
        let book = self.current()?;
        let name = format!("{} glossary.json", books::file_name(&book.title()));
        let Some(path) = self.s.host.pick_save(name).await else { return Ok(None) };
        let (info, known) = book.store.read(|db| Ok((repo::book(db)?, repo::lore(db)?)))?;
        let entries = (known.into_iter())
            .filter(|e| e.status != LoreStatus::Rejected && e.supersedes_id.is_none())
            .map(|e| LoreItem {
                entry_type: e.entry_type,
                source_term: e.source_term,
                target_term: e.target_term,
                aliases: e.aliases,
                pronouns: e.pronouns,
                speech_style: e.speech_style,
                notes: e.notes,
                match_mode: Some(e.match_mode),
                status: e.status,
            })
            .collect();
        let file = LoreFile {
            format: "novel-lorebook".into(),
            version: 1,
            source_lang: info.source_lang.as_str().into(),
            target_lang: info.target_lang.as_str().into(),
            entries,
        };
        books::write_whole(&path, &serde_json::to_vec_pretty(&file).expect("plain data serializes"))?;
        Ok(Some(path.display().to_string()))
    }

    // ------------------------------------------------------------ summaries

    pub(crate) fn summary_get(&self, chapter: String) -> Result<SummaryView, Fail> {
        Ok(self.current()?.store.read(|db| editor::summary(db, &chapter))?)
    }

    pub(crate) async fn summary_set(&self, chapter: String, kind: SummaryKind, body: String) -> Result<(), Fail> {
        let body = body.trim().to_string();
        if body.is_empty() || body.chars().count() > 20_000 {
            return Err(invalid("Please enter a summary."));
        }
        let (book, id) = (self.current()?, chapter.clone());
        book.store.write(move |tx| repo::save_summary(tx, &id, kind, &body, true)).await?;
        self.emit(&book.id, AppEvent::SummaryChanged { chapter_id: chapter });
        Ok(())
    }
}
