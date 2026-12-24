//! The files of one book: `ID.iveq`, what SQLite keeps beside it, and copies made
//! before an upgrade. All of them start with the same name and a dot.

use crate::{StoreError, verify_project};
use rusqlite::{Connection, OpenFlags};
use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

/// What SQLite may keep beside a database.
const PARTS: [&str; 3] = ["", "-wal", "-shm"];

/// Claims a data folder for as long as the result is kept, also if the app crashes.
/// Two copies of iveq would translate, and pay for, the same book at the same time.
pub fn claim(folder: &Path) -> Result<std::fs::File, StoreError> {
    let file = std::fs::File::options().create(true).write(true).truncate(false).open(folder.join("in-use.lock"))?;
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => Err(StoreError::InUse),
        // Some network folders know no locks. That is no reason not to start.
        _ => Ok(file),
    }
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The newest copy iveq kept of this book before an upgrade, and when it was made.
pub fn newest_backup(path: &Path) -> Option<(PathBuf, String)> {
    let start = format!("{}.v", path.file_stem()?.to_string_lossy());
    std::fs::read_dir(path.parent()?)
        .ok()?
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "bak"))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&start)))
        .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
        .max()
        .and_then(|(at, p)| Some((p, format!("{:.3}", jiff::Timestamp::try_from(at).ok()?))))
}

/// Puts a copy in the place of a lost or damaged book. The copy is checked first and
/// has to be of the book with this title. A damaged file is set aside as
/// `ID.damaged`, because part of it may still be readable with other tools.
/// `Ok(Some(title))` means that the copy is of another book, and nothing changed.
pub fn restore_book(path: &Path, copy: &Path, title: &str) -> Result<Option<String>, StoreError> {
    let new = path.with_extension("restoring");
    let check = || {
        std::fs::copy(copy, &new)?;
        verify_project(&new)?;
        let db = Connection::open_with_flags(&new, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        Ok::<String, StoreError>(db.query_row("SELECT title FROM projects", [], |r| r.get(0))?)
    };
    let found = check();
    let clean = |parts: &[&str]| parts.iter().for_each(|s| drop(std::fs::remove_file(beside(&new, s))));
    match found {
        Ok(t) if t == title => clean(&PARTS[1..]),
        other => {
            clean(&PARTS);
            return other.map(Some);
        }
    }
    let aside = path.with_extension("damaged");
    // A log left from the old file would be played into the new one.
    for s in PARTS {
        match std::fs::rename(beside(path, s), beside(&aside, s)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    std::fs::rename(&new, path)?;
    Ok(None)
}

/// Removes a book and everything kept beside it. The book itself goes last, so
/// that after a failure it is still on the shelf and can be deleted again.
pub fn remove_book(path: &Path) -> io::Result<()> {
    let (Some(folder), Some(stem)) = (path.parent(), path.file_stem()) else { return Ok(()) };
    let start = format!("{}.", stem.to_string_lossy());
    let mut found: Vec<_> = std::fs::read_dir(folder)?
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&start)))
        .collect();
    found.sort_by_key(|p| p == path);
    for p in found {
        match std::fs::remove_file(p) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Removes copies that belong to no book any more: versions before 0.8.2 left them
/// behind. A copy stays if its book is on the shelf or its file still exists.
pub fn remove_stray_backups(folder: &Path, shelved: &[String]) {
    let known: BTreeSet<_> = shelved.iter().filter_map(|f| Path::new(f).file_stem()).collect();
    for p in std::fs::read_dir(folder).into_iter().flatten().filter_map(|f| Some(f.ok()?.path())) {
        if p.extension().is_none_or(|e| e != "bak") {
            continue;
        }
        // `ID.v6.bak` without its two endings.
        let Some(book) = p.file_stem().map(Path::new).and_then(Path::file_stem) else { continue };
        if !known.contains(book) && !folder.join(book).with_extension("iveq").exists() {
            let _ = std::fs::remove_file(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<_> =
            std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    #[test]
    fn a_book_goes_with_its_backups_and_leaves_others_alone() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["a.iveq", "a.iveq-wal", "a.v6.bak", "ab.iveq", "ab.v6.bak"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        remove_book(&dir.path().join("a.iveq")).unwrap();
        assert_eq!(names(dir.path()), ["ab.iveq", "ab.v6.bak"]);
    }

    #[test]
    fn the_newest_backup_of_this_book_is_found() {
        let dir = tempfile::tempdir().unwrap();
        for (f, age) in [("a.v5.bak", 90), ("a.v6.bak", 30), ("ab.v7.bak", 0)] {
            let file = std::fs::File::create(dir.path().join(f)).unwrap();
            file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age)).unwrap();
        }
        assert!(newest_backup(&dir.path().join("a.iveq")).unwrap().0.ends_with("a.v6.bak"));
        assert!(newest_backup(&dir.path().join("b.iveq")).is_none());
    }

    #[test]
    fn only_backups_without_a_book_are_stray() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["gone.v6.bak", "missing.v6.bak", "unknown.iveq", "unknown.v5.bak", "note.txt"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        remove_stray_backups(dir.path(), &["missing.iveq".into()]);
        assert_eq!(names(dir.path()), ["missing.v6.bak", "note.txt", "unknown.iveq", "unknown.v5.bak"]);
    }
}
