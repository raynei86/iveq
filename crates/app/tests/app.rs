//! The commands the window uses, called the way the window calls them.

mod support;

use iveq_app::{App, Asked, Host, Install, Keys, Outside, Pick, Progress};
use iveq_types::{AppEvent, ErrorCode, EventEnvelope, JobState, LocalSetup, LocalStep};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
    time::Duration,
};

#[derive(Clone, Default)]
struct Desk {
    open: Arc<Mutex<Option<PathBuf>>>,
    save: Arc<Mutex<Option<PathBuf>>>,
    volumes: Arc<Mutex<Vec<PathBuf>>>,
    suggested: Arc<Mutex<Option<String>>>,
    link: Arc<Mutex<String>>,
    updates: Arc<Updates>,
}

/// A stand-in updater. It notes what it was asked to do.
#[derive(Default)]
struct Updates {
    done: Mutex<Vec<&'static str>>,
    fail_download: std::sync::atomic::AtomicBool,
    fail_install: std::sync::atomic::AtomicBool,
    /// When set, a download waits for it.
    held: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// When set, an install waits for a word on it, as it does for a password.
    password: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// When set, the file dialog stays open until told.
    dialog: Mutex<Option<Arc<tokio::sync::Notify>>>,
}

impl Updates {
    fn done(&self) -> Vec<&'static str> {
        self.done.lock().unwrap().clone()
    }
}

impl Host for Desk {
    fn pick_open(&self, _: Pick) -> Asked {
        let p = self.open.lock().unwrap().clone();
        let dialog = self.updates.dialog.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(dialog) = dialog {
                dialog.notified().await;
            }
            p
        })
    }
    fn pick_volumes(&self) -> Asked<Vec<PathBuf>> {
        let p = self.volumes.lock().unwrap().clone();
        Box::pin(async { p })
    }
    fn pick_save(&self, name: String) -> Asked {
        *self.suggested.lock().unwrap() = Some(name);
        let p = self.save.lock().unwrap().clone();
        Box::pin(async { p })
    }
    fn open_link(&self, url: &str) {
        *self.link.lock().unwrap() = url.into();
    }
    fn reveal(&self, _: &Path) {}
    fn can_update(&self) -> bool {
        true
    }
    fn download_update(&self, progress: Progress) -> Asked<Result<Install, String>> {
        let updates = self.updates.clone();
        updates.done.lock().unwrap().push("download");
        Box::pin(async move {
            progress(5, Some(10));
            let held = updates.held.lock().unwrap().clone();
            if let Some(held) = held {
                held.notified().await;
            }
            if updates.fail_download.load(Ordering::SeqCst) {
                return Err("no file".to_string());
            }
            Ok(Box::new(move || {
                updates.done.lock().unwrap().push("install");
                if let Some(password) = updates.password.lock().unwrap().take() {
                    let _ = password.recv();
                }
                match updates.fail_install.load(Ordering::SeqCst) {
                    true => Err("no right".to_string()),
                    false => Ok(()),
                }
            }) as Install)
        })
    }
    fn restart(&self) {
        self.updates.done.lock().unwrap().push("restart");
    }
}

struct Test {
    dir: tempfile::TempDir,
    app: App,
    desk: Desk,
    events: tokio::sync::mpsc::UnboundedReceiver<EventEnvelope>,
}

impl Test {
    fn new() -> Self {
        Self::with(iveq_app::catalog::Catalog::official())
    }

    fn with(catalog: iveq_app::catalog::Catalog) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let desk = Desk::default();
        let app = App::with(
            dir.path().join("data"),
            Keys::session_only(),
            desk.clone(),
            Outside { catalog, ..Outside::default() },
        )
        .unwrap();
        let (send, events) = tokio::sync::mpsc::unbounded_channel();
        app.subscribe(move |e| drop(send.send(e))).unwrap();
        Self { dir, app, desk, events }
    }

    async fn call(&self, name: &str, args: Value) -> Value {
        self.app.call(name, args).await.unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    async fn fails(&self, name: &str, args: Value) -> ErrorCode {
        self.app.call(name, args).await.unwrap_err().code
    }

    /// Sets up the stand-in provider with this key.
    async fn provider(&self, key: &str, delay: u64) -> String {
        let url = support::provider(0, Duration::from_millis(delay)).await;
        let config = json!({"id": "", "name": "Test", "kind": "openai_compatible", "baseUrl": url, "hasKey": false, "maxConcurrency": 2});
        let p = self.call("provider_save", json!({"config": config})).await;
        let id = p["id"].as_str().unwrap().to_string();
        self.call("provider_set_key", json!({"id": id, "key": key, "storage": "session"})).await;
        for stage in ["translator", "extractor", "critic"] {
            let s = json!({"stage": stage, "providerId": id, "model": "mock-model", "temperature": null, "thinking": false});
            self.call("stage_settings_set", json!({"settings": s})).await;
        }
        id
    }

    async fn import(&self, excluded: &[u32]) -> String {
        self.import_into(excluded, "en").await
    }

    async fn import_into(&self, excluded: &[u32], target: &str) -> String {
        let path = self.dir.path().join("novel.txt");
        let mut text = String::new();
        for c in 1..=4 {
            text += &format!("第{c}章　雨の夜\n\n");
            for p in 0..15 {
                text += &format!(
                    "　黒崎は{c}の門の下で{p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n"
                );
            }
        }
        std::fs::write(&path, text).unwrap();
        *self.desk.open.lock().unwrap() = Some(path);
        let preview = self.call("ingest_pick_file", json!({})).await;
        assert_eq!(preview["guessedLang"], "ja");
        let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": excluded});
        let options = json!({"title": "Rain", "sourceLang": "ja", "targetLang": target, "chapterRules": rules});
        let id = self.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
        id.as_str().unwrap().to_string()
    }

    async fn start(&self) {
        self.start_with(json!(false)).await;
    }

    async fn start_with(&self, whole_book: Value) {
        let scope = json!({"chapterIds": [], "chunkIds": [], "onlyParagraphIds": [], "waitForOffPeak": null, "spendingLimitMicros": null, "wholeBook": whole_book});
        self.call("job_start", json!({"kind": "translate", "scope": scope})).await;
    }

    /// Waits for a model setup to end. Also returns every step on the way.
    async fn until_set_up(&mut self) -> (LocalSetup, Vec<LocalStep>) {
        let mut steps = vec![];
        loop {
            let e = tokio::time::timeout(Duration::from_secs(30), self.events.recv()).await.unwrap().unwrap();
            if let AppEvent::LocalChanged { setup } = e.event {
                steps.push(setup.step);
                if matches!(setup.step, LocalStep::Ready | LocalStep::Stopped | LocalStep::Failed) {
                    steps.dedup();
                    return (setup, steps);
                }
            }
        }
    }

    async fn until_stopped(&mut self) -> (JobState, Value) {
        loop {
            let e = tokio::time::timeout(Duration::from_secs(20), self.events.recv()).await.unwrap().unwrap();
            if let AppEvent::JobState { job } = e.event
                && job.state != JobState::Running
            {
                return (job.state, json!(job.pause_reason));
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_takes_a_book_from_file_to_epub() {
    let mut t = Test::new();
    let provider = t.provider("good", 0).await;
    let test = t.call("provider_test", json!({"id": provider, "model": "mock-model"})).await;
    assert_eq!(test["ok"], true, "{test}");
    let id = t.import(&[]).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["view"], "reader");
    t.start().await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("questions_after_chapter_one")));

    let q = t.call("question_list", json!({"state": "open"})).await[0].clone();
    assert!(q["prompt"].as_str().unwrap().contains(q["term"].as_str().unwrap()));
    t.call("question_answer", json!({"id": q["id"], "answer": "he/him"})).await;
    assert_eq!(
        t.fails(
            "export_run",
            json!({"options": {"allowDraft": false, "acceptAsReader": true, "layoutOverride": true}})
        )
        .await,
        ErrorCode::ExportBlocked
    );
    t.start_with(json!(true)).await;
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));

    let book = t.call("project_open", json!({"projectId": id})).await;
    let chapter = book["chapters"][0]["id"].clone();
    let text = t.call("reader_chapter", json!({"chapterId": chapter})).await;
    let p = text["paragraphs"][3].clone();
    assert!(p["text"].as_str().unwrap().len() > 40 && !p["text"].as_str().unwrap().contains("[["));

    // Rename, then take it back.
    let r = t.call("rename_preview", json!({"entryId": null, "from": "rain", "to": "snow"})).await;
    assert!(!r["matches"].as_array().unwrap().is_empty());
    let undo = t.call("rename_apply", json!({"previewId": r["previewId"]})).await;
    assert_eq!(
        t.call("rename_preview", json!({"entryId": null, "from": "rain", "to": "x"})).await["matches"],
        json!([])
    );
    t.call("rename_undo", json!({"renameId": undo})).await;
    assert_eq!(t.call("reader_chapter", json!({"chapterId": chapter})).await, text);

    // A remark redoes one passage, and the old text can come back.
    let n = t.call("reader_note", json!({"paragraphId": p["id"], "category": "too_stiff", "body": null})).await;
    assert_eq!((&n["fix"], &n["changed"]), (&json!("retranslated"), &json!(true)), "{n}");
    assert_ne!(n["paragraph"]["text"], p["text"]);
    let back = t.call("paragraph_restore", json!({"versionId": n["previousVersion"]})).await;
    assert_eq!(back["text"], p["text"]);
    let n = t.call("reader_note", json!({"paragraphId": p["id"], "category": "confusing", "body": null})).await;
    assert_eq!(n["fix"], "needs_unlock");

    let out = t.dir.path().join("Rain.epub");
    *t.desk.save.lock().unwrap() = Some(out.clone());
    let check = t.call("export_check", json!({})).await;
    assert_eq!(check["blockers"], json!([]));
    assert_eq!(check["uncertain"], t.call("uncertain_list", json!({})).await.as_array().unwrap().len());
    t.call("export_run", json!({"options": {"allowDraft": false, "acceptAsReader": true, "layoutOverride": true}}))
        .await;
    assert!(std::fs::read(&out).unwrap().starts_with(b"PK"));
    let saved = iveq_ingest::book::import_epub(std::fs::read(out).unwrap()).unwrap();
    assert_eq!(saved.title, "Rain", "the typed title is used");
}

