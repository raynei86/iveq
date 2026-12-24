//! Import: any supported file becomes an EPUB container plus ordered paragraphs.

use crate::{
    IngestError, contents,
    epub::Epub,
    pages,
    repair::{decode_markup, guess_encoding, repair},
    xhtml::{Block, find_blocks, find_labels},
};
use iveq_types::{LeftOut, ParagraphKind, SourceFormat, SourceLang, plain_text};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::sync::LazyLock;

pub struct Book {
    pub title: String,
    pub format: SourceFormat,
    pub encoding: String,
    pub guessed_lang: Option<SourceLang>,
    /// The original EPUB, or one built from the TXT or HTML input.
    pub container: Vec<u8>,
    /// Documents whose text had to be repaired; these replace the originals.
    pub repaired: BTreeMap<String, String>,
    /// `chapters[0]` is always ch00: the title and contents labels.
    pub chapters: Vec<Chapter>,
    pub warnings: Vec<String>,
}

#[derive(Default)]
pub struct Chapter {
    pub title: Option<String>,
    pub paragraphs: Vec<Paragraph>,
    /// Set for pages that are not part of the story.
    pub left_out: Option<LeftOut>,
}

pub struct Paragraph {
    pub doc_path: String,
    pub block: Block,
}

#[derive(Default)]
pub struct TextRules {
    /// Regular expression for a heading line; `None` uses the built-in one.
    pub heading: Option<String>,
    /// `None` decides from the file.
    pub blank_line_paragraphs: Option<bool>,
}

pub fn hash_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn import_epub(bytes: Vec<u8>) -> Result<Book, IngestError> {
    let epub = Epub::open(bytes)?;
    let (mut repaired, mut warnings) = (BTreeMap::new(), Vec::new());
    let mut read = |path: &str, bytes: Vec<u8>| -> Option<Vec<Block>> {
        let result = decode_markup(bytes).and_then(|(text, changed)| match find_blocks(&text) {
            Ok(b) => Ok((text, b, changed)),
            Err(_) => {
                let text = repair(&text)?;
                find_blocks(&text).map(|b| (text, b, true))
            }
        });
        match result {
            Ok((text, blocks, changed)) => {
                if changed {
                    warnings.push(format!("{path} had formatting errors and was repaired."));
                    repaired.insert(path.to_string(), text);
                }
                Some(blocks)
            }
            Err(e) => {
                warnings.push(format!("{path} could not be read and will stay untranslated: {e}"));
                None
            }
        }
    };

    let mut front = Chapter::default();
    let add = |c: &mut Chapter, path: &str, blocks: Vec<Block>| {
        c.paragraphs.extend(blocks.into_iter().map(|block| Paragraph { doc_path: path.into(), block }))
    };
    add(
        &mut front,
        &epub.opf_path,
        find_labels(&epub.opf, "title", ParagraphKind::Metadata)?.into_iter().take(1).collect(),
    );
    if let Some((path, bytes)) = &epub.nav {
        let blocks = read(path, bytes.clone()).unwrap_or_default();
        add(&mut front, path, blocks.into_iter().map(|b| Block { kind: ParagraphKind::TocLabel, ..b }).collect());
    }
    if let Some((path, text)) = &epub.ncx {
        add(&mut front, path, find_labels(text, "text", ParagraphKind::TocLabel)?);
    }
    let title = front.paragraphs.first().map(|p| plain_text(&p.block.source_text)).unwrap_or_default();

    let mut chapters = vec![front];
    let nav_path = epub.nav.as_ref().map(|(p, _)| p.as_str());
    for d in &epub.documents {
        if Some(d.path.as_str()) == nav_path {
            continue;
        }
        let Some(bytes) = d.bytes.clone() else {
            continue;
        };
        let blocks = read(&d.path, bytes).unwrap_or_default();
        if blocks.is_empty() {
            continue;
        }
        let mut c = Chapter {
            title: blocks.iter().find(|b| b.kind == ParagraphKind::Heading).map(|b| plain_text(&b.source_text)),
            ..Default::default()
        };
        add(&mut c, &d.path, blocks);
        chapters.push(c);
    }
    let missing = epub.documents.iter().filter(|d| d.bytes.is_none()).count();
    if missing > 0 {
        warnings.push(format!("{missing} page(s) listed in the book are missing from the file."));
    }
    if chapters.len() == 1 {
        return Err(IngestError::NoText);
    }
    let lines = epub.nav.as_ref().map(|(p, b)| contents::nav_lines(p, &String::from_utf8_lossy(b))).unwrap_or_default();
    let older = epub.ncx.as_ref().filter(|_| lines.is_empty()).map(|(p, t)| contents::ncx_lines(p, t));
    let mut labels = BTreeMap::new();
    for l in lines.into_iter().chain(older.unwrap_or_default()) {
        labels.entry(l.path).or_insert(l.label);
    }
    let creators = find_labels(&epub.opf, "creator", ParagraphKind::Metadata)?;
    let creators: Vec<String> = creators.iter().map(|b| plain_text(&b.source_text)).collect();
    pages::mark(&mut chapters, &title, &creators, &labels);
    let guessed_lang = guess_lang(&chapters);
    Ok(Book {
        title: if title.is_empty() { "Untitled".into() } else { title },
        format: SourceFormat::Epub,
        encoding: "UTF-8".into(),
        guessed_lang,
        container: epub.into_bytes(),
        repaired,
        chapters,
        warnings,
    })
}

