//! Names, story and voice from earlier volumes, against a stand-in provider.

use iveq_ingest::book::{TextRules, import_html, import_text};
use iveq_llm::client::{ChatReply, ChatRequest, LlmError};
use iveq_pipeline::{Engine, Outcome, Settings, StageModel, book::save_new, mock::Mock, series};
use iveq_store::{Store, editor, repo, series as saved};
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

type Hook = Box<dyn Fn(&ChatRequest, usize) -> Option<Result<ChatReply, LlmError>> + Send + Sync>;

/// "Kuchiki" is spelled differently in the first volume, and "Kurosakl" is a typo.
const FIRST: &str = "Kurosaki waited at the Gate with Kutsuki while the Rainfall went on. ";
const SECOND: &str = "Kurosaki and Kuchiki, who was called KUCHIKI once, went back to the Gate.\n\nHe’d stay. ";

async fn book(hook: Option<Hook>) -> Book {
    book_into(hook, TargetLang::En).await
}

async fn book_into(hook: Option<Hook>, into: TargetLang) -> Book {
    let mut html = String::from("<html><head><title>雨の本</title></head><body>");
    for c in 1..=2 {
        html += &format!("<h1>第{c}章　雨の夜</h1>");
        for p in 1..=30 {
            html += &format!(
                "<p>黒崎は門の下で{p}度目の雨やみを待っていた。朽木は空を見上げている。専門の話はしない。</p>"
            );
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("b.iveq")).unwrap();
    save_new(&store, "b", (SourceLang::Ja, into), import_html(html.into_bytes(), "b", &|_| None).unwrap(), &[])
        .await
        .unwrap();
    let mock = Arc::new(Mock { hook, ..Mock::default() });
    let model =
        StageModel { chat: mock.clone(), model: "m".into(), thinking: false, temperature: Some(0.2), price: None };
    let mut settings = Settings::new(model);
    settings.backoff = Duration::from_millis(1);
    Book { _dir: dir, store, mock, settings }
}

fn volume(text: &str, times: usize) -> iveq_store::series::Volume {
    let text: String = (0..times).map(|_| format!("{text}\n\n")).collect::<String>() + "Kurosakl fell.";
    series::volume(&import_text(text.as_bytes(), "Volume", &TextRules::default()).unwrap(), TargetLang::En).unwrap()
}

impl Book {
    async fn earlier_volumes(&self) {
        series::set_volumes(&self.store, vec![volume(FIRST, 700), volume(SECOND, 600)]).await.unwrap();
    }
    async fn run(&self) -> Outcome {
        Engine::new(self.store.clone(), self.settings.clone(), CancellationToken::new(), |_| {}).run().await.unwrap()
    }
    fn lore(&self) -> Vec<LoreEntry> {
        self.store.read(repo::lore).unwrap()
    }
    fn found(&self, term: &str) -> (LoreEntry, SeriesMatch) {
        let l = self.lore().into_iter().find(|l| l.source_term == term).unwrap_or_else(|| panic!("no {term}"));
        let m = self.store.read(saved::matches).unwrap().into_iter().find(|m| m.entry_id == l.id).unwrap();
        (l, m)
    }
}

const REVIEW: Outcome = Outcome::Paused(PauseReason::SeriesReview, None);

#[tokio::test]
async fn names_from_earlier_volumes_wait_for_a_person_before_anything_is_translated() {
    let b = book(None).await;
    b.earlier_volumes().await;
    assert_eq!(b.run().await, REVIEW);
    assert!(b.mock.requests("translation").is_empty());
    let mut terms: Vec<String> = b.lore().into_iter().map(|l| l.source_term).collect();
    terms.sort();
    assert_eq!(terms, ["朽木", "門", "雨", "黒崎"], "空 has no counterpart, so it is new and not proposed");
    assert!(b.lore().iter().all(|l| l.status == LoreStatus::PendingReview && l.origin == LoreOrigin::Prescan));

    // Both spellings are offered, and the latest volume's comes first.
    let (l, m) = b.found("朽木");
    let offered: Vec<(&str, u32)> = m.options.iter().map(|o| (o.name.as_str(), o.volume)).collect();
    assert_eq!(offered, [("Kuchiki", 2), ("Kutsuki", 1)]);
    assert!(m.options.iter().all(|o| o.uses > 1));
    assert_eq!((l.target_term.as_deref(), m.sure), (Some("Kuchiki"), false));
    // The scan missed this one; searching found it, and it is matched exactly.
    assert_eq!(b.found("門").0.match_mode, MatchMode::Exact);

    let compared = &b.mock.requests("series_match")[0];
    let known: Vec<&str> =
        compared["earlier_names"].as_array().unwrap().iter().map(|k| k["name"].as_str().unwrap()).collect();
    assert!(known.contains(&"Kurosaki") && !known.contains(&"Kurosakl"), "{known:?}");
    for r in b.mock.seen.lock().unwrap().iter() {
        assert_eq!(r.thinking, r.schema_name == "series_match", "{}", r.schema_name);
    }

    // Each volume's events are merged into the story of the volumes before it.
    let recaps = b.mock.requests("series_recap");
    assert_eq!(recaps.len(), 2);
    assert!(recaps[0]["earlier"].is_null() && recaps[1]["earlier"].as_str().unwrap().starts_with("Earlier, "));
    let parts = b.mock.requests("series_read").len();
    let merged: usize = recaps.iter().map(|r| r["volume"].as_array().unwrap().len()).sum();
    assert_eq!(merged, parts);

    // A person approves one name. The others stay suggestions.
    let id = b.found("黒崎").0.id;
    b.store.write(move |tx| repo::review_lore(tx, &id, true)).await.unwrap();
    assert_eq!(b.run().await, Outcome::Paused(PauseReason::QuestionsAfterChapterOne, None));
    let sent = b.mock.requests("translation");
    let body = sent.iter().find(|r| r["translate"][0]["id"] == "ch01_p001").unwrap();
    assert_eq!(body["glossary"].as_array().unwrap().len(), 1);
    assert_eq!(body["glossary"][0]["english"], "Kurosaki");
    assert!(body["unconfirmed_suggestions"].to_string().contains("Kuchiki"));
    assert!(body["story_so_far"].as_str().unwrap().starts_with("Earlier, "));
    let seen = b.mock.seen.lock().unwrap();
    let system = &seen.iter().find(|r| r.schema_name == "translation").unwrap().system;
    assert!(system.contains("First person, dry humor.") && system.contains("Match its voice"));
}

#[tokio::test]
async fn stopping_anywhere_repeats_nothing_and_changes_nothing() {
    let whole = book(None).await;
    whole.earlier_volumes().await;
    assert_eq!(whole.run().await, REVIEW);
    let requests = whole.mock.seen.lock().unwrap().len();
    let summary = |b: &Book| {
        let mut all: Vec<_> = b
            .lore()
            .into_iter()
            .map(|l| (l.source_term.clone(), l.target_term, b.found(&l.source_term).1.options))
            .collect();
        all.sort_by(|a, b| a.0.cmp(&b.0));
        all
    };

    // The service refuses the key once at every request, which stops the run.
    let last = Arc::new(Mutex::new(String::new()));
    let hook: Hook = Box::new(move |r, _| {
        let mut last = last.lock().unwrap();
        let again = *last == r.user;
        *last = r.user.clone();
        (!again).then_some(Err(LlmError::KeyInvalid))
    });
    let mut b = book(Some(hook)).await;
    b.settings.reviews_at_once = 1;
    b.earlier_volumes().await;
    let mut stops = 0;
    loop {
        match b.run().await {
            Outcome::Paused(PauseReason::KeyProblem, _) => stops += 1,
            other => break assert_eq!(other, REVIEW),
        }
    }
    assert_eq!(stops, requests, "every request was interrupted once");
    assert_eq!(b.mock.seen.lock().unwrap().len(), 2 * requests, "and only then sent again");
    assert_eq!(summary(&b), summary(&whole));
}

#[tokio::test]
async fn unusable_answers_do_not_block_the_book() {
    let hook: Hook = Box::new(|r, _| {
        r.schema_name.starts_with("series").then(|| Ok(iveq_pipeline::mock::reply("I cannot do that.".into())))
    });
    let mut b = book(Some(hook)).await;
    b.settings.pause_after_first_chapter = false;
    b.earlier_volumes().await;
    assert_eq!(b.run().await, Outcome::Finished { failed: 0 });
    assert!(b.store.read(saved::matches).unwrap().is_empty());
}

#[tokio::test]
async fn one_odd_entry_does_not_cost_the_whole_answer() {
    let hook: Hook = Box::new(|r, _| {
        let odd = r#"{"entries":[{"name":null},"?",{"name":"Kurosaki","type":null,"about":null}],"part_summary":"x"}"#;
        (r.schema_name == "series_read").then(|| Ok(iveq_pipeline::mock::reply(odd.into())))
    });
    let b = book(Some(hook)).await;
    b.earlier_volumes().await;
    assert_eq!(b.run().await, REVIEW);
    assert_eq!(b.found("黒崎").0.target_term.as_deref(), Some("Kurosaki"));
}

#[tokio::test]
async fn new_volumes_replace_suggestions_but_not_decisions() {
    let b = book(None).await;
    b.earlier_volumes().await;
    assert_eq!(b.run().await, REVIEW);
    let (mut mine, _) = b.found("黒崎");
    (mine.target_term, mine.status) = (Some("Blackcape".into()), LoreStatus::Approved);
    b.store.write(move |tx| editor::save_lore(tx, &mine, Some(0))).await.unwrap();

    series::set_volumes(&b.store, vec![volume(FIRST, 100)]).await.unwrap();
    assert_eq!(b.lore().len(), 1);
    assert_eq!(b.run().await, REVIEW);
    let own: Vec<LoreEntry> = b.lore().into_iter().filter(|l| l.source_term == "黒崎").collect();
    assert_eq!((own.len(), own[0].target_term.as_deref()), (1, Some("Blackcape")));
    assert_eq!(b.found("朽木").0.target_term.as_deref(), Some("Kutsuki"));

    // Without earlier volumes, nothing of them is left.
    series::set_volumes(&b.store, vec![]).await.unwrap();
    assert!(!b.store.read(saved::waiting).unwrap());
    assert_eq!(b.store.read(saved::recap).unwrap(), None);
}

#[tokio::test]
async fn a_chinese_book_takes_its_names_from_chinese_volumes() {
    let b = book_into(None, TargetLang::ZhHans).await;
    let earlier = |text: &str| {
        let text = format!("{text}\n\n").repeat(700);
        let book = import_text(text.as_bytes(), "卷", &TextRules::default()).unwrap();
        series::volume(&book, TargetLang::ZhHans).unwrap()
    };
    let volumes = vec![earlier("黑崎和久木在大门下等着，雨幕没有停。"), earlier("黑崎对朽木说：「我们回大门去吧。」")];
    assert!(volumes[0].parts.len() > 1 && volumes[0].parts.iter().all(|p| p.chars().count() < 10_000));
    series::set_volumes(&b.store, volumes).await.unwrap();
    assert_eq!(b.run().await, REVIEW);

    let target = |term: &str| b.found(term).0.target_term.unwrap();
    assert_eq!((target("黒崎").as_str(), target("門").as_str(), target("雨").as_str()), ("黑崎", "大门", "雨幕"));
    let offered: Vec<(String, u32)> = b.found("朽木").1.options.into_iter().map(|o| (o.name, o.volume)).collect();
    assert_eq!(offered, [("朽木".into(), 2), ("久木".into(), 1)]);

    // Every request asks for Chinese, and the voice is kept with Chinese quotation marks.
    for r in b.mock.seen.lock().unwrap().iter().filter(|r| r.schema_name.starts_with("series")) {
        assert!(r.system.contains("Simplified Chinese") && !r.system.contains("English"), "{}", r.schema_name);
    }
    let style = b.store.read(repo::book).unwrap().style.unwrap();
    assert!(style.passages[0].contains("“我们回大门去吧。”"), "{:?}", style.passages);
}
