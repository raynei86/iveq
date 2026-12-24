//! The whole pipeline against a stand-in provider.

use iveq_ingest::{book::import_html, epub::Epub};
use iveq_llm::client::{ChatReply, ChatRequest, LlmError};
use iveq_pipeline::{
    Engine, Outcome, Settings, StageModel,
    ask::Question,
    book::{BookError, ExportMode, export_book, save_new},
    mock::{Mock, answer, reply},
    rename,
};
use iveq_store::{Store, repo};
use iveq_types::*;
use std::{
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

struct Book {
    _dir: tempfile::TempDir,
    store: Store,
    mock: Arc<Mock>,
    settings: Settings,
}

type Hook = fn(&ChatRequest, usize) -> Option<Result<ChatReply, LlmError>>;

async fn book(chapters: usize, paragraphs: usize, imperfect: bool, hook: Option<Hook>) -> Book {
    book_without(&[], chapters, paragraphs, imperfect, hook).await
}

async fn book_without(
    excluded: &[u32],
    chapters: usize,
    paragraphs: usize,
    imperfect: bool,
    hook: Option<Hook>,
) -> Book {
    let mut html = String::from("<html><head><title>雨の本</title></head><body>");
    for c in 1..=chapters {
        html += &format!("<h1>第{c}章　雨の夜</h1>");
        for p in 1..=paragraphs {
            html += &format!(
                "<p>黒崎は<em>第{c}の門</em>の下で{p}度目の雨やみを静かに待っていた。<ruby>朽木<rt>くちき</rt></ruby>は何も言わずに空を見上げている。</p>"
            );
        }
        html += "<p>＊　＊　＊</p>";
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("b.iveq")).unwrap();
    save_new(
        &store,
        "b",
        (SourceLang::Ja, TargetLang::En),
        import_html(html.into_bytes(), "b", &|_| None).unwrap(),
        excluded,
    )
    .await
    .unwrap();
    let mock = Arc::new(Mock { imperfect, hook: hook.map(|h| Box::new(h) as Box<_>), ..Mock::default() });
    let model = StageModel { chat: mock.clone(), model: "m".into(), thinking: false, temperature: None, price: None };
    let mut settings = Settings::new(model);
    settings.pause_after_first_chapter = false;
    settings.backoff = Duration::from_millis(1);
    settings.chunk_tokens = 400;
    Book { _dir: dir, store, mock, settings }
}

impl Book {
    async fn run(&self) -> Outcome {
        Engine::new(self.store.clone(), self.settings.clone(), CancellationToken::new(), |_| {}).run().await.unwrap()
    }
    fn engine(&self) -> Engine {
        Engine::new(self.store.clone(), self.settings.clone(), CancellationToken::new(), |_| {})
    }
    /// How often the translator was given text of this chapter.
    fn asked(&self, chapter: &str) -> usize {
        let of = |r: &serde_json::Value| r["translate"][0]["id"].as_str().is_some_and(|id| id.starts_with(chapter));
        self.mock.requests("translation").iter().filter(|r| of(r)).count()
    }
    fn count(&self, sql: &str) -> u32 {
        self.store.read(|db| Ok(db.query_row(sql, [], |r| r.get(0))?)).unwrap()
    }
    fn paragraphs(&self) -> Vec<repo::ParagraphRow> {
        self.store.read(repo::all_paragraphs).unwrap()
    }
}

const DONE: Outcome = Outcome::Finished { failed: 0 };

#[tokio::test]
async fn translates_checks_fixes_and_exports() {
    let b = book(3, 40, true, None).await;
    assert_eq!(b.run().await, DONE);
    for p in b.paragraphs() {
        let t = p.translated.unwrap_or_else(|| panic!("{} is empty", p.id));
        assert!(validate(&p.source_text, &t).is_empty(), "{}", p.id);
        assert!(!t.contains('漢') && !t.contains("TAG_99"), "{}: {t}", p.id);
    }
    assert!(b.count("SELECT sum(retry_count) FROM chunks") > 0);
    assert!(b.count("SELECT sum(auto_fix_count) FROM chunks") > 0);
    assert_eq!(b.count("SELECT count(*) FROM summaries WHERE is_current"), 6);
    assert_eq!(b.count("SELECT count(*) FROM jobs WHERE state='succeeded'"), 1);
    // Fixed text is only kept once the critic is satisfied with it.
    let fixed = b.paragraphs().iter().filter(|p| p.translated.as_deref().unwrap().starts_with("Revised.")).count();
    assert!(fixed > 0);

    assert!(matches!(export_book(&b.store, ExportMode::Approved, true, None).await, Err(BookError::NotReady(_))));
    let epub = export_book(&b.store, ExportMode::AcceptAsReader, true, None).await.unwrap();
    assert!(epub.starts_with(b"PK"));
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE approved_via IS NOT 'reader_accepted'"), 0);
}

#[tokio::test]
async fn context_reaches_the_model() {
    let b = book(2, 30, false, None).await;
    let lore = LoreEntry {
        id: "l1".into(),
        entry_type: LoreType::Character,
        source_term: "黒崎".into(),
        target_term: Some("Kurosaki".into()),
        aliases: vec![],
        pronouns: Some("he/him".into()),
        speech_style: None,
        notes: None,
        match_mode: MatchMode::Auto,
        status: LoreStatus::Approved,
        supersedes_id: None,
        origin: LoreOrigin::Human,
        evidence_paragraph_id: None,
        revision: 0,
    };
    b.store.write(move |tx| repo::add_lore(tx, &lore)).await.unwrap();
    assert_eq!(b.run().await, DONE);
    let sent = b.mock.requests("translation");
    assert!(sent[0]["story_so_far"].is_null() && sent[0]["read_only"].is_null());
    assert_eq!(sent[0]["glossary"][0]["english"], "Kurosaki");
    assert_eq!(sent[0]["translate"][1]["readings"][0], "朽木 = くちき");
    assert_eq!(sent[1]["read_only"].as_array().unwrap().len(), 8);
    assert!(sent[1]["read_only"][0]["translation"].as_str().unwrap().contains("<t1>"));
    let second = sent.iter().find(|r| r["translate"][0]["id"] == "ch02_p001").unwrap();
    assert!(second["read_only"].is_null(), "overlap must not cross chapters");
    assert!(second["story_so_far"].as_str().unwrap().starts_with("Story"));
    // The critic knows the scene too, or it cannot tell whom a sentence is about.
    let reviews = b.mock.requests("review");
    let review = |id: &str| reviews.iter().find(|r| r["paragraphs"].as_array().unwrap().iter().any(|p| p["id"] == id));
    let next = review(sent[1]["translate"][0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(next["context"], sent[1]["read_only"]);
    let second = review("ch02_p002").unwrap();
    assert!(second["context"].is_null() && second["story_so_far"].as_str().unwrap().starts_with("Story"));
    // Contents labels copy the translated headings instead of asking again.
    let ps = b.paragraphs();
    let heading = ps.iter().find(|p| p.id == "ch01_p001").unwrap();
    let label = ps.iter().find(|p| p.kind == ParagraphKind::TocLabel && p.source_text == heading.source_text).unwrap();
    assert_eq!(label.translated, heading.translated);
}

#[tokio::test]
async fn stays_two_chapters_ahead_of_the_reader() {
    const AHEAD: Outcome = Outcome::Paused(PauseReason::ReadAhead, None);
    let mut b = book(7, 5, false, None).await;
    b.settings.follow_reader = true;
    let done = |b: &Book| {
        b.count("SELECT count(DISTINCT chapter_id) FROM chunks WHERE status NOT IN ('pending','translating')")
    };
    let read = async |b: &Book, chapter: &'static str, jump: bool| {
        b.store.write(move |tx| repo::read_to(tx, chapter, jump)).await.unwrap()
    };
    assert_eq!(b.run().await, AHEAD);
    assert_eq!(done(&b), 3);
    // Going back changes nothing, and neither does a glance at a far chapter.
    assert!(!read(&b, "ch01", false).await && !read(&b, "ch06", false).await);
    assert!(!b.store.read(repo::pending_ahead).unwrap());
    let asked = b.mock.requests("translation").len();
    assert_eq!(b.run().await, AHEAD);
    assert_eq!(b.mock.requests("translation").len(), asked, "nothing is paid for twice");

    assert!(read(&b, "ch02", false).await);
    assert!(b.store.read(repo::pending_ahead).unwrap());
    assert_eq!(b.run().await, AHEAD);
    assert_eq!(done(&b), 4);
    // The titles and contents come with the last chapter.
    assert!(read(&b, "ch05", true).await);
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status='pending'"), 0);
}

#[tokio::test]
async fn pauses_once_for_questions_then_continues() {
    let mut b = book(3, 20, false, None).await;
    b.settings.pause_after_first_chapter = true;
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::QuestionsAfterChapterOne, None));
    assert_eq!(b.count("SELECT count(*) FROM jobs WHERE state='paused'"), 1);
    let (id, q) = b.store.read(repo::open_questions).unwrap().remove(0);
    assert_eq!(q.kind, QuestionKind::Pronouns);
    b.store.write(move |tx| repo::answer_question(tx, id, "she/her")).await.unwrap();
    let l = b.store.read(repo::lore).unwrap().into_iter().find(|l| l.id == q.entry_id).unwrap();
    assert_eq!((l.status, l.pronouns.as_deref()), (LoreStatus::Approved, Some("she/her")));
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.count("SELECT count(*) FROM jobs"), 1, "the paused job continues");
}

