//! Export: translated text goes back into the exact places it came from.

use crate::{
    IngestError,
    epub::{Epub, attributes, resolve},
    structure::{self, Edit, Look, Page, Text, normal},
    style::{Classes, has_class, stylesheet},
    typography,
    xhtml::{TagSpan, restore, splice, tag_spans},
};
use iveq_types::{ChineseQuotes, TargetLang, TokenDef, TokenMap, plain_text};
use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;

pub struct ExportParagraph {
    pub doc_path: String,
    pub span: Range<usize>,
    pub source_text: String,
    pub token_map: TokenMap,
    pub translated: Option<String>,
}

pub struct ExportSettings {
    pub lang: TargetLang,
    /// Horizontal, left-to-right pages marked as being in that language.
    pub layout: bool,
    /// Prefixed to the book title of an unfinished export.
    pub draft: bool,
    /// Used for Chinese only.
    pub quotes: ChineseQuotes,
}

/// What an export in one language needs. `zh-CN` is what most reading apps know.
struct Layout {
    tag: &'static str,
    id: &'static str,
    draft: &'static str,
}

fn layout(lang: TargetLang) -> Layout {
    match lang {
        TargetLang::En => Layout { tag: "en", id: "iveq-english", draft: "[Draft] " },
        TargetLang::ZhHans => Layout { tag: "zh-CN", id: "iveq-chinese", draft: "【草稿】" },
    }
}

/// One page and what is known about it.
struct Sheet<'a> {
    path: String,
    src: String,
    tags: Vec<TagSpan>,
    /// In the order of the page.
    paragraphs: Vec<&'a ExportParagraph>,
    page: Page,
}

pub fn export(
    container: Vec<u8>,
    repaired: &BTreeMap<String, String>,
    paragraphs: &[ExportParagraph],
    options: &ExportSettings,
) -> Result<Vec<u8>, IngestError> {
    let epub = Epub::open(container)?;
    let read = |path: &str| -> Result<Option<String>, IngestError> {
        Ok(match repaired.get(path) {
            Some(t) => Some(t.clone()),
            // Unreadable pages were reported at import and stay as they are.
            None => epub.read(path)?.and_then(|b| String::from_utf8(b).ok()),
        })
    };
    let mut by_path: BTreeMap<&str, Vec<&ExportParagraph>> = BTreeMap::new();
    for p in paragraphs {
        by_path.entry(&p.doc_path).or_default().push(p);
    }
    by_path.values_mut().for_each(|l| l.sort_by_key(|p| p.span.start));

    let mut changed = BTreeMap::new();
    if !options.layout {
        let paths: BTreeSet<&str> = by_path.keys().copied().chain(repaired.keys().map(String::as_str)).collect();
        for path in paths {
            let Some(src) = read(path)? else { continue };
            let mut edits = Vec::new();
            for p in by_path.get(path).into_iter().flatten() {
                let Some(t) = &p.translated else { continue };
                let draft = if options.draft && path == epub.opf_path { layout(options.lang).draft } else { "" };
                edits.push((p.span.clone(), format!("{draft}{}", restore(&p.source_text, &p.token_map, t)?)));
            }
            changed.insert(path.to_string(), splice(&src, edits)?);
        }
        return epub.write(&changed, &BTreeMap::new());
    }

    let l = layout(options.lang);
    let mut classes = Classes::default();
    for a in attributes(&epub.opf, "item", &["href", "media-type"])?.iter().filter(|a| a[1] == "text/css") {
        if let Some(css) = epub.read(&resolve(&epub.opf_path, &a[0]))? {
            classes.read(&String::from_utf8_lossy(&css));
        }
    }
    let lines = contents_lines(&epub, repaired);
    let nav = epub.nav.as_ref().map(|n| n.0.as_str());
    let mut sheets = Vec::new();
    for d in epub.documents.iter().filter(|d| d.bytes.is_some() && Some(d.path.as_str()) != nav) {
        let Some(src) = read(&d.path)? else { continue };
        let tags = tag_spans(&src);
        let paragraphs = by_path.get(d.path.as_str()).cloned().unwrap_or_default();
        let labels: Vec<String> = lines.iter().filter(|l| l.0 == d.path).map(|l| l.1.clone()).collect();
        let plain: Vec<String> = paragraphs.iter().map(|p| with_indent(&src, p)).collect();
        let page = structure::read(&src, &tags, &texts(&paragraphs, &plain), &labels);
        sheets.push(Sheet { path: d.path.clone(), src, tags, paragraphs, page });
    }
    let (mut single, mut longer, mut all) = (0, 0, 0);
    for s in &sheets {
        let c = s.page.count();
        (single, longer, all) = (single + c.0, longer + c.1, all + c.2);
    }
    let look = Look::new(options.lang, single, longer, all);

    for s in &sheets {
        let plain: Vec<String> = s.paragraphs.iter().map(|p| with_indent(&s.src, p)).collect();
        let (mut edits, set) = s.page.edits(&s.src, &s.tags, &texts(&s.paragraphs, &plain), &classes, &look);
        for (n, p) in s.paragraphs.iter().enumerate() {
            let Some(text) = finished(p, options, set.contains(&n), &classes)? else { continue };
            if set.contains(&n) || options.lang == TargetLang::En {
                edits.extend(indent_before(&s.src, p.span.start).into_iter().map(|r| (r, String::new())));
            }
            edits.push((p.span.clone(), text));
        }
        edits.extend(emphasis_around(s, options.lang, &classes));
        edits.extend(page_layout(&s.src, &s.path, &epub.opf_path, &l, &classes));
        changed.insert(s.path.clone(), splice(&s.src, edits)?);
    }
    // The package file and the contents.
    let others = [Some(epub.opf_path.as_str()), nav, epub.ncx.as_ref().map(|n| n.0.as_str())];
    for path in others.into_iter().flatten() {
        let Some(src) = read(path)? else { continue };
        let mut edits = Vec::new();
        for p in by_path.get(path).into_iter().flatten() {
            let Some(text) = finished(p, options, true, &classes)? else { continue };
            let draft = if options.draft && path == epub.opf_path { l.draft } else { "" };
            edits.push((p.span.clone(), format!("{draft}{text}")));
        }
        if path == epub.opf_path {
            edits.extend(opf_layout(&src, &l));
        } else if Some(path) == nav {
            edits.extend(page_layout(&src, path, &epub.opf_path, &l, &classes));
        }
        changed.insert(path.to_string(), splice(&src, edits)?);
    }
    // Repaired files that are none of these, such as a page listed twice.
    for (path, text) in repaired {
        changed.entry(path.clone()).or_insert_with(|| text.clone());
    }
    let added = [(sibling(&epub.opf_path, &format!("{}.css", l.id)), stylesheet(options.lang))].into();
    epub.write(&changed, &added)
}

