//! The shelf, importing, and exporting.

use crate::{App, Fail, Open, Pick, covers, new_id};
use iveq_ingest::book::{Book, Chapter, TextRules, import_epub, import_html, import_text};
use iveq_pipeline::book::{ExportMode, blockers, export_book, save_new};
use iveq_store::{Store, StoreError, files, repo, verify_project};
use iveq_types::*;
use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
};

const MAX_FILE: u64 = 500 * 1024 * 1024;
/// Characters that fill about one line of the list.
const OPENING: usize = 60;

pub(crate) struct Import {
    path: PathBuf,
    /// Kept so that confirming does not read the file twice.
    book: Option<Book>,
}

pub(crate) fn read_book(path: &Path, rules: &TextRules) -> Result<Book, Fail> {
    if std::fs::metadata(path)?.len() > MAX_FILE {
        return Err(Fail::new(ErrorCode::UnsupportedFile, "This file is too large."));
    }
    let bytes = std::fs::read(path)?;
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
    Ok(match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "epub" => import_epub(bytes)?,
        "txt" | "text" => import_text(&bytes, &name, rules)?,
        "html" | "htm" | "xhtml" => import_html(bytes, &name, &|p| {
            // Only pictures beside the file or below it.
            let inside = Path::new(p).components().all(|c| matches!(c, Component::Normal(_)));
            inside.then(|| std::fs::read(folder.join(p)).ok())?
        })?,
        _ => return Err(Fail::new(ErrorCode::UnsupportedFile, "iveq opens EPUB, TXT and HTML files.")),
    })
}

/// The first words of a page, to recognise it by.
pub(crate) fn opening(c: &Chapter) -> String {
    let start = c.paragraphs.iter().take(OPENING).map(|p| plain_text(&p.block.source_text));
    let words = start.collect::<Vec<_>>().join(" ");
    words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(OPENING).collect()
}

pub(crate) async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f).await.expect("file work does not panic")
}

/// A file name that every system accepts.
pub(crate) fn file_name(title: &str) -> String {
    let clean: String =
        title.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let short: String = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(100).collect();
    let short = short.trim_matches(['.', ' ']);
    if short.is_empty() { "Book".into() } else { short.into() }
}

/// Writes beside the target first, so a failure never leaves half a file.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = path.with_extension(format!("{}.part", new_id("tmp")));
    let result = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

type Counts = ((SourceLang, TargetLang), (u32, u32), Option<String>, Option<JobView>);

/// What the shelf shows about a book.
fn counts(store: &Store) -> Result<Counts, StoreError> {
    let paused = paused_job(store)?;
    store.read(|db| {
        let b = repo::book(db)?;
        Ok(((b.source_lang, b.target_lang), repo::progress(db)?, repo::reading(db)?, paused))
    })
}

/// The last run, if it can go on. It is not running now.
fn paused_job(store: &Store) -> Result<Option<JobView>, StoreError> {
    store.read(|db| {
        let Some((id, state, pause_reason, error_code)) = repo::unfinished_job(db)? else { return Ok(None) };
        let policy = repo::settings(db)?.view.unwrap_or(ViewMode::Reader);
        let (done, total) = repo::progress(db)?;
        // A "running" row was left by a crash.
        let state = if state == JobState::Running { JobState::Interrupted } else { state };
        let kind = JobKind::Translate;
        Ok(Some(JobView { id, kind, state, policy, done, total, pause_reason, error_code, waiting_until: None }))
    })
}

fn look(path: &Path) -> Result<Counts, StoreError> {
    // Opening would make a new, empty file.
    if !path.exists() {
        return Err(StoreError::NotFound(path.display().to_string()));
    }
    counts(&Store::open(path)?)
}

fn problem(path: &Path, e: &StoreError) -> ShelfProblem {
    match e {
        StoreError::TooNew => ShelfProblem::TooNew,
        _ if !path.exists() => ShelfProblem::Missing,
        // An emptied file opens, but there is no book in it.
        e if e.damaged() || e.found_nothing() => ShelfProblem::Damaged,
        _ => ShelfProblem::Unreadable,
    }
}

