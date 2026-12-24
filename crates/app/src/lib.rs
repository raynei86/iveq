//! Everything the window can ask for, without depending on the window.
//! `App::call` is the only way in.

mod adding;
mod asking;
mod books;
mod covers;
mod editor;
mod find;
mod incoming;
mod keys;
mod local;
mod log;
mod notes;
mod providers;
mod reader;
mod reading;
mod repeats;
mod series;
mod updates;

pub use iveq_local::catalog;
pub use keys::Keys;

use iveq_ingest::IngestError;
use iveq_llm::client::LlmError;
use iveq_pipeline::{book::BookError, rename::Plan};
use iveq_store::{Store, StoreError, library::Library, repo};
use iveq_types::*;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};
use tokio_util::sync::CancellationToken;

pub type Asked<T = Option<PathBuf>> = Pin<Box<dyn Future<Output = T> + Send>>;

pub enum Pick {
    Novel,
    Project,
    Model,
    Glossary,
}

/// Installs a downloaded version. On Windows it ends the program and does not return.
pub type Install = Box<dyn FnOnce() -> Result<(), String> + Send>;
/// Bytes downloaded so far, and how many there are.
pub type Progress = Box<dyn Fn(u64, Option<u64>) + Send + Sync>;

/// What only the real desktop can do.
pub trait Host: Send + Sync {
    fn pick_open(&self, what: Pick) -> Asked;
    /// Several novels at once; empty if the person changed their mind.
    fn pick_volumes(&self) -> Asked<Vec<PathBuf>>;
    fn pick_save(&self, suggested: String) -> Asked;
    fn open_link(&self, url: &str);
    fn reveal(&self, file: &Path);
    /// A run has started or ended. Meanwhile the computer should not fall asleep.
    fn working(&self, _on: bool) {}
    /// Whether this copy came from a package that a newer one can replace.
    fn can_update(&self) -> bool {
        false
    }
    /// Downloads the newest version and checks that it is signed by iveq.
    fn download_update(&self, _progress: Progress) -> Asked<Result<Install, String>> {
        Box::pin(async { Err("this copy cannot update itself".to_string()) })
    }
    fn restart(&self) {}
}

#[derive(Debug, Clone)]
/// The second part is for the log: like the message, but it never quotes anything.
pub struct Fail(pub AppError, String);

impl Fail {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        let retryable = matches!(code, ErrorCode::RateLimited | ErrorCode::ProviderUnreachable);
        Self(AppError { code, message: message.into(), retryable, details: None }, String::new())
    }
}

impl From<StoreError> for Fail {
    fn from(e: StoreError) -> Self {
        // SQLite's own words, such as "file is not a database", help nobody.
        let raw = matches!(e, StoreError::Sqlite(_)) && e.damaged();
        let fail = Self::new(e.code(), if raw { "This book's file is damaged.".into() } else { e.to_string() });
        Self(fail.0, log::sqlite(&e))
    }
}
impl From<IngestError> for Fail {
    fn from(e: IngestError) -> Self {
        Self::new(e.code(), e.to_string())
    }
}
impl From<LlmError> for Fail {
    fn from(e: LlmError) -> Self {
        Self::new(e.code(), e.to_string())
    }
}
impl From<BookError> for Fail {
    fn from(e: BookError) -> Self {
        match e {
            BookError::Store(e) => e.into(),
            BookError::Ingest(e) => e.into(),
            BookError::NotReady(_) => Self::new(ErrorCode::ExportBlocked, e.to_string()),
        }
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        let full = e.kind() == std::io::ErrorKind::StorageFull;
        let fail = Self::new(if full { ErrorCode::DiskFull } else { ErrorCode::Storage }, e.to_string());
        Self(fail.0, log::io(&e))
    }
}

fn about() -> About {
    let system = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    };
    About { version: env!("CARGO_PKG_VERSION").into(), system: format!("{system} {}", std::env::consts::ARCH) }
}

type Events = Box<dyn Fn(EventEnvelope) + Send + Sync>;

