//! SQLite storage. One file per book, plus one app-level file.

pub mod annotations;
pub mod editor;
pub mod files;
pub mod library;
pub mod repo;
pub mod series;
mod writer;

pub use writer::Store;

use iveq_types::{ChunkStatus, ErrorCode};
use rusqlite::Connection;
use std::path::Path;

const PROJECT: &[&str] = &[
    include_str!("../migrations/project/0001_init.sql"),
    include_str!("../migrations/project/0002_series.sql"),
    include_str!("../migrations/project/0003_questions.sql"),
    include_str!("../migrations/project/0004_bookmarks.sql"),
    include_str!("../migrations/project/0005_notes.sql"),
    include_str!("../migrations/project/0006_annotations.sql"),
    include_str!("../migrations/project/0007_translator_notes.sql"),
    include_str!("../migrations/project/0008_left_out.sql"),
];
const APP: &[&str] = &[
    include_str!("../migrations/app/0001_init.sql"),
    include_str!("../migrations/app/0002_local.sql"),
    include_str!("../migrations/app/0003_opencode_go.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("this file was made by a newer version of iveq")]
    TooNew,
    #[error("{0} was not found")]
    NotFound(String),
    #[error("a chunk cannot go from {0:?} to {1:?}")]
    IllegalTransition(ChunkStatus, ChunkStatus),
    #[error("iveq is already open")]
    InUse,
    #[error("the database writer has stopped")]
    Closed,
    #[error("stored data is not valid: {0}")]
    Corrupt(String),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl StoreError {
    /// The file is not, or no longer, a book that SQLite can read.
    pub fn damaged(&self) -> bool {
        use rusqlite::ErrorCode as Sql;
        match self {
            Self::Corrupt(_) => true,
            Self::Sqlite(e) => matches!(e.sqlite_error_code(), Some(Sql::NotADatabase | Sql::DatabaseCorrupt)),
            _ => false,
        }
    }

    pub fn found_nothing(&self) -> bool {
        matches!(self, Self::Sqlite(rusqlite::Error::QueryReturnedNoRows))
    }

    pub fn code(&self) -> ErrorCode {
        use rusqlite::ErrorCode as Sql;
        match self {
            Self::TooNew => ErrorCode::ProjectTooNew,
            Self::NotFound(_) => ErrorCode::NotFound,
            Self::IllegalTransition(..) => ErrorCode::IllegalTransition,
            Self::Sqlite(rusqlite::Error::SqliteFailure(e, m)) => match e.code {
                Sql::DiskFull => ErrorCode::DiskFull,
                Sql::ConstraintViolation if m.as_deref() == Some("paragraph_locked") => ErrorCode::ParagraphLocked,
                _ => ErrorCode::Storage,
            },
            _ => ErrorCode::Storage,
        }
    }
}

/// Opens a book's database, upgrading it if needed.
pub fn open_project(path: &Path) -> Result<Connection, StoreError> {
    open(path, PROJECT)
}

/// Opens the app-level database (providers, prices, library).
pub fn open_app(path: &Path) -> Result<Connection, StoreError> {
    open(path, APP)
}

fn open(path: &Path, migrations: &[&str]) -> Result<Connection, StoreError> {
    let mut db = Connection::open(path)?;
    let have = db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
    if have > migrations.len() {
        return Err(StoreError::TooNew);
    }
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "FULL")?;
    if have > 0 && have < migrations.len() {
        // Keep a copy from before the upgrade; the backup API includes the WAL.
        db.backup("main", path.with_extension(format!("v{have}.bak")), None::<fn(rusqlite::backup::Progress)>)?;
    }
    // Table rebuilds in migrations need foreign keys off; they are checked after.
    db.pragma_update(None, "foreign_keys", false)?;
    for (i, sql) in migrations.iter().enumerate().skip(have) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as u32)?;
        tx.commit()?;
    }
    db.pragma_update(None, "foreign_keys", true)?;
    Ok(db)
}

