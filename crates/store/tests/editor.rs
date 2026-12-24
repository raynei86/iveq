//! What a person can and cannot do to finished text.

use iveq_store::{
    Store, StoreError, editor,
    repo::{self, MachineText, NewBook, NewChapter, NewIssue, NewParagraph, ReviewResult},
};
use iveq_types::*;
use std::collections::BTreeMap;

const ONE: &str = "ch01_c00";
const TWO: &str = "ch01_c01";

/// One chapter in two parts of two paragraphs. The first part is translated and
/// reviewed with `issues`; the second failed its checks with one paragraph missing.
async fn book(issues: Vec<NewIssue>) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("b.iveq")).unwrap();
    let paragraph = |i: usize| NewParagraph {
        kind: ParagraphKind::Body,
        source_text: format!("文{i}"),
        source_hash: i.to_string(),
        token_map: TokenMap::new(),
        doc_path: "a".into(),
        span: 0..1,
    };
    let chapter =
        |n: std::ops::Range<usize>| NewChapter { title: None, paragraphs: n.map(paragraph).collect(), left_out: None };
    let b = NewBook {
        id: "b".into(),
        title: "t".into(),
        source_lang: SourceLang::Ja,
        target_lang: TargetLang::En,
        format: SourceFormat::Txt,
        container: vec![],
        repaired: BTreeMap::new(),
        chapters: vec![chapter(0..1), chapter(0..4)],
    };
    store
        .write(move |tx| {
            repo::create_book(tx, &b)?;
            let ids: Vec<String> = repo::chapter_paragraphs(tx, "ch01")?.into_iter().map(|p| p.id).collect();
            repo::create_chunks(tx, 1, &[ids[..2].to_vec(), ids[2..].to_vec()])?;
            let text = |id: &String| MachineText {
                id: id.clone(),
                revision: 0,
                text: "Text.".into(),
                origin: TextOrigin::Llm,
            };
            for (chunk, done) in [(ONE, &ids[..2]), (TWO, &ids[2..3])] {
                repo::start_attempt(tx, chunk, "a", &[], &[], None)?;
                repo::save_machine_text(tx, chunk, "a", &done.iter().map(text).collect::<Vec<_>>())?;
            }
            repo::finish_checks(tx, ONE, "a", &ids[..2], &[], false, true, None)?;
            let gone = [issue(&ids[3], None, None)];
            repo::finish_checks(tx, TWO, "a", &ids[2..], &gone, true, true, None)?;
            repo::apply_review(tx, ONE, "a", ReviewResult { issues, fixes: vec![], tried_fix: false })?;
            Ok(())
        })
        .await
        .unwrap();
    (dir, store)
}

fn issue(paragraph: &str, suggestion: Option<&str>, based_on: Option<u32>) -> NewIssue {
    NewIssue {
        paragraph_id: Some(paragraph.into()),
        category: "mistranslation".into(),
        severity: Severity::Major,
        explanation: "wrong".into(),
        suggested_revision: suggestion.map(Into::into),
        based_on_revision: based_on,
    }
}

fn parts(s: &Store) -> Vec<ChunkView> {
    s.read(|db| editor::chapter_view(db, "ch01")).unwrap()
}
fn clean(s: &Store) -> Vec<String> {
    s.read(|db| editor::clean(db, Some("ch01"))).unwrap()
}
async fn approve(s: &Store, id: &'static str) -> Result<(), StoreError> {
    s.write(move |tx| editor::approve(tx, &[id.into()], ApprovedVia::Reviewed)).await
}

#[tokio::test]
async fn only_finished_text_can_be_approved_and_any_change_takes_it_back() {
    let (_d, s) = book(vec![]).await;
    assert_eq!(clean(&s), [ONE], "the failed part is never offered");
    assert!(matches!(approve(&s, TWO).await, Err(StoreError::IllegalTransition(..))));
    let p = parts(&s)[0].paragraphs[0].clone();

    approve(&s, ONE).await.unwrap();
    assert!(clean(&s).is_empty());
    let id = p.id.clone();
    s.write(move |tx| repo::save_human_text(tx, &id, "Mine.", 1)).await.unwrap();
    assert_eq!(parts(&s)[0].status, ChunkStatus::Translated, "an edit withdraws approval and does not give it");

    approve(&s, ONE).await.unwrap();
    let id = p.id.clone();
    let c = s.write(move |tx| editor::add_comment(tx, &id, NoteCategory::Other, "softer")).await.unwrap();
    assert_eq!(parts(&s)[0].status, ChunkStatus::Translated);
    assert!(clean(&s).is_empty(), "a comment is waiting");
    s.write(move |tx| editor::delete_comment(tx, c.id)).await.unwrap();
    assert_eq!(clean(&s), [ONE]);
    s.write(|tx| editor::mark_stale(tx, &[ONE.into()])).await.unwrap();
    assert!(clean(&s).is_empty(), "the glossary has changed");
}