#[tokio::test]
async fn left_out_pages_are_never_sent() {
    let mut b = book_without(&[1, 4], 4, 20, false, None).await;
    b.settings.pause_after_first_chapter = true;
    // The first chapter that is translated is the one to ask about.
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::QuestionsAfterChapterOne, None));
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE extract_state='done'"), 1);
    assert_eq!(b.run().await, DONE);
    let sent = b.mock.seen.lock().unwrap().iter().map(|r| r.user.clone()).collect::<String>();
    assert!(sent.contains("第2") && sent.contains("第3"));
    assert!(!sent.contains("第1の門") && !sent.contains("第4の門"));
    let of = |c: &str| b.paragraphs().iter().filter(|p| p.id.starts_with(c)).count();
    assert_eq!((of("ch01"), of("ch02"), of("ch04")), (0, 22, 0));
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE chapter_id IN ('ch01','ch04')"), 0);

    // The pages are still there to read, and stay as they are in the saved book.
    let all = b.store.read(repo::every_paragraph).unwrap();
    let page = |c: &str| all.iter().find(|p| p.id.starts_with(c)).unwrap().doc_path.clone();
    let before = b.store.read(repo::source_files).unwrap().0;
    let after = export_book(&b.store, ExportMode::AcceptAsReader, false, None).await.unwrap();
    let read = |book: &[u8], page: &str| Epub::open(book.to_vec()).unwrap().read(page).unwrap().unwrap();
    for c in ["ch01", "ch04"] {
        assert!(read(&before, &page(c)) == read(&after, &page(c)), "{c} changed");
    }
    assert!(read(&before, &page("ch02")) != read(&after, &page("ch02")));
}

#[tokio::test]
async fn reading_a_left_out_page_translates_nothing_more() {
    let b = book_without(&[1, 8], 8, 2, false, None).await;
    let through = || b.store.read(repo::translate_through).unwrap();
    assert_eq!(through(), Some(4), "the first chapter of the story and two more");
    for jump in [false, true] {
        assert!(!b.store.write(move |tx| repo::read_to(tx, "ch08", jump)).await.unwrap());
        assert_eq!(through(), Some(4));
    }
    // The last chapter of the story ends the translation, not the page after it.
    assert!(b.store.write(|tx| repo::read_to(tx, "ch05", true)).await.unwrap());
    assert_eq!(through(), None);
}

#[tokio::test]
async fn a_left_out_page_is_translated_on_request() {
    let mut b = book_without(&[1], 3, 20, false, None).await;
    b.settings.pause_after_first_chapter = true;
    b.store.write(|tx| Ok(tx.execute("UPDATE chapters SET left_out='copyright' WHERE id='ch01'", [])?)).await.unwrap();
    assert_eq!(b.engine().translate_page("ch01").await.unwrap(), Ok(()));
    let page: Vec<_> = b.paragraphs().into_iter().filter(|p| p.id.starts_with("ch01")).collect();
    assert_eq!(page.len(), 22);
    assert!(page.iter().all(|p| p.translated.is_some()));
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE left_out IS NOT NULL"), 0);
    assert!(!b.mock.requests("review").is_empty(), "it is checked like any other text");

    // It brings no names, so the first chapter of the story is still the one to ask about.
    let asked = b.asked("ch01");
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::QuestionsAfterChapterOne, None));
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE id='ch02' AND extract_state='done'"), 1);
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE extract_state='done'"), 1);
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.asked("ch01"), asked, "nothing is translated twice");
}

#[tokio::test]
async fn a_chapter_that_a_person_left_out_brings_its_names_later() {
    let b = book_without(&[2], 3, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.engine().translate_page("ch02").await.unwrap(), Ok(()));
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE extract_state='done'"), 3);
}

#[tokio::test]
async fn a_page_that_cannot_be_translated_stays_left_out() {
    fn no_key(_: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        Some(Err(LlmError::KeyInvalid))
    }
    fn nonsense(_: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        Some(Ok(reply("no".into())))
    }
    let stopped = CancellationToken::new();
    stopped.cancel();
    let going = CancellationToken::new();
    let key = Outcome::Paused(PauseReason::KeyProblem, Some(ErrorCode::KeyInvalid));
    let nothing = Outcome::Finished { failed: 1 };
    let cases: [(Option<Hook>, _, _); 3] =
        [(Some(no_key), &going, key), (Some(nonsense), &going, nothing), (None, &stopped, Outcome::Cancelled)];
    for (hook, stop, outcome) in cases {
        let b = book_without(&[1], 2, 3, false, hook).await;
        let engine = Engine::new(b.store.clone(), b.settings.clone(), stop.clone(), |_| {});
        assert_eq!(engine.translate_page("ch01").await.unwrap(), Err(outcome));
        assert_eq!(b.count("SELECT count(*) FROM chapters WHERE id='ch01' AND left_out='chosen'"), 1);
        let (nodes, progress) = b.store.read(|db| Ok((repo::chapter_nodes(db)?, repo::progress(db)?))).unwrap();
        assert_eq!((nodes[0].chunks.len(), progress), (0, (0, 0)));
    }
}