#[tokio::test(flavor = "multi_thread")]
async fn translation_follows_the_reader() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[]).await;
    let open = json!({"projectId": id});
    t.call("project_open", open.clone()).await;
    t.start_with(Value::Null).await;
    assert_eq!(t.until_stopped().await.1, json!("questions_after_chapter_one"));
    // Other pauses wait for a person, whatever they open.
    t.call("reading_at", json!({"chapterId": "ch01", "jump": false})).await;
    assert_eq!(t.call("job_list", json!({})).await, json!([]));
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("read_ahead")));
    let book = t.call("project_open", open.clone()).await;
    assert_eq!((&book["translateThrough"], &book["wholeBook"]), (&json!(3), &json!(false)));
    assert_eq!(book["chapters"][3]["chunks"][0]["status"], "pending");

    assert_eq!(t.call("reading_at", json!({"chapterId": "ch04", "jump": false})).await, json!(false));
    assert_eq!(t.call("job_list", json!({})).await, json!([]));
    assert_eq!(t.call("reading_at", json!({"chapterId": "ch02", "jump": false})).await, json!(true));
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));
    assert_eq!(t.call("project_open", open).await["resumableJob"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn account_problems_are_explained_and_recoverable() {
    let mut t = Test::new();
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(t.fails("job_resume", json!({})).await, ErrorCode::KeyMissing);
    let provider = t.provider("broke", 0).await;
    let test = t.call("provider_test", json!({"id": provider, "model": "mock-model"})).await;
    assert_eq!(test["error"]["code"], "no_credit");
    t.start().await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("no_credit")));
    t.call("provider_set_key", json!({"id": provider, "key": "good", "storage": "session"})).await;
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await.1, json!("questions_after_chapter_one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn pausing_waits_until_everything_is_saved() {
    let mut t = Test::new();
    t.provider("good", 30).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    t.start().await;
    // Pressing Continue again changes nothing.
    let same = t.call("job_resume", json!({})).await;
    assert_eq!(same, t.call("job_list", json!({})).await[0]["id"]);
    let service = t.call("provider_list", json!({})).await[0]["id"].clone();
    assert_eq!(t.fails("provider_delete_key", json!({"id": service})).await, ErrorCode::JobActive);
    let id_now = t.call("job_list", json!({})).await[0]["id"].clone();
    t.call("job_pause", json!({"id": id_now})).await;
    assert_eq!(t.call("job_list", json!({})).await, json!([]));
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("user")));
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["resumableJob"]["pauseReason"], "user");
    t.call("provider_delete_key", json!({"id": service})).await;
    assert_eq!(t.call("provider_list", json!({})).await[0]["hasKey"], false);
    // An upgrade leaves a copy of the whole book.
    std::fs::write(t.dir.path().join(format!("data/books/{id}.v6.bak")), "copy").unwrap();
    t.call("project_delete", json!({"projectId": id})).await;
    assert_eq!(t.call("library_list", json!({})).await, json!([]));
    assert_eq!(std::fs::read_dir(t.dir.path().join("data/books")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn excluded_chapters_stay_in_the_original_language() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[1, 3]).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    let left_out: Vec<_> = book["chapters"].as_array().unwrap().iter().map(|c| &c["leftOut"]).collect();
    assert_eq!(left_out, [&Value::Null, &json!("chosen"), &Value::Null, &json!("chosen")]);
    let page = t.call("reader_chapter", json!({"chapterId": "ch02"})).await;
    assert_eq!((&page["leftOut"], &page["nextId"]), (&json!("chosen"), &json!("ch03")));
    assert_eq!(page["paragraphs"][0]["source"], "第2章　雨の夜");
    t.start().await;
    t.until_stopped().await;
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await.0, JobState::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_left_out_page_can_be_translated_later() {
    let mut t = Test::new();
    let id = t.import(&[1]).await;
    let left_out = async |t: &Test| t.call("reader_chapter", json!({"chapterId": "ch02"})).await["leftOut"].clone();
    t.call("project_open", json!({"projectId": id})).await;
    let page = json!({"chapterId": "ch02"});
    // Without a service nothing changes.
    t.fails("page_translate", page.clone()).await;
    assert_eq!(left_out(&t).await, "chosen");
    t.provider("good", 0).await;
    assert_eq!(t.fails("page_translate", json!({"chapterId": "ch01"})).await, ErrorCode::InvalidInput);
    assert_eq!(t.fails("page_translate", json!({"chapterId": "ch99"})).await, ErrorCode::NotFound);

    t.start().await;
    t.until_stopped().await;
    assert_eq!(t.call("page_translate", page.clone()).await, true);
    let now = t.call("reader_chapter", page.clone()).await;
    assert_eq!(now["leftOut"], Value::Null);
    assert!(now["paragraphs"].as_array().unwrap().iter().all(|p| p["text"].is_string()));
    assert_eq!(t.fails("page_translate", page).await, ErrorCode::InvalidInput, "once is enough");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_can_be_stopped() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[1]).await;
    t.call("project_open", json!({"projectId": id})).await;
    t.start().await;
    t.until_stopped().await;
    t.provider("good", 5000).await;
    // The model takes five seconds. Before the first request there is nothing to stop yet.
    let stop = async {
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            t.call("chunk_retry_stop", json!({})).await;
        }
    };
    let done = tokio::select! {
        done = t.call("page_translate", json!({"chapterId": "ch02"})) => Some(done),
        () = stop => None,
        () = tokio::time::sleep(Duration::from_secs(4)) => None,
    };
    assert_eq!(done, Some(json!(false)), "it does not wait for the model");
    assert_eq!(t.call("reader_chapter", json!({"chapterId": "ch02"})).await["leftOut"], "chosen");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shelf_says_what_is_running_and_takes_new_names() {
    let mut t = Test::new();
    t.provider("good", 20).await;
    let (id, other) = (t.import(&[]).await, t.import(&[]).await);
    let card = async |id: &str| {
        let all = t.app.call("library_list", json!({})).await.unwrap();
        all.as_array().unwrap().iter().find(|b| b["id"] == id).unwrap().clone()
    };
    t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(card(&id).await["job"], Value::Null);
    t.start().await;
    assert_eq!(card(&id).await["job"]["state"], "running");
    assert_eq!(card(&other).await["job"], Value::Null);
    t.call("project_rename", json!({"projectId": id, "title": "  The Gate "})).await;
    assert_eq!(t.call("project_open", json!({"projectId": id})).await["title"], "The Gate");
    t.call("job_pause", json!({"id": card(&id).await["job"]["id"]})).await;
    let paused = card(&id).await;
    assert_eq!((&paused["title"], &paused["job"]["state"]), (&json!("The Gate"), &json!("paused")));
    assert_eq!(paused["job"]["pauseReason"], "user");
    assert_eq!(t.fails("project_rename", json!({"projectId": id, "title": " "})).await, ErrorCode::InvalidInput);
    t.call("project_close", json!({})).await;
    assert_eq!(t.call("project_open", json!({"projectId": id})).await["title"], "The Gate");
    let file = t.dir.path().join("out.epub");
    *t.desk.save.lock().unwrap() = Some(file);
    let draft = json!({"allowDraft": true, "acceptAsReader": false, "layoutOverride": true, "chineseQuotes": null});
    t.call("export_run", json!({"options": draft})).await;
    assert_eq!(t.desk.suggested.lock().unwrap().as_deref(), Some("The Gate.epub"));
    t.until_stopped().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_book_is_read_while_another_is_translated() {
    let mut t = Test::new();
    t.provider("good", 30).await;
    let (a, b) = (t.import(&[]).await, t.import(&[]).await);
    let open = |id: &str| json!({"projectId": id});
    let snapshot = |t: &Test| t.app.subscribe(|_| ()).unwrap();
    t.call("project_open", open(&a)).await;
    t.start().await;
    t.call("project_close", json!({})).await;

    // The other book can be read and changed. Its passages have the same names.
    let book = t.call("project_open", open(&b)).await;
    assert_eq!((&book["id"], &book["resumableJob"]), (&json!(b), &Value::Null));
    t.call("bookmark_set", json!({"paragraphId": "ch01_p002", "on": true})).await;
    assert_eq!(t.call("reading_at", json!({"chapterId": "ch02", "jump": true})).await, json!(true));
    assert_eq!(t.fails("job_resume", json!({})).await, ErrorCode::JobActive);
    // A run that is over cannot be paused in place of this one.
    t.call("job_pause", json!({"id": "run-old"})).await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("questions_after_chapter_one")));
    assert_eq!(t.call("project_open", open(&b)).await["spentMicros"], 0);
    let done = async |id: &str| {
        let all = t.app.call("library_list", json!({})).await.unwrap();
        all.as_array().unwrap().iter().find(|b| b["id"] == id).unwrap()["doneChunks"].as_u64().unwrap()
    };
    assert_eq!(done(&b).await, 0);
    let first = done(&a).await;
    assert!(first > 0);

    // Opened again during a run, the book is the very same one.
    t.call("project_open", open(&a)).await;
    assert!(t.call("bookmark_list", json!({})).await.as_array().unwrap().is_empty());
    t.call("job_resume", json!({})).await;
    t.call("project_open", open(&b)).await;
    assert_eq!(t.call("bookmark_list", json!({})).await.as_array().unwrap().len(), 1);
    t.call("project_open", open(&a)).await;
    assert_eq!(t.fails("chapters_pick", json!({})).await, ErrorCode::JobActive);
    assert_eq!(snapshot(&t).running_project.as_deref(), Some(a.as_str()));

    // Deleting the running book stops the run and leaves the open one alone.
    t.call("project_open", open(&b)).await;
    t.call("project_delete", open(&a)).await;
    // Windows cannot delete a file that is still open.
    #[cfg(target_os = "linux")]
    for f in std::fs::read_dir("/proc/self/fd").unwrap().flatten() {
        let to = std::fs::read_link(f.path()).unwrap_or_default();
        assert!(!to.to_string_lossy().contains(&a), "still open: {}", to.display());
    }
    assert_eq!(snapshot(&t).running_project, None);
    assert_eq!(t.call("bookmark_list", json!({})).await.as_array().unwrap().len(), 1);
    t.start().await;
    t.call("project_close", json!({})).await;
    t.app.shutdown().await;
    assert_eq!(t.call("project_open", open(&b)).await["resumableJob"]["pauseReason"], "user");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_log_and_reports_tell_nothing_private() {
    let mut t = Test::new();
    t.provider("bad", 0).await;
    let id = t.import(&[]).await;
    t.call("project_rename", json!({"projectId": id, "title": "PRIVATETITLE"})).await;
    t.call("project_open", json!({"projectId": id})).await;
    // A refused key. A lost file and a strange one.
    t.start().await;
    assert_eq!(t.until_stopped().await.1, json!("key_problem"));
    let copy = t.dir.path().join("PRIVATEFILE.iveq");
    std::fs::write(&copy, "PRIVATETEXT").unwrap();
    *t.desk.open.lock().unwrap() = Some(copy.clone());
    t.fails("project_open_copy", json!({})).await;
    std::fs::remove_file(&copy).unwrap();
    t.fails("project_open_copy", json!({})).await;
    t.fails("PRIVATECOMMAND", json!({})).await;
    t.fails("reader_chapter", json!({"chapterId": "PRIVATEID"})).await;
    for (kind, at) in
        [("TypeError", "PRIVATE 黒崎.js:1:2"), ("PRIVATE words Error", "a.js:1:2"), ("TypeError", "index-a1.js:10:20")]
    {
        t.call("log_page", json!({"kind": kind, "places": [at]})).await;
    }
    let log = t.call("log_read", json!({})).await;
    let log = log.as_str().unwrap();
    for known in [
        "run Some(KeyProblem) KeyInvalid",
        "project_open_copy Storage",
        "io NotFound",
        "page TypeError index-a1.js:10:20",
    ] {
        assert!(log.contains(known), "{known} is missing in\n{log}");
    }
    let folder = t.dir.path().to_str().unwrap();
    for private in ["PRIVATE", "bad", "Rain", "黒", "雨", folder] {
        assert!(!log.contains(private), "{private} is in\n{log}");
    }
    t.call("link_open", json!({"link": "report"})).await;
    let link = t.desk.link.lock().unwrap().clone();
    assert!(link.starts_with("https://github.com/raynei86/iveq/issues/new?body=What+happened"), "{link}");
    assert!(link.contains(&format!("iveq+{}", env!("CARGO_PKG_VERSION"))) && !link.contains("PRIVATE"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_whole_book_does_not_wait_for_answers() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    t.start_with(json!(true)).await;
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));
    // The questions are still there, and an answer still counts.
    let open = t.call("question_list", json!({"state": "open"})).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["openQuestions"], open.as_array().unwrap().len());
    let q = open.as_array().unwrap().iter().find(|q| q["prompt"].as_str().unwrap().contains("he, she")).unwrap();
    t.call("question_answer", json!({"id": q["id"], "answer": "she/her"})).await;
    assert!(t.call("project_open", json!({"projectId": id})).await["staleChunks"].as_u64().unwrap() > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn copies_travel_and_strange_files_are_refused() {
    let t = Test::new();
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    let copy = t.dir.path().join("copy.iveq");
    *t.desk.save.lock().unwrap() = Some(copy.clone());
    t.call("project_save_copy", json!({})).await;
    *t.desk.open.lock().unwrap() = Some(copy.clone());
    let second = t.call("project_open_copy", json!({})).await;
    assert_eq!(t.call("project_open", json!({"projectId": second})).await["title"], "Rain");

    // A trigger could change text behind the reader's back.
    let db = iveq_store::open_project(&copy).unwrap();
    db.execute_batch("CREATE TRIGGER x AFTER UPDATE ON chunks BEGIN DELETE FROM paragraphs; END;").unwrap();
    drop(db);
    assert_eq!(t.fails("project_open_copy", json!({})).await, ErrorCode::Storage);
    std::fs::write(&copy, "not a database").unwrap();
    assert_eq!(t.fails("project_open_copy", json!({})).await, ErrorCode::Storage);
    assert!(copy.exists(), "the chosen file is never touched");
    assert_eq!(t.call("library_list", json!({})).await.as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_from_outside_are_opened_when_the_page_asks() {
    let mut t = Test::new();
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    let at = |name: &str| t.dir.path().join(name);
    let waiting = |t: &Test| json!(t.app.subscribe(|_| ()).unwrap().waiting_file);
    let (novel, copy, picture) = (at("novel.txt"), at("copy.IVEQ"), at("cover.png"));
    *t.desk.save.lock().unwrap() = Some(copy.clone());
    t.call("project_save_copy", json!({})).await;
    std::fs::write(&picture, "").unwrap();
    std::fs::create_dir(at("folder.epub")).unwrap();

    // The page hears the name, never the place, and the open book stays open.
    while t.events.try_recv().is_ok() {}
    t.app.files_came(vec![novel.clone()]);
    let AppEvent::FileWaiting { file } = t.events.recv().await.unwrap().event else { panic!("no news of the file") };
    assert_eq!(json!(file), json!({"name": "novel.txt", "problem": null}));
    assert_eq!(waiting(&t), json!(file), "a page that connects later hears of it too");
    let opened = t.call("file_open", json!({})).await;
    assert_eq!((&opened["kind"], &opened["preview"]["title"]), (&json!("novel"), &json!("novel")));
    assert_eq!(t.call("export_check", json!({})).await["warnings"], json!([]));
    assert_eq!(t.fails("file_open", json!({})).await, ErrorCode::NotFound, "it is opened once");

    t.app.files_came(vec![copy.clone()]);
    let opened = t.call("file_open", json!({})).await;
    assert_eq!(opened["kind"], "book");
    assert_eq!(t.call("project_open", json!({"projectId": opened["id"]})).await["title"], "Rain");
    assert!(copy.exists());

    for (files, words) in [
        (vec![picture], "EPUB, TXT and HTML"),
        (vec![at("folder.epub")], "EPUB, TXT and HTML"),
        (vec![at("gone.epub")], "not found"),
        (vec![novel, copy], "one file at a time"),
    ] {
        t.app.files_came(files);
        assert!(waiting(&t)["problem"].as_str().unwrap().contains(words), "{words}");
    }
    t.call("file_decline", json!({})).await;
    assert_eq!(waiting(&t), Value::Null);
    t.app.files_came(vec![]);
    assert_eq!(waiting(&t), Value::Null);
    assert_eq!(t.call("library_list", json!({})).await.as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_and_damaged_books_are_named_and_restored() {
    let t = Test::new();
    let id = t.import(&[]).await;
    let open = json!({"projectId": id});
    let card = async || t.call("library_list", json!({})).await[0].clone();
    assert_eq!(card().await["problem"], Value::Null);
    let restore = |backup: bool| json!({"projectId": id, "fromBackup": backup});
    t.call("project_open", open.clone()).await;
    let copy = t.dir.path().join("copy.iveq");
    *t.desk.save.lock().unwrap() = Some(copy.clone());
    t.call("project_save_copy", json!({})).await;
    t.call("project_close", json!({})).await;

    // A book in good order is never replaced.
    *t.desk.open.lock().unwrap() = Some(copy.clone());
    assert_eq!(t.fails("project_restore", restore(false)).await, ErrorCode::InvalidInput);

    let books = t.dir.path().join("data/books");
    let file = books.join(format!("{id}.iveq"));
    for (bytes, name) in [(Some("not a database"), "damaged"), (Some(""), "damaged"), (None, "missing")] {
        match bytes {
            Some(b) => std::fs::write(&file, b).unwrap(),
            None => std::fs::remove_file(&file).unwrap(),
        }
        let c = card().await;
        assert_eq!((&c["problem"], &c["backupFrom"], &c["title"]), (&json!(name), &Value::Null, &json!("Rain")));
        assert_eq!(t.fails("project_restore", restore(true)).await, ErrorCode::NotFound);
        assert_eq!(t.call("project_restore", restore(false)).await, json!(true));
        assert_eq!(card().await["problem"], Value::Null);
        assert_eq!(t.call("project_open", open.clone()).await["title"], "Rain");
        t.call("project_close", json!({})).await;
    }

    // The copy kept before an upgrade works too. Neither it nor the damaged file is lost.
    std::fs::copy(&copy, books.join(format!("{id}.v6.bak"))).unwrap();
    std::fs::write(&file, "broken").unwrap();
    let e = t.app.call("project_open", open.clone()).await.unwrap_err();
    assert_eq!(e.message, "This book's file is damaged.");
    assert!(card().await["backupFrom"].is_string());
    t.call("project_restore", restore(true)).await;
    assert_eq!(card().await["problem"], Value::Null);
    assert_eq!(std::fs::read(books.join(format!("{id}.damaged"))).unwrap(), b"broken");
    assert!(books.join(format!("{id}.v6.bak")).exists());

    // A copy of another book, or no book at all, changes nothing.
    let db = iveq_store::open_project(&copy).unwrap();
    db.execute("UPDATE projects SET title='Snow'", []).unwrap();
    drop(db);
    std::fs::write(&file, "broken").unwrap();
    assert_eq!(t.fails("project_restore", restore(false)).await, ErrorCode::InvalidInput);
    std::fs::write(&copy, "no book").unwrap();
    assert_eq!(t.fails("project_restore", restore(false)).await, ErrorCode::Storage);
    assert_eq!(std::fs::read(&file).unwrap(), b"broken");
    t.call("project_delete", open).await;
    assert_eq!(std::fs::read_dir(&books).unwrap().count(), 0);
}

#[tokio::test]
async fn only_one_copy_works_in_a_folder() {
    let t = Test::new();
    let start = || {
        let catalog = iveq_app::catalog::Catalog::official();
        App::with(
            t.dir.path().join("data"),
            Keys::session_only(),
            Desk::default(),
            Outside { catalog, ..Outside::default() },
        )
    };
    assert!(matches!(start().err(), Some(iveq_store::StoreError::InUse)));
    // Closing it frees the folder. The file itself stays and means nothing.
    drop(t.app);
    assert!(start().is_ok());
}

#[tokio::test]
async fn keys_never_come_back_and_stay_with_their_address() {
    let t = Test::new();
    let id = t.provider("sk-secret-123", 0).await;
    let mut shown = String::new();
    for c in ["provider_list", "stage_settings_get", "library_list"] {
        shown += &t.call(c, json!({})).await.to_string();
    }
    assert!(shown.contains("\"hasKey\":true") && !shown.contains("secret"));
    let mut p = t.call("provider_list", json!({})).await[0].clone();
    p["baseUrl"] = json!("https://elsewhere.example/v1");
    assert_eq!(t.call("provider_save", json!({"config": p})).await["hasKey"], false);
    p["baseUrl"] = json!("http://elsewhere.example/v1");
    assert_eq!(t.fails("provider_save", json!({"config": p})).await, ErrorCode::InvalidInput);
    for f in std::fs::read_dir(t.dir.path().join("data")).unwrap().flatten().filter(|f| f.path().is_file()) {
        // Always empty, and Windows lets nobody read it while it is locked.
        if f.file_name() == "in-use.lock" {
            assert_eq!(f.metadata().unwrap().len(), 0);
            continue;
        }
        let bytes = std::fs::read(f.path()).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"secret"), "{:?}", f.path());
    }
    assert_eq!(
        t.fails("provider_set_key", json!({"id": id, "key": "two words", "storage": "session"})).await,
        ErrorCode::KeyInvalid
    );
    assert_eq!(t.fails("no_such_command", json!({})).await, ErrorCode::InvalidInput);
    assert_eq!(t.fails("project_open", json!({})).await, ErrorCode::InvalidInput);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_model_is_recommended_set_up_and_used() {
    let mut t = Test::with(support::local_catalog(0).await);
    let before = t.call("local_state", json!({"check": false})).await;
    assert_eq!(
        (&before["hardware"], &before["recommended"]),
        (&Value::Null, &Value::Null),
        "nothing is fetched unasked"
    );

    let s = t.call("local_state", json!({"check": true})).await;
    assert_eq!(s["hardware"]["gpu"], "NVIDIA GeForce RTX 3060");
    assert_eq!(s["recommended"], "medium");
    assert_eq!(s["models"][3]["fits"], false);

    t.call("local_setup", json!({"modelId": "medium"})).await;
    let (end, steps) = t.until_set_up().await;
    assert_eq!(steps, [LocalStep::Model, LocalStep::Starting, LocalStep::Ready], "{end:?}");
    assert!(end.novel_hours.unwrap() > 0.0);

    let book = t.import(&[1, 2, 3]).await;
    t.call("project_open", json!({"projectId": book})).await;
    assert_eq!(t.call("cost_estimate", json!({})).await["highMicros"], 0);
    t.start().await;
    // Changing the model would pull it away from the running translation.
    assert_eq!(t.fails("local_setup", json!({"modelId": "small"})).await, ErrorCode::JobActive);
    let (state, _) = t.until_stopped().await;
    assert!(matches!(state, JobState::Succeeded | JobState::Paused));

    let now = t.call("local_state", json!({"check": false})).await;
    assert_eq!((&now["active"], &now["models"][2]["downloaded"]), (&json!("medium"), &json!(true)));
    assert_eq!(t.fails("local_remove", json!({"modelId": "medium"})).await, ErrorCode::InvalidInput);
    t.app.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reader_can_use_their_own_model_file() {
    let mut t = Test::with(support::local_catalog(0).await);
    t.call("local_state", json!({"check": true})).await;
    let file = t.dir.path().join("My Model.gguf");
    let own = json!({"modelId": format!("file:{}", file.display())});

    // The page cannot make up a path; only the file dialog can choose one.
    std::fs::write(&file, b"GGUF fine").unwrap();
    assert_eq!(t.fails("local_setup", own.clone()).await, ErrorCode::NotFound);

    std::fs::write(&file, b"not a model").unwrap();
    *t.desk.open.lock().unwrap() = Some(file.clone());
    assert_eq!(t.fails("local_pick_file", json!({})).await, ErrorCode::UnsupportedFile);

    std::fs::write(&file, b"GGUF broken").unwrap();
    assert_eq!(t.call("local_pick_file", json!({})).await["name"], "My Model");
    t.call("local_setup", own.clone()).await;
    let (end, _) = t.until_set_up().await;
    assert_eq!(end.step, LocalStep::Failed);
    assert!(end.error.unwrap().message.contains("failed to load model"));
    assert_eq!(t.call("stage_settings_get", json!({})).await, json!([]), "a failed model is not chosen");

    std::fs::write(&file, b"GGUF fine").unwrap();
    t.call("local_setup", own.clone()).await;
    assert_eq!(t.until_set_up().await.0.step, LocalStep::Ready);
    assert_eq!(t.call("local_state", json!({"check": false})).await["active"], own["modelId"]);
    assert_eq!(t.fails("local_remove", own).await, ErrorCode::InvalidInput);
    assert!(file.exists());
    t.app.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn downloads_can_be_stopped_continued_and_are_checked() {
    let mut t = Test::with(support::local_catalog(0).await);
    t.call("local_state", json!({"check": true})).await;
    t.call("local_setup", json!({"modelId": "small"})).await;
    assert_eq!(t.fails("local_setup", json!({"modelId": "medium"})).await, ErrorCode::JobActive);
    tokio::time::sleep(Duration::from_millis(200)).await;
    t.call("local_cancel", json!({})).await;
    assert_eq!(t.until_set_up().await.0.step, LocalStep::Stopped);
    let part = std::fs::metadata(t.dir.path().join("data/local/models/small.part")).unwrap().len();
    assert!(part > 0 && part < 3_000_000, "{part}");

    t.call("local_setup", json!({"modelId": "small"})).await;
    let first = loop {
        let e = t.events.recv().await.unwrap();
        if let AppEvent::LocalChanged { setup } = e.event {
            break setup;
        }
    };
    assert!(first.done >= part as f64, "continues where it stopped");
    assert_eq!(t.until_set_up().await.0.step, LocalStep::Ready);

    t.call("local_setup", json!({"modelId": "damaged"})).await;
    let (end, _) = t.until_set_up().await;
    assert!(end.step == LocalStep::Failed && end.error.unwrap().message.contains("damaged"));
    let s = t.call("local_state", json!({"check": false})).await;
    assert_eq!((&s["models"][0]["downloaded"], &s["active"]), (&json!(false), &json!("small")));
    t.app.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_editor_checks_corrects_and_approves_a_book() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    // Something to read before anything is translated.
    let before = t.call("chapter_view", json!({"chapterId": "ch01"})).await;
    assert_eq!((before[0]["id"].as_str(), before[0]["status"].as_str()), (Some("ch01"), Some("pending")));
    t.call("view_set", json!({"view": "editor"})).await;
    t.start().await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("term_review_after_chapter_one")));

    // The glossary: decide on what was found, add a term, export it, import it again.
    let filter = |status: Value| json!({"filter": {"status": status, "entryType": null, "query": null, "page": 0}});
    let found = t.call("lore_list", filter(json!("pending_review"))).await["entries"].clone();
    let ids: Vec<&str> = found.as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert!(!ids.is_empty());
    t.call("lore_review", json!({"ids": ids, "decision": "approve"})).await;
    assert!(t.call("question_list", json!({"state": "open"})).await.as_array().unwrap().is_empty());
    let mut entry = found[0].clone();
    for (k, v) in [("id", ""), ("sourceTerm", " 朽木 "), ("targetTerm", "Kuchiki"), ("status", "approved")] {
        entry[k] = json!(v);
    }
    entry["supersedesId"] = Value::Null;
    let mut added = t.call("lore_upsert", json!({"entry": entry, "expectedRevision": 0})).await;
    assert_eq!((added["sourceTerm"].as_str(), added["origin"].as_str()), (Some("朽木"), Some("human")));
    assert_eq!(t.fails("lore_upsert", json!({"entry": entry, "expectedRevision": 0})).await, ErrorCode::InvalidInput);
    let affected = t.call("lore_impact", json!({"id": added["id"]})).await;
    assert!(affected.as_array().unwrap().iter().all(|c| c.as_str().unwrap().starts_with("ch01_")), "{affected}");
    assert!(!affected.as_array().unwrap().is_empty());
    let file = t.dir.path().join("terms.json");
    *t.desk.save.lock().unwrap() = Some(file.clone());
    t.call("lore_export", json!({})).await;
    *t.desk.open.lock().unwrap() = Some(file.clone());
    let p = t.call("lore_import", json!({})).await;
    assert!(p["entries"].as_array().unwrap().is_empty(), "nothing new: {p}");
    std::fs::write(&file, std::fs::read_to_string(&file).unwrap().replace("Kuchiki", "Kutsuki")).unwrap();
    let p = t.call("lore_import", json!({})).await;
    assert_eq!((p["entries"].as_array().unwrap().len(), p["conflicts"].as_u64()), (1, Some(1)));
    t.call("lore_import_commit", json!({"previewId": p["previewId"], "approveAll": true})).await;
    let all = t.call("lore_list", filter(json!("approved"))).await["entries"].clone();
    let names: Vec<&str> = all.as_array().unwrap().iter().filter_map(|e| e["targetTerm"].as_str()).collect();
    assert!(names.contains(&"Kutsuki") && !names.contains(&"Kuchiki"), "{names:?}");
    added["targetTerm"] = json!("X");
    assert_eq!(t.fails("lore_upsert", json!({"entry": added, "expectedRevision": 0})).await, ErrorCode::NotFound);

    let s = t.call("summary_get", json!({"chapterId": "ch01"})).await;
    assert!(s["storySoFar"].is_string() && s["humanEdited"] == false);
    t.call("summary_set", json!({"chapterId": "ch01", "kind": "story_so_far", "body": "Mine."})).await;
    assert_eq!(t.call("summary_get", json!({"chapterId": "ch01"})).await["storySoFar"], "Mine.");

    t.start_with(json!(true)).await;
    let (state, reason) = t.until_stopped().await;
    assert_eq!(state, JobState::Succeeded, "{reason}");

    // Editing: broken formatting and old revisions are refused, and nothing is approved by itself.
    let rows = t.call("chapter_view", json!({"chapterId": "ch02"})).await;
    let p = rows[0]["paragraphs"][1].clone();
    let save =
        |text: &str, revision: &Value| json!({"paragraphId": p["id"], "text": text, "expectedRevision": revision});
    assert_eq!(t.fails("paragraph_save", save("a [[TAG_09]]", &p["revision"])).await, ErrorCode::TokensInvalid);
    assert_eq!(t.fails("paragraph_save", save(" ", &p["revision"])).await, ErrorCode::InvalidInput);
    let same = t.call("paragraph_save", save(p["translatedText"].as_str().unwrap(), &p["revision"])).await;
    assert_eq!(same["humanEdited"], false, "nothing was changed");
    let saved = t.call("paragraph_save", save("Mine\nnow.", &p["revision"])).await;
    assert_eq!((saved["translatedText"].as_str(), saved["humanEdited"].as_bool()), (Some("Mine now."), Some(true)));
    assert_eq!(t.fails("paragraph_save", save("Late.", &p["revision"])).await, ErrorCode::RevisionConflict);
    let blocked = t.call("export_check", json!({})).await["blockers"].as_array().unwrap().len();
    assert!(blocked > 4, "nothing is approved yet");
    let options = |draft| json!({"options": {"allowDraft": draft, "acceptAsReader": false, "layoutOverride": true}});
    assert_eq!(t.fails("export_run", options(false)).await, ErrorCode::ExportBlocked);

    // A line is found in the original and in the translation, with both to compare.
    let found = t.call("text_find", json!({"query": "「門の下で、２度目の」"})).await;
    let ids: Vec<_> = found["hits"].as_array().unwrap().iter().map(|h| h["paragraphId"].as_str().unwrap()).collect();
    assert!(ids.len() > 1 && ids.is_sorted() && found["total"] == ids.len(), "{found}");
    assert!(found["hits"][0]["translation"].is_array());
    let mine = t.call("text_find", json!({"query": "mine now"})).await;
    assert_eq!((&mine["total"], &mine["hits"][0]["paragraphId"]), (&json!(1), &p["id"]));
    assert_eq!(
        mine["hits"][0]["translation"],
        json!([{"text": "Mine now", "found": true}, {"text": ".", "found": false}])
    );
    assert_eq!(t.call("text_find", json!({"query": "！"})).await["total"], 0);

    // A question about one passage. The answer is only a proposal.
    let ask = |marked: Value, question: &str| json!({"paragraphId": rows[0]["paragraphs"][3]["id"], "marked": marked, "question": question});
    let answer = t.call("passage_ask", ask(json!(" 門の下で "), "Why?")).await;
    assert_eq!(answer["answer"], "Answer 1 about “門の下で”.");
    assert!(answer["suggestion"].as_str().unwrap().starts_with("Reworded."));
    assert_eq!(t.fails("passage_ask", ask(Value::Null, " ")).await, ErrorCode::InvalidInput);
    let mut now = t.call("chapter_view", json!({"chapterId": "ch02"})).await[0]["paragraphs"][3].take();
    assert_eq!(now["questions"].take(), json!([answer]), "kept with the book");
    now["questions"] = json!([]);
    assert_eq!(now, rows[0]["paragraphs"][3], "and nothing else changed");
    t.call("passage_question_delete", json!({"id": answer["id"]})).await;
    assert_eq!(t.fails("passage_question_delete", json!({"id": answer["id"]})).await, ErrorCode::NotFound);

    // Notes in the language of the interface, without changing the originals.
    let summary = t.call("summary_get", json!({"chapterId": "ch01"})).await;
    let told = t.call("notes_translate", json!({"texts": [summary["storySoFar"]], "into": "zh-Hans"})).await;
    assert!(told[0].as_str().unwrap().starts_with("译文"), "{told}");
    assert_eq!(t.call("summary_get", json!({"chapterId": "ch01"})).await, summary);
    assert_eq!(t.fails("notes_translate", json!({"texts": [" "], "into": "en"})).await, ErrorCode::InvalidInput);

    // A note for readers. Nothing makes one alone, and a draft is only a proposal.
    let about = rows[0]["paragraphs"][3].clone();
    assert_eq!(about["notes"], json!([]));
    let words: String = iveq_types::plain_text(about["translatedText"].as_str().unwrap()).chars().take(5).collect();
    let note = |words: &str, body: &str| json!({"paragraphId": about["id"], "words": words, "body": body});
    let draft = t.call("note_draft", json!({"paragraphId": about["id"], "words": words})).await;
    assert_eq!(draft, format!("A note about {}.", words.trim()));
    assert_eq!(t.fails("note_draft", json!({"paragraphId": about["id"], "words": " "})).await, ErrorCode::InvalidInput);
    let notes = async || t.call("chapter_view", json!({"chapterId": "ch02"})).await[0]["paragraphs"][3]["notes"].take();
    assert_eq!(notes().await, json!([]));
    assert_eq!(t.fails("note_add", note("not in there", "x")).await, ErrorCode::InvalidInput);
    assert_eq!(t.fails("note_add", note(&words, " ")).await, ErrorCode::InvalidInput);
    let added = t.call("note_add", note(&words, "First.")).await;
    t.call("note_change", json!({"id": added["id"], "body": " Second. "})).await;
    assert_eq!(notes().await, json!([{"id": added["id"], "words": words.trim(), "body": "Second.", "placed": true}]));
    t.call("note_remove", json!({"id": added["id"]})).await;
    assert_eq!(notes().await, json!([]));
    assert_eq!(t.fails("note_change", json!({"id": added["id"], "body": "x"})).await, ErrorCode::NotFound);

    // Some words translated again: a proposal that only an edit saves.
    let old = about["translatedText"].as_str().unwrap();
    let redo = |ids: Value, marked: Value| json!({"paragraphIds": ids, "marked": marked, "wish": ""});
    let first = json!({"start": 0, "end": 1, "revision": about["revision"]});
    let new = t.call("passage_redo", redo(json!([about["id"]]), first)).await;
    assert_eq!(new[0]["text"], format!("anew {old}"));
    let new = t.call("passage_redo", redo(json!([about["id"], p["id"]]), Value::Null)).await;
    assert_eq!(new.as_array().unwrap().len(), 2, "also for text a person wrote, since nothing is replaced");
    let now = t.call("chapter_view", json!({"chapterId": "ch02"})).await[0]["paragraphs"][3].take();
    assert_eq!(now["translatedText"], old);
    let late = json!({"start": 0, "end": 1, "revision": 99});
    assert_eq!(t.fails("passage_redo", redo(json!([about["id"]]), late)).await, ErrorCode::RevisionConflict);
    assert_eq!(t.fails("passage_redo", redo(json!([]), Value::Null)).await, ErrorCode::InvalidInput);
    assert_eq!(
        t.fails("passage_redo", redo(json!(vec![&about["id"]; 41]), Value::Null)).await,
        ErrorCode::InvalidInput
    );

    // A comment and another try for one passage.
    let other = rows[0]["paragraphs"][2]["id"].clone();
    t.call("comment_add", json!({"paragraphId": other, "category": "other", "body": "Softer."})).await;
    assert_eq!(t.call("chunk_retry", json!({"chunkIds": [rows[0]["id"]]})).await, 1);
    let rows = t.call("chapter_view", json!({"chapterId": "ch02"})).await;
    assert!(rows[0]["paragraphs"][2]["translatedText"].as_str().unwrap().starts_with("Revised."));
    assert!(rows[0]["paragraphs"][2]["comments"].as_array().unwrap().is_empty());
    assert_eq!(rows[0]["paragraphs"][1]["translatedText"], "Mine now.");

    // Whatever is clean goes in one step; the rest is looked at.
    let tree = t.call("chapter_tree", json!({})).await;
    let parts = || tree.as_array().unwrap().iter().flat_map(|c| c["chunks"].as_array().unwrap());
    let clean = parts().filter(|c| c["clean"] == true).count();
    assert_eq!(t.call("chunk_approve_clean", json!({"chapterId": null})).await, clean as u64);
    let rest: Vec<Value> = parts().filter(|c| c["clean"] == false).map(|c| c["id"].clone()).collect();
    assert_eq!(t.call("export_check", json!({})).await["blockers"].as_array().unwrap().len(), rest.len());
    for id in &rest {
        for c in t
            .call("chapter_view", json!({"chapterId": id.as_str().unwrap().split('_').next()}))
            .await
            .as_array()
            .unwrap()
        {
            for i in c["paragraphs"].as_array().unwrap().iter().flat_map(|p| p["issues"].as_array().unwrap()) {
                match t.app.call("issue_accept", json!({"issueId": i["id"]})).await {
                    Ok(p) => assert!(p["translatedText"].as_str().unwrap().starts_with("Suggested.")),
                    Err(_) => drop(t.app.call("issue_dismiss", json!({"issueId": i["id"]})).await),
                }
            }
        }
        if t.app.call("chunk_approve", json!({"chunkIds": [id]})).await.is_err() {
            t.call("chunk_retry", json!({"chunkIds": [id]})).await;
            t.call("chunk_approve", json!({"chunkIds": [id]})).await;
        }
    }
    *t.desk.save.lock().unwrap() = Some(t.dir.path().join("out.epub"));
    assert!(t.call("export_check", json!({})).await["blockers"].as_array().unwrap().is_empty());
    assert!(t.call("export_run", options(false)).await.is_string());
}

#[tokio::test]
async fn a_new_volume_uses_the_names_of_earlier_ones_once_a_person_agrees() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    let write = |name: &str, text: &str| {
        let p = t.dir.path().join(name);
        std::fs::write(&p, text).unwrap();
        p
    };
    let first = write("Volume 9.txt", &"Kurosaki waited at the Gate with Kutsuki.\n\n".repeat(30));
    let second = write("Volume 10.txt", &"Kurosaki and Kuchiki went back to the Gate.\n\n".repeat(30));
    let plain = t.call("cost_estimate", json!({})).await;

    // Files in the wrong language are refused, and nothing is kept.
    let wrong = t.dir.path().join("novel.txt");
    *t.desk.volumes.lock().unwrap() = vec![first.clone(), wrong];
    assert_eq!(t.fails("series_add", json!({})).await, ErrorCode::UnsupportedFile);
    assert_eq!(t.call("series_get", json!({})).await["volumes"], json!([]));

    *t.desk.volumes.lock().unwrap() = vec![second, first];
    let v = t.call("series_add", json!({})).await;
    let titles: Vec<&str> = v["volumes"].as_array().unwrap().iter().map(|v| v["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Volume 9", "Volume 10"], "in reading order, whatever the dialog returns");
    assert_ne!(t.call("cost_estimate", json!({})).await["assumptions"], plain["assumptions"]);
    assert_eq!(t.fails("series_arrange", json!({"keep": [1, 1]})).await, ErrorCode::InvalidInput);
    t.call("series_arrange", json!({"keep": [2, 1]})).await;
    t.call("series_arrange", json!({"keep": [2, 1]})).await;

    t.start().await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("series_review")));
    let v = t.call("series_get", json!({})).await;
    let names = v["names"].as_array().unwrap().clone();
    assert_eq!((names[0]["sourceTerm"].as_str(), names[0]["sure"].as_bool()), (Some("朽木"), Some(false)));
    assert_eq!(names[0]["options"].as_array().unwrap().len(), 2);
    assert!(names[0]["example"].as_str().unwrap().contains("朽木"));
    assert!(v["recap"].as_str().unwrap().starts_with("Earlier"));
    let approved = json!({"filter": {"status": "approved", "entryType": null, "query": null, "page": 0}});
    assert_eq!(t.call("lore_list", approved.clone()).await["total"], 0, "nothing is approved by itself");

    let id = |term: &str| names.iter().find(|n| n["sourceTerm"] == term).unwrap()["entryId"].clone();
    let empty = json!([{"entryId": id("黒崎"), "name": "Kurosaki"}, {"entryId": id("朽木"), "name": " "}]);
    assert_eq!(t.fails("series_decide", json!({"decisions": empty})).await, ErrorCode::InvalidInput);
    assert_eq!(t.call("lore_list", approved.clone()).await["total"], 0, "all or nothing");
    let choices = json!([
        {"entryId": id("黒崎"), "name": "Kurosaki"},
        {"entryId": id("朽木"), "name": "Kutsuki"},
        {"entryId": id("門"), "name": null},
    ]);
    t.call("series_decide", json!({"decisions": choices})).await;
    assert_eq!(t.fails("series_decide", json!({"decisions": choices})).await, ErrorCode::RevisionConflict);
    let list = t.call("lore_list", approved).await;
    let mut english: Vec<&str> =
        list["entries"].as_array().unwrap().iter().map(|e| e["targetTerm"].as_str().unwrap()).collect();
    english.sort_unstable();
    assert_eq!(english, ["Kurosaki", "Kutsuki"]);
    let left = t.call("series_get", json!({})).await["names"].as_array().unwrap().len();
    assert_eq!(left, names.len() - 3);

    t.call("job_resume", json!({})).await;
    assert_eq!(t.fails("series_arrange", json!({"keep": []})).await, ErrorCode::JobActive);
    assert_eq!(t.until_stopped().await.1, json!("questions_after_chapter_one"));
}

/// Only the start of a PNG, which is enough to know its size.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    b.extend(width.to_be_bytes());
    b.extend(height.to_be_bytes());
    b.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
    b
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_and_the_place_are_kept() {
    let t = Test::new();
    let file = |n: &str| t.dir.path().join(n);
    for (name, w, h) in [("cover.png", 800, 1200), ("art.png", 640, 480), ("glyph.png", 120, 120), ("dot.png", 12, 12)]
    {
        std::fs::write(file(name), png(w, h)).unwrap();
    }
    let line = "黒崎は門の下で雨やみを静かに待っていた。";
    let html = format!(
        "<html><body><p><img src=\"cover.png\"/></p><h1>第1章</h1><p>{line}</p><p>{line}</p><p><img src=\"art.png\"/></p><p>{line}<img src=\"dot.png\"/>{line}</p><h1>第2章</h1><p>{line}</p></body></html>"
    );
    std::fs::write(file("novel.html"), html).unwrap();
    *t.desk.open.lock().unwrap() = Some(file("novel.html"));
    let preview = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": []});
    let options = json!({"title": "Rain", "sourceLang": "ja", "targetLang": "en", "chapterRules": rules});
    let id = t.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["place"], Value::Null);

    let mut seen = vec![];
    for c in book["chapters"].as_array().unwrap() {
        for p in t.call("chapter_pictures", json!({"chapterId": c["id"]})).await.as_array().unwrap() {
            seen.push((p["width"].as_u64().unwrap(), p["after"].is_null()));
            let shown = t.call("picture_get", json!({"file": p["file"]})).await;
            assert!(shown.as_str().unwrap().starts_with("data:image/png;base64,"));
        }
    }
    assert_eq!(seen, [(800, true), (640, false)], "the dot is not an illustration");
    assert_eq!(t.fails("picture_get", json!({"file": "OEBPS/content.opf"})).await, ErrorCode::NotFound);

    assert_eq!(t.fails("place_set", json!({"paragraphId": "ch99_p001"})).await, ErrorCode::NotFound);
    let last = book["chapters"].as_array().unwrap().last().unwrap()["id"].as_str().unwrap();
    let at = format!("{last}_p002");
    t.call("place_set", json!({"paragraphId": at})).await;
    t.call("project_close", json!({})).await;
    assert_eq!(t.call("library_list", json!({})).await[0]["reading"], "第2章");
    assert_eq!(t.call("project_open", json!({"projectId": id})).await["place"], json!(at));
}