#[tokio::test]
async fn suggestions_are_locked_when_accepted_and_refused_when_outdated() {
    let (_d, s) =
        book(vec![issue("ch01_p001", Some("Better."), Some(1)), issue("ch01_p002", Some("No."), Some(1))]).await;
    let ids: Vec<String> = parts(&s)[0].paragraphs.iter().map(|p| p.id.clone()).collect();
    let first = parts(&s)[0].paragraphs[0].clone();
    assert_eq!(parts(&s)[0].status, ChunkStatus::QaFlaggedLlm, "{ids:?}");
    assert!(first.issues[0].can_accept);
    let (i, other) = (first.issues[0].id, parts(&s)[0].paragraphs[1].issues[0].id);
    assert_eq!(s.write(move |tx| editor::accept_issue(tx, i)).await.unwrap(), Some(first.id.clone()));
    let p = parts(&s)[0].paragraphs[0].clone();
    assert_eq!((p.translated_text.as_deref(), p.human_edited), (Some("Better."), true));
    assert!(s.write(move |tx| editor::accept_issue(tx, i)).await.is_err(), "only once");
    assert_eq!(parts(&s)[0].status, ChunkStatus::QaFlaggedLlm, "the other remark is still open");

    // The text moves on underneath the second suggestion.
    s.write(|tx| Ok(tx.execute("UPDATE paragraphs SET revision=9 WHERE chunk_id='ch01_c00' AND human_edited=0", [])?))
        .await
        .unwrap();
    assert!(!parts(&s)[0].paragraphs[1].issues[0].can_accept);
    assert_eq!(s.write(move |tx| editor::accept_issue(tx, other)).await.unwrap(), None);
    s.write(move |tx| editor::dismiss_issue(tx, other)).await.unwrap();
    assert_eq!(parts(&s)[0].status, ChunkStatus::Translated);
}

#[tokio::test]
async fn approving_flagged_text_is_remembered_as_reviewed() {
    let (_d, s) = book(vec![issue("ch01_p001", None, Some(1))]).await;
    assert!(clean(&s).is_empty());
    let doubts = |s: &Store| s.read(repo::uncertain).unwrap().iter().filter(|u| u.0 == "ch01_p001").count();
    assert_eq!(doubts(&s), 1);
    approve(&s, ONE).await.unwrap();
    assert_eq!(doubts(&s), 0);
    s.write(|tx| editor::unapprove(tx, ONE)).await.unwrap();
    assert_eq!((parts(&s)[0].status, doubts(&s)), (ChunkStatus::QaFlaggedLlm, 1), "the remark comes back");
}

#[tokio::test]
async fn a_failed_part_is_finished_by_writing_what_is_missing() {
    let (_d, s) = book(vec![]).await;
    let gap = parts(&s)[1].paragraphs[1].clone();
    assert_eq!((parts(&s)[1].status, gap.translated_text), (ChunkStatus::QaFailedDeterministic, None));
    let i = gap.issues[0].id;
    assert!(s.write(move |tx| editor::dismiss_issue(tx, i)).await.is_err(), "missing text cannot be waved through");
    let id = gap.id.clone();
    s.write(move |tx| repo::save_human_text(tx, &id, "Written.", 0)).await.unwrap();
    assert_eq!(parts(&s)[1].status, ChunkStatus::Translated);
    approve(&s, TWO).await.unwrap();
}