/// Checks a book file that came from someone else before it is ever opened for
/// writing. Triggers and views can run SQL of their own, so the structure must be
/// exactly ours.
pub fn verify_project(path: &Path) -> Result<(), StoreError> {
    let bad = |what: &str| StoreError::Corrupt(what.into());
    let shape = |db: &Connection| -> rusqlite::Result<Vec<(String, String, Option<String>)>> {
        let mut q = db.prepare("SELECT type,name,sql FROM sqlite_master ORDER BY type,name")?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()
    };
    let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.pragma_update(None, "trusted_schema", false)?;
    let version = db.pragma_query_value(None, "user_version", |r| r.get::<_, u32>(0))? as usize;
    if version > PROJECT.len() {
        return Err(StoreError::TooNew);
    }
    let fresh = Connection::open_in_memory()?;
    for sql in &PROJECT[..version] {
        fresh.execute_batch(sql)?;
    }
    if version == 0 || shape(&db)? != shape(&fresh)? {
        return Err(bad("this is not an iveq book"));
    }
    match db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))?.as_str() {
        "ok" => Ok(()),
        _ => Err(bad("the file is damaged")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upgrades_keep_data_and_leave_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.iveq");
        let v1 = &["CREATE TABLE a(x) STRICT;".replace("a(x)", "a(x TEXT)")];
        let v1: Vec<&str> = v1.iter().map(String::as_str).collect();
        open(&path, &v1).unwrap().execute("INSERT INTO a VALUES('kept')", []).unwrap();
        let v2 = [v1[0], "ALTER TABLE a ADD COLUMN y TEXT;"];
        let db = open(&path, &v2).unwrap();
        assert_eq!(db.query_row("SELECT x FROM a", [], |r| r.get::<_, String>(0)).unwrap(), "kept");
        assert!(dir.path().join("b.v1.bak").exists());
        drop(db);
        assert!(matches!(open(&path, &v1), Err(StoreError::TooNew)));
    }

    #[test]
    fn providers_and_choices_survive_the_upgrade_from_0_1_0() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.db");
        let sql =
            "INSERT INTO provider_configs(id,name,kind,base_url,created_at) VALUES('p','D','deepseek','https://x','t');
                   INSERT INTO stage_defaults(stage,provider_id,model) VALUES('translator','p','m');";
        open(&path, &APP[..1]).unwrap().execute_batch(sql).unwrap();
        let db = open_app(&path).unwrap();
        let count = |t: &str| db.query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((count("provider_configs"), count("stage_defaults")), (1, 1));
        db.execute(
            "INSERT INTO provider_configs(id,name,kind,base_url,created_at) VALUES('l','L','local','local','t')",
            [],
        )
        .unwrap();
        db.execute("DELETE FROM provider_configs WHERE id='p'", []).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM stage_defaults", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn books_from_0_1_0_open_and_keep_their_story() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.iveq");
        let sql = "INSERT INTO projects(id,title,source_lang,target_lang,source_format,created_at,updated_at) VALUES('p','t','ja','en','epub','x','x');
                   INSERT INTO chapters(id,project_id,ordinal) VALUES('ch00','p',0),('ch01','p',1);
                   INSERT INTO summaries(chapter_id,kind,body,created_at) VALUES('ch01','story_so_far','so far','x');";
        open(&path, &PROJECT[..1]).unwrap().execute_batch(sql).unwrap();
        verify_project(&path).unwrap();
        let db = open_project(&path).unwrap();
        assert!(!series::waiting(&db).unwrap());
        assert_eq!(repo::memory(&db, 2, 3).unwrap().story.unwrap().1, "so far");
        drop(db);
        verify_project(&path).unwrap();
    }

    #[test]
    fn failed_upgrade_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("b.iveq");
        assert!(open(&path, &["CREATE TABLE ok(x TEXT) STRICT; CREATE TABLE broken(;"]).is_err());
        let db = Connection::open(&path).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }
}
