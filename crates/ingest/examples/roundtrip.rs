//! Spike 1: measures the byte-span approach on real books.
//! Usage: cargo run --release -p iveq-ingest --example roundtrip -- FOLDER

use iveq_ingest::{epub::Epub, xhtml::*};
use iveq_types::TokenDef;
use quick_xml::{Reader, events::Event};
use std::collections::BTreeMap;

/// Document meaning with source line wrapping and entity spelling removed.
fn canonical(src: &str) -> Vec<String> {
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

fn main() {
    let dir = std::env::args().nth(1).expect("folder of EPUB files");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.sort();
    let mut failures = 0;
    println!(
        "{:<34}{:>5}{:>8}{:>8}{:>7}{:>6}{:>6}  result",
        "book", "docs", "blocks", "chars", "tokens", "ruby", "max"
    );
    for f in files.iter().filter(|f| f.extension().is_some_and(|e| e == "epub")) {
        let name = f.file_stem().unwrap().to_string_lossy();
        let bytes = std::fs::read(f).unwrap();
        let book = match Epub::open(bytes.clone()) {
            Ok(b) => b,
            Err(e) => {
                println!("{name:<34} NOT OPENED: {e}");
                failures += 1;
                continue;
            }
        };
        let (mut blocks, mut chars, mut tokens, mut ruby, mut worst) = (0, 0, 0, 0, 0);
        let (mut notes, mut changed) = (Vec::new(), BTreeMap::new());
        for d in &book.documents {
            let src = match &d.text {
                Ok(t) => t,
                Err(e) => {
                    notes.push(format!("{}: {e}", d.path));
                    continue;
                }
            };
            let found = match find_blocks(src) {
                Ok(b) => b,
                Err(e) => {
                    notes.push(format!("{}: {e}", d.path));
                    continue;
                }
            };
            let mut edits = Vec::new();
            let mut has_ruby = false;
            for b in &found {
                let r = b.token_map.values().filter(|t| matches!(t, TokenDef::Ruby { .. })).count();
                has_ruby |= r > 0;
                ruby += r;
                let t = b.token_map.len() - r;
                tokens += t;
                worst = worst.max(t);
                chars += iveq_types::plain_text(&b.source_text).chars().count();
                match restore(&b.source_text, &b.token_map, &b.source_text) {
                    Ok(x) => edits.push((b.span.clone(), x)),
                    Err(e) => notes.push(format!("{}: {e}", d.path)),
                }
            }
            blocks += found.len();
            if splice(src, vec![]).unwrap() != *src {
                notes.push(format!("{}: untouched copy differs", d.path));
            }
            // "Translate" every block to itself: the document must mean the same.
            let out = splice(src, edits).unwrap();
            if !has_ruby && canonical(&out) != canonical(src) {
                let (a, b) = (canonical(src), canonical(&out));
                let i = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                notes.push(format!("{}: changed at {:?} -> {:?}", d.path, a.get(i), b.get(i)));
            }
            changed.insert(d.path.clone(), out);
        }
        // Untouched export: every entry must be byte-identical.
        let same = book.write(&BTreeMap::new()).unwrap();
        if !entries_equal(&bytes, &same) {
            notes.push("untouched export differs".into());
        }
        if Epub::open(book.write(&changed).unwrap()).is_err() {
            notes.push("changed export does not reopen".into());
        }
        if let Some(out) = std::env::args().nth(2) {
            std::fs::write(format!("{out}/{name}.epub"), book.write(&changed).unwrap()).unwrap();
        }
        failures += usize::from(!notes.is_empty());
        println!(
            "{name:<34}{:>5}{blocks:>8}{chars:>8}{tokens:>7}{ruby:>6}{worst:>6}  {}",
            book.documents.len(),
            if notes.is_empty() { "ok" } else { "PROBLEM" }
        );
        for n in notes.iter().take(3) {
            println!("      {}", n.chars().take(260).collect::<String>());
        }
        if notes.len() > 3 {
            println!("      ... {} in total", notes.len());
        }
    }
    println!("{failures} book(s) with problems");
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