/// Counts letters that identify each language. Kana decides Japanese, because
/// Japanese text is mostly Han characters.
fn guess_lang(chapters: &[Chapter]) -> Option<SourceLang> {
    let (mut kana, mut hangul, mut han) = (0, 0, 0);
    let text = chapters.iter().flat_map(|c| &c.paragraphs).flat_map(|p| p.block.source_text.chars());
    for c in text.take(200_000) {
        match c {
            '\u{3041}'..='\u{30ff}' => kana += 1,
            '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' => hangul += 1,
            '\u{3400}'..='\u{9fff}' => han += 1,
            _ => {}
        }
    }
    match () {
        _ if kana + hangul + han < 10 => None,
        _ if hangul > kana + han => Some(SourceLang::Ko),
        _ if kana * 20 > han => Some(SourceLang::Ja),
        _ => Some(SourceLang::Zh),
    }
}

pub(crate) const HEADING: &str = r"(?i)^[\s【\[「]*(第\s*[0-9０-９一二三四五六七八九十百千零〇两兩]+\s*[章話话回節节卷巻部幕集]|제\s*\d+\s*[장화권부]|\d+\s*화(\s|$|[.:]) ?|chapter\s+[0-9ivxlc]+\b|(プロローグ|エピローグ|序章|序幕|終章|终章|楔子|尾声|番外|프롤로그|에필로그|prologue|epilogue)(\s|$|[：:　「]))";

pub fn import_text(bytes: &[u8], name: &str, rules: &TextRules) -> Result<Book, IngestError> {
    let encoding = encoding_rs::Encoding::for_bom(bytes)
        .map(|(e, _)| e)
        .unwrap_or_else(|| if std::str::from_utf8(bytes).is_ok() { encoding_rs::UTF_8 } else { guess_encoding(bytes) });
    let (text, _, broken) = encoding.decode(bytes);
    let heading =
        Regex::new(rules.heading.as_deref().unwrap_or(HEADING)).map_err(|e| IngestError::Rule(e.to_string()))?;
    let is_heading = |l: &str| l.chars().count() <= 60 && heading.is_match(l);
    let lines: Vec<&str> = text.lines().map(|l| l.trim_matches([' ', '\t', '\r', '\u{3000}', '\u{feff}'])).collect();

    let mut chapters: Vec<(String, Vec<String>)> = vec![(name.to_string(), Vec::new())];
    let mut joined = String::new();
    let by_blank = rules.blank_line_paragraphs.unwrap_or_else(|| hard_wrapped(&lines));
    let p = |s: &str| format!("<p>{}</p>", quick_xml::escape::partial_escape(s));
    for l in lines.iter().chain([&""]) {
        let head = is_heading(l);
        if (l.is_empty() || head) && !joined.is_empty() {
            chapters.last_mut().unwrap().1.push(p(&std::mem::take(&mut joined)));
        }
        if head {
            chapters.push((l.to_string(), vec![format!("<h1>{}</h1>", quick_xml::escape::partial_escape(*l))]));
        } else if by_blank {
            if joined.ends_with(|c: char| c.is_ascii()) && !l.is_empty() {
                joined.push(' ');
            }
            joined.push_str(l);
        } else if !l.is_empty() {
            chapters.last_mut().unwrap().1.push(p(l));
        }
    }
    let mut book = import_built(name, chapters, BTreeMap::new(), SourceFormat::Txt)?;
    book.encoding = encoding.name().into();
    if broken {
        book.warnings.insert(0, format!("Some characters could not be read as {}.", encoding.name()));
    }
    Ok(book)
}