struct Open {
    id: String,
    store: Store,
    title: Mutex<String>,
    pictures: OnceLock<Vec<reading::Placed>>,
    repeats: OnceLock<repeats::Repeats>,
}

struct Running {
    /// Need not be the open book.
    book: Arc<Open>,
    cancel: CancellationToken,
    /// The services it uses.
    providers: Vec<String>,
    view: JobView,
}

struct PendingRename {
    plan: Plan,
    entry: Option<String>,
    to: String,
}

/// What tests replace with their own.
pub struct Outside {
    pub catalog: catalog::Catalog,
    pub clock: fn() -> jiff::Timestamp,
    /// Where to look for a newer version, if anywhere.
    pub releases: Option<String>,
}

impl Default for Outside {
    fn default() -> Self {
        Self { catalog: catalog::Catalog::official(), clock: jiff::Timestamp::now, releases: None }
    }
}

struct State {
    /// Keeps other copies of iveq away from this folder.
    _claimed: std::fs::File,
    folder: PathBuf,
    library: Library,
    keys: Keys,
    host: Box<dyn Host>,
    open: Mutex<Option<Arc<Open>>>,
    running: Mutex<Option<Running>>,
    /// Signalled whenever a run ends.
    ended: tokio::sync::Notify,
    imports: Mutex<HashMap<String, books::Import>>,
    adding: Mutex<Option<adding::Adding>>,
    /// A file from outside that the page has not opened yet.
    waiting: Mutex<Option<incoming::Waiting>>,
    renames: Mutex<HashMap<String, PendingRename>>,
    /// Finished renames, with the entry and its earlier spelling for undo.
    renamed: Mutex<HashMap<String, Option<(String, String)>>>,
    /// The glossary file being looked at, and the book it is for.
    terms: Mutex<Option<(String, LoreImportPreview)>>,
    /// Set while passages are translated again on request.
    retrying: Mutex<Option<CancellationToken>>,
    /// Set while a question about a passage is being answered.
    asking: Mutex<Option<CancellationToken>>,
    /// Set while notes are being translated for display.
    noting: Mutex<Option<CancellationToken>>,
    models: Mutex<HashMap<String, Vec<ModelInfo>>>,
    local: iveq_local::Local,
    clock: fn() -> jiff::Timestamp,
    releases: Option<String>,
    setup: Mutex<local::Setup>,
    exported: Mutex<Option<PathBuf>>,
    log: log::Log,
    /// Held while a cover is made, and while a book's files are replaced or removed.
    covers: tokio::sync::Mutex<()>,
    /// Held from the press of the update button until it has failed.
    updating: tokio::sync::Mutex<()>,
    /// Shared by every command while it runs; closed while an update installs, so that
    /// nothing is started or changed with the books closed.
    gate: tokio::sync::RwLock<()>,
    events: Mutex<Option<Events>>,
    seq: AtomicU32,
}

#[derive(Clone)]
pub struct App {
    s: Arc<State>,
}

pub(crate) fn new_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{prefix}-{nanos:x}{:x}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, Fail> {
    let value = args.get(name).cloned().unwrap_or(Value::Null);
    serde_json::from_value(value).map_err(|_| Fail::new(ErrorCode::InvalidInput, format!("\"{name}\" is not valid")))
}

impl Open {
    fn title(&self) -> String {
        self.title.lock().unwrap().clone()
    }
}

impl App {
    pub fn new(folder: PathBuf, keys: Keys, host: impl Host + 'static) -> Result<Self, StoreError> {
        Self::with(folder, keys, host, Outside { releases: Some(updates::RELEASES.into()), ..Outside::default() })
    }