/// A whole picture in one colour.
fn picture(width: u32, height: u32, colour: [u8; 3], format: image::ImageFormat) -> Vec<u8> {
    let mut out = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(width, height, image::Rgb(colour)).write_to(&mut out, format).unwrap();
    out.into_inner()
}

impl Test {
    /// Adds an HTML book with these pictures in its text.
    async fn import_pictures(&self, pictures: &[&[u8]]) -> String {
        let mut html = String::from("<h1>第1章</h1>");
        for (i, bytes) in pictures.iter().enumerate() {
            std::fs::write(self.dir.path().join(format!("{i}.png")), bytes).unwrap();
            html += &format!("<p>黒崎は門の下で雨やみを静かに待っていた。</p><p><img src=\"{i}.png\"/></p>");
        }
        let path = self.dir.path().join("pictures.html");
        std::fs::write(&path, html + "<p>終わり。</p>").unwrap();
        *self.desk.open.lock().unwrap() = Some(path);
        let preview = self.call("ingest_pick_file", json!({})).await;
        let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": []});
        let options = json!({"title": "Rain", "sourceLang": "ja", "targetLang": "en", "chapterRules": rules});
        let id = self.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
        id.as_str().unwrap().into()
    }

    /// Size and colour of a book's cover.
    async fn cover(&self, id: &str) -> Option<(u32, u32, [u8; 3])> {
        use base64::Engine as _;
        let shown = self.call("cover_get", json!({"projectId": id})).await;
        let data = shown.as_str()?.strip_prefix("data:image/jpeg;base64,").unwrap();
        let p = image::load_from_memory(&base64::engine::general_purpose::STANDARD.decode(data).unwrap()).unwrap();
        Some((p.width(), p.height(), p.to_rgb8().get_pixel(9, 9).0))
    }

