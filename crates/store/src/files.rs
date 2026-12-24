//! The files of one book: `ID.iveq`, what SQLite keeps beside it, and copies made
//! before an upgrade. All of them start with the same name and a dot.

use std::{collections::BTreeSet, io, path::Path};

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
    fn only_backups_without_a_book_are_stray() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["gone.v6.bak", "missing.v6.bak", "unknown.iveq", "unknown.v5.bak", "note.txt"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        remove_stray_backups(dir.path(), &["missing.iveq".into()]);
        assert_eq!(names(dir.path()), ["missing.v6.bak", "note.txt", "unknown.iveq", "unknown.v5.bak"]);
    }
}