    pub fn with(folder: PathBuf, keys: Keys, host: impl Host + 'static, outside: Outside) -> Result<Self, StoreError> {
        std::fs::create_dir_all(folder.join("books"))?;
        let claimed = iveq_store::files::claim(&folder)?;
        let library = Library::open(&folder.join("app.db"))?;
        let shelved: Vec<String> = library.books()?.into_iter().map(|b| b.file).collect();
        iveq_store::files::remove_stray_backups(&folder.join("books"), &shelved);
        let state = State {
            _claimed: claimed,
            library,
            local: iveq_local::Local::new(folder.join("local"), outside.catalog),
            clock: outside.clock,
            releases: outside.releases,
            log: log::Log::new(&folder),
            setup: Mutex::default(),
            folder,
            keys,
            host: Box::new(host),
            open: Mutex::default(),
            running: Mutex::default(),
            ended: tokio::sync::Notify::new(),
            imports: Mutex::default(),
            adding: Mutex::default(),
            waiting: Mutex::default(),
            renames: Mutex::default(),
            renamed: Mutex::default(),
            terms: Mutex::default(),
            retrying: Mutex::default(),
            asking: Mutex::default(),
            noting: Mutex::default(),
            models: Mutex::default(),
            exported: Mutex::default(),
            covers: Default::default(),
            updating: Default::default(),
            gate: Default::default(),
            events: Mutex::default(),
            seq: AtomicU32::new(0),
        };
        Ok(Self { s: Arc::new(state) })
    }