/// Lines wrapped at a fixed width need blank lines to mark paragraphs.
fn hard_wrapped(lines: &[&str]) -> bool {
    let full: Vec<usize> = lines.iter().filter(|l| !l.is_empty()).map(|l| l.chars().count()).collect();
    let blank = lines.len() - full.len();
    let Some(max) = full.iter().max().filter(|m| (20..=100).contains(*m)) else {
        return false;
    };
    let near = full.iter().filter(|n| **n + 6 >= *max).count();
    blank > 0 && full.len() >= 10 && near * 2 > full.len()
}

/// `load` returns a picture next to the HTML file, or `None`.
pub fn import_html(bytes: Vec<u8>, name: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Book, IngestError> {
    static IMG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img\b[^>]*?/?>"#).unwrap());
    static SRC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\ssrc="([^"]*)""#).unwrap());
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"\s(href|id|name|style|class|on\w+)="[^"]*""#).unwrap());
    let src = repair(&decode_markup(bytes)?.0)?;
    let mut images: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut picture = |tag: &str| -> String {
        let Some(from) = SRC.captures(tag).map(|c| quick_xml::escape::unescape(&c[1]).unwrap_or_default().into_owned())
        else {
            return String::new();
        };
        let Some((ext, _)) = image_type(&from) else { return String::new() };
        let Some(data) = load(&from) else { return String::new() };
        let file = format!("images/{}.{ext}", &hash_hex(&data)[..16]);
        images.insert(file.clone(), data);
        format!("<img src=\"{file}\" alt=\"\"/>")
    };
    let mut chapters: Vec<(String, Vec<String>)> = vec![(name.to_string(), Vec::new())];
    let mut at = 0;
    let blocks = find_blocks(&src)?;
    let mut between = |range: &str, out: &mut Vec<String>| {
        for m in IMG.find_iter(range) {
            let img = picture(m.as_str());
            if !img.is_empty() {
                out.push(format!("<p>{img}</p>"));
            }
        }
    };
    for b in &blocks {
        between(&src[at..b.span.start], &mut chapters.last_mut().unwrap().1);
        at = b.span.end;
        let inner = LINK.replace_all(&src[b.span.clone()], "").into_owned();
        let mut pics = Vec::new();
        between(&inner, &mut pics);
        let inner = IMG.replace_all(&inner, "").into_owned();
        if b.kind == ParagraphKind::Heading {
            let title = plain_text(&b.source_text);
            chapters.push((title, vec![format!("<h1>{inner}</h1>")]));
        } else {
            chapters.last_mut().unwrap().1.push(format!("<p>{inner}</p>"));
        }
        chapters.last_mut().unwrap().1.extend(pics);
    }
    between(&src[at..], &mut chapters.last_mut().unwrap().1);
    import_built(name, chapters, images, SourceFormat::Html)
}

fn image_type(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => ("jpg", "image/jpeg"),
        "png" => ("png", "image/png"),
        "gif" => ("gif", "image/gif"),
        _ => return None,
    })
}