fn can_restore(p: ShelfProblem) -> bool {
    matches!(p, ShelfProblem::Missing | ShelfProblem::Damaged)
}

impl App {
    pub(crate) fn book_path(&self, file: &str) -> PathBuf {
        self.s.folder.join("books").join(file)
    }

    pub(crate) fn library_list(&self) -> Result<Vec<ProjectCard>, Fail> {
        let open = self.s.open.lock().unwrap().clone();
        let running = self.s.running.lock().unwrap().as_ref().map(|r| (r.book.clone(), r.view.clone()));
        let mut out = Vec::new();
        for b in self.s.library.books()? {
            let path = self.book_path(&b.file);
            let known = [open.as_ref(), running.as_ref().map(|r| &r.0)].into_iter().flatten().find(|o| o.id == b.id);
            let read = known.map_or_else(|| look(&path), |o| counts(&o.store));
            let problem = read.as_ref().err().map(|e| problem(&path, e));
            // One damaged book must not hide the others.
            let unknown = ((SourceLang::Ja, TargetLang::En), (0, 0), None, None);
            let ((source_lang, target_lang), (done_chunks, total_chunks), reading, paused) = read.unwrap_or(unknown);
            let live = running.as_ref().filter(|(book, _)| book.id == b.id).map(|(_, view)| view.clone());
            out.push(ProjectCard {
                job: live.or(paused),
                id: b.id,
                title: b.title,
                source_lang,
                target_lang,
                done_chunks,
                total_chunks,
                last_opened_at: b.last_opened_at,
                reading,
                problem,
                backup_from: problem.filter(|p| can_restore(*p)).and_then(|_| Some(files::newest_backup(&path)?.1)),
            });
        }
        Ok(out)
    }

    pub(crate) fn project_open(&self, id: String) -> Result<ProjectOverview, Fail> {
        if let Ok(o) = self.current()
            && o.id == id
        {
            return self.overview(&o);
        }
        // A book that is being translated is open already, so its text and what is
        // known about it are shared with the run.
        if let Some(o) = self.running().filter(|o| o.id == id) {
            self.s.library.touch_book(&id)?;
            *self.s.open.lock().unwrap() = Some(o.clone());
            return self.overview(&o);
        }
        let shelved = self.s.library.books()?.into_iter().find(|b| b.id == id);
        let shelved = shelved.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This book is no longer on the shelf."))?;
        let path = self.book_path(&shelved.file);
        if !path.exists() {
            return Err(Fail::new(ErrorCode::NotFound, "This book's file is missing."));
        }
        let open = Arc::new(Open {
            id: id.clone(),
            store: Store::open(&path)?,
            title: shelved.title.into(),
            pictures: Default::default(),
            repeats: Default::default(),
        });
        self.s.library.touch_book(&id)?;
        *self.s.open.lock().unwrap() = Some(open.clone());
        self.overview(&open)
    }

    /// A running translation goes on in the background.
    pub(crate) fn project_close(&self) {
        *self.s.open.lock().unwrap() = None;
    }

    /// Changes the name on the shelf. The book itself keeps its title.
    pub(crate) fn project_rename(&self, id: String, title: String) -> Result<(), Fail> {
        let title = title.trim();
        if title.is_empty() || title.chars().count() > 300 {
            return Err(Fail::new(ErrorCode::InvalidInput, "Enter a name."));
        }
        self.s.library.rename_book(&id, title)?;
        for o in [self.current().ok(), self.running()].into_iter().flatten().filter(|o| o.id == id) {
            *o.title.lock().unwrap() = title.into();
        }
        Ok(())
    }

