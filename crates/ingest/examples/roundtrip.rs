//! Checks import and export on a folder of real books.
//! Usage: cargo run --release -p iveq-ingest --example roundtrip -- FOLDER [OUTPUT_FOLDER]

use iveq_ingest::{IngestError, book::*, epub::*, export::*};
use iveq_types::{Piece, TokenDef, pieces};
use quick_xml::{Reader, events::Event};
use std::collections::BTreeMap;

const QUOTES: iveq_types::ChineseQuotes = iveq_types::ChineseQuotes::Corner;

/// Document meaning with source line wrapping and entity spelling removed.
fn canonical(src: &str) -> Vec<String> {
    let src = src.trim_start_matches('\u{feff}');
    let (mut r, mut out, mut text) = (Reader::from_str(src), Vec::new(), String::new());
    loop {
        let start = r.buffer_position() as usize;
        let ev = r.read_event().expect("parses");
        let raw = &src[start..r.buffer_position() as usize];
        match ev {
            Event::Text(t) => text.push_str(&t),
            Event::CData(t) => text.push_str(&t),
            Event::GeneralRef(_) => {
                match quick_xml::escape::unescape_with(raw, quick_xml::escape::resolve_html5_entity) {
                    Ok(v) => text.push_str(&v),
                    Err(_) => text.push_str(raw),
                }
            }
            ev => {
                let t: Vec<&str> = text.split([' ', '\t', '\r', '\n']).filter(|s| !s.is_empty()).collect();
                if !t.is_empty() {
                    out.push(t.join(" "));
                }
                text.clear();
                if matches!(ev, Event::Eof) {
                    return out;
                }
                out.push(raw.to_string());
            }
        }
    }
}