fn import_built(
    title: &str,
    chapters: Vec<(String, Vec<String>)>,
    images: BTreeMap<String, Vec<u8>>,
    format: SourceFormat,
) -> Result<Book, IngestError> {
    let chapters: Vec<_> = chapters.into_iter().filter(|(_, body)| !body.is_empty()).collect();
    if chapters.is_empty() {
        return Err(IngestError::NoText);
    }
    let mut book = import_epub(build_epub(title, &chapters, &images)?)?;
    book.format = format;
    // The title page is ours, not a chapter of the book.
    let title_page = book.chapters.remove(1);
    book.chapters[0].paragraphs.extend(title_page.paragraphs);
    pages::keep_something(&mut book.chapters);
    Ok(book)
}

/// A small, valid EPUB 3. The same input always gives the same bytes.
fn build_epub(
    title: &str,
    chapters: &[(String, Vec<String>)],
    images: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, IngestError> {
    let esc = |s: &str| quick_xml::escape::escape(s).into_owned();
    let page = |title: &str, body: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"und\" lang=\"und\">\n<head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body>\n{body}\n</body>\n</html>\n",
            esc(title)
        )
    };
    let mut files: Vec<(String, Vec<u8>)> = vec![(
        "style.css".into(),
        b"body { margin: 5%; line-height: 1.5; }\nh1 { text-align: center; margin: 2em 0; }\np { margin: 0; text-indent: 1.5em; }\n.title { text-align: center; margin-top: 30%; }\nimg { max-width: 100%; }\n".to_vec(),
    )];
    files.push(("title.xhtml".into(), page(title, &format!("<h1 class=\"title\">{}</h1>", esc(title))).into_bytes()));
    let (mut items, mut spine, mut toc) = (String::new(), String::from("<itemref idref=\"title\"/>"), String::new());
    let mut hash = Sha256::new();
    for (i, (name, body)) in chapters.iter().enumerate() {
        let file = format!("chapter{:04}.xhtml", i + 1);
        items.push_str(&format!("<item id=\"c{i}\" href=\"{file}\" media-type=\"application/xhtml+xml\"/>\n"));
        spine.push_str(&format!("<itemref idref=\"c{i}\"/>"));
        toc.push_str(&format!("<li><a href=\"{file}\">{}</a></li>\n", esc(name)));
        let text = page(name, &body.join("\n"));
        hash.update(text.as_bytes());
        files.push((file, text.into_bytes()));
    }
    for (i, (file, data)) in images.iter().enumerate() {
        let media = image_type(file).map_or("image/png", |t| t.1);
        items.push_str(&format!("<item id=\"i{i}\" href=\"{file}\" media-type=\"{media}\"/>\n"));
        files.push((file.clone(), data.clone()));
    }
    let nav = format!("<nav epub:type=\"toc\" id=\"toc\"><ol>\n{toc}</ol></nav>");
    files.push(("nav.xhtml".into(), page(title, &nav).into_bytes()));
    let id: String = hash.finalize().iter().take(16).map(|b| format!("{b:02x}")).collect();
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"id\">urn:iveq:{id}</dc:identifier>\n<dc:title>{}</dc:title>\n<dc:language>und</dc:language>\n<meta property=\"dcterms:modified\">2020-01-01T00:00:00Z</meta>\n</metadata>\n<manifest>\n<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n<item id=\"title\" href=\"title.xhtml\" media-type=\"application/xhtml+xml\"/>\n{items}</manifest>\n<spine>{spine}</spine>\n</package>\n",
        esc(title)
    );
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opt = zip::write::SimpleFileOptions::default();
    z.start_file("mimetype", opt.compression_method(zip::CompressionMethod::Stored))?;
    z.write_all(b"application/epub+zip")?;
    z.start_file("META-INF/container.xml", opt)?;
    z.write_all(b"<?xml version=\"1.0\"?>\n<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>")?;
    z.start_file("OEBPS/content.opf", opt)?;
    z.write_all(opf.as_bytes())?;
    for (name, data) in files {
        z.start_file(format!("OEBPS/{name}"), opt)?;
        z.write_all(&data)?;
    }
    Ok(z.finish()?.into_inner())
}