#[tokio::test]
async fn a_run_leaves_a_page_alone_while_it_is_translated() {
    let mut b = book_without(&[1], 2, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    // With nothing left to do, a run starts and ends during the first request.
    b.mock = Arc::new(Mock { delay: Duration::from_millis(60), ..Mock::default() });
    b.settings.translator.chat = b.mock.clone();
    let engine = b.engine();
    let (page, run) = tokio::join!(engine.translate_page("ch01"), async {
        tokio::time::sleep(Duration::from_millis(20)).await;
        b.run().await
    });
    assert_eq!((page.unwrap(), run), (Ok(()), DONE));
    let sent = b.mock.requests("translation");
    let mut ids: Vec<_> = sent.iter().flat_map(|r| r["translate"].as_array().unwrap()).map(|p| &p["id"]).collect();
    let all = ids.len();
    ids.sort_by_key(|id| id.to_string());
    ids.dedup();
    assert!(all > 0 && ids.len() == all, "nothing is asked for twice");
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status<>'translated'"), 0);
}

#[tokio::test]
async fn a_translated_back_page_does_not_pull_the_rest_of_the_book_along() {
    let mut b = book_without(&[8], 8, 2, false, None).await;
    b.settings.follow_reader = true;
    let ahead = Outcome::Paused(PauseReason::ReadAhead, None);
    assert_eq!(b.run().await, ahead);
    let waiting = "SELECT count(DISTINCT chapter_id) FROM chunks WHERE status='pending' AND chapter_id<>'ch00'";
    assert_eq!(b.count(waiting), 4);
    assert_eq!(b.engine().translate_page("ch08").await.unwrap(), Ok(()));
    // Looking at it again is not reading up to it.
    assert!(!b.store.write(|tx| repo::read_to(tx, "ch08", false)).await.unwrap());
    assert_eq!(b.store.read(repo::translate_through).unwrap(), Some(3));
    assert_eq!(b.run().await, ahead);
    assert_eq!(b.count(waiting), 4);
    // Asked for, it still means everything up to there.
    assert!(b.store.write(|tx| repo::read_to(tx, "ch08", true)).await.unwrap());
    assert_eq!(b.run().await, DONE);
}

#[tokio::test]
async fn a_page_is_taken_in_only_as_a_whole() {
    // One paragraph never comes back.
    fn one_missing(r: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        if r.schema_name != "translation" {
            return None;
        }
        let mut v = answer(r, false);
        v["paragraphs"].as_array_mut().unwrap().retain(|p| p["id"] != "ch01_p009");
        Some(Ok(reply(v.to_string())))
    }
    let mut b = book_without(&[1], 2, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    let all = b.store.read(repo::progress).unwrap();
    b.settings.translator.chat = Arc::new(Mock { hook: Some(Box::new(one_missing)), ..Mock::default() });
    assert_eq!(b.engine().translate_page("ch01").await.unwrap(), Err(Outcome::Finished { failed: 1 }));
    assert_eq!(b.count("SELECT count(*) FROM chapters WHERE id='ch01' AND left_out='chosen'"), 1);
    assert!(b.count("SELECT count(*) FROM paragraphs WHERE chapter_id='ch01' AND translated_text IS NOT NULL") > 10);

    // Nothing else in the book notices.
    assert_eq!(b.store.read(repo::progress).unwrap(), all);
    assert_eq!(b.store.read(repo::failed).unwrap(), 0);
    assert!(!b.store.read(repo::pending_ahead).unwrap());
    assert!(b.store.read(repo::uncertain).unwrap().iter().all(|(id, _)| !id.starts_with("ch01")));
    b.store.write(|tx| Ok(tx.execute("UPDATE chunks SET stale_reason='lore_changed'", [])?)).await.unwrap();
    assert!(b.store.read(repo::stale).unwrap().iter().all(|id| !id.starts_with("ch01")));
    b.store.write(|tx| Ok(tx.execute("UPDATE chunks SET stale_reason=NULL", [])?)).await.unwrap();
    assert_eq!(b.run().await, DONE);
    export_book(&b.store, ExportMode::AcceptAsReader, false, None).await.unwrap();

    // Trying again asks only for what is missing.
    b.mock = Arc::new(Mock::default());
    b.settings.translator.chat = b.mock.clone();
    assert_eq!(b.engine().translate_page("ch01").await.unwrap(), Ok(()));
    let sent = b.mock.requests("translation");
    let ids: Vec<_> = sent.iter().flat_map(|r| r["translate"].as_array().unwrap()).map(|p| &p["id"]).collect();
    assert_eq!(ids, ["ch01_p009"]);
    export_book(&b.store, ExportMode::AcceptAsReader, false, None).await.unwrap();
}

#[tokio::test]
async fn small_doubts_do_not_keep_an_editor_from_a_page() {
    // Usable, but far too long: the Editor view makes a chapter wait for a person then.
    fn wordy(r: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        if r.schema_name != "translation" {
            return None;
        }
        let mut v = answer(r, false);
        for p in v["paragraphs"].as_array_mut().unwrap() {
            p["text"] = format!("{}{}", p["text"].as_str().unwrap(), " and so on".repeat(200)).into();
        }
        Some(Ok(reply(v.to_string())))
    }
    let mut b = book_without(&[1], 2, 3, false, Some(wordy)).await;
    b.settings.policy = ViewMode::Editor;
    assert!(matches!(b.run().await, Outcome::Finished { failed: 1.. }));
    assert_eq!(b.engine().translate_page("ch01").await.unwrap(), Ok(()));
    assert!(b.store.read(repo::uncertain).unwrap().iter().any(|(id, _)| id.starts_with("ch01")), "but it is marked");
}

#[tokio::test]
async fn an_interrupted_page_is_in_nobodys_way() {
    let mut b = book_without(&[1], 2, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    let all = b.store.read(repo::progress).unwrap();
    // The app goes away during the first request.
    let quick = b.settings.translator.chat.clone();
    b.settings.translator.chat = Arc::new(Mock { delay: Duration::from_secs(60), ..Mock::default() });
    let cut = tokio::time::timeout(Duration::from_millis(50), b.engine().translate_page("ch01")).await;
    assert!(cut.is_err());
    assert!(b.count("SELECT count(*) FROM chunks WHERE chapter_id='ch01'") > 0, "it had begun");
    assert_eq!(b.store.read(repo::progress).unwrap(), all);
    let nodes = b.store.read(repo::chapter_nodes).unwrap();
    assert_eq!((nodes[0].left_out, nodes[0].chunks.len()), (Some(LeftOut::Chosen), 0));
    assert_eq!(b.run().await, DONE);
    export_book(&b.store, ExportMode::AcceptAsReader, false, None).await.unwrap();

    b.settings.translator.chat = quick;
    assert_eq!(b.engine().translate_page("ch01").await.unwrap(), Ok(()));
    assert!(b.paragraphs().iter().all(|p| p.translated.is_some()));
}

#[tokio::test]
async fn account_problems_pause_and_lose_nothing() {
    for (error, reason) in [
        (LlmError::KeyInvalid, PauseReason::KeyProblem),
        (LlmError::NoCredit, PauseReason::NoCredit),
        (LlmError::Unreachable("x".into()), PauseReason::ProviderUnreachable),
    ] {
        let mut b = book(2, 30, false, None).await;
        let e = error.clone();
        let failing = Mock { hook: Some(Box::new(move |_, n| (n > 2).then(|| Err(e.clone())))), ..Mock::default() };
        let good = b.settings.translator.clone();
        let chat: Arc<Mock> = Arc::new(failing);
        b.settings.translator.chat = chat.clone();
        b.settings.critic = None;
        assert!(matches!(b.run().await, Outcome::Paused(r, Some(_)) if r == reason), "{error}");
        assert_eq!(chat.seen.lock().unwrap().len(), if error.is_temporary() { 8 } else { 3 });
        assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status='translating'"), 0);
        let before = b.count("SELECT count(*) FROM paragraphs WHERE translated_text IS NOT NULL");
        assert!(before > 0);
        b.settings.translator = good;
        assert_eq!(b.run().await, DONE);
        let again = b.mock.requests("translation").iter().any(|r| r["translate"][0]["id"] == "ch01_p001");
        assert!(!again, "finished text is not paid for twice");
    }
}

#[tokio::test]
async fn short_outages_are_waited_out() {
    let b = book(1, 10, false, Some(|_, n| (n % 2 == 1).then_some(Err(LlmError::RateLimited(None))))).await;
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.count("SELECT sum(retry_count) FROM chunks"), 0);
}

#[tokio::test]
async fn oversized_replies_are_split() {
    fn cut(r: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        let v: serde_json::Value = serde_json::from_str(&r.user).unwrap();
        (r.schema_name == "translation" && v["translate"].as_array().unwrap().len() > 3)
            .then(|| Ok(ChatReply { truncated: true, ..reply("{\"paragraphs\":[{".into()) }))
    }
    let b = book(1, 20, false, Some(cut)).await;
    assert_eq!(b.run().await, DONE);
    assert_eq!(b.count("SELECT sum(retry_count) FROM chunks"), 0);
}

#[tokio::test]
async fn hopeless_models_stop_early_and_block_export() {
    let b = book(2, 40, false, Some(|r, _| (r.schema_name == "translation").then(|| Ok(reply("   ".into()))))).await;
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::RepeatedFailures, None));
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status='qa_failed_deterministic'"), 3);
    assert!(matches!(export_book(&b.store, ExportMode::AcceptAsReader, true, None).await, Err(BookError::NotReady(_))));
    assert!(export_book(&b.store, ExportMode::Draft, true, None).await.is_ok());
}