/// The letters of every page, its pictures, and links that lead nowhere.
fn contents(book: &[u8]) -> (Vec<(String, String, usize)>, Vec<String>) {
    let epub = Epub::open(book.to_vec()).unwrap();
    let tag =
        regex::Regex::new(r"(?s)<head\b.*?</head>|<head/>|<rt\b.*?</rt>|<rp\b.*?</rp>|<!--.*?-->|<[^>]*>").unwrap();
    let link = regex::Regex::new(r#"\s(?:href|src)="([^":]*)""#).unwrap();
    let id = regex::Regex::new(r#"\s(?:id|name)="([^"]*)""#).unwrap();
    // The contents are completed on purpose.
    let nav = epub.nav.as_ref().map(|n| n.0.as_str());
    let pages: BTreeMap<String, String> = (epub.documents.iter().filter(|d| Some(d.path.as_str()) != nav))
        .filter_map(|d| Some((d.path.clone(), String::from_utf8_lossy(d.bytes.as_ref()?).into_owned())))
        .collect();
    let mut dead = Vec::new();
    let mut out = Vec::new();
    for (path, text) in &pages {
        for l in link.captures_iter(text) {
            let (file, anchor) = l[1].split_once('#').unwrap_or((&l[1], ""));
            let folder = path.rsplit_once('/').map_or("", |x| x.0);
            let to = if file.is_empty() { path.clone() } else { format!("{folder}/{file}") };
            let Some(page) = pages.get(to.trim_start_matches('/')) else { continue };
            if !anchor.is_empty() && !id.captures_iter(page).any(|c| c[1] == *anchor) {
                dead.push(format!("{path}: {}", &l[1]));
            }
        }
        let plain = tag.replace_all(text, "");
        let plain =
            quick_xml::escape::unescape_with(&plain, quick_xml::escape::resolve_html5_entity).unwrap_or_default();
        let letters = plain.chars().map(|c| match c {
            '\u{ff01}'..='\u{ff5d}' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            c => c,
        });
        let pictures = text.matches("<img").count() + text.matches("<image").count();
        out.push((path.clone(), letters.filter(|c| c.is_alphanumeric()).collect(), pictures));
    }
    (out, dead)
}

/// Stand-in English: same tokens, new words of roughly the right length.
fn pseudo(src: &str) -> String {
    let out: String = pieces(src)
        .iter()
        .map(|p| match p {
            Piece::Text(t) => {
                let n = t.chars().filter(|c| !c.is_whitespace()).count();
                if n == 0 { t.to_string() } else { " word & <more>".chars().cycle().take(n * 2).collect() }
            }
            Piece::Open(i) => format!("[[TAG_{i}]]"),
            Piece::Close(i) => format!("[[/TAG_{i}]]"),
            Piece::Void(i) => format!("[[TAG_{i}/]]"),
        })
        .collect();
    out
}

fn paragraphs(book: &Book, f: impl Fn(&str) -> Option<String>) -> Vec<ExportParagraph> {
    book.chapters
        .iter()
        .flat_map(|c| &c.paragraphs)
        .map(|p| ExportParagraph {
            notes: vec![],
            readings: vec![],
            doc_path: p.doc_path.clone(),
            span: p.block.span.clone(),
            source_text: p.block.source_text.clone(),
            token_map: p.block.token_map.clone(),
            translated: f(&p.block.source_text),
        })
        .collect()
}

fn check(path: &std::path::Path, out: Option<&str>) -> (String, bool) {
    let name = path.file_stem().unwrap().to_string_lossy().into_owned();
    let bytes = std::fs::read(path).unwrap();
    let book = match import_epub(bytes.clone()) {
        Ok(b) => b,
        // Picture books have nothing to translate; saying so is correct.
        Err(IngestError::NoText) => return (format!("{name:<34} no text"), true),
        Err(e) => return (format!("{name:<34} NOT OPENED: {e}"), false),
    };
    let mut notes = Vec::new();
    let plain = ExportSettings {
        lang: iveq_types::TargetLang::En,
        layout: false,
        draft: false,
        modified: "2026-01-02T03:04:05Z".into(),
        quotes: QUOTES,
    };
    let run = |p: &[ExportParagraph], o: &ExportSettings| export(book.container.clone(), &book.repaired, p, o);
    if book.repaired.is_empty() && !entries_equal(&bytes, &run(&[], &plain).unwrap()) {
        notes.push("untouched export differs".to_string());
    }
    // "Translate" every paragraph to itself: every page must mean the same.
    match run(&paragraphs(&book, |s| Some(s.into())), &plain) {
        Err(e) => notes.push(format!("identity export: {e}")),
        Ok(same) => {
            let (a, b) = (Epub::open(bytes).unwrap(), Epub::open(same).unwrap());
            let ruby: std::collections::BTreeSet<_> = (book.chapters.iter().flat_map(|c| &c.paragraphs))
                .filter(|p| p.block.token_map.values().any(|t| matches!(t, TokenDef::Ruby { .. })))
                .map(|p| &p.doc_path)
                .collect();
            for (x, y) in a.documents.iter().zip(&b.documents) {
                if ruby.contains(&x.path) || book.repaired.contains_key(&x.path) {
                    continue;
                }
                let text = |d: &Document| String::from_utf8(d.bytes.clone().unwrap_or_default()).unwrap_or_default();
                if canonical(&text(x)) != canonical(&text(y)) {
                    notes.push(format!("{} changed meaning", x.path));
                }
            }
        }
    }
    // With the new layout too, nothing may get lost.
    for lang in [iveq_types::TargetLang::En, iveq_types::TargetLang::ZhHans] {
        let options = ExportSettings { lang, layout: true, modified: "2026-01-02T03:04:05Z".into(), ..plain.clone() };
        match run(&paragraphs(&book, |s| Some(s.into())), &options) {
            Err(e) => notes.push(format!("layout export: {e}")),
            Ok(new) => {
                let ((a, dead), (b, dead_now)) = (contents(&book.container), contents(&new));
                for (x, y) in a.iter().zip(&b).filter(|(x, _)| !book.repaired.contains_key(&x.0)) {
                    if x != y {
                        let at = x.1.chars().zip(y.1.chars()).position(|(p, q)| p != q);
                        notes.push(format!("{}: text or pictures differ at {at:?}, {} and {}", x.0, x.2, y.2));
                    }
                }
                if a.len() != b.len() || dead_now.len() > dead.len() {
                    notes.push(format!("{} pages, {} dead links {:?}", b.len(), dead_now.len(), dead_now.first()));
                }
            }
        }
    }
    match run(
        &paragraphs(&book, |s| Some(pseudo(s))),
        &ExportSettings {
            lang: iveq_types::TargetLang::En,
            layout: true,
            draft: false,
            modified: "2026-01-02T03:04:05Z".into(),
            quotes: QUOTES,
        },
    ) {
        Err(e) => notes.push(format!("translated export: {e}")),
        Ok(done) => {
            if import_epub(done.clone()).is_err() {
                notes.push("translated export does not reopen".into());
            }
            if let Some(dir) = out {
                std::fs::write(format!("{dir}/{name}.epub"), done).unwrap();
            }
        }
    }
    let n: usize = book.chapters.iter().map(|c| c.paragraphs.len()).sum();
    let ok = notes.is_empty();
    notes.truncate(3);
    let line = format!(
        "{name:<34}{:>6} chapters{n:>8} paragraphs{:>4} repaired  {} {}",
        book.chapters.len() - 1,
        book.repaired.len(),
        if ok { "ok" } else { "PROBLEM" },
        notes.join("; ")
    );
    (line, ok)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut files: Vec<_> = std::fs::read_dir(&args[0]).unwrap().map(|e| e.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "epub"));
    files.sort();
    let mut bad = 0;
    for group in files.chunks(4) {
        std::thread::scope(|s| {
            let jobs: Vec<_> = group.iter().map(|f| s.spawn(|| check(f, args.get(1).map(String::as_str)))).collect();
            for j in jobs {
                let (line, ok) = j.join().unwrap();
                println!("{line}");
                bad += usize::from(!ok);
            }
        });
    }
    println!("{} book(s), {bad} with problems", files.len());
    std::process::exit(i32::from(bad > 0));
}

fn entries_equal(a: &[u8], b: &[u8]) -> bool {
    use std::io::{Cursor, Read};
    let read = |x: &[u8]| -> BTreeMap<String, Vec<u8>> {
        let mut z = zip::ZipArchive::new(Cursor::new(x.to_vec())).unwrap();
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).unwrap();
                let mut v = Vec::new();
                f.read_to_end(&mut v).unwrap();
                (f.name().unwrap().to_string(), v)
            })
            .collect()
    };
    let (mut a, mut b) = (read(a), read(b));
    a.remove("mimetype");
    b.remove("mimetype");
    a == b
}