    /// Runs one command. Arguments and results are described in `commands.ts`.
    pub async fn call(&self, name: &str, args: Value) -> Result<Value, AppError> {
        let a = &args;
        // These go on during an update: the link is the way out if it takes too long.
        const ALWAYS: &[&str] = &["update_install", "update_check", "about", "log_read", "link_open"];
        let result: Result<Value, Fail> = async {
            let _open = match ALWAYS.contains(&name) {
                true => None,
                false => Some(
                    self.s
                        .gate
                        .try_read()
                        .map_err(|_| Fail::new(ErrorCode::JobActive, "iveq is installing an update."))?,
                ),
            };
            Ok(match name {
                "library_list" => json!(self.library_list()?),
                "project_open" => json!(self.project_open(arg(a, "projectId")?)?),
                "project_close" => json!(self.project_close()),
                "project_delete" => json!(self.project_delete(arg(a, "projectId")?).await?),
                "project_rename" => json!(self.project_rename(arg(a, "projectId")?, arg(a, "title")?)?),
                "project_save_copy" => json!(self.project_save_copy().await?),
                "project_open_copy" => json!(self.project_open_copy().await?),
                "project_restore" => {
                    json!(self.project_restore(arg(a, "projectId")?, arg(a, "fromBackup")?).await?)
                }
                "cover_get" => json!(self.cover_get(arg(a, "projectId")?).await?),
                "file_open" => json!(self.file_open().await?),
                "file_decline" => json!(self.file_decline()),
                "ingest_pick_file" => json!(self.ingest_pick_file().await?),
                "ingest_commit" => json!(self.ingest_commit(arg(a, "previewId")?, arg(a, "options")?).await?),

                "provider_list" => json!(self.provider_list()?),
                "provider_save" => json!(self.provider_save(arg(a, "config")?)?),
                "provider_delete" => json!(self.provider_delete(arg(a, "id")?).await?),
                "provider_set_key" => {
                    json!(self.provider_set_key(arg(a, "id")?, arg(a, "key")?, arg(a, "storage")?).await?)
                }
                "provider_delete_key" => json!(self.provider_delete_key(arg(a, "id")?).await?),
                "provider_test" => json!(self.provider_test(arg(a, "id")?, arg(a, "model")?).await?),
                "provider_models" => json!(self.provider_models(arg(a, "id")?).await?),
                "local_state" => json!(self.local_state(arg(a, "check")?).await?),
                "local_pick_file" => json!(self.local_pick_file().await?),
                "local_setup" => json!(self.local_setup(arg(a, "modelId")?)?),
                "local_cancel" => json!(self.local_cancel()),
                "local_remove" => json!(self.local_remove(arg(a, "modelId")?).await?),
                "stage_settings_get" => json!(self.stage_settings()?),
                "stage_settings_set" => json!(self.stage_settings_set(arg(a, "settings")?)?),
                "cost_estimate" => json!(self.cost_estimate()?),

                "series_get" => json!(self.series_get()?),
                "series_add" => json!(self.series_add().await?),
                "series_arrange" => json!(self.series_arrange(arg(a, "keep")?).await?),
                "series_decide" => json!(self.series_decide(arg(a, "decisions")?).await?),

                "job_start" => json!(self.job_start(arg(a, "kind")?, arg(a, "scope")?).await?),
                "job_pause" | "job_cancel" => json!(self.job_pause(arg(a, "id")?).await),
                "job_resume" => json!(self.job_resume().await?),
                "reading_at" => json!(self.reading_at(arg(a, "chapterId")?, arg(a, "jump")?).await?),
                "place_set" => json!(self.place_set(arg(a, "paragraphId")?).await?),
                "chapter_pictures" => json!(self.chapter_pictures(arg(a, "chapterId")?).await?),
                "picture_get" => json!(self.picture_get(arg(a, "file")?).await?),
                "chapters_pick" => json!(self.chapters_pick().await?),
                "chapters_diff" => json!(self.chapters_diff(arg(a, "previewId")?, arg(a, "index")?)?),
                "chapters_add" => json!(self.chapters_add(arg(a, "previewId")?, arg(a, "indexes")?).await?),
                "job_list" => json!(self.jobs()?),

                "reader_chapter" => json!(self.reader_chapter(arg(a, "chapterId")?)?),
                "reader_note" => {
                    json!(self.reader_note(arg(a, "paragraphId")?, arg(a, "category")?, arg(a, "body")?).await?)
                }
                "question_list" => json!(self.questions(arg(a, "state")?)?),
                "question_answer" => json!(self.question_answer(arg(a, "id")?, arg(a, "answer")?).await?),
                "question_dismiss" => json!(self.question_dismiss(arg(a, "id")?).await?),
                "rename_preview" => json!(self.rename_preview(arg(a, "entryId")?, arg(a, "from")?, arg(a, "to")?)?),
                "rename_apply" => json!(self.rename_apply(arg(a, "previewId")?).await?),
                "rename_undo" => json!(self.rename_undo(arg(a, "renameId")?).await?),
                "uncertain_list" => json!(self.uncertain()?),
                "paragraph_history" => json!(self.history(arg(a, "paragraphId")?)?),
                "paragraph_unlock" => json!(self.unlock(arg(a, "paragraphId")?).await?),
                "paragraph_restore" => json!(self.restore(arg(a, "versionId")?).await?),
                "chapter_tree" => json!(self.chapter_tree()?),
                "chapter_view" => json!(self.chapter_view(arg(a, "chapterId")?).await?),
                "text_find" => json!(self.text_find(arg(a, "query")?)?),
                "passage_redo" => {
                    json!(self.passage_redo(arg(a, "paragraphIds")?, arg(a, "marked")?, arg(a, "wish")?).await?)
                }
                "passage_ask" => {
                    json!(self.passage_ask(arg(a, "paragraphId")?, arg(a, "marked")?, arg(a, "question")?).await?)
                }
                "passage_question_delete" => json!(self.passage_question_delete(arg(a, "id")?).await?),
                "passage_ask_stop" => json!(self.passage_ask_stop()),
                "bookmark_set" => json!(self.bookmark_set(arg(a, "paragraphId")?, arg(a, "on")?).await?),
                "bookmark_list" => json!(self.bookmark_list()?),
                "tokens_validate" => json!(self.tokens_validate(arg(a, "paragraphId")?, arg(a, "text")?)?),
                "paragraph_save" => {
                    json!(
                        self.paragraph_save(arg(a, "paragraphId")?, arg(a, "text")?, arg(a, "expectedRevision")?)
                            .await?
                    )
                }
                "issue_accept" => json!(self.issue_accept(arg(a, "issueId")?).await?),
                "issue_dismiss" => json!(self.issue_dismiss(arg(a, "issueId")?).await?),
                "comment_add" => {
                    json!(self.comment_add(arg(a, "paragraphId")?, arg(a, "category")?, arg(a, "body")?).await?)
                }
                "comment_update" => json!(self.comment_update(arg(a, "id")?, arg(a, "body")?).await?),
                "comment_delete" => json!(self.comment_delete(arg(a, "id")?).await?),
                "reading_change" => json!(self.reading_change(arg(a, "id")?, arg(a, "reading")?).await?),
                "reading_remove" => json!(self.reading_remove(arg(a, "id")?).await?),
                "readings_add" => json!(self.readings_add().await?),
                "note_add" => json!(self.note_add(arg(a, "paragraphId")?, arg(a, "words")?, arg(a, "body")?).await?),
                "note_change" => json!(self.note_change(arg(a, "id")?, arg(a, "body")?).await?),
                "note_remove" => json!(self.note_remove(arg(a, "id")?).await?),
                "note_draft" => json!(self.note_draft(arg(a, "paragraphId")?, arg(a, "words")?).await?),
                "chunk_retry" => json!(self.chunk_retry(arg(a, "chunkIds")?).await?),
                "page_translate" => json!(self.page_translate(arg(a, "chapterId")?).await?),
                "chunk_retry_stop" => json!(self.chunk_retry_stop()),
                "chunk_approve" => json!(self.chunk_approve(arg(a, "chunkIds")?).await?),
                "chunk_unapprove" => json!(self.chunk_unapprove(arg(a, "chunkId")?).await?),
                "chunk_approve_clean" => json!(self.chunk_approve_clean(arg(a, "chapterId")?).await?),

                "lore_list" => json!(self.lore_list(arg(a, "filter")?)?),
                "lore_upsert" => json!(self.lore_upsert(arg(a, "entry")?, arg(a, "expectedRevision")?).await?),
                "lore_review" => json!(self.lore_review(arg(a, "ids")?, arg(a, "decision")?).await?),
                "lore_delete" => json!(self.lore_delete(arg(a, "id")?).await?),
                "lore_impact" => json!(self.lore_impact(arg(a, "id")?)?),
                "lore_import" => json!(self.lore_import().await?),
                "lore_import_commit" => {
                    json!(self.lore_import_commit(arg(a, "previewId")?, arg(a, "approveAll")?).await?)
                }
                "lore_export" => json!(self.lore_export().await?),
                "summary_get" => json!(self.summary_get(arg(a, "chapterId")?)?),
                "summary_set" => json!(self.summary_set(arg(a, "chapterId")?, arg(a, "kind")?, arg(a, "body")?).await?),

                "notes_translate" => json!(self.notes_translate(arg(a, "texts")?, arg(a, "into")?).await?),

                "view_set" => json!(self.view_set(arg(a, "view")?).await?),

                "export_check" => json!(self.export_check()?),
                "export_run" => json!(self.export_run(arg(a, "options")?).await?),
                "export_reveal" => {
                    if let Some(p) = self.s.exported.lock().unwrap().as_deref() {
                        self.s.host.reveal(p);
                    }
                    Value::Null
                }
                "link_open" => json!(self.link_open(arg(a, "link")?)?),
                "update_check" => json!(self.update_check(arg(a, "asked")?).await?),
                "update_install" => json!(self.update_install().await?),
                "about" => json!(about()),
                "log_read" => json!(self.log_read()),
                "log_page" => json!(self.log_page(arg(a, "kind")?, arg(a, "places")?)),
                n if COMMANDS.contains(&n) => {
                    return Err(Fail::new(ErrorCode::InvalidInput, "This is not available in this version."));
                }
                _ => return Err(Fail::new(ErrorCode::InvalidInput, "Unknown command.")),
            })
        }
        .await;
        result.map_err(|Fail(e, detail)| {
            use ErrorCode::*;
            // These are answers to a person rather than faults.
            if !matches!(e.code, InvalidInput | JobActive | RevisionConflict) {
                let name = COMMANDS.iter().find(|c| **c == name).unwrap_or(&"unknown");
                self.s.log.add(&format!("{name} {:?} {detail}", e.code));
            }
            e
        })
    }

