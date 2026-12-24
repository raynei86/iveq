//! Rules the database enforces by itself, whatever the calling code does.

use iveq_store::{StoreError, open_app, open_project};
use iveq_types::*;
use rusqlite::Connection;

fn book() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = open_project(&dir.path().join("book.iveq")).unwrap();
    db.execute_batch(
        "INSERT INTO projects(id,title,source_lang,target_lang,source_format,created_at,updated_at) VALUES('p','t','ja','en','epub','x','x');
         INSERT INTO chapters(id,project_id,ordinal) VALUES('ch01','p',1);
         INSERT INTO chunks(id,chapter_id,ordinal,updated_at) VALUES('ch01_c00','ch01',0,'x');
         INSERT INTO paragraphs(id,chapter_id,chunk_id,ordinal,kind,source_text,source_hash,updated_at)
           VALUES('ch01_p001','ch01','ch01_c00',1,'body','a','h','x');
         INSERT INTO lorebook_entries(id,project_id,type,source_term,origin,updated_at) VALUES('l','p','character','黒崎','extract','x');",
    )
    .unwrap();
    (dir, db)
}

#[test]
fn machine_text_never_replaces_a_human_edit() {
    let (_d, db) = book();
    db.execute("UPDATE paragraphs SET translated_text='mine',text_origin='human',human_edited=1", []).unwrap();
    for origin in ["llm", "memory", "rename"] {
        let e = db.execute("UPDATE paragraphs SET translated_text='x',text_origin=?1", [origin]).unwrap_err();
        assert_eq!(StoreError::from(e).code(), ErrorCode::ParagraphLocked);
    }
    db.execute("UPDATE paragraphs SET translated_text='mine 2',text_origin='human'", []).unwrap();
    db.execute("UPDATE paragraphs SET human_edited=0", []).unwrap();
    db.execute("UPDATE paragraphs SET translated_text='x',text_origin='llm'", []).unwrap();
}

#[test]
fn only_one_job_runs_per_book() {
    let (_d, db) = book();
    let add = |id: &str, kind: &str| {
        db.execute("INSERT INTO jobs(id,project_id,kind,scope,state,created_at,updated_at) VALUES(?1,'p',?2,'{}','running','x','x')", [id, kind])
    };
    add("a", "translate").unwrap();
    assert!(add("b", "retry").is_err());
    add("c", "export").unwrap();
}

#[test]
fn comments_must_match_their_chunk() {
    let (_d, db) = book();
    let add = |chunk: &str| {
        db.execute(
            "INSERT INTO review_comments(chunk_id,paragraph_id,body,created_at) VALUES(?1,'ch01_p001','hi','x')",
            [chunk],
        )
    };
    add("ch01_c00").unwrap();
    assert!(add("ch01_c01").is_err());
}

/// Every value the Rust enums can produce must be accepted by the schema.
#[test]
fn schema_accepts_every_enum_value() {
    let (dir, db) = book();
    fn all<T: Copy>(db: &Connection, sql: &str, values: &[T], f: impl Fn(T) -> &'static str) {
        for v in values {
            db.execute(sql, [f(*v)]).unwrap_or_else(|e| panic!("{sql} with {}: {e}", f(*v)));
        }
        assert!(db.execute(sql, ["nonsense"]).is_err(), "{sql} accepts anything");
    }
    all(&db, "UPDATE projects SET source_format=?1", SourceFormat::ALL, SourceFormat::as_str);
    all(&db, "UPDATE chapters SET left_out=?1", LeftOut::ALL, LeftOut::as_str);
    all(&db, "UPDATE chunks SET status=?1", ChunkStatus::ALL, ChunkStatus::as_str);
    all(&db, "UPDATE chunks SET critic_state=?1", CriticState::ALL, CriticState::as_str);
    all(&db, "UPDATE chunks SET approved_via=?1", ApprovedVia::ALL, ApprovedVia::as_str);
    all(&db, "UPDATE paragraphs SET kind=?1", ParagraphKind::ALL, ParagraphKind::as_str);
    all(&db, "UPDATE paragraphs SET text_origin=?1", TextOrigin::ALL, TextOrigin::as_str);
    all(&db, "UPDATE lorebook_entries SET type=?1", LoreType::ALL, LoreType::as_str);
    all(&db, "UPDATE lorebook_entries SET status=?1", LoreStatus::ALL, LoreStatus::as_str);
    all(&db, "UPDATE lorebook_entries SET origin=?1", LoreOrigin::ALL, LoreOrigin::as_str);
    all(&db, "UPDATE lorebook_entries SET match_mode=?1", MatchMode::ALL, MatchMode::as_str);
    db.execute(
        "INSERT INTO review_comments(chunk_id,paragraph_id,body,created_at) VALUES('ch01_c00','ch01_p001','hi','x')",
        [],
    )
    .unwrap();
    all(&db, "UPDATE review_comments SET state=?1", CommentState::ALL, CommentState::as_str);
    all(&db, "UPDATE review_comments SET category=?1", NoteCategory::ALL, NoteCategory::as_str);
    db.execute("INSERT INTO summaries(chapter_id,kind,body,created_at) VALUES('ch01','chapter_digest','x','x')", [])
        .unwrap();
    all(&db, "UPDATE summaries SET kind=?1", SummaryKind::ALL, SummaryKind::as_str);
    db.execute("INSERT INTO reader_questions(chapter_id,entry_id,kind,options,best_guess,created_at) VALUES('ch01','l','pronouns','[]','he','x')", []).unwrap();
    all(&db, "UPDATE reader_questions SET kind=?1", QuestionKind::ALL, QuestionKind::as_str);
    all(&db, "UPDATE reader_questions SET state=?1", QuestionState::ALL, QuestionState::as_str);
    db.execute("INSERT INTO jobs(id,project_id,kind,scope,state,created_at,updated_at) VALUES('j','p','qa','{}','queued','x','x')", []).unwrap();
    all(&db, "UPDATE jobs SET kind=?1", JobKind::ALL, JobKind::as_str);
    all(&db, "UPDATE jobs SET state=?1", JobState::ALL, JobState::as_str);
    db.execute(
        "INSERT INTO qa_reports(id,chunk_id,attempt_id,pass,ok,created_at) VALUES(1,'ch01_c00','a','critic',1,'x')",
        [],
    )
    .unwrap();
    db.execute("INSERT INTO qa_issues(report_id,category,severity,explanation) VALUES(1,'cadence','minor','x')", [])
        .unwrap();
    all(&db, "UPDATE qa_issues SET severity=?1", Severity::ALL, Severity::as_str);
    all(&db, "UPDATE qa_issues SET resolution=?1", IssueResolution::ALL, IssueResolution::as_str);

    let app = open_app(&dir.path().join("app.db")).unwrap();
    app.execute("INSERT INTO provider_configs(id,name,kind,base_url,created_at) VALUES('o','OpenCode','opencode','https://opencode.ai/inference/openai/v1','x')", []).unwrap();
    all(&app, "UPDATE provider_configs SET kind=?1", ProviderKind::ALL, ProviderKind::as_str);
    app.execute("INSERT INTO stage_defaults(stage,provider_id,model) VALUES('critic','o','m')", []).unwrap();
    all(&app, "UPDATE stage_defaults SET stage=?1", Stage::ALL, Stage::as_str);
}

#[test]
fn deleting_a_book_leaves_nothing_behind() {
    let (_d, db) = book();
    db.execute("DELETE FROM projects", []).unwrap();
    for t in ["chapters", "chunks", "paragraphs", "lorebook_entries"] {
        assert_eq!(db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
