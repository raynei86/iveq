//! The commands the window uses, called the way the window calls them.

mod support;

use iveq_app::{App, Asked, Host, Keys, Pick};
use iveq_types::{AppEvent, ErrorCode, EventEnvelope, JobState, LocalSetup, LocalStep};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Default)]
struct Desk {
    open: Arc<Mutex<Option<PathBuf>>>,
    save: Arc<Mutex<Option<PathBuf>>>,
}

impl Host for Desk {
    fn pick_open(&self, _: Pick) -> Asked {
        let p = self.open.lock().unwrap().clone();
        Box::pin(async { p })
    }
    fn pick_save(&self, _: String) -> Asked {
        let p = self.save.lock().unwrap().clone();
        Box::pin(async { p })
    }
    fn open_link(&self, _: &'static str) {}
    fn reveal(&self, _: &Path) {}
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
        let app = App::with_catalog(dir.path().join("data"), Keys::session_only(), desk.clone(), catalog).unwrap();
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
        let options = json!({"title": "Rain", "sourceLang": "ja", "chapterRules": rules});
        let id = self.call("ingest_commit", json!({"previewId": preview["previewId"], "options": options})).await;
        id.as_str().unwrap().to_string()
    }

    async fn start(&self) {
        let scope = json!({"chapterIds": [], "chunkIds": [], "onlyParagraphIds": [], "waitForOffPeak": false, "spendingLimitMicros": null});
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
    t.call("job_resume", json!({})).await;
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
    assert_eq!(t.fails("job_resume", json!({})).await, ErrorCode::JobActive);
    t.call("job_pause", json!({"id": ""})).await;
    assert_eq!(t.call("job_list", json!({})).await, json!([]));
    assert_eq!(t.until_stopped().await, (JobState::Paused, json!("user")));
    let book = t.call("project_open", json!({"projectId": id})).await;
    assert_eq!(book["resumableJob"]["pauseReason"], "user");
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
    assert_eq!(book["chapters"].as_array().unwrap().len(), 2);
    t.start().await;
    t.until_stopped().await;
    t.call("job_resume", json!({})).await;
    assert_eq!(t.until_stopped().await.0, JobState::Succeeded);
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