    /// Connects the window. Earlier connections stop receiving events.
    pub fn subscribe(&self, events: impl Fn(EventEnvelope) + Send + Sync + 'static) -> Result<Snapshot, AppError> {
        *self.s.events.lock().unwrap() = Some(Box::new(events));
        let book = self.current().ok().map(|o| self.overview(&o)).transpose().map_err(|f| f.0)?;
        let jobs = self.jobs().map_err(|f| f.0)?;
        let running_project = self.running().map(|o| o.id.clone());
        let (seq, waiting_file) = (self.s.seq.load(Ordering::SeqCst), self.waiting_file());
        Ok(Snapshot { seq, open_project: book, jobs, running_project, update: None, waiting_file })
    }

    fn emit(&self, book: &str, event: AppEvent) {
        self.send(Some(book.into()), event);
    }

    fn send(&self, project_id: Option<String>, event: AppEvent) {
        // Numbered under the lock, so events arrive in order.
        let events = self.s.events.lock().unwrap();
        let seq = self.s.seq.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(send) = events.as_ref() {
            send(EventEnvelope { seq, project_id, event });
        }
    }

    fn current(&self) -> Result<Arc<Open>, Fail> {
        self.s.open.lock().unwrap().clone().ok_or_else(|| Fail::new(ErrorCode::NotFound, "No book is open."))
    }