#[tokio::test]
async fn glossary_changes_mark_the_text_they_were_used_for() {
    let (_d, s) = book(vec![]).await;
    let entry = LoreEntry {
        id: "l".into(),
        entry_type: LoreType::Character,
        source_term: "黒崎".into(),
        target_term: Some("Kurosaki".into()),
        aliases: vec!["一護".into()],
        pronouns: None,
        speech_style: None,
        notes: None,
        match_mode: MatchMode::Auto,
        status: LoreStatus::Approved,
        supersedes_id: None,
        origin: LoreOrigin::Human,
        evidence_paragraph_id: None,
        revision: 0,
    };
    let e = entry.clone();
    assert!(s.write(move |tx| editor::save_lore(tx, &e, None)).await.unwrap());
    let changed = LoreEntry { aliases: vec!["黒崎さん".into()], ..entry };
    let (a, b) = (changed.clone(), changed);
    assert!(s.write(move |tx| editor::save_lore(tx, &a, Some(0))).await.unwrap());
    assert!(!s.write(move |tx| editor::save_lore(tx, &b, Some(0))).await.unwrap(), "changed in the meantime");
    let now = s.read(repo::lore).unwrap().remove(0);
    assert_eq!((now.aliases, now.revision), (vec!["黒崎さん".to_string()], 1));

    s.write(|tx| Ok(tx.execute("UPDATE chunks SET injected_lore_ids='[\"l\"]' WHERE id='ch01_c00'", [])?))
        .await
        .unwrap();
    s.write(|tx| editor::delete_lore(tx, "l")).await.unwrap();
    assert_eq!(s.read(repo::stale).unwrap(), [ONE]);
}

#[tokio::test]
async fn answers_are_kept_and_step_back_when_the_text_changes() {
    let (_dir, s) = book(vec![]).await;
    let ask = async |suggestion: Option<&str>| {
        let a = editor::NewAnswer {
            paragraph: "ch01_p001".into(),
            marked: None,
            question: "Why?".into(),
            answer: "Because.".into(),
            suggestion: suggestion.map(Into::into),
            translation: Some("Text.".into()),
        };
        s.write(move |tx| editor::add_answer(tx, &a)).await.unwrap()
    };
    let current = || parts(&s)[0].paragraphs[0].questions.iter().map(|q| q.current).collect::<Vec<_>>();
    let save = async |text: &'static str, revision| {
        assert!(s.write(move |tx| repo::save_human_text(tx, "ch01_p001", text, revision)).await.unwrap());
    };
    assert_eq!(clean(&s), [ONE]);
    approve(&s, ONE).await.unwrap();
    ask(None).await;
    let better = ask(Some("Better.")).await;
    assert_eq!(parts(&s)[0].status, ChunkStatus::Approved, "a question is not a remark");
    s.write(|tx| editor::unapprove(tx, ONE)).await.unwrap();
    assert_eq!((clean(&s), current()), (vec![ONE.to_string()], vec![true, true]));

    // Taking a suggestion keeps its answer as the reason for the new text.
    save("Better.", 1).await;
    assert_eq!(current(), [false, true]);
    save("Other.", 2).await;
    assert_eq!(current(), [false, false]);
    save("Text.", 3).await;
    assert_eq!(current(), [true, true], "the old text is back");

    s.write(move |tx| editor::delete_answer(tx, better.id)).await.unwrap();
    assert_eq!(s.read(|db| editor::answers(db, "ch01_p001", 6)).unwrap().len(), 1);
}

#[tokio::test]
async fn bookmarks_are_listed_in_book_order_and_hold_nothing_up() {
    let (_dir, s) = book(vec![]).await;
    let set = async |id: &'static str, on| s.write(move |tx| editor::set_bookmark(tx, id, on)).await;
    let list =
        || s.read(editor::bookmarks).unwrap().into_iter().map(|b| (b.paragraph_id, b.translation)).collect::<Vec<_>>();
    for id in ["ch01_p004", "ch01_p001", "ch01_p001"] {
        set(id, true).await.unwrap();
    }
    assert_eq!(list(), [("ch01_p001".into(), Some("Text.".into())), ("ch01_p004".into(), None)]);
    assert_eq!(parts(&s)[0].paragraphs.iter().map(|p| p.bookmarked).collect::<Vec<_>>(), [true, false]);
    assert_eq!(clean(&s), [ONE]);
    set("ch01_p001", false).await.unwrap();
    assert_eq!(list().len(), 1);
    assert!(matches!(set("ch09_p001", true).await, Err(StoreError::NotFound(_))));
}