    pub(crate) async fn project_delete(&self, id: String) -> Result<(), Fail> {
        self.passage_ask_end().await;
        self.notes_end().await;
        self.chunk_retry_end().await;
        if self.current().is_ok_and(|o| o.id == id) {
            self.project_close();
        }
        if self.is_running(&id) {
            self.job_pause(None).await;
        }
        if let Some(b) = self.s.library.books()?.into_iter().find(|b| b.id == id) {
            // A cover being made now would be written after its book is gone.
            let _still = self.s.covers.lock().await;
            // On Windows a file cannot be deleted while a last read, or a virus scanner, has it open.
            let mut tries = 0;
            while let Err(e) = files::remove_book(&self.book_path(&b.file)) {
                tries += 1;
                if tries > 20 {
                    return Err(e.into());
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            self.s.library.remove_book(&id)?;
        }
        Ok(())
    }

    pub(crate) fn overview(&self, o: &Open) -> Result<ProjectOverview, Fail> {
        let live = self.s.running.lock().unwrap().as_ref().filter(|r| r.book.id == o.id).map(|r| r.view.clone());
        let paused = if live.is_some() { None } else { paused_job(&o.store)? };
        let view = o.store.read(|db| {
            let (info, settings, chapters) = (repo::book(db)?, repo::settings(db)?, repo::chapter_nodes(db)?);
            let pending = repo::lore(db)?.iter().filter(|l| l.status == LoreStatus::PendingReview).count();
            let policy = settings.view.unwrap_or(ViewMode::Reader);
            let failed =
                db.query_row("SELECT count(*) FROM chunks WHERE status='qa_failed_deterministic'", [], |r| r.get(0))?;
            Ok(ProjectOverview {
                id: o.id.clone(),
                title: o.title(),
                source_lang: info.source_lang,
                target_lang: info.target_lang,
                source_format: info.format,
                view: policy,
                chapters,
                open_questions: repo::open_questions(db)?.len() as u32,
                pending_lore: pending as u32,
                resumable_job: paused,
                spent_micros: repo::spent(db)?,
                spending_limit_micros: settings.spending_limit_micros,
                failed_chunks: failed,
                stale_chunks: repo::stale(db)?.len() as u32,
                whole_book: settings.whole_book,
                wait_for_off_peak: settings.off_peak,
                translate_through: repo::translate_through(db)?,
                place: settings.at,
            })
        })?;
        Ok(view)
    }

    pub(crate) async fn project_save_copy(&self) -> Result<Option<String>, Fail> {
        let book = self.current()?;
        let Some(path) = self.s.host.pick_save(format!("{}.iveq", file_name(&book.title()))).await else {
            return Ok(None);
        };
        let to = path.clone();
        blocking(move || {
            let part = to.with_extension(new_id("tmp"));
            book.store.save_copy(&part)?;
            std::fs::rename(&part, &to)?;
            Ok::<_, Fail>(())
        })
        .await?;
        *self.s.exported.lock().unwrap() = Some(path.clone());
        Ok(Some(path.display().to_string()))
    }

    pub(crate) async fn project_open_copy(&self) -> Result<Option<String>, Fail> {
        let Some(path) = self.s.host.pick_open(Pick::Project).await else { return Ok(None) };
        self.shelve_copy(path).await.map(Some)
    }

    /// Copies a saved book onto the shelf and returns its id.
    pub(crate) async fn shelve_copy(&self, path: PathBuf) -> Result<String, Fail> {
        let id = new_id("book");
        let file = format!("{id}.iveq");
        let to = self.book_path(&file);
        let title = blocking(move || {
            let check = || -> Result<String, Fail> {
                std::fs::copy(&path, &to)?;
                verify_project(&to)?;
                Ok(Store::open(&to)?.read(repo::book)?.title)
            };
            // Only our own copy is removed, never the file the person chose.
            check().inspect_err(|_| {
                for suffix in ["", "-wal", "-shm"] {
                    let _ = std::fs::remove_file(format!("{}{suffix}", to.display()));
                }
            })
        })
        .await?;
        self.s.library.add_book(&id, &file, &title)?;
        Ok(id)
    }

    /// Replaces a lost or damaged book with a copy: the one kept before an upgrade, or
    /// a file the person chooses. False if they changed their mind.
    pub(crate) async fn project_restore(&self, id: String, from_backup: bool) -> Result<bool, Fail> {
        let shelved = self.s.library.books()?.into_iter().find(|b| b.id == id);
        let shelved = shelved.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This book is no longer on the shelf."))?;
        let path = self.book_path(&shelved.file);
        let copy = if from_backup {
            let gone = || Fail::new(ErrorCode::NotFound, "There is no backup of this book.");
            files::newest_backup(&path).ok_or_else(gone)?.0
        } else {
            let Some(p) = self.s.host.pick_open(Pick::Project).await else { return Ok(false) };
            p
        };
        // Looked at only now: the dialog may have been open for a while.
        let lost = !self.current().is_ok_and(|o| o.id == id)
            && !self.is_running(&id)
            && look(&path).is_err_and(|e| can_restore(problem(&path, &e)));
        if !lost {
            return Err(Fail::new(ErrorCode::InvalidInput, "This book does not need to be restored."));
        }
        let _still = self.s.covers.lock().await;
        // The copy can have another cover.
        let _ = std::fs::remove_file(covers::kept_at(&path));
        match blocking(move || files::restore_book(&path, &copy, &shelved.title)).await? {
            None => Ok(true),
            Some(other) => {
                Err(Fail::new(ErrorCode::InvalidInput, format!("This is a copy of another book, “{other}”.")))
            }
        }
    }

    pub(crate) async fn ingest_pick_file(&self) -> Result<Option<IngestPreview>, Fail> {
        let Some(path) = self.s.host.pick_open(Pick::Novel).await else { return Ok(None) };
        self.preview_file(path).await.map(Some)
    }

    pub(crate) async fn preview_file(&self, path: PathBuf) -> Result<IngestPreview, Fail> {
        let from = path.clone();
        let book = blocking(move || read_book(&from, &TextRules::default())).await?;
        let chapters = (book.chapters.iter().skip(1))
            .map(|c| DetectedChapter {
                title: c.title.clone(),
                opening: opening(c),
                paragraphs: c.paragraphs.len() as u32,
                characters: c.paragraphs.iter().map(|p| plain_text(&p.block.source_text).chars().count() as u32).sum(),
                left_out: c.left_out,
            })
            .collect();
        let preview = IngestPreview {
            preview_id: new_id("import"),
            title: book.title.clone(),
            format: book.format,
            guessed_lang: book.guessed_lang,
            encoding: book.encoding.clone(),
            chapters,
            warnings: book.warnings.clone(),
        };
        let mut imports = self.s.imports.lock().unwrap();
        imports.clear();
        imports.insert(preview.preview_id.clone(), Import { path, book: Some(book) });
        Ok(preview)
    }

    pub(crate) async fn ingest_commit(&self, preview: String, o: IngestOptions) -> Result<String, Fail> {
        if !o.target_lang.suits(o.source_lang) {
            return Err(Fail::new(ErrorCode::InvalidInput, "A Chinese book can only be translated into English."));
        }
        let (path, kept) = {
            let mut imports = self.s.imports.lock().unwrap();
            let gone = || Fail::new(ErrorCode::NotFound, "Please choose the file again.");
            let i = imports.get_mut(&preview).ok_or_else(gone)?;
            (i.path.clone(), i.book.take())
        };
        let rules = TextRules {
            heading: o.chapter_rules.heading_pattern.clone(),
            blank_line_paragraphs: o.chapter_rules.blank_line_paragraphs,
        };
        let custom = rules.heading.is_some() || rules.blank_line_paragraphs.is_some();
        let mut book = match kept {
            Some(b) if !custom => b,
            _ => blocking(move || read_book(&path, &rules)).await?,
        };
        let title = if o.title.trim().is_empty() { "Untitled".to_string() } else { o.title.trim().to_string() };
        let original = std::mem::replace(&mut book.title, title.clone());
        // Chapters are numbered from 1; 0 is the book's own title and contents.
        let excluded: Vec<u32> = o.chapter_rules.excluded_chapters.iter().map(|n| n + 1).collect();
        if (1..book.chapters.len() as u32).all(|n| excluded.contains(&n)) {
            return Err(Fail::new(ErrorCode::InvalidInput, "Choose at least one chapter to translate."));
        }
        let id = new_id("book");
        let file = format!("{id}.iveq");
        let store = Store::open(&self.book_path(&file))?;
        save_new(&store, &id, (o.source_lang, o.target_lang), book, &excluded).await?;
        if title != original {
            // A title the person typed is the title; no need to translate it.
            let typed = title.clone();
            store
                .write(move |tx| {
                    for p in repo::chapter_paragraphs(tx, "ch00")? {
                        if p.source_text == original {
                            repo::save_human_text(tx, &p.id, &typed, p.revision)?;
                        }
                    }
                    Ok(())
                })
                .await?;
        }
        self.s.library.add_book(&id, &file, &title)?;
        self.s.imports.lock().unwrap().remove(&preview);
        Ok(id)
    }

    pub(crate) fn export_check(&self) -> Result<ExportCheck, Fail> {
        let book = self.current()?;
        let view = book.store.read(repo::settings)?.view.unwrap_or(ViewMode::Reader);
        let mode = if view == ViewMode::Editor { ExportMode::Approved } else { ExportMode::AcceptAsReader };
        let blocked = blockers(&book.store, mode)?;
        let mut uncertain: Vec<String> = book.store.read(repo::uncertain)?.into_iter().map(|u| u.0).collect();
        uncertain.dedup();
        let blockers = (blocked.into_iter())
            .map(|(chunk, status)| ExportProblem {
                message: match status {
                    ChunkStatus::QaFailedDeterministic => "A passage could not be translated.".into(),
                    ChunkStatus::QaFlaggedLlm => "This part has an open problem.".into(),
                    ChunkStatus::Translated => "This part is not approved yet.".into(),
                    _ => "A passage has not been translated yet.".into(),
                },
                chunk_id: Some(chunk),
                allows_draft: true,
            })
            .collect();
        // Approved before a term changed, so somebody should know.
        let stale = if view == ViewMode::Editor { book.store.read(repo::stale)? } else { vec![] };
        let warnings = (stale.into_iter())
            .map(|chunk| ExportProblem {
                chunk_id: Some(chunk),
                message: "The glossary changed after this part was translated.".into(),
                allows_draft: true,
            })
            .collect();
        // Books translated before readings were kept.
        let readings = iveq_pipeline::ruby::waiting(&book.store)?.len() as u32;
        Ok(ExportCheck { blockers, warnings, uncertain: uncertain.len() as u32, readings })
    }

    pub(crate) async fn export_run(&self, o: ExportOptions) -> Result<Option<String>, Fail> {
        let book = self.current()?;
        let mode = match (o.accept_as_reader, o.allow_draft) {
            (true, false) => ExportMode::AcceptAsReader,
            (_, true) => ExportMode::Draft,
            (false, false) => ExportMode::Approved,
        };
        if !blockers(&book.store, mode)?.is_empty() {
            return Err(Fail::new(ErrorCode::ExportBlocked, "Some passages are not ready."));
        }
        let (imported, first) = book
            .store
            .read(|db| Ok((repo::book(db)?.title, repo::chapter_paragraphs(db, "ch00")?.into_iter().next())))?;
        // A name given on the shelf says best what the person calls this book.
        let title = match first.and_then(|p| p.translated) {
            Some(t) if book.title() == imported => plain_text(&t),
            _ => book.title(),
        };
        let Some(path) = self.s.host.pick_save(format!("{}.epub", file_name(&title))).await else { return Ok(None) };
        let bytes = export_book(&book.store, mode, o.layout_override, o.chinese_quotes).await?;
        let to = path.clone();
        blocking(move || write_whole(&to, &bytes)).await?;
        *self.s.exported.lock().unwrap() = Some(path.clone());
        Ok(Some(path.display().to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn file_names_work_everywhere() {
        assert_eq!(file_name("Who? What: a/b \"Story\"..."), "Who What a b Story");
        assert_eq!(file_name("  .. "), "Book");
        assert_eq!(file_name("羅生門"), "羅生門");
    }
}