    /// The book that is being translated.
    fn running(&self) -> Option<Arc<Open>> {
        self.s.running.lock().unwrap().as_ref().map(|r| r.book.clone())
    }

    fn is_running(&self, book: &str) -> bool {
        self.running().is_some_and(|o| o.id == book)
    }

    fn link_open(&self, link: String) -> Result<(), Fail> {
        // The page can only choose from this list, never pass an address.
        let url = match link.as_str() {
            "opencode_keys" => "https://opencode.ai/auth",
            "deepseek_keys" => "https://platform.deepseek.com/api_keys",
            "latest_release" => "https://github.com/raynei86/iveq/releases/latest",
            "ollama_download" => "https://ollama.com/download",
            "source" => "https://github.com/raynei86/iveq",
            // The form in the browser is sent by the person, or not at all.
            "report" => {
                let About { version, system } = about();
                let body = format!("What happened?\n\n\nWhat did you expect?\n\n\niveq {version}, {system}\n");
                let url =
                    reqwest::Url::parse_with_params("https://github.com/raynei86/iveq/issues/new", [("body", body)]);
                self.s.host.open_link(url.expect("a valid address").as_str());
                return Ok(());
            }
            _ => return Err(Fail::new(ErrorCode::InvalidInput, "Unknown link.")),
        };
        self.s.host.open_link(url);
        Ok(())
    }

    async fn view_set(&self, view: ViewMode) -> Result<(), Fail> {
        let book = self.current()?;
        book.store
            .write(move |tx| {
                let mut s = repo::settings(tx)?;
                s.view = Some(view);
                repo::save_settings(tx, &s)
            })
            .await?;
        Ok(())
    }

    /// The person wants to close the window. Returns whether a run is going on. Then the
    /// window asks what to do.
    pub fn ask_close(&self) -> bool {
        let busy = self.s.running.lock().unwrap().is_some() && self.s.events.lock().unwrap().is_some();
        if busy {
            self.send(None, AppEvent::CloseAsked);
        }
        busy
    }

    /// Stops a run and waits until everything is saved. Call before exiting.
    pub async fn shutdown(&self) {
        self.local_cancel();
        self.passage_ask_end().await;
        self.notes_end().await;
        self.chunk_retry_end().await;
        self.job_pause(None).await;
        self.s.local.stop().await;
        *self.s.open.lock().unwrap() = None;
    }
}
