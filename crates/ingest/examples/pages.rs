//! Shows which pages of real books would be left out, and the short ones that are kept.
//! Usage: cargo run --release -p iveq-ingest --example pages -- FOLDER_OR_BOOK...

use iveq_ingest::book::import_epub;
use iveq_types::plain_text;
use std::path::{Path, PathBuf};

const SHORT: usize = 400;

fn books(at: &Path, out: &mut Vec<PathBuf>) {
    if at.is_dir() {
        let mut inside: Vec<_> = std::fs::read_dir(at).into_iter().flatten().flatten().map(|e| e.path()).collect();
        inside.sort();
        inside.iter().for_each(|p| books(p, out));
    } else if at.extension().is_some_and(|e| e == "epub") {
        out.push(at.into());
    }
}

fn main() {
    let mut found = Vec::new();
    std::env::args().skip(1).for_each(|a| books(Path::new(&a), &mut found));
    let (mut left, mut kept) = (0, 0);
    for path in &found {
        let book = match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| import_epub(b).map_err(|e| e.to_string()))
        {
            Ok(b) if b.guessed_lang.is_some() => b,
            Ok(_) => continue,
            Err(e) => {
                println!("\n## {}\n   {e}", path.display());
                continue;
            }
        };
        println!("\n## {}", book.title);
        for (n, c) in book.chapters.iter().enumerate().skip(1) {
            let text: Vec<String> = c.paragraphs.iter().map(|p| plain_text(&p.block.source_text)).collect();
            let length: usize = text.iter().map(|t| t.chars().count()).sum();
            let start: String = text.join(" / ").chars().filter(|c| *c != '\n').take(60).collect();
            match c.left_out {
                Some(why) => println!("   - {n:>3} {:<10} {length:>5}  {start}", why.as_str()),
                None if length < SHORT => println!("     {n:>3} kept       {length:>5}  {start}"),
                None => continue,
            }
            *if c.left_out.is_some() { &mut left } else { &mut kept } += 1;
        }
    }
    println!("\n{} books: {left} pages left out, {kept} short pages kept", found.len());
}
