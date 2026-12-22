//! The commands the window uses, called the way the window calls them.

mod support;

use iveq_app::{App, Asked, Host, Keys, Pick};
use iveq_types::{AppEvent, ErrorCode, EventEnvelope, JobState};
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
        let dir = tempfile::tempdir().unwrap();
        let desk = Desk::default();
        let app = App::new(dir.path().join("data"), Keys::session_only(), desk.clone()).unwrap();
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
