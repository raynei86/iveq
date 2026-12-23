//! Export: translated text goes back into the exact places it came from.

use crate::{
    IngestError,
    append::{esc, prefix},
    contents::{self, Entry, Found, Line},
    epub::{Epub, attributes, resolve},
    package,
    structure::{self, Edit, Look, Page, Text, normal},
    style::{Classes, has_class, stylesheet},
    typography, upgrade,
    xhtml::{TagSpan, restore, splice, tag_spans, write},
};
use iveq_types::{ChineseQuotes, TargetLang, TokenDef, TokenMap, find_words, plain_text, validate};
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
    /// Words of a Chinese translation and what stands above them.
    pub readings: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct ExportSettings {
    pub lang: TargetLang,
    /// Horizontal, left-to-right pages marked as being in that language.
    pub layout: bool,
    /// Prefixed to the book title of an unfinished export.
    pub draft: bool,
    /// Time of the export, `2026-12-23T10:00:00Z`.
    pub modified: String,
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
    let nav = epub.nav.as_ref().map(|n| n.0.as_str());
    let nav_src = nav.map(&read).transpose()?.flatten();
    let from_nav = nav_src.as_ref().zip(nav).map(|(s, p)| contents::nav_lines(p, s)).unwrap_or_default();
    let from_ncx = epub.ncx.as_ref().map(|(p, s)| contents::ncx_lines(p, s)).unwrap_or_default();
    let mut sheets = Vec::new();
    for d in epub.documents.iter().filter(|d| d.bytes.is_some() && Some(d.path.as_str()) != nav) {
        let Some(src) = read(&d.path)? else { continue };
        let tags = tag_spans(&src);
        let paragraphs = by_path.get(d.path.as_str()).cloned().unwrap_or_default();
        let labels: Vec<String> =
            (from_nav.iter().chain(&from_ncx)).filter(|l| l.path == d.path).map(|l| normal(&l.label)).collect();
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

    let front = by_path.get(epub.opf_path.as_str()).and_then(|l| l.first());
    let source_title = front.map(|p| plain_text(&p.source_text)).unwrap_or_default();
    let mut title = match front.map(|p| finished(p, options, true, false, &classes)).transpose()?.flatten() {
        Some(t) => text_of(&t),
        None => source_title.clone(),
    };
    if options.draft {
        title = format!("{}{title}", l.draft);
    }

    let mut found = Vec::new();
    let mut drawings = BTreeSet::new();
    let mut pictures = false;
    for (n, s) in sheets.iter().enumerate() {
        let plain: Vec<String> = s.paragraphs.iter().map(|p| with_indent(&s.src, p)).collect();
        let (mut edits, set) = s.page.edits(&s.src, &s.tags, &texts(&s.paragraphs, &plain), &classes, &look);
        let mut needed: Vec<Edit> = Vec::new();
        let mut words: Vec<String> = plain.iter().map(|p| p.trim().to_string()).collect();
        for (n, p) in s.paragraphs.iter().enumerate() {
            let Some(text) = finished(p, options, set.contains(&n), true, &classes)? else { continue };
            words[n] = text_of(&text).trim().to_string();
            if set.contains(&n) || options.lang == TargetLang::En {
                edits.extend(indent_before(&s.src, p.span.start).into_iter().map(|r| (r, String::new())));
            }
            needed.push((p.span.clone(), text));
        }
        edits.extend(emphasis_around(s, options.lang, &classes));
        edits.extend(page_layout(&s.src, &s.path, &epub.opf_path, &l, &classes));
        let mut page_title = None;
        for h in s.page.headings() {
            // The book's own title is no chapter.
            if normal(&plain[h.text]) == normal(&source_title) {
                continue;
            }
            if h.rank <= structure::LOWEST_TITLE && page_title.is_none() {
                page_title = Some(words[h.text].clone());
            }
            let id = s.tags[h.tag].attribute(&s.src, "id").map(|a| unescape(&s.src[a.value]));
            found.push(Found {
                path: s.path.clone(),
                anchor: id.unwrap_or_else(|| structure::anchor(h.tag)),
                label: words[h.text].clone(),
                rank: h.rank,
                at: (n, h.at),
                joined: h.joined,
                first: h.first,
            });
        }
        if s.tags.iter().any(|t| t.name == "svg") {
            drawings.insert(s.path.clone());
        }
        pictures |= s.tags.iter().any(|t| matches!(t.name.as_str(), "img" | "svg"));
        // The text always goes in, whatever becomes of the layout.
        let page = splice(&s.src, [needed.clone(), edits].concat()).or_else(|_| splice(&s.src, needed))?;
        changed.insert(s.path.clone(), upgrade::page(&page, page_title.as_deref().unwrap_or(&title), options.lang)?);
    }

    // The contents, from the page or else the older file.
    let (source, mut lines) =
        if from_nav.is_empty() { (epub.ncx.as_ref().map(|n| n.0.as_str()), from_ncx) } else { (nav, from_nav) };
    for line in &mut lines {
        let inside = |p: &&&ExportParagraph| line.at.start <= p.span.start && p.span.end <= line.at.end;
        let label = source.and_then(|s| by_path.get(s)).and_then(|l| l.iter().find(inside));
        if let Some(text) = label.map(|p| finished(p, options, true, false, &classes)).transpose()?.flatten() {
            line.label = text_of(&text).trim().to_string();
        }
    }
    let place = |line: &Line| {
        let n = sheets.iter().position(|s| s.path == line.path)?;
        let named = |t: &&TagSpan| {
            let id = t.attribute(&sheets[n].src, "id").or_else(|| t.attribute(&sheets[n].src, "name"));
            id.is_some_and(|a| Some(&sheets[n].src[a.value]) == line.anchor.as_deref())
        };
        Some((n, sheets[n].tags.iter().find(named).map_or(0, |t| t.open.start)))
    };
    let entries = contents::complete(&lines, &found, place);

    let new = package::New {
        path: &epub.opf_path,
        lang: options.lang,
        tag: l.tag,
        style: l.id,
        title: &title,
        modified: &options.modified,
        drawings: &drawings,
        contents: nav_src.is_none(),
        pictures,
    };
    let mut added: BTreeMap<String, String> =
        [(sibling(&epub.opf_path, &format!("{}.css", l.id)), stylesheet(options.lang))].into();
    let translated = |path: &str, src: &str, skip: Range<usize>| -> Result<Vec<Edit>, IngestError> {
        let mut edits = Vec::new();
        for p in by_path.get(path).into_iter().flatten().filter(|p| !skip.contains(&p.span.start)) {
            let Some(text) = finished(p, options, true, false, &classes)? else { continue };
            let draft = if options.draft && path == epub.opf_path { l.draft } else { "" };
            edits.push((p.span.clone(), format!("{draft}{text}")));
            debug_assert!(p.span.end <= src.len());
        }
        Ok(edits)
    };
    if let (Some(path), Some(src)) = (nav, &nav_src) {
        let list = contents::nav_list(src, &tag_spans(src)).filter(|_| !entries.is_empty());
        let mut edits = translated(path, src, list.clone().unwrap_or(0..0))?;
        edits.extend(list.map(|r| (r, contents::write_nav(path, &entries))));
        edits.extend(page_layout(src, path, &epub.opf_path, &l, &classes));
        changed.insert(path.to_string(), upgrade::page(&splice(src, edits)?, &title, options.lang)?);
    } else {
        let mut marks = package::landmarks(&epub.opf, &epub.opf_path);
        marks.retain(|m| sheets.iter().any(|s| s.path == m.2));
        let list = if entries.is_empty() {
            let path = sheets.first().map(|s| s.path.clone()).unwrap_or_default();
            vec![Entry { path, anchor: None, label: title.clone(), inner: Vec::new() }]
        } else {
            Vec::new()
        };
        let list = if list.is_empty() { &entries } else { &list };
        let from = sibling(&epub.opf_path, "iveq-nav.xhtml");
        added.extend([package::nav_page(&new, &contents::write_nav(&from, list), &marks)]);
    }
    let opf = splice(&epub.opf, translated(&epub.opf_path, &epub.opf, 0..0)?)?;
    let opf = package::upgrade(&opf, &new)?;
    if let Some((path, src)) = &epub.ncx {
        let tags = tag_spans(src);
        // Numbered pages and other lists share the order with the contents.
        let alone = !tags.iter().any(|t| matches!(t.name.as_str(), "pagelist" | "navlist"));
        let map = tags.iter().find(|t| t.name == "navmap" && !t.empty && alone && !entries.is_empty());
        let mut edits = translated(path, src, map.map_or(0..0, |m| m.content.clone()))?;
        if let Some(m) = map {
            let p = prefix(&src[m.open.clone()], "navMap");
            edits.push((m.content.clone(), contents::write_ncx(path, &entries, p, &mut 0)));
        }
        for t in &tags {
            let name = t.attribute(src, "name").map(|a| &src[a.value]);
            let value = match name {
                Some("dtb:uid") => package::identifier(&opf).map(|i| esc(&i)),
                Some("dtb:depth") if map.is_some() => Some(contents::depth(&entries).to_string()),
                _ => None,
            };
            let content = t.attribute(src, "content");
            edits.extend(content.zip(value).map(|(a, v)| (a.value, v)));
            if t.name == "ncx" {
                edits.extend(t.attribute(src, "xml:lang").map(|a| (a.value, l.tag.into())));
            }
        }
        changed.insert(path.clone(), splice(src, edits)?);
    }
    changed.insert(epub.opf_path.clone(), opf);
    // Repaired files that are none of these, such as a page listed twice.
    for (path, text) in repaired {
        changed.entry(path.clone()).or_insert_with(|| text.clone());
    }
    epub.write(&changed, &added)
}

/// Text ready for the page. The indent of a paragraph that is `set` comes from the
/// stylesheet instead.
fn finished(
    p: &ExportParagraph,
    options: &ExportSettings,
    set: bool,
    in_page: bool,
    classes: &Classes,
) -> Result<Option<String>, IngestError> {
    let Some(t) = &p.translated else { return Ok(None) };
    let t = if set { typography::without_indent(t) } else { t.clone() };
    let t = match options.lang {
        TargetLang::En => typography::english(&t, &p.token_map),
        TargetLang::ZhHans => {
            let issues = validate(&p.source_text, &t);
            if !issues.is_empty() {
                return Err(IngestError::Tokens(issues));
            }
            // Titles and contents files hold plain text only.
            let (text, map) = with_readings(&t, if in_page { &p.readings } else { &[] }, &p.token_map);
            return write(&map, &typography::chinese(&text, &map, options.quotes)).map(Some);
        }
    };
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

/// Puts readings above their words. One whose words are gone or taken is left out.
fn with_readings(text: &str, readings: &[(String, String)], map: &TokenMap) -> (String, TokenMap) {
    let mut places: Vec<(Range<usize>, &str)> = Vec::new();
    for (words, reading) in readings {
        let free = |r: &Range<usize>| places.iter().all(|(o, _)| r.end <= o.start || o.end <= r.start);
        if let Some(at) = find_words(text, words).filter(free) {
            places.push((at, reading));
        }
    }
    places.sort_by_key(|(at, _)| at.start);
    let (mut text, mut map) = (text.to_string(), map.clone());
    let used = map.clone();
    let mut free = (100u32..).map(|n| n.to_string()).filter(|n| !used.contains_key(n));
    for (at, reading) in places.into_iter().rev() {
        let id = free.next().expect("numbers do not run out");
        text.insert_str(at.end, &format!("[[/TAG_{id}]]"));
        text.insert_str(at.start, &format!("[[TAG_{id}]]"));
        let close = format!("<rp>（</rp><rt>{}</rt><rp>）</rp></ruby>", esc(reading));
        map.insert(id, TokenDef::Pair { open: "<ruby>".into(), close });
    }
    (text, map)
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

pub(crate) fn unescape(s: &str) -> String {
    quick_xml::escape::unescape(s).map_or_else(|_| s.to_string(), |v| v.into_owned())
}

/// The words of some markup, without readings.
pub(crate) fn text_of(markup: &str) -> String {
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

pub(crate) fn sibling(path: &str, name: &str) -> String {
    path.rsplit_once('/').map_or(name.to_string(), |(dir, _)| format!("{dir}/{name}"))
}

/// A relative link from one file in the book to another.
pub(crate) fn relative(from: &str, to: &str) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (from.split('/').collect(), to.split('/').collect());
    let same = a.iter().zip(&b).take(a.len().min(b.len()) - 1).take_while(|(x, y)| x == y).count();
    "../".repeat(a.len() - 1 - same) + &b[same..].join("/")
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