#[tokio::test]
async fn a_refused_passage_does_not_stop_the_book() {
    fn refuse(r: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        (r.schema_name == "translation" && r.user.contains("\"id\":\"ch01_p001\",\"text\""))
            .then_some(Err(LlmError::Refused))
    }
    let b = book(2, 30, false, Some(refuse)).await;
    assert_eq!(b.run().await, Outcome::Finished { failed: 1 });
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE last_error_code='provider_refusal'"), 1);
}

#[tokio::test]
async fn spending_limit_and_cancel_stop_the_job() {
    let mut b = book(2, 40, false, None).await;
    b.settings.critic = None;
    let price = iveq_llm::cost::Price { input: 1.0, cached: 1.0, output: 1.0, deepseek_peak: 1.0 };
    b.settings.translator.price = Some(price);
    b.settings.spending_limit_micros = Some(3000);
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::SpendingLimit, Some(ErrorCode::BudgetReached)));
    assert_eq!(b.mock.seen.lock().unwrap().len(), 2);
    b.settings.spending_limit_micros = None;
    let token = CancellationToken::new();
    let stop = token.clone();
    let engine = Engine::new(b.store.clone(), b.settings.clone(), token, move |e| {
        if matches!(e, AppEvent::JobProgress { .. }) {
            stop.cancel();
        }
    });
    assert_eq!(engine.run().await.unwrap(), Outcome::Cancelled);
    assert_eq!(b.run().await, DONE);
}