    fn kept_cover(&self, id: &str) -> PathBuf {
        self.dir.path().join(format!("data/books/{id}.cover"))
    }
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8)
}

const PNG: image::ImageFormat = image::ImageFormat::Png;

#[tokio::test(flavor = "multi_thread")]
async fn a_cover_is_made_once_and_goes_with_its_book() {
    let t = Test::new();
    let (red, blue) = ([200, 30, 30], [30, 30, 200]);
    let broken = [&picture(400, 600, red, PNG)[..60], &[7; 50]].concat();
    let id = t
        .import_pictures(&[
            &picture(900, 80, red, PNG),
            &broken,
            b"no picture",
            &png(60_000, 60_000),
            &picture(1000, 1500, blue, image::ImageFormat::Jpeg),
            &picture(400, 600, red, PNG),
        ])
        .await;
    // Nothing is made before a card asks, as with books from older versions.
    assert!(!t.kept_cover(&id).exists());
    let (w, h, colour) = t.cover(&id).await.unwrap();
    assert!((w, h) == (360, 540) && close(colour, blue), "{w} {h} {colour:?}");

    // The second time the small file is enough, also while the book is open.
    let small = picture(20, 30, red, image::ImageFormat::Jpeg);
    std::fs::write(t.kept_cover(&id), &small).unwrap();
    t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(t.cover(&id).await.unwrap().0, 20);
    std::fs::write(t.kept_cover(&id), "spoilt").unwrap();
    assert_eq!(t.cover(&id).await.unwrap().0, 360);

    // A copy finds its own.
    std::fs::write(t.kept_cover(&id), &small).unwrap();
    let copy = t.dir.path().join("copy.iveq");
    *t.desk.save.lock().unwrap() = Some(copy.clone());
    t.call("project_save_copy", json!({})).await;
    t.call("project_close", json!({})).await;
    *t.desk.open.lock().unwrap() = Some(copy);
    let second = t.call("project_open_copy", json!({})).await;
    assert_eq!(t.cover(second.as_str().unwrap()).await.unwrap().0, 360);

    // A book brought back does too.
    let file = t.dir.path().join(format!("data/books/{id}.iveq"));
    std::fs::remove_file(&file).unwrap();
    t.call("project_restore", json!({"projectId": id, "fromBackup": false})).await;
    assert_eq!(t.cover(&id).await.unwrap().0, 360);

    for id in [json!(id), second] {
        t.call("project_delete", json!({"projectId": id})).await;
        assert_eq!(t.fails("cover_get", json!({"projectId": id})).await, ErrorCode::NotFound);
    }
    assert_eq!(std::fs::read_dir(t.dir.path().join("data/books")).unwrap().count(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_book_without_a_cover_is_remembered_too() {
    let t = Test::new();
    let text = t.import(&[]).await;
    let ornaments = t.import_pictures(&[&picture(900, 80, [0; 3], PNG), &png(60_000, 60_000), b"no picture"]).await;
    for id in [&text, &ornaments] {
        assert_eq!(t.cover(id).await, None);
        assert_eq!(std::fs::read(t.kept_cover(id)).unwrap(), b"");
        assert_eq!(t.cover(id).await, None);
    }
    // Asking makes no new, empty book in the place of a lost one.
    let file = t.dir.path().join(format!("data/books/{text}.iveq"));
    std::fs::remove_file(&file).unwrap();
    std::fs::remove_file(t.kept_cover(&text)).unwrap();
    assert_eq!(t.fails("cover_get", json!({"projectId": text})).await, ErrorCode::NotFound);
    assert!(!file.exists());
    assert_eq!(t.call("library_list", json!({})).await.as_array().unwrap().len(), 2);
}

impl Test {
    /// Picks a file with these chapters, as `import` writes them.
    async fn pick_more(&self, chapters: &[u32], edit: impl Fn(String) -> String) -> Value {
        let mut text = String::new();
        for c in chapters {
            text += &format!("第{c}章　雨の夜\n\n");
            for p in 0..15 {
                text += &format!(
                    "　黒崎は{c}の門の下で{p}度目の雨やみを静かに待っていた。朽木は何も言わずに空を見上げている。\n\n"
                );
            }
        }
        let path = self.dir.path().join("more.txt");
        std::fs::write(&path, edit(text)).unwrap();
        *self.desk.open.lock().unwrap() = Some(path);
        self.call("chapters_pick", json!({})).await
    }

    async fn export(&self) -> iveq_ingest::book::Book {
        let out = self.dir.path().join("out.epub");
        *self.desk.save.lock().unwrap() = Some(out.clone());
        let options = json!({"allowDraft": false, "acceptAsReader": true, "layoutOverride": true});
        self.call("export_run", json!({"options": options})).await;
        iveq_ingest::book::import_epub(std::fs::read(out).unwrap()).unwrap()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_import_list_says_what_is_not_story() {
    let t = Test::new();
    let story = "黒崎は門の下で雨やみを静かに待っていた。".repeat(5);
    let html = format!(
        "<p>雨の夜に　</p><p>{story}</p><h1>制作信息</h1><p>作者：橘</p><h1>第1章</h1><p>{story}</p><h1>奥付</h1><p>2015年</p>"
    );
    let path = t.dir.path().join("novel.html");
    std::fs::write(&path, html).unwrap();
    *t.desk.open.lock().unwrap() = Some(path);
    let check = |preview: &Value| {
        let list = preview["chapters"].as_array().unwrap();
        let why: Vec<_> = list.iter().map(|c| c["leftOut"].as_str()).collect();
        assert_eq!(why, [None, Some("credits"), None, Some("copyright")]);
        assert_eq!((&list[0]["title"], &list[2]["title"]), (&Value::Null, &json!("第1章")));
        let opening = list[0]["opening"].as_str().unwrap();
        assert!(opening.starts_with("雨の夜に 黒崎は") && opening.chars().count() == 60, "{opening}");
    };
    check(&t.call("ingest_pick_file", json!({})).await);
    // The same when the file is added to a book.
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    *t.desk.open.lock().unwrap() = Some(t.dir.path().join("novel.html"));
    check(&t.call("chapters_pick", json!({})).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_chapters_follow_a_left_out_last_page() {
    let t = Test::new();
    let page = |title: &str| {
        let lines: String =
            (0..15).map(|p| format!("<p>黒崎は{title}の門の下で{p}度目の雨やみを待っていた。</p>")).collect();
        format!("<h1>{title}</h1>{lines}")
    };
    let end = "<h1>奥付</h1><p>2015年12月1日 発行</p><p>発行者 三坂泰二</p>";
    let pick = |name: &str, chapters: &[&str]| {
        let path = t.dir.path().join(name);
        std::fs::write(&path, chapters.iter().map(|c| page(c)).collect::<String>() + end).unwrap();
        *t.desk.open.lock().unwrap() = Some(path);
    };
    pick("novel.html", &["第1章", "第2章"]);
    let preview = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": [2]});
    let options = json!({"title": "Rain", "sourceLang": "ja", "targetLang": "en", "chapterRules": rules});
    let id = t.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["chapters"][2]["leftOut"], "copyright");
    pick("more.html", &["第1章", "第2章", "第3章"]);
    let p = t.call("chapters_pick", json!({})).await;
    assert_eq!((states(&p), &p["lastChapter"]), (vec!["same", "same", "new", "same"], &json!("第2章")));
}

#[tokio::test(flavor = "multi_thread")]
async fn pictures_between_front_pages_open_the_story() {
    use std::io::Write;
    let t = Test::new();
    let body = |b: &str| format!("<html><body>{b}</body></html>").into_bytes();
    let story = "<p>黒崎は門の下で雨やみを静かに待っていた。</p>".repeat(20);
    let pages = [
        body("<p>雨の本</p><p>橘 公司</p>"),
        body("<p><img src=\"a.png\"/></p>"),
        body("<p>無断複製を禁じます。</p>"),
        body("<p><img src=\"b.png\"/></p>"),
        body(&story),
    ];
    let path = t.dir.path().join("novel.epub");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let mut put = |name: &str, bytes: &[u8]| {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(bytes).unwrap();
    };
    let items: String =
        (0..5).map(|i| format!(r#"<item id="p{i}" href="{i}.xhtml" media-type="application/xhtml+xml"/>"#)).collect();
    let spine: String = (0..5).map(|i| format!(r#"<itemref idref="p{i}"/>"#)).collect();
    put("mimetype", b"application/epub+zip");
    put("META-INF/container.xml", br#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#);
    put("book.opf", format!(r#"<package xmlns:dc="d"><metadata><dc:title>雨の本</dc:title><dc:creator>橘 公司</dc:creator></metadata><manifest>{items}</manifest><spine>{spine}</spine></package>"#).as_bytes());
    pages.iter().enumerate().for_each(|(i, p)| put(&format!("{i}.xhtml"), p));
    put("a.png", &png(800, 1200));
    put("b.png", &png(640, 480));
    z.finish().unwrap();
    *t.desk.open.lock().unwrap() = Some(path);
    let preview = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": [0, 1]});
    let options = json!({"title": "雨の本", "sourceLang": "ja", "targetLang": "en", "chapterRules": rules});
    let id = t.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    let mut seen = vec![];
    for c in book["chapters"].as_array().unwrap() {
        let pictures = t.call("chapter_pictures", json!({"chapterId": c["id"]})).await;
        seen.push(
            pictures
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p["width"].as_u64().unwrap(), p["after"].is_null()))
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(seen, [vec![], vec![], vec![(800, true), (640, true)]]);
}

fn states(preview: &Value) -> Vec<&str> {
    preview["chapters"].as_array().unwrap().iter().map(|c| c["state"].as_str().unwrap()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn new_chapters_join_a_book_that_is_being_read() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let open = json!({"projectId": t.import(&[]).await});
    t.call("project_open", open.clone()).await;
    t.start_with(Value::Null).await;
    t.until_stopped().await;
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await.1, json!("read_ahead"));
    let before = t.call("reader_chapter", json!({"chapterId": "ch02"})).await;
    let terms = t.call("project_open", open.clone()).await["pendingLore"].clone();

    let p = t.pick_more(&[5, 6, 7], |s| s).await;
    assert_eq!((states(&p), &p["lastChapter"]), (vec!["new"; 3], &json!("第4章　雨の夜")));
    // The last one is not wanted.
    assert_eq!(t.call("chapters_add", json!({"previewId": p["previewId"], "indexes": [1, 2]})).await, json!(2));
    assert_eq!(
        t.fails("chapters_add", json!({"previewId": p["previewId"], "indexes": [1]})).await,
        ErrorCode::NotFound,
        "nothing is added twice"
    );
    let book = t.call("project_open", open.clone()).await;
    let titles: Vec<_> = book["chapters"].as_array().unwrap().iter().map(|c| c["title"].clone()).collect();
    assert_eq!(titles[4..], [json!("第5章　雨の夜"), json!("第6章　雨の夜")]);
    assert_eq!((&book["translateThrough"], &book["pendingLore"]), (&json!(3), &terms));
    assert_eq!(t.call("reader_chapter", json!({"chapterId": "ch02"})).await, before);

    // It keeps two chapters ahead, into the new ones and to the end.
    t.call("reading_at", json!({"chapterId": "ch03", "jump": false})).await;
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("read_ahead")));
    t.call("reading_at", json!({"chapterId": "ch05", "jump": false})).await;
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));
    let saved = t.export().await;
    let all: Vec<_> = saved.chapters.iter().flat_map(|c| &c.paragraphs).map(|p| &p.block.source_text).collect();
    assert!(all.iter().all(|p| !p.contains('章') && !p.contains('門')), "{all:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_book_grows_from_the_whole_novel() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let open = json!({"projectId": t.import(&[]).await});
    t.call("project_open", open.clone()).await;
    t.start().await;
    assert_eq!(t.fails("chapters_pick", json!({})).await, ErrorCode::JobActive);
    t.until_stopped().await;
    t.start_with(json!(true)).await;
    assert_eq!(t.until_stopped().await.0, JobState::Succeeded);
    let before = t.call("reader_chapter", json!({"chapterId": "ch02"})).await;

    let edit = |s: String| s.replace("2の門の下で3度目", "2の橋の下で3度目");
    let p = t.pick_more(&[1, 2, 3, 4, 5], edit).await;
    assert_eq!(states(&p), ["same", "changed", "same", "same", "new"]);
    let rows = t.call("chapters_diff", json!({"previewId": p["previewId"], "index": 2})).await;
    let rows = rows.as_array().unwrap();
    assert_eq!((rows.len(), &rows[0]["same"], &rows[2]["same"]), (3, &json!(4), &json!(11)));
    for (side, word) in [("old", "門"), ("new", "橋")] {
        let changed: Vec<_> = rows[1][side].as_array().unwrap().iter().filter(|x| x["changed"] == true).collect();
        assert_eq!((changed.len(), &changed[0]["text"]), (1, &json!(word)));
    }
    let add = |i: u32| json!({"previewId": p["previewId"], "indexes": [i]});
    assert_eq!(t.fails("chapters_add", add(2)).await, ErrorCode::InvalidInput);
    t.call("chapters_add", add(5)).await;

    // The person asked for the old whole book, so they decide about more.
    assert_eq!(t.call("job_list", json!({})).await, json!([]));
    let book = t.call("project_open", open.clone()).await;
    assert_eq!(book["resumableJob"]["pauseReason"], "read_ahead");
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));
    assert_eq!(t.call("reader_chapter", json!({"chapterId": "ch02"})).await["paragraphs"], before["paragraphs"]);
    let saved = t.export().await;
    let labels: Vec<_> = saved.chapters[0].paragraphs.iter().map(|p| &p.block.source_text).collect();
    assert!(labels.iter().all(|l| !l.contains('章')), "{labels:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_novel_can_become_chinese() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let id = t.import_into(&[], "zh-Hans").await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!((&book["targetLang"], &book["sourceLang"]), (&json!("zh-Hans"), &json!("ja")));
    assert_eq!(t.call("library_list", json!({})).await[0]["targetLang"], "zh-Hans");

    // Earlier volumes have to be in Chinese too.
    let english = t.dir.path().join("Volume 1.txt");
    std::fs::write(&english, "Kurosaki waited at the Gate with Kutsuki.\n\n".repeat(30)).unwrap();
    let chinese = t.dir.path().join("第1卷.txt");
    std::fs::write(&chinese, "黑崎和朽木在大门下等着，雨幕没有停。\n\n".repeat(30)).unwrap();
    *t.desk.volumes.lock().unwrap() = vec![english];
    assert_eq!(t.fails("series_add", json!({})).await, ErrorCode::UnsupportedFile);
    *t.desk.volumes.lock().unwrap() = vec![chinese];
    let v = t.call("series_add", json!({})).await;
    // Characters, because Chinese words are not divided by spaces.
    assert!(v["volumes"][0]["length"].as_u64().unwrap() >= 18 * 30, "{v}");
    t.call("series_arrange", json!({"keep": []})).await;

    t.start().await;
    assert_eq!(t.until_stopped().await.1, json!("questions_after_chapter_one"));
    t.start_with(json!(true)).await;
    assert_eq!(t.until_stopped().await, (JobState::Succeeded, Value::Null));
    let text = t.call("reader_chapter", json!({"chapterId": "ch01"})).await;
    let first = text["paragraphs"][1]["text"].as_str().unwrap().to_string();
    assert!(first.chars().all(|c| c > '\u{3000}'), "{first}");
    // Within a sentence, as Chinese has no spaces.
    let r = t.call("rename_preview", json!({"entryId": null, "from": "石头", "to": "岩石"})).await;
    assert!(!r["matches"].as_array().unwrap().is_empty());
    let saved = t.export().await;
    assert_eq!(saved.guessed_lang, Some(iveq_types::SourceLang::Zh));

    // A glossary says which language its translations are in.
    let file = t.dir.path().join("glossary.json");
    let entry = json!({"type": "character", "source_term": "黒崎", "target_term": "Kurosaki", "aliases": [], "status": "approved"});
    let mut glossary =
        json!({"format": "novel-lorebook", "version": 1, "source_lang": "ja", "target_lang": "en", "entries": [entry]});
    for (lang, warnings) in [("en", 1), ("zh-Hans", 0)] {
        glossary["target_lang"] = json!(lang);
        std::fs::write(&file, glossary.to_string()).unwrap();
        *t.desk.open.lock().unwrap() = Some(file.clone());
        let p = t.call("lore_import", json!({})).await;
        assert_eq!(p["warnings"].as_array().unwrap().len(), warnings, "{p}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn chinese_into_chinese_is_refused() {
    let t = Test::new();
    let path = t.dir.path().join("zh.txt");
    std::fs::write(&path, "第1章 山门\n清晨，雾气弥漫在山谷之间。\n他推开了门。\n").unwrap();
    *t.desk.open.lock().unwrap() = Some(path);
    let preview = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": []});
    let options = json!({"title": "山", "sourceLang": "zh", "targetLang": "zh-Hans", "chapterRules": rules});
    let args = json!({"previewId": preview["previewId"], "options": options});
    assert_eq!(t.fails("ingest_commit", args).await, ErrorCode::InvalidInput);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_can_be_stopped_and_never_holds_a_book_open() {
    let t = Test::new();
    t.provider("good", 60_000).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    let ask = json!({"paragraphId": "ch01_p002", "marked": null, "question": "Why?"});
    let asked = async |then: &str, args: Value| {
        let end = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert_eq!(t.fails("passage_ask", ask.clone()).await, ErrorCode::JobActive, "one at a time");
            t.call(then, args).await;
        };
        tokio::join!(t.fails("passage_ask", ask.clone()), end).0
    };
    assert_eq!(asked("passage_ask_stop", json!({})).await, ErrorCode::InvalidInput);
    let notes = json!({"texts": ["He left."], "into": "zh-Hans"});
    let redo = json!({"paragraphIds": ["ch01_p002"], "marked": null, "wish": ""});
    assert_eq!(t.fails("passage_redo", redo).await, ErrorCode::NotFound, "nothing to translate again yet");
    let (stopped, ()) = tokio::join!(t.fails("notes_translate", notes), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        t.app.shutdown().await;
    });
    assert_eq!(stopped, ErrorCode::InvalidInput);
    t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(asked("project_delete", json!({"projectId": id})).await, ErrorCode::InvalidInput);
    assert!(t.call("library_list", json!({})).await.as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_lines_are_noted_and_compared() {
    let t = Test::new();
    let path = t.dir.path().join("novel.html");
    let chapter = |n: u32, line: &str| format!("<h1>第{n}章</h1><p>{n}度目の雨が降っていた。</p><p>{line}</p>");
    let body = chapter(1, "「必ず、<em>戻る</em>」と朽木は言った。") + &chapter(2, "『必ず戻る』と黒崎は言った。");
    std::fs::write(&path, format!("<html><body>{body}</body></html>")).unwrap();
    *t.desk.open.lock().unwrap() = Some(path);
    let p = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": []});
    let options = json!({"title": "T", "sourceLang": "ja", "targetLang": "en", "chapterRules": rules});
    let id = t.call("ingest_commit", json!({"previewId": p["previewId"], "options": options})).await;
    t.call("project_open", json!({"projectId": id})).await;

    let last = async |chapter: &str| {
        let view = t.call("chapter_view", json!({"chapterId": chapter})).await;
        view[0]["paragraphs"].as_array().unwrap().last().unwrap().clone()
    };
    let save = async |p: &Value, text: &str| {
        let args = json!({"paragraphId": p["id"], "text": text, "expectedRevision": p["revision"]});
        t.call("paragraph_save", args).await;
    };
    let note = |differs| json!([{"line": "必ず、戻る", "others": 1, "differs": differs}]);
    assert_eq!(last("ch01").await["repeats"], note(false), "nothing to compare yet");
    let view = t.call("chapter_view", json!({"chapterId": "ch01"})).await;
    assert_eq!(view[0]["paragraphs"][1]["repeats"], json!([]));
    save(&last("ch01").await, "“I’ll [[TAG_01]]be back[[/TAG_01]],” said Kuchiki.").await;
    assert_eq!(last("ch01").await["repeats"], note(false), "one of them is not translated");
    save(&last("ch02").await, "“I shall return,” said Kurosaki.").await;
    assert_eq!((&last("ch01").await["repeats"], &last("ch02").await["repeats"]), (&note(true), &note(true)));
    save(&last("ch02").await, "\"I'll be back!\" said Kurosaki.").await;
    assert_eq!(last("ch01").await["repeats"], note(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_changes_and_removes_readings() {
    let mut t = Test::new();
    t.provider("good", 0).await;
    let path = t.dir.path().join("novel.html");
    let line = "<p>彼は<ruby>単独<rt>ソロ</rt></ruby>で門の下に立ち、静かに待っていた。</p>";
    std::fs::write(&path, format!("<h1>第1章</h1>{}", line.repeat(2))).unwrap();
    *t.desk.open.lock().unwrap() = Some(path);
    let preview = t.call("ingest_pick_file", json!({})).await;
    let rules = json!({"headingPattern": null, "blankLineParagraphs": null, "excludedChapters": []});
    let options = json!({"title": "剣", "sourceLang": "ja", "targetLang": "zh-Hans", "chapterRules": rules});
    let id = t.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
    t.call("project_open", json!({"projectId": id})).await;
    t.start().await;
    while t.until_stopped().await.0 != JobState::Succeeded {
        t.call("job_resume", json!({})).await;
    }
    assert_eq!(t.call("export_check", json!({})).await["readings"], 0, "nothing is left to look at");
    t.call("readings_add", json!({})).await;

    let view = t.call("chapter_view", json!({"chapterId": "ch01"})).await;
    let found: Vec<&Value> = (view.as_array().unwrap().iter())
        .flat_map(|c| c["paragraphs"].as_array().unwrap())
        .flat_map(|p| p["readings"].as_array().unwrap())
        .collect();
    assert_eq!(found.len(), 2, "{view}");
    assert_eq!((&found[0]["reading"], &found[0]["placed"]), (&json!("Solo"), &json!(true)));
    let (first, second) = (found[0]["id"].clone(), found[1]["id"].clone());
    assert_eq!(t.fails("reading_change", json!({"id": first, "reading": "  "})).await, ErrorCode::InvalidInput);
    t.call("reading_change", json!({"id": first, "reading": " 独行  侠 "})).await;
    t.call("reading_remove", json!({"id": second})).await;
    assert_eq!(t.fails("reading_change", json!({"id": second, "reading": "x"})).await, ErrorCode::NotFound);

    t.export().await;
    let book = iveq_ingest::epub::Epub::open(std::fs::read(t.dir.path().join("out.epub")).unwrap()).unwrap();
    let pages: String =
        book.documents.iter().filter_map(|d| Some(String::from_utf8(d.bytes.clone()?).unwrap())).collect();
    assert_eq!(pages.matches("<ruby>").count(), 1, "{pages}");
    assert!(pages.contains("<rt>独行 侠</rt>"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_downloads_installs_and_restarts() {
    let mut t = Test::new();
    t.call("update_install", json!({})).await;
    assert_eq!(t.desk.updates.done(), ["download", "install", "restart"]);
    let e = t.events.try_recv().unwrap();
    assert!(matches!(e.event, AppEvent::UpdateProgress { done, total: Some(total) } if done == 5.0 && total == 10.0));
    assert_eq!(t.events.try_recv().unwrap().event, AppEvent::UpdateInstalling);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_update_while_a_book_is_translated() {
    let mut t = Test::new();
    t.provider("good", 200).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    t.start().await;
    assert_eq!(t.fails("update_install", json!({})).await, ErrorCode::JobActive);
    assert!(t.desk.updates.done().is_empty());
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("questions_after_chapter_one")));
}

/// Waits until the stand-in updater got this far.
async fn until_done(updates: &Updates, step: &str) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while !updates.done().contains(&step) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_translation_started_during_the_download_is_not_cut_off() {
    let mut t = Test::new();
    t.provider("good", 200).await;
    let id = t.import(&[]).await;
    t.call("project_open", json!({"projectId": id})).await;
    let held = Arc::new(tokio::sync::Notify::new());
    *t.desk.updates.held.lock().unwrap() = Some(held.clone());
    let app = t.app.clone();
    let update = tokio::spawn(async move { app.call("update_install", json!({})).await });
    until_done(&t.desk.updates, "download").await;
    // A second press does nothing.
    assert_eq!(t.fails("update_install", json!({})).await, ErrorCode::JobActive);
    t.start().await;
    held.notify_one();
    assert_eq!(update.await.unwrap().unwrap_err().code, ErrorCode::JobActive);
    assert_eq!(t.desk.updates.done(), ["download"]);
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("questions_after_chapter_one")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_update_leaves_the_book_usable() {
    let t = Test::new();
    let id = t.import(&[]).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    let chapter = book["chapters"][0]["id"].clone();

    t.desk.updates.fail_download.store(true, Ordering::SeqCst);
    assert_eq!(t.fails("update_install", json!({})).await, ErrorCode::ProviderUnreachable);
    t.call("reader_chapter", json!({"chapterId": chapter})).await;

    t.desk.updates.fail_download.store(false, Ordering::SeqCst);
    t.desk.updates.fail_install.store(true, Ordering::SeqCst);
    assert_eq!(t.fails("update_install", json!({})).await, ErrorCode::Internal);
    t.call("reader_chapter", json!({"chapterId": chapter})).await;
    assert!(!t.desk.updates.done().contains(&"restart"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_version_says_whether_this_copy_can_install_it() {
    let provider = support::provider(0, Duration::ZERO).await;
    let dir = tempfile::tempdir().unwrap();
    let releases = Some(provider.replace("/v1", "/release"));
    let outside = Outside { releases, ..Outside::default() };
    let app = App::with(dir.path().join("data"), Keys::session_only(), Desk::default(), outside).unwrap();
    let found = app.call("update_check", json!({"asked": true})).await.unwrap();
    assert_eq!(found, json!({"version": "99.0.1", "canInstall": true}));
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_starts_or_changes_while_an_update_installs() {
    let t = Test::new();
    let id = t.import(&[]).await;
    let book = t.call("project_open", json!({"projectId": id})).await;
    let chapter = book["chapters"][0]["id"].clone();
    let (typed, password) = std::sync::mpsc::channel();
    *t.desk.updates.password.lock().unwrap() = Some(password);
    t.desk.updates.fail_install.store(true, Ordering::SeqCst);
    let app = t.app.clone();
    let update = tokio::spawn(async move { app.call("update_install", json!({})).await });
    until_done(&t.desk.updates, "install").await;

    assert_eq!(t.fails("project_open", json!({"projectId": id})).await, ErrorCode::JobActive);
    let scope = json!({"chapterIds": [], "chunkIds": [], "onlyParagraphIds": [], "waitForOffPeak": null, "spendingLimitMicros": null, "wholeBook": false});
    assert_eq!(t.fails("job_start", json!({"kind": "translate", "scope": scope})).await, ErrorCode::JobActive);
    // The link to download it by hand still works.
    t.call("link_open", json!({"link": "latest_release"})).await;

    typed.send(()).unwrap();
    assert_eq!(update.await.unwrap().unwrap_err().code, ErrorCode::Internal);
    t.call("reader_chapter", json!({"chapterId": chapter})).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_waits_for_what_is_already_being_done() {
    let t = Test::new();
    let dialog = Arc::new(tokio::sync::Notify::new());
    *t.desk.updates.dialog.lock().unwrap() = Some(dialog.clone());
    let app = t.app.clone();
    let picking = tokio::spawn(async move { app.call("ingest_pick_file", json!({})).await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let app = t.app.clone();
    let update = tokio::spawn(async move { app.call("update_install", json!({})).await });
    until_done(&t.desk.updates, "download").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(t.desk.updates.done(), ["download"]);
    dialog.notify_one();
    picking.await.unwrap().unwrap();
    update.await.unwrap().unwrap();
    assert_eq!(t.desk.updates.done(), ["download", "install", "restart"]);
}