/// Text ready for the page. The indent of a paragraph that is `set` comes from the
/// stylesheet instead.
fn finished(
    p: &ExportParagraph,
    options: &ExportSettings,
    set: bool,
    classes: &Classes,
) -> Result<Option<String>, IngestError> {
    let Some(t) = &p.translated else { return Ok(None) };
    let t = if set { typography::without_indent(t) } else { t.clone() };
    let t = match options.lang {
        TargetLang::En => typography::english(&t, &p.token_map),
        TargetLang::ZhHans => typography::chinese(&t, &p.token_map, options.quotes),
    };
    if options.lang != TargetLang::En {
        return restore(&p.source_text, &p.token_map, &t).map(Some);
    }
    let mut map = p.token_map.clone();
    for def in map.values_mut() {
        if let TokenDef::Pair { open, close } = def
            && let Some(new) = emphasis(open, classes)
        {
            if open.starts_with("<span") {
                *close = "</em>".into();
            }
            *open = new;
        }
    }
    restore(&p.source_text, &map, &t).map(Some)
}

/// The tag of a stressed word as English marks it, if it is one.
fn emphasis(open: &str, classes: &Classes) -> Option<String> {
    let whole = format!("{open}</{}>", open[1..].split(|c: char| !c.is_ascii_alphanumeric()).next()?);
    let tags = tag_spans(&whole);
    let t = tags.first()?;
    let a = t.attribute(&whole, "class").filter(|a| has_class(&whole[a.value.clone()], &classes.emphasis))?;
    let new = format!("{} iveq-em{}", &open[..a.value.end], &open[a.value.end..]);
    Some(match new.strip_prefix("<span") {
        Some(rest) => format!("<em{rest}"),
        None => new,
    })
}

/// The same for tags around a whole paragraph, which are not part of its text.
fn emphasis_around(s: &Sheet, lang: TargetLang, classes: &Classes) -> Vec<Edit> {
    let mut out = Vec::new();
    if lang != TargetLang::En {
        return out;
    }
    for t in s.tags.iter().filter(|t| t.name == "span") {
        let Some(a) = t.attribute(&s.src, "class") else { continue };
        let holds = |p: &&&ExportParagraph| t.content.contains(&p.span.start) && p.translated.is_some();
        if has_class(&s.src[a.value], &classes.emphasis) && s.paragraphs.iter().find(holds).is_some() {
            out.extend(structure::rename(&s.src, t, "em").unwrap_or_default());
            out.push(structure::add_class(&s.src, t, "iveq-em"));
        }
    }
    out
}

/// The original text with an indent that import left outside of it.
fn with_indent(src: &str, p: &ExportParagraph) -> String {
    let before = indent_before(src, p.span.start).len();
    format!("{}{}", "\u{3000}".repeat(before), plain_text(&p.source_text))
}

fn texts<'a>(paragraphs: &[&ExportParagraph], plain: &'a [String]) -> Vec<Text<'a>> {
    let read = |(p, s): (&&ExportParagraph, &'a String)| Text {
        span: p.span.clone(),
        source: s,
        translated: p.translated.is_some(),
    };
    paragraphs.iter().zip(plain).map(read).collect()
}