#[tokio::test]
async fn waits_for_cheaper_hours_only_when_asked() {
    // Busy hours end 60 ms after the test starts.
    fn clock() -> jiff::Timestamp {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let passed = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as i64;
        let end: jiff::Timestamp = "2026-12-22T04:00:00Z".parse().unwrap();
        jiff::Timestamp::from_millisecond(end.as_millisecond() - 60 + passed).unwrap()
    }
    let mut b = book(2, 30, false, None).await;
    let price = iveq_llm::cost::Price { input: 1.0, cached: 1.0, output: 1.0, deepseek_peak: 2.0 };
    for m in [&mut b.settings.translator, &mut b.settings.extractor] {
        m.price = Some(price);
    }
    b.settings.critic = None;
    b.settings.off_peak = true;
    let mut busy = b.settings.clone();
    busy.clock = || "2026-12-22T02:00:00Z".parse().unwrap();
    b.settings.clock = clock;
    let seen: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let (list, mock) = (seen.clone(), b.mock.clone());
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), move |e| {
        if let AppEvent::JobState { job } = e
            && job.state == JobState::Running
        {
            if job.waiting_until.is_some() {
                assert!(mock.seen.lock().unwrap().is_empty(), "something was sent in busy hours");
            }
            list.lock().unwrap().push(job.waiting_until);
        }
    });
    assert_eq!(engine.run().await.unwrap(), DONE);
    assert_eq!(*seen.lock().unwrap(), [None, Some("2026-12-22T04:00:00Z".into()), None]);
    let at_base_price = b.mock.seen.lock().unwrap().len() as i64 * 1500;
    assert_eq!(b.store.read(repo::spent).unwrap(), at_base_price);

    // What a person asks for is done at once, and a waiting run can be stopped.
    let again = Engine::new(b.store.clone(), busy.clone(), CancellationToken::new(), |_| {});
    let one = b.paragraphs().iter().find(|p| p.id.starts_with("ch01") && p.translated.is_some()).unwrap().id.clone();
    let asked = tokio::time::timeout(Duration::from_secs(5), again.revise(&[one], "Shorter.")).await;
    assert!(asked.expect("it waited").unwrap().is_ok());
    let fresh = book(1, 5, false, None).await;
    let mut settings = busy;
    settings.translator = StageModel { price: Some(price), ..fresh.settings.translator.clone() };
    let stop = CancellationToken::new();
    let token = stop.clone();
    let waiting = Engine::new(fresh.store.clone(), settings, stop, move |e| {
        if matches!(&e, AppEvent::JobState { job } if job.waiting_until.is_some()) {
            token.cancel();
        }
    });
    assert_eq!(waiting.run().await.unwrap(), Outcome::Cancelled);
    assert!(fresh.mock.seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_edit_made_during_a_run_always_wins() {
    let b = book(1, 40, true, None).await;
    let edited: Arc<Mutex<Vec<String>>> = Arc::default();
    let (store, list) = (b.store.clone(), edited.clone());
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), move |e| {
        // Edit every paragraph the moment it appears, while its chunk is in work.
        if let AppEvent::ParagraphChanged { paragraph_id, revision } = e {
            let (store, list) = (store.clone(), list.clone());
            tokio::spawn(async move {
                let id = paragraph_id.clone();
                if store.write(move |tx| repo::save_human_text(tx, &id, "Mine.", revision)).await.unwrap() {
                    list.lock().unwrap().push(paragraph_id);
                }
            });
        }
    });
    assert!(matches!(engine.run().await.unwrap(), Outcome::Finished { .. }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let edited = edited.lock().unwrap().clone();
    assert!(edited.len() > 20);
    for p in b.paragraphs().iter().filter(|p| edited.contains(&p.id)) {
        assert_eq!(p.translated.as_deref(), Some("Mine."), "{}", p.id);
    }
}

#[tokio::test]
async fn editor_view_leaves_decisions_to_the_person() {
    let mut b = book(2, 40, true, None).await;
    b.settings.policy = ViewMode::Editor;
    assert!(matches!(b.run().await, Outcome::Finished { .. }));
    assert_eq!(b.count("SELECT sum(auto_fix_count) FROM chunks"), 0);
    assert!(b.count("SELECT count(*) FROM chunks WHERE status='qa_flagged_llm'") > 0);
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status='approved'"), 0);
}

#[tokio::test]
async fn an_unusable_critic_never_blocks() {
    let b = book(1, 20, false, Some(|r, _| (r.schema_name == "review").then(|| Ok(reply("no idea".into()))))).await;
    assert_eq!(b.run().await, DONE);
    assert!(b.count("SELECT count(*) FROM chunks WHERE critic_state='error'") > 0);
}

#[tokio::test]
async fn a_fix_the_critic_dislikes_is_thrown_away() {
    fn grumble(r: &ChatRequest, _: usize) -> Option<Result<ChatReply, LlmError>> {
        let mut v = answer(r, false);
        if r.schema_name == "review" {
            let input: serde_json::Value = serde_json::from_str(&r.user).unwrap();
            v["issues"] = serde_json::json!([{"paragraph_id": input["paragraphs"][0]["id"], "category": "omission", "severity": "major", "explanation": "x"}]);
        }
        Some(Ok(reply(v.to_string())))
    }
    let b = book(1, 20, false, Some(grumble)).await;
    assert_eq!(b.run().await, DONE);
    assert!(b.paragraphs().iter().all(|p| !p.translated.as_deref().unwrap_or("").starts_with("Revised.")));
    let doubtful = b.store.read(repo::uncertain).unwrap();
    assert!(!doubtful.is_empty());
    for (id, _) in doubtful {
        let revision = b.paragraphs().iter().find(|p| p.id == id).unwrap().revision;
        b.store.write(move |tx| repo::save_human_text(tx, &id, "Mine.", revision)).await.unwrap();
    }
    assert!(b.store.read(repo::uncertain).unwrap().is_empty(), "remarks go with the text they were about");
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status='qa_flagged_llm'"), 0);
}

#[tokio::test]
async fn rename_can_be_undone() {
    let b = book(1, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    let before: Vec<_> = b.paragraphs().into_iter().map(|p| p.translated).collect();
    b.store.write(|tx| Ok(tx.execute("UPDATE paragraphs SET human_edited=1 WHERE id='ch01_p003'", [])?)).await.unwrap();
    let plan = rename::preview(&b.store, "rain", "snow").unwrap();
    assert!(plan.matches.len() > 3 && plan.matches.iter().all(|m| m.paragraph_id != "ch01_p003"));
    let batch = rename::apply(&b.store, plan).await.unwrap();
    assert!(b.paragraphs().iter().any(|p| p.translated.as_deref().unwrap().contains("snow")));
    rename::undo(&b.store, batch).await.unwrap();
    assert_eq!(before, b.paragraphs().into_iter().map(|p| p.translated).collect::<Vec<_>>());
}

#[tokio::test]
async fn a_readers_remark_rewrites_one_paragraph_only() {
    let b = book(1, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    let before = b.paragraphs();
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let changed = engine.revise(&["ch01_p005".into()], "Wrong person is speaking.").await.unwrap().unwrap();
    assert_eq!(changed, ["ch01_p005"]);
    let sent = b.mock.requests("translation").pop().unwrap();
    assert_eq!(sent["translate"][0]["reviewer_comments"][0], "Wrong person is speaking.");
    for (old, new) in before.iter().zip(b.paragraphs()) {
        assert_eq!(old.translated != new.translated, new.id == "ch01_p005", "{}", new.id);
    }
    b.store.write(|tx| repo::save_human_text(tx, "ch01_p006", "Mine.", 1)).await.unwrap();
    assert!(engine.revise(&["ch01_p006".into()], "x").await.unwrap().unwrap().is_empty(), "locked text stays");
}

#[tokio::test]
async fn pronoun_answers_reach_text_that_already_exists() {
    let mut b = book(2, 10, false, None).await;
    b.settings.pause_after_first_chapter = true;
    b.run().await;
    let (id, q) = b.store.read(repo::open_questions).unwrap().remove(0);
    let before = b.mock.requests("translation").len();
    b.store.write(move |tx| repo::answer_question(tx, id, "she/her")).await.unwrap();
    assert!(!b.store.read(repo::stale).unwrap().is_empty());
    assert_eq!(b.run().await, DONE);
    assert!(b.store.read(repo::stale).unwrap().is_empty());
    let first = &b.mock.requests("translation")[before];
    assert!(first["translate"][0]["reviewer_comments"][0].as_str().unwrap().contains("glossary"));
    assert_eq!(first["glossary"][0]["pronouns"], "she/her");
    assert_eq!(
        first["glossary"][0]["source"],
        b.store.read(repo::lore).unwrap().iter().find(|l| l.id == q.entry_id).unwrap().source_term
    );
}

/// Changes the text of every translated paragraph that `f` picks.
fn change(
    r: &ChatRequest,
    f: impl Fn(&serde_json::Value, &str) -> Option<String>,
) -> Option<Result<ChatReply, LlmError>> {
    let input: serde_json::Value = serde_json::from_str(&r.user).unwrap();
    let mut out = answer(r, false);
    for (p, sent) in out["paragraphs"].as_array_mut()?.iter_mut().zip(input["translate"].as_array()?) {
        if let Some(text) = f(sent, p["text"].as_str()?) {
            p["text"] = text.into();
        }
    }
    Some(Ok(reply(out.to_string())))
}

#[tokio::test]
async fn a_wrong_name_is_noticed_and_the_right_one_suggested() {
    let hook: Hook = |r, _| {
        (r.schema_name == "translation").then(|| {
            change(r, |sent, text| {
                let source = sent["text"].as_str()?;
                let first_try = sent["problems"].is_null();
                let name = if source.contains("で25度目") && first_try { "Onizuka" } else { "Kurosaki" };
                source.contains("黒崎").then(|| format!("{name} waited. {text}"))
            })
        })?
    };
    let b = book(1, 30, false, Some(hook)).await;
    assert_eq!(b.run().await, DONE);
    assert!(b.paragraphs().iter().all(|p| !p.translated.as_ref().unwrap().contains("Onizuka")));
    let sent = b.mock.requests("translation");
    let problems: Vec<String> = (sent.iter().flat_map(|r| r["translate"].as_array().unwrap()))
        .filter_map(|p| Some(p["problems"].as_array()?[0].as_str()?.to_string()))
        .collect();
    assert_eq!(problems, ["The name “Onizuka” looks wrong: elsewhere the book writes 黒崎 as “Kurosaki”."]);
    // Known from the text alone, before the glossary has it.
    let last = sent.last().unwrap();
    assert_eq!(
        last["unconfirmed_suggestions"][0],
        serde_json::json!({"source": "黒崎", "english": "Kurosaki", "type": "name"})
    );
}

#[tokio::test]
async fn failed_reviews_are_done_again_by_the_next_run() {
    let b = book(2, 20, false, Some(|r, _| (r.schema_name == "review").then(|| Ok(reply("no idea".into()))))).await;
    assert_eq!(b.run().await, DONE);
    let failed = "SELECT count(*) FROM chunks WHERE critic_state='error'";
    assert!(b.count(failed) > 0);
    let translated = b.mock.requests("translation").len();
    let mock = Arc::new(Mock::default());
    let mut settings = b.settings.clone();
    for stage in [&mut settings.translator, &mut settings.extractor] {
        stage.chat = mock.clone();
    }
    settings.critic.as_mut().unwrap().chat = mock.clone();
    let again = Engine::new(b.store.clone(), settings, CancellationToken::new(), |_| {});
    assert_eq!(again.run().await.unwrap(), DONE);
    assert_eq!((b.count(failed), mock.requests("translation").len()), (0, 0));
    assert!(translated > 0 && !mock.requests("review").is_empty());
}

#[tokio::test]
async fn a_repeated_title_is_translated_once_and_asked_about() {
    let page = "<p>第一話　蟹</p>".to_string() + &"<p>彼は雨の中で静かに待っていた。</p>".repeat(20);
    let html = format!(
        "<html><head><title>本</title></head><body><h1>表紙</h1>{page}<h1>目次</h1>{page}<h1>第一話　蟹</h1>{page}</body></html>"
    );
    let mut b = book(
        1,
        1,
        false,
        Some(|r, n| {
            // The model never writes a title the same way twice.
            (r.schema_name == "translation").then_some(n).and_then(|n| {
                change(r, |sent, _| sent["text"].as_str()?.contains("蟹").then(|| format!("Chapter {n}: The Crab {n}")))
            })
        }),
    )
    .await;
    b.store = Store::open(&b._dir.path().join("titles.iveq")).unwrap();
    let book = import_html(html.into_bytes(), "b", &|_| None).unwrap();
    save_new(&b.store, "b", (SourceLang::Ja, TargetLang::En), book, &[]).await.unwrap();
    assert_eq!(b.run().await, DONE);
    let titles: Vec<String> =
        b.paragraphs().into_iter().filter(|p| p.source_text.contains("蟹")).filter_map(|p| p.translated).collect();
    assert!(titles.len() >= 4 && titles.iter().all(|t| *t == titles[0]), "{titles:?}");
    let lore = b.store.read(repo::lore).unwrap();
    let crab = lore.iter().find(|l| l.source_term == "蟹").unwrap();
    assert!(titles[0].ends_with(crab.target_term.as_ref().unwrap()) && crab.status == LoreStatus::PendingReview);
    let asked = b.store.read(repo::open_questions).unwrap();
    assert!(asked.iter().any(|(_, q)| q.entry_id == crab.id && q.kind == QuestionKind::TermChoice));
}

#[tokio::test]
async fn remarks_end_up_where_they_belong() {
    let b = book(1, 12, false, Some(|r, _| {
        let input: serde_json::Value = serde_json::from_str(&r.user).unwrap();
        let rows = (r.schema_name == "review").then(|| input["paragraphs"].as_array().unwrap().clone())?;
        let issue = |p: &str, explanation: &str, better: Option<&str>| {
            serde_json::json!({"paragraph_id": p, "category": "mistranslation", "severity": "minor", "explanation": explanation, "suggested_revision": better})
        };
        let issues = if rows.iter().any(|p| p["id"] == "ch01_p004") && rows.iter().any(|p| p["id"] == "ch01_p005") {
            vec![
                // Paragraph 5 is the only one with the fourth wait.
                issue("ch01_p004", "“不” is added, but the source says \"の下で4度目の雨やみを\".", Some("Wrong place.")),
                issue("ch01_p004", "It says 「の下で3度目の雨やみを」, not 「の下で4度目の雨やみを」.", None),
                issue("ch01_p004", "与下一段的“の下で5度目の雨やみを”重复。", None),
                issue("ch01_p003", "The words 「雨やみを静かに待っていた」 are in every paragraph.", None),
                issue("ch01_p002", "Close to the source, and the wording is fine. No issue.", None),
                issue("ch01_p002", "“大意相同”，因此没有问题。", None),
            ]
        } else {
            vec![]
        };
        Some(Ok(reply(serde_json::json!({"issues": issues}).to_string())))
    }))
    .await;
    assert_eq!(b.run().await, DONE);
    let sql = "SELECT paragraph_id,suggested_revision IS NOT NULL FROM qa_issues ORDER BY id";
    let kept: Vec<(String, bool)> = b
        .store
        .read(|db| Ok(db.prepare(sql)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?))
        .unwrap();
    let at: Vec<&str> = kept.iter().map(|k| k.0.as_str()).collect();
    assert_eq!(at, ["ch01_p005", "ch01_p004", "ch01_p004", "ch01_p003"]);
    assert!(kept.iter().all(|k| !k.1));
}

fn flagged(b: &Book) -> Vec<ChunkView> {
    let all = b.store.read(|db| iveq_store::editor::chapter_view(db, "ch01")).unwrap();
    all.into_iter().filter(|c| c.status == ChunkStatus::QaFlaggedLlm).collect()
}

#[tokio::test]
async fn comments_redo_only_their_own_paragraphs() {
    let mut b = book(1, 20, false, None).await;
    b.settings.policy = ViewMode::Editor;
    assert_eq!(b.run().await, DONE);
    let before = b.paragraphs();
    b.store
        .write(|tx| {
            repo::save_human_text(tx, "ch01_p006", "Mine.", 1)?;
            for id in ["ch01_p005", "ch01_p006"] {
                iveq_store::editor::add_comment(tx, id, NoteCategory::TooStiff, "Shorter.")?;
            }
            Ok(())
        })
        .await
        .unwrap();
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let chunk = b.paragraphs().iter().find(|p| p.id == "ch01_p005").unwrap().chunk_id.clone().unwrap();
    assert_eq!(engine.retry(std::slice::from_ref(&chunk)).await.unwrap().unwrap(), 1);
    let sent = b.mock.requests("translation").pop().unwrap();
    assert!(sent["translate"][0]["reviewer_comments"][0].as_str().unwrap().ends_with("fiction. Shorter."));
    for (old, new) in before.iter().zip(b.paragraphs()) {
        assert_eq!(
            old.translated != new.translated,
            ["ch01_p005", "ch01_p006"].contains(&new.id.as_str()),
            "{}",
            new.id
        );
    }
    assert_eq!(b.paragraphs().iter().find(|p| p.id == "ch01_p006").unwrap().translated.as_deref(), Some("Mine."));
    let open = "SELECT count(*) FROM review_comments WHERE state='open'";
    assert_eq!(b.count(open), 1, "the comment on locked text still waits for an answer");
}

#[tokio::test]
async fn failed_and_outdated_parts_can_be_redone() {
    // The model leaves out every first paragraph until it is asked again.
    fn lazy(r: &ChatRequest, n: usize) -> Option<Result<ChatReply, LlmError>> {
        let mut v = answer(r, false);
        if n < 1000 && r.schema_name == "translation" {
            v["paragraphs"].as_array_mut().unwrap().retain(|p| p["id"] != "ch01_p004");
        }
        Some(Ok(reply(v.to_string())))
    }
    let mut b = book(1, 20, false, Some(lazy)).await;
    b.settings.policy = ViewMode::Editor;
    assert_eq!(b.run().await, Outcome::Finished { failed: 1 });
    let good = Arc::new(Mock::default());
    b.settings.translator.chat = good.clone();
    b.settings.critic = Some(StageModel { chat: good.clone(), ..b.settings.translator.clone() });
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let failed = "SELECT id FROM chunks WHERE status='qa_failed_deterministic'";
    let id: String = b.store.read(|db| Ok(db.query_row(failed, [], |r| r.get(0))?)).unwrap();
    assert_eq!(engine.retry(std::slice::from_ref(&id)).await.unwrap().unwrap(), 1, "finished paragraphs are kept");
    assert_eq!(good.requests("translation")[0]["translate"].as_array().unwrap().len(), 1);
    assert_eq!(b.count("SELECT count(*) FROM chunks WHERE status<>'translated'"), 0);
    let checked = "SELECT count(*) FROM chunks WHERE chapter_id='ch01' AND critic_state<>'passed'";
    assert_eq!(b.count(checked), 0, "the new text is reviewed too");

    let chunk = id.clone();
    b.store.write(move |tx| iveq_store::editor::mark_stale(tx, &[chunk])).await.unwrap();
    engine.retry(std::slice::from_ref(&id)).await.unwrap().unwrap();
    assert!(b.store.read(repo::stale).unwrap().is_empty());
}

#[tokio::test]
async fn doubts_about_old_text_survive_a_retry_of_something_else() {
    let mut b = book(1, 40, true, None).await;
    b.settings.policy = ViewMode::Editor;
    b.run().await;
    let rows = flagged(&b);
    let issues: Vec<&QaIssue> = rows.iter().flat_map(|c| &c.paragraphs).flat_map(|p| &p.issues).collect();
    assert!(issues.iter().any(|i| i.can_accept), "{issues:?}");
    let (chunk, paragraph) = (rows[0].id.clone(), rows[0].paragraphs[0].id.clone());
    b.store
        .write(move |tx| {
            // A suspicious but usable paragraph from an earlier try.
            tx.execute("INSERT INTO qa_reports(id,chunk_id,attempt_id,pass,ok,created_at) VALUES(9999,?1,'x','deterministic',0,'x')", [&chunk])?;
            tx.execute("INSERT INTO qa_issues(report_id,paragraph_id,category,severity,explanation) VALUES(9999,?1,'length','major','short')", [&paragraph])?;
            tx.execute("UPDATE chunks SET status='translating' WHERE id=?1", [&chunk])?;
            let s = repo::finish_checks(tx, &chunk, "y", &["other".into()], &[], false, true, None)?;
            assert_eq!(s, ChunkStatus::QaFailedDeterministic);
            tx.execute("UPDATE chunks SET status='translating' WHERE id=?1", [&chunk])?;
            assert_eq!(repo::finish_checks(tx, &chunk, "z", &[paragraph], &[], false, true, None)?, ChunkStatus::Translated);
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn notes_are_translated_for_display_and_paid_for_once() {
    let b = book(1, 3, false, None).await;
    assert_eq!(b.run().await, DONE);
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let lore = b.store.read(repo::lore).unwrap();
    let name = lore[0].target_term.clone().unwrap();
    let story = b.store.read(|db| repo::memory(db, 9, 3)).unwrap().story;
    let notes: Vec<String> = (0..25).map(|n| format!("{name} opens door {}.", n % 24)).collect();
    let done = engine.translate_notes(&notes, TargetLang::ZhHans).await.unwrap().unwrap();
    assert!(done.iter().all(|t| t.as_ref().unwrap().starts_with("译文")) && done[0] == done[24] && done[0] != done[1]);

    let sent = b.mock.requests("translated_notes");
    assert_eq!(sent.iter().map(|r| r["notes"].as_array().unwrap().len()).collect::<Vec<_>>(), [20, 4]);
    assert_eq!(sent[0]["names"][0], name.as_str());
    assert_eq!(engine.translate_notes(&notes, TargetLang::ZhHans).await.unwrap().unwrap(), done);
    assert_eq!(b.mock.requests("translated_notes").len(), 2, "kept");
    engine.translate_notes(&notes[..1], TargetLang::En).await.unwrap().unwrap();
    assert_eq!(b.mock.requests("translated_notes").len(), 3, "another language");
    // What the model reads is as before.
    assert_eq!(b.store.read(|db| repo::memory(db, 9, 3)).unwrap().story, story);
}

#[tokio::test]
async fn a_note_without_a_usable_translation_stays_as_it_is() {
    let b = book(
        1,
        3,
        false,
        Some(|r, _| {
            let text =
                r#"{"notes":[{"id":0,"text":"zero"},{"id":2,"text":"二"},{"id":3,"text":" "},{"id":9,"text":"nine"}]}"#;
            (r.schema_name == "translated_notes").then(|| Ok(reply(text.into())))
        }),
    )
    .await;
    assert_eq!(b.run().await, DONE);
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let notes = ["One.", "Two.", "Three."].map(String::from);
    let done = engine.translate_notes(&notes, TargetLang::ZhHans).await.unwrap().unwrap();
    assert_eq!(done, [None, Some("二".to_string()), None]);
}

fn about(paragraph: &str) -> Question {
    let (marked, question) = (Some("門".to_string()), "Why gate?".to_string());
    Question { paragraph: paragraph.into(), marked, question, elsewhere: vec![] }
}

#[tokio::test]
async fn a_question_brings_its_surroundings_and_changes_nothing() {
    let b = book(2, 30, false, None).await;
    assert_eq!(b.run().await, DONE);
    let before = b.paragraphs();
    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    engine.ask(about("ch02_p028")).await.unwrap().unwrap().unwrap();
    let elsewhere = before.iter().filter(|p| p.id == "ch01_p004").cloned().collect();
    let a = engine.ask(Question { elsewhere, ..about("ch02_p028") }).await.unwrap().unwrap().unwrap();
    assert_eq!((a.answer.as_str(), a.current), ("Answer 2 about “門”.", true));
    let suggestion = a.suggestion.unwrap();
    assert!(suggestion.starts_with("Reworded. ") && suggestion.contains("[[TAG_01]]"), "{suggestion}");

    let sent = b.mock.requests("passage_answer").pop().unwrap();
    let ids = |k: &str| sent[k].as_array().unwrap().iter().map(|p| p["id"].clone()).collect::<Vec<_>>();
    assert_eq!((ids("before").last().unwrap(), &ids("after")[0]), (&"ch02_p027".into(), &"ch02_p029".into()));
    assert!(ids("before").len() < 27, "only what is near");
    assert_eq!(ids("elsewhere"), ["ch01_p004"]);
    assert!(
        sent["earlier_questions"][0]["question"] == "Why gate?" && sent["earlier_questions"][0]["outdated"].is_null()
    );
    assert!(sent["story_so_far"].is_string() && sent["style"]["tone"].is_string());
    assert!(sent["passage"]["source"].as_str().unwrap().contains("<t1>") && sent["passage"]["readings"].is_array());
    let same =
        |a: &repo::ParagraphRow, b: &repo::ParagraphRow| (&a.translated, a.revision) == (&b.translated, b.revision);
    assert!(before.iter().zip(&b.paragraphs()).all(|(x, y)| same(x, y)));
}

#[tokio::test]
async fn answers_that_cannot_be_used_do_no_harm() {
    fn say(r: &ChatRequest, text: &str) -> Option<Result<ChatReply, LlmError>> {
        (r.schema_name == "passage_answer").then(|| Ok(reply(text.into())))
    }
    let cases: [(Hook, Option<&str>); 4] = [
        (|r, _| say(r, r#"{"answer":"The <t1>gate</t1>.","suggested_revision":"No markers."}"#), Some("The gate.")),
        (|r, _| say(r, "It is a temple gate."), Some("It is a temple gate.")),
        (|r, _| say(r, r#"{"answer":"cut o"#), None),
        (|r, _| say(r, r#"{"answer":" "}"#), None),
    ];
    for (said, want) in cases {
        let b = book(1, 3, false, Some(said)).await;
        assert_eq!(b.run().await, DONE);
        let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
        let a = engine.ask(about("ch01_p002")).await.unwrap().unwrap();
        assert_eq!(a.as_ref().map(|a| a.answer.as_str()), want);
        assert!(a.is_none_or(|a| a.suggestion.is_none()));
    }
}

/// Where these words stand in the visible text.
fn mark(p: &repo::ParagraphRow, words: &str) -> MarkedWords {
    let plain = plain_text(p.translated.as_deref().unwrap());
    let start = plain[..plain.find(words).unwrap()].chars().count() as u32;
    MarkedWords { start, end: start + words.chars().count() as u32, revision: p.revision }
}

#[tokio::test]
async fn marked_words_are_translated_again_and_nothing_else() {
    let b = book(1, 20, false, None).await;
    assert_eq!(b.run().await, DONE);
    let before = b.paragraphs();
    let p = before.iter().find(|p| p.id == "ch01_p010").unwrap();
    let old = p.translated.clone().unwrap();
    let last = plain_text(&old).split(' ').next_back().unwrap().to_string();
    let at = old.rfind(&last).unwrap();
    let plain = plain_text(&old);
    let start = plain[..plain.rfind(&last).unwrap()].chars().count() as u32;
    let marked = MarkedWords { start, end: start + 2, revision: p.revision };

    let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
    let new = engine.redo_words(&p.id, &marked, "Softer.").await.unwrap().unwrap().unwrap();
    assert_eq!((new.text, new.revision), (format!("{}anew {}", &old[..at], &old[at..]), p.revision));
    let sent = b.mock.requests("new_words").pop().unwrap();
    assert_eq!((&sent["marked"], &sent["editor_wish"]), (&last.into(), &"Softer.".into()), "whole words");
    assert_eq!(sent["before"].as_array().unwrap().last().unwrap()["id"], "ch01_p009");
    assert_eq!(sent["after"][0]["id"], "ch01_p011");

    // Whole passages, in two parts of the chapter.
    let ids = ["ch01_p002".to_string(), "ch01_p018".to_string()];
    let new = engine.redo_passages(&ids, "Shorter.").await.unwrap().unwrap();
    assert_eq!(new.iter().map(|n| &n.paragraph_id).collect::<Vec<_>>(), ids.iter().collect::<Vec<_>>());
    assert!(new.iter().all(|n| n.text.starts_with("Revised. ")));
    let sent = b.mock.requests("translation").pop().unwrap();
    assert_eq!(sent["translate"].as_array().unwrap().len(), 1, "only what was asked for");
    assert!(sent["translate"][0]["reviewer_comments"][0].as_str().unwrap().ends_with("Shorter."));
    assert!(sent["read_only"].as_array().unwrap().len() > 1);

    // Nothing is saved, not even for a person to find later.
    let same =
        |x: &repo::ParagraphRow, y: &repo::ParagraphRow| (&x.translated, x.revision) == (&y.translated, y.revision);
    assert!(before.iter().zip(&b.paragraphs()).all(|(x, y)| same(x, y)));
}

#[tokio::test]
async fn new_words_that_do_not_fit_are_refused() {
    fn say(r: &ChatRequest, text: &str) -> Option<Result<ChatReply, LlmError>> {
        (r.schema_name == "new_words").then(|| Ok(reply(text.into())))
    }
    let cases: [(Hook, bool); 5] = [
        (|r, _| say(r, r#"{"replacement":"a <t9>gate</t9>"}"#), false),
        (|r, _| say(r, r#"{"replacement":" "}"#), false),
        (|r, _| say(r, "Sure!"), false),
        // Corrected when told what is wrong.
        (
            |r, _| {
                say(
                    r,
                    if r.user.contains("\"problem\"") {
                        r#"{"replacement":"a gate"}"#
                    } else {
                        r#"{"replacement":"a 門"}"#
                    },
                )
            },
            true,
        ),
        (|_, _| None, true),
    ];
    for (n, (said, fits)) in cases.into_iter().enumerate() {
        let b = book(1, 3, false, Some(said)).await;
        assert_eq!(b.run().await, DONE);
        let p = b.paragraphs().into_iter().find(|p| p.id == "ch01_p002").unwrap();
        let word = plain_text(p.translated.as_deref().unwrap()).split(' ').next().unwrap().to_string();
        let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
        let new = engine.redo_words(&p.id, &mark(&p, &word), "").await.unwrap().unwrap();
        assert_eq!(new.is_some(), fits, "case {n}");
        assert!(new.is_none_or(|t| validate(&p.source_text, &t.text).is_empty() && !t.text.contains('門')));
    }
}

#[tokio::test]
async fn meaningful_readings_are_kept_for_chinese_books() {
    let html = "<title>剣</title><h1>第1章　剣士</h1><p>彼は<ruby>単独<rt>ソロ</rt></ruby>で<ruby>歩<rt>ある</rt></ruby>いていた。長い道だった。</p><p>朝の道を静かに歩いていた。</p>";
    for target in [TargetLang::ZhHans, TargetLang::En] {
        let mut b = book(1, 1, false, None).await;
        let dir = tempfile::tempdir().unwrap();
        b.store = Store::open(&dir.path().join("r.iveq")).unwrap();
        let made = import_html(html.as_bytes().to_vec(), "r", &|_| None).unwrap();
        save_new(&b.store, "r", (SourceLang::Ja, target), made, &[]).await.unwrap();
        assert_eq!(b.run().await, DONE);
        let asked = b.mock.requests("readings");
        let readings = b.store.read(|db| iveq_store::annotations::readings(db, None)).unwrap();
        if target == TargetLang::En {
            assert!(asked.is_empty() && readings.is_empty(), "never for English");
            continue;
        }
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(
            asked[0]["paragraphs"][0]["readings"],
            serde_json::json!([{"n": 1, "base": "単独", "reading": "ソロ"}])
        );
        let (id, found) = readings.first_key_value().map(|(k, v)| (k.clone(), v[0].clone())).unwrap();
        assert_eq!((found.reading.as_str(), found.placed), ("Solo", true));

        // Nothing is asked twice, and a person's edit is no reason to ask again.
        let row = b.paragraphs().into_iter().find(|p| p.id == id).unwrap();
        let (key, text) = (id.clone(), "完全不同。".to_string());
        b.store.write(move |tx| repo::save_human_text(tx, &key, &text, row.revision)).await.unwrap();
        assert_eq!(b.run().await, DONE);
        assert_eq!(b.mock.requests("readings").len(), 1);
        let now = b.store.read(|db| iveq_store::annotations::readings(db, None)).unwrap();
        assert!(!now[&id][0].placed, "its words are gone");

        // A page that is translated later has them at once, without another run.
        let made = import_html(html.as_bytes().to_vec(), "r", &|_| None).unwrap();
        let store = Store::open(&dir.path().join("s.iveq")).unwrap();
        save_new(&store, "s", (SourceLang::Ja, target), made, &[1]).await.unwrap();
        let mut settings = b.settings.clone();
        settings.extractor.chat = Arc::new(Mock::default());
        let later = Engine::new(store.clone(), settings, CancellationToken::new(), |_| {});
        assert_eq!(later.translate_page("ch01").await.unwrap(), Ok(()));
        assert_eq!(store.read(|db| iveq_store::annotations::readings(db, None)).unwrap().len(), 1);

        // One that was removed does not come back when the text is new.
        b.store.write(move |tx| iveq_store::annotations::remove(tx, found.id)).await.unwrap();
        b.store
            .write(|tx| Ok(tx.execute("UPDATE paragraphs SET human_edited=0, revision=revision+1", [])?))
            .await
            .unwrap();
        let engine = Engine::new(b.store.clone(), b.settings.clone(), CancellationToken::new(), |_| {});
        assert_eq!(iveq_pipeline::ruby::waiting(&b.store).unwrap().len(), 1);
        engine.add_readings().await.unwrap().unwrap();
        assert!(iveq_pipeline::ruby::waiting(&b.store).unwrap().is_empty());
        assert_eq!(b.mock.requests("readings").len(), 2);
        assert!(b.store.read(|db| iveq_store::annotations::readings(db, None)).unwrap().is_empty());
    }
}
