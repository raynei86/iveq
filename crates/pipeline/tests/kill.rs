//! Kills the real program again and again. The finished book must be identical to
//! one translated without interruption.

use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn program(dir: &Path, out: &str, ms: &str) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_iveq-headless"));
    c.arg(dir.join("in.html"))
        .arg(dir.join(out))
        .args(["ja", "--mock", ms])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// Every file of a book in its order. Only the time of the export is set aside.
fn files(path: &Path) -> Vec<(String, Vec<u8>)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for n in 0..zip.len() {
        let mut file = zip.by_index(n).unwrap();
        let name = file.name().unwrap().to_string();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        if name.ends_with(".opf") {
            let text = String::from_utf8(bytes).unwrap();
            let (before, rest) = text.split_once("<meta property=\"dcterms:modified\">").unwrap();
            let (time, after) = rest.split_once("</meta>").unwrap();
            assert_eq!(time.len(), "2026-12-23T10:00:00Z".len(), "{time}");
            bytes = format!("{before}{after}").into_bytes();
        }
        out.push((name, bytes));
    }
    out
}

#[test]
fn survives_being_killed_at_any_point() {
    let dir = tempfile::tempdir().unwrap();
    let mut html = String::from("<title>雨</title>");
    for c in 1..=6 {
        html += &format!("<h1>第{c}章</h1>");
        for p in 0..60 {
            html += &format!(
                "<p>{c}の{p}、<b>下人</b>は羅生門の下で、長い間、雨やみを待っていたのである。誰もいない広い門の下には、この男のほかに誰もいない。</p>"
            );
        }
    }
    std::fs::write(dir.path().join("in.html"), html).unwrap();
    assert!(program(dir.path(), "plain.epub", "0").status().unwrap().success());

    let (mut kills, start) = (0, Instant::now());
    // Growing, uneven delays hit import, translation, review, notes and export.
    for n in 1u64.. {
        assert!(start.elapsed() < Duration::from_secs(90), "no progress after {kills} kills");
        let mut p = program(dir.path(), "killed.epub", "8").spawn().unwrap();
        std::thread::sleep(Duration::from_millis(5 + n * 37 % 150 + n));
        if let Some(status) = p.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        p.kill().unwrap();
        p.wait().unwrap();
        kills += 1;
        let db = dir.path().join("killed.iveq");
        if db.exists() {
            let store = iveq_store::Store::open(&db).unwrap();
            let ok: String = store.read(|db| Ok(db.query_row("PRAGMA integrity_check", [], |r| r.get(0))?)).unwrap();
            assert_eq!(ok, "ok");
        }
    }
    assert!(kills >= 5, "only {kills} kills; make the book longer");
    let (plain, killed) = (files(&dir.path().join("plain.epub")), files(&dir.path().join("killed.epub")));
    let names = |l: &[(String, Vec<u8>)]| l.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&plain), names(&killed));
    for (a, b) in plain.iter().zip(&killed) {
        assert!(a.1 == b.1, "{} differs after {kills} kills", a.0);
    }
    eprintln!("{kills} kills");
}