/// Every line of the contents: the page it leads to and its words.
fn contents_lines(epub: &Epub, repaired: &BTreeMap<String, String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut add = |path: &str, src: &str, line: &str, label: &str, link: &str| {
        let tags = tag_spans(src);
        for t in tags.iter().filter(|t| t.name == line) {
            let inside = |x: &&TagSpan| x.open.start >= t.open.start && x.open.start < t.close.end;
            let words = tags.iter().filter(inside).find(|x| x.name == label);
            let target = tags.iter().filter(inside).find_map(|x| x.attribute(src, link));
            if let (Some(w), Some(a)) = (words, target) {
                out.push((resolve(path, &unescape(&src[a.value])), normal(&text_of(&src[w.content.clone()]))));
            }
        }
    };
    if let Some((path, bytes)) = &epub.nav {
        let src = repaired.get(path).cloned().unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned());
        add(path, &src, "a", "a", "href");
    }
    if let Some((path, src)) = &epub.ncx {
        add(path, src, "navpoint", "text", "src");
    }
    out
}

fn unescape(s: &str) -> String {
    quick_xml::escape::unescape(s).map_or_else(|_| s.to_string(), |v| v.into_owned())
}

/// The words of some markup, without readings.
fn text_of(markup: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<rt\b.*?</rt>|<rp\b.*?</rp>|<[^>]*>").unwrap());
    unescape(&TAG.replace_all(markup, ""))
}

/// Ideographic spaces between the start of a block and its first word. Before a tag
/// they are not part of the text that is translated.
fn indent_before(src: &str, start: usize) -> Vec<Range<usize>> {
    static BEFORE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:\s|<(?:span|a|b|i|em|strong|font|small|big)\b[^<>]*>)*$").unwrap());
    let Some(found) = src.get(..start).and_then(|s| BEFORE.find(s)) else { return Vec::new() };
    let mut inside = false;
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, c) in found.as_str().char_indices() {
        let at = found.start() + i;
        match c {
            '<' => inside = true,
            '>' => inside = false,
            '\u{3000}' if !inside => out.push(at..at + c.len_utf8()),
            _ => {}
        }
    }
    out
}

fn sibling(path: &str, name: &str) -> String {
    path.rsplit_once('/').map_or(name.to_string(), |(dir, _)| format!("{dir}/{name}"))
}

/// A relative link from one file in the book to another.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (from.split('/').collect(), to.split('/').collect());
    let same = a.iter().zip(&b).take(a.len().min(b.len()) - 1).take_while(|(x, y)| x == y).count();
    "../".repeat(a.len() - 1 - same) + &b[same..].join("/")
}

fn opf_layout(src: &str, l: &Layout) -> Vec<Edit> {
    let mut out = Vec::new();
    let mut languages = 0;
    for t in tag_spans(src) {
        match t.name.as_str() {
            "language" if !t.empty => {
                // The first language becomes the new one; later ones stay as extra facts.
                if languages == 0 {
                    out.push((t.content.clone(), l.tag.into()));
                }
                languages += 1;
            }
            "spine" => {
                if let Some(a) = t.attribute(src, "page-progression-direction") {
                    out.push((a.value, "ltr".into()));
                }
            }
            "manifest" if !t.empty => {
                let prefix = src[t.open.clone()].trim_start_matches('<').split_once("manifest").map_or("", |(p, _)| p);
                let item = format!("<{prefix}item id=\"{0}\" href=\"{0}.css\" media-type=\"text/css\"/>", l.id);
                out.push((t.content.end..t.content.end, item));
            }
            _ => {}
        }
    }
    out
}

fn page_layout(src: &str, path: &str, opf_path: &str, l: &Layout, classes: &Classes) -> Vec<Edit> {
    static VERTICAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:^|\s)vrtl(?:\s|$)").unwrap());
    let mut out = Vec::new();
    let mut linked = false;
    for t in tag_spans(src) {
        if classes.horizontal
            && let Some(a) = t.attribute(src, "class")
            && let Some(m) = VERTICAL.find(&src[a.value.clone()])
        {
            let at = a.value.start + m.start() + m.as_str().find('v').unwrap_or(0);
            out.push((at..at + 4, "hltr".into()));
        }
        match t.name.as_str() {
            "html" => {
                for name in ["xml:lang", "lang"] {
                    match t.attribute(src, name) {
                        Some(a) => out.push((a.value, l.tag.into())),
                        None => out.push((t.open.start + 5..t.open.start + 5, format!(" {name}=\"{}\"", l.tag))),
                    }
                }
            }
            "body" => out.push(structure::add_class(src, &t, "iveq-page")),
            "head" if !t.empty && !linked => {
                let href = relative(path, &sibling(opf_path, &format!("{}.css", l.id)))
                    .replace('&', "&amp;")
                    .replace(' ', "%20");
                let link = format!("<link rel=\"stylesheet\" type=\"text/css\" href=\"{href}\"/>");
                out.push((t.content.end..t.content.end, link));
                linked = true;
            }
            _ => {}
        }
    }
    out
}
