//! Brings the package file up to EPUB 3 and to the new language.

use crate::{
    IngestError,
    append::{esc, prefix},
    epub::resolve,
    export::{Note, sibling, unescape},
    structure::Edit,
    xhtml::{TagSpan, splice_loosely, tag_spans},
};
use iveq_types::TargetLang;
use std::collections::{BTreeMap, BTreeSet};

const OPF: &str = "http://www.idpf.org/2007/opf";
/// The names of Dublin Core.
const CORE: [&str; 15] = [
    "contributor",
    "coverage",
    "creator",
    "date",
    "description",
    "format",
    "identifier",
    "language",
    "publisher",
    "relation",
    "rights",
    "source",
    "subject",
    "title",
    "type",
];
/// Prefixes that books use without saying what they stand for.
const PREFIXES: [(&str, &str); 3] = [
    ("access", "http://www.access-company.com/2012/layout#"),
    ("ibooks", "http://vocabulary.itunes.apple.com/rdf/ibooks/vocabulary-extensions-1.0/"),
    ("ebpaj", "http://www.ebpaj.jp/"),
];

pub struct New<'a> {
    pub path: &'a str,
    pub lang: TargetLang,
    /// `zh-CN` and the like.
    pub tag: &'a str,
    /// Name of the added stylesheet without its ending.
    pub style: &'a str,
    pub title: &'a str,
    /// Time of the export, `2026-12-23T10:00:00Z`.
    pub modified: &'a str,
    /// Pages with an SVG picture.
    pub drawings: &'a BTreeSet<String>,
    /// A contents page was made for a book without one.
    pub contents: bool,
    pub pictures: bool,
    /// Name of the added page with notes, without its ending.
    pub notes: Option<&'a str>,
}

/// What the unique identifier says, for the older contents file.
pub fn identifier(src: &str) -> Option<String> {
    let tags = tag_spans(src);
    let id = tags.iter().find(|t| t.name == "package")?.attribute(src, "unique-identifier")?;
    let own = |t: &&TagSpan| t.attribute(src, "id").is_some_and(|a| src[a.value] == src[id.value.clone()]);
    tags.iter().filter(|t| t.name == "identifier").find(own).map(|t| unescape(src[t.content.clone()].trim()))
}

/// How a title is filed: without the article in front.
fn sort_title(title: &str, lang: TargetLang) -> String {
    let cut = ["The ", "A ", "An "].into_iter().find_map(|a| title.strip_prefix(a).map(|rest| (rest, a.trim())));
    match cut {
        Some((rest, article)) if lang == TargetLang::En && !rest.is_empty() => format!("{rest}, {article}"),
        _ => title.to_string(),
    }
}

/// `src` already has the translated title in it.
pub fn upgrade(src: &str, new: &New) -> Result<String, IngestError> {
    let tags = tag_spans(src);
    let mut edits: Vec<Edit> = Vec::new();
    let get = |t: &TagSpan, name: &str| t.attribute(src, name).map(|a| src[a.value].to_string());
    let whole = |t: &TagSpan| t.open.start..t.close.end.max(t.open.end);
    let Some(package) = tags.iter().find(|t| t.name == "package") else { return Ok(src.to_string()) };
    let old = get(package, "version").is_none_or(|v| !v.starts_with('3'));
    let p = prefix(&src[package.open.clone()], "package").to_string();
    match package.attribute(src, "version") {
        Some(a) if old => edits.push((a.value, "3.0".into())),
        Some(_) => {}
        None => edits.push((package.open.end - 1..package.open.end - 1, " version=\"3.0\"".into())),
    }
    let name = format!("xmlns{}", if p.is_empty() { String::new() } else { format!(":{}", p.trim_end_matches(':')) });
    match package.attribute(src, &name) {
        Some(a) if src[a.value.clone()] != *OPF => edits.push((a.value, OPF.into())),
        Some(_) => {}
        None => edits.push((package.open.end - 1..package.open.end - 1, format!(" {name}=\"{OPF}\""))),
    }
    // Some shops leave out the declaration of their own prefix.
    let declared = get(package, "prefix").unwrap_or_default();
    let mut missing = Vec::new();
    for (prefix, address) in PREFIXES {
        let start = format!("{prefix}:");
        let uses = |v: String| v.split_whitespace().any(|x| x.starts_with(&start));
        let used = tags.iter().any(|t| ["property", "properties"].iter().any(|n| get(t, n).is_some_and(uses)));
        if used && !declared.contains(&start) {
            missing.push(format!("{prefix}: {address}"));
        }
    }
    if !missing.is_empty() {
        let text = missing.join(" ");
        match package.attribute(src, "prefix") {
            Some(a) => edits.push((a.value.end..a.value.end, format!(" {text}"))),
            None => edits.push((package.open.end - 1..package.open.end - 1, format!(" prefix=\"{text}\""))),
        }
    }
    // A file may be listed once only, also under another name.
    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    let mut same: BTreeMap<String, String> = BTreeMap::new();
    let mut shown = BTreeSet::new();
    let mut twice = BTreeSet::new();
    for (n, t) in tags.iter().enumerate() {
        let id = get(t, "id").unwrap_or_default();
        if t.name == "item" {
            let path = resolve(new.path, &unescape(&get(t, "href").unwrap_or_default()));
            if let Some(first) = listed.get(&path) {
                twice.insert(n);
                same.insert(id, first.clone());
            } else {
                listed.insert(path, id);
            }
        } else if t.name == "itemref" {
            let named = get(t, "idref").unwrap_or_default();
            let first = same.get(&named).cloned().unwrap_or_else(|| named.clone());
            if !shown.insert(first.clone()) {
                twice.insert(n);
            } else if first != named {
                edits.extend(t.attribute(src, "idref").map(|a| (a.value, first)));
            }
        }
    }

    let sorted = esc(&sort_title(new.title, new.lang));
    let title_id = tags.iter().find(|t| t.name == "title").and_then(|t| get(t, "id"));
    let cover = tags.iter().find(|t| t.name == "meta" && get(t, "name").as_deref() == Some("cover"));
    let cover = cover.and_then(|t| get(t, "content"));
    let has_cover = tags.iter().any(|t| get(t, "properties").is_some_and(|v| v.contains("cover-image")));
    let mut more = String::new();
    let (mut languages, mut dates, mut titles, mut modified) = (0, 0, 0, false);
    let mut accessible = false;
    for (n, t) in tags.iter().enumerate() {
        if twice.contains(&n) {
            edits.push((whole(t), String::new()));
            continue;
        }
        let is_core = src[t.open.clone()].starts_with("<dc:");
        match t.name.as_str() {
            "language" if !t.empty => {
                // The first language becomes the new one; later ones stay as extra facts.
                if languages == 0 {
                    edits.push((t.content.clone(), new.tag.into()));
                }
                languages += 1;
            }
            "date" if is_core => {
                dates += 1;
                if dates > 1 || t.empty || src[t.content.clone()].trim().is_empty() {
                    edits.push((whole(t), String::new()));
                    continue;
                }
            }
            "meta" => {
                let (name, property) = (get(t, "name").unwrap_or_default(), get(t, "property").unwrap_or_default());
                accessible |= name.starts_with("schema:access") || property.starts_with("schema:access");
                let refines = get(t, "refines");
                match (name.as_str(), property.as_str()) {
                    ("primary-writing-mode", _) => {
                        if let Some(a) = t.attribute(src, "content") {
                            edits.push((a.value, "horizontal-lr".into()));
                        }
                    }
                    ("calibre:title_sort", _) => {
                        if let Some(a) = t.attribute(src, "content") {
                            edits.push((a.value, sorted.clone()));
                        }
                    }
                    (_, "dcterms:modified") if refines.is_none() => {
                        let first = !std::mem::replace(&mut modified, true);
                        edits.push(if first {
                            (t.content.clone(), new.modified.into())
                        } else {
                            (whole(t), String::new())
                        });
                    }
                    (_, "file-as")
                        if title_id.is_some() && refines.map(|r| r.trim_start_matches('#').to_string()) == title_id =>
                    {
                        edits.push((t.content.clone(), sorted.clone()));
                    }
                    _ => {}
                }
            }
            "manifest" if !t.empty => {
                let mut items = format!("<{p}item id=\"{0}\" href=\"{0}.css\" media-type=\"text/css\"/>\n", new.style);
                if new.contents {
                    items.push_str(&format!(
                        "<{p}item id=\"iveq-nav\" href=\"iveq-nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n"
                    ));
                }
                if let Some(n) = new.notes {
                    items.push_str(&format!(
                        "<{p}item id=\"{n}\" href=\"{n}.xhtml\" media-type=\"application/xhtml+xml\"/>\n"
                    ));
                }
                edits.push((t.content.end..t.content.end, items));
            }
            "item" => {
                let path = resolve(new.path, &unescape(&get(t, "href").unwrap_or_default()));
                let mut properties = get(t, "properties").unwrap_or_default();
                let mut add = |word: &str| {
                    if !properties.split_whitespace().any(|x| x == word) {
                        properties = format!("{properties} {word}").trim().to_string();
                    }
                };
                if new.drawings.contains(&path) {
                    add("svg");
                }
                let image = get(t, "media-type").is_some_and(|m| m.starts_with("image/"));
                if !has_cover && image && cover.is_some() && cover == get(t, "id") {
                    add("cover-image");
                }
                match t.attribute(src, "properties") {
                    Some(a) => edits.push((a.value, properties)),
                    None if properties.is_empty() => {}
                    None => {
                        let at = t.open.start + 1 + p.len() + "item".len();
                        edits.push((at..at, format!(" properties=\"{properties}\"")));
                    }
                }
                if let Some(a) = t.attribute(src, "media-type")
                    && matches!(&src[a.value.clone()], "text/html" | "text/x-oeb1-document")
                {
                    edits.push((a.value, "application/xhtml+xml".into()));
                }
            }
            "spine" => {
                if let Some(n) = new.notes {
                    edits.push((t.content.end..t.content.end, format!("<{p}itemref idref=\"{n}\"/>\n")));
                }
                if let Some(a) = t.attribute(src, "page-progression-direction") {
                    edits.push((a.value, "ltr".into()));
                }
            }
            "tours" => edits.push((whole(t), String::new())),
            "reference" => {
                if let Some(a) = t.attribute(src, "title") {
                    edits.push((a.value, guide(&get(t, "type").unwrap_or_default(), new).into()));
                }
            }
            _ => {}
        }
        if is_core && old {
            let empty = t.empty || src[t.content.clone()].trim().is_empty();
            let known = CORE.contains(&t.name.as_str());
            if !known || empty && t.name != "title" && t.name != "language" {
                edits.push((whole(t), String::new()));
                continue;
            }
            refine(src, t, n, &p, &mut titles, &sorted, &mut edits, &mut more);
        }
    }
    if identifier(src).is_none() {
        // Reading apps tell books apart by it.
        let id = format!("urn:iveq:{}", &crate::book::hash_hex(src.as_bytes())[..32]);
        match tags.iter().find(|t| {
            t.name == "identifier" && t.attribute(src, "id").is_none() && !src[t.content.clone()].trim().is_empty()
        }) {
            Some(t) => {
                let at = t.open.start + src[t.open.clone()].find("identifier").unwrap_or(1) + "identifier".len();
                edits.push((at..at, " id=\"iveq-id\"".into()));
            }
            None => more.push_str(&format!(
                "<dc:identifier xmlns:dc=\"http://purl.org/dc/elements/1.1/\" id=\"iveq-id\">{id}</dc:identifier>\n"
            )),
        }
        match package.attribute(src, "unique-identifier") {
            Some(a) => edits.push((a.value, "iveq-id".into())),
            None => edits.push((package.open.end - 1..package.open.end - 1, " unique-identifier=\"iveq-id\"".into())),
        }
    }
    if !modified {
        more.push_str(&format!("<{p}meta property=\"dcterms:modified\">{}</{p}meta>\n", new.modified));
    }
    if !accessible {
        let mut facts = vec![("accessMode", "textual")];
        if new.pictures {
            facts.push(("accessMode", "visual"));
        }
        for f in ["displayTransformability", "readingOrder", "structuralNavigation", "tableOfContents"] {
            facts.push(("accessibilityFeature", f));
        }
        facts.push(("accessibilityHazard", "unknown"));
        for (name, value) in facts {
            more.push_str(&format!("<{p}meta property=\"schema:{name}\">{value}</{p}meta>\n"));
        }
    }
    if let Some(m) = tags.iter().find(|t| t.name == "metadata" && !t.empty) {
        edits.push((m.content.end..m.content.end, more));
    }
    splice_loosely(src, edits)
}

/// EPUB 2 kept roles and sort names in attributes, EPUB 3 has an element for each.
#[allow(clippy::too_many_arguments)]
fn refine(
    src: &str,
    t: &TagSpan,
    n: usize,
    p: &str,
    titles: &mut usize,
    sorted: &str,
    edits: &mut Vec<Edit>,
    more: &mut String,
) {
    let tag = &src[t.open.clone()];
    let id = t.attribute(src, "id").map(|a| src[a.value].to_string());
    let name = id.clone().unwrap_or_else(|| format!("iveq-{}-{n}", t.name));
    let mut facts = String::new();
    let mut fact = |property: &str, scheme: &str, value: &str| {
        facts.push_str(&format!("<{p}meta refines=\"#{name}\" property=\"{property}\"{scheme}>{value}</{p}meta>\n"));
    };
    if t.name == "title" {
        *titles += 1;
        if *titles == 1 {
            fact("file-as", "", sorted);
        }
    }
    static OLD: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\s+(?:\w+:)?(role|file-as|scheme|event)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap()
    });
    for c in OLD.captures_iter(tag) {
        let m = c.get(0).map_or(0..0, |m| t.open.start + m.start()..t.open.start + m.end());
        let value = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
        edits.push((m, String::new()));
        match &c[1] {
            "role" if value.len() == 3 => fact("role", " scheme=\"marc:relators\"", value),
            "file-as" if !value.is_empty() && t.name != "title" => fact("file-as", "", value),
            _ => {}
        }
    }
    if !facts.is_empty() {
        if id.is_none() {
            let at = t.open.start + tag.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(1);
            edits.push((at..at, format!(" id=\"{name}\"")));
        }
        more.push_str(&facts);
    }
}

/// The name of a kind of page. The guide's own titles are in the original language.
fn guide(kind: &str, new: &New) -> &'static str {
    let (en, zh) = match kind {
        "cover" => ("Cover", "封面"),
        "toc" => ("Table of Contents", "目录"),
        "title-page" => ("Title Page", "书名页"),
        "copyright-page" | "colophon" => ("Copyright", "版权页"),
        "text" | "start" | "bodymatter" => ("Start", "正文"),
        _ => ("Page", "页面"),
    };
    if new.lang == TargetLang::En { en } else { zh }
}

/// The pages a guide names, as EPUB 3 names them.
pub fn landmarks(src: &str, opf_path: &str) -> Vec<(&'static str, &'static str, String)> {
    let mut out: Vec<(&str, &str, String)> = Vec::new();
    for t in tag_spans(src).iter().filter(|t| t.name == "reference") {
        let (Some(kind), Some(href)) = (t.attribute(src, "type"), t.attribute(src, "href")) else { continue };
        let kind = match &src[kind.value] {
            "cover" => ("cover", "cover"),
            "toc" => ("toc", "toc"),
            "title-page" => ("titlepage", "title-page"),
            "text" | "start" => ("bodymatter", "text"),
            _ => continue,
        };
        let path = resolve(opf_path, &unescape(&src[href.value]));
        if !out.iter().any(|l| l.0 == kind.0) {
            out.push((kind.0, kind.1, path));
        }
    }
    out
}

/// A contents page for a book that has only the older contents file.
pub fn nav_page(new: &New, contents: &str, landmarks: &[(&str, &str, String)]) -> (String, String) {
    let path = sibling(new.path, "iveq-nav.xhtml");
    let title = guide("toc", new);
    let marks: String = (landmarks.iter())
        .map(|(kind, old, target)| {
            let href = crate::append::link(&crate::export::relative(&path, target));
            format!("<li><a epub:type=\"{kind}\" href=\"{href}\">{}</a></li>\n", guide(old, new))
        })
        .collect();
    let marks = if marks.is_empty() {
        String::new()
    } else {
        format!("<nav epub:type=\"landmarks\" hidden=\"hidden\"><ol>\n{marks}</ol></nav>\n")
    };
    let text = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{0}\" lang=\"{0}\">\n<head><meta charset=\"utf-8\"/><title>{title}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"{1}.css\"/></head>\n<body class=\"iveq-page\">\n<nav epub:type=\"toc\" id=\"toc\"><h1 class=\"iveq-h iveq-new\">{title}</h1><ol>{contents}</ol></nav>\n{marks}</body>\n</html>\n",
        new.tag, new.style
    );
    (path, text)
}

/// The page behind the numbers. Reading apps that know this form show a note in a
/// small window; elsewhere the number leads here and back.
pub fn notes_page(new: &New, path: &str, title: &str, notes: &[Note]) -> String {
    let one = |(n, note): (usize, &Note)| {
        let n = n + 1;
        let back = crate::append::link(&crate::export::relative(path, &note.page));
        let mut lines = note.body.lines().map(str::trim).filter(|l| !l.is_empty());
        let first = esc(lines.next().unwrap_or_default());
        let more: String = lines.map(|l| format!("<p>{}</p>", esc(l))).collect();
        format!(
            "<aside epub:type=\"footnote\" role=\"doc-footnote\" id=\"iveq-note-{n}\" class=\"iveq-note\"><p><a role=\"doc-backlink\" href=\"{back}#iveq-ref-{n}\">{n}</a>. <b>{}</b> {first}</p>{more}</aside>\n",
            esc(&note.words)
        )
    };
    let notes: String = notes.iter().enumerate().map(one).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{0}\" lang=\"{0}\">\n<head><meta charset=\"utf-8\"/><title>{title}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"{1}.css\"/></head>\n<body class=\"iveq-page\">\n<section epub:type=\"endnotes\" role=\"doc-endnotes\">\n<h1 class=\"iveq-h iveq-new\">{title}</h1>\n{notes}</section>\n</body>\n</html>\n",
        new.tag, new.style
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(drawings: &BTreeSet<String>) -> New<'_> {
        New {
            path: "O/b.opf",
            lang: TargetLang::En,
            tag: "en",
            style: "iveq-english",
            title: "The Crab & I",
            modified: "2026-01-02T03:04:05Z",
            drawings,
            contents: true,
            pictures: true,
            notes: None,
        }
    }

    #[test]
    fn an_epub_2_package_becomes_epub_3() {
        let src = r##"<package version="2.0" unique-identifier="u"><metadata><dc:title>The Crab &amp; I</dc:title><dc:creator opf:role="aut" opf:file-as="ニシオ">西尾</dc:creator><dc:identifier id="u" opf:scheme="uuid"> 1 </dc:identifier><dc:language>ja</dc:language><dc:language>en</dc:language><dc:date>2015</dc:date><dc:date opf:event="modification">2016</dc:date><dc:subject/><meta name="cover" content="c"/><meta name="primary-writing-mode" content="vertical-rl"/></metadata><manifest><item id="c" href="c.jpg" media-type="image/jpeg"/><item id="p" href="p%201.html" media-type="text/html"/><item id="q" href="p%201.html" media-type="text/html"/></manifest><spine page-progression-direction="rtl"><itemref idref="q"/><itemref idref="p"/></spine><guide><reference type="cover" title="表紙" href="p%201.html"/></guide></package>"##;
        let drawings = ["O/p 1.html".to_string()].into();
        let out = upgrade(src, &new(&drawings)).unwrap();
        for want in [
            r#"version="3.0""#,
            r#"<dc:creator id="iveq-creator-3">西尾</dc:creator>"#,
            r##"<meta refines="#iveq-creator-3" property="role" scheme="marc:relators">aut</meta>"##,
            r##"<meta refines="#iveq-creator-3" property="file-as">ニシオ</meta>"##,
            r##"property="file-as">Crab &amp; I, The</meta>"##,
            r#"<dc:identifier id="u"> 1 </dc:identifier>"#,
            "<dc:language>en</dc:language><dc:language>en</dc:language><dc:date>2015</dc:date><meta",
            r#"content="horizontal-lr""#,
            r#"<item properties="cover-image" id="c""#,
            r#"<item properties="svg" id="p" href="p%201.html" media-type="application/xhtml+xml"/>"#,
            r#"properties="nav"/>"#,
            r#"<itemref idref="p"/></spine>"#,
            r#"xmlns="http://www.idpf.org/2007/opf""#,
            r#"direction="ltr""#,
            r#"title="Cover""#,
            r#"<meta property="dcterms:modified">2026-01-02T03:04:05Z</meta>"#,
            r#"<meta property="schema:accessMode">visual</meta>"#,
        ] {
            assert!(out.contains(want), "{want} not in {out}");
        }
        assert!(!out.contains("opf:"), "{out}");
        assert_eq!((out.matches("p%201.html\" media").count(), out.matches("<itemref").count()), (1, 1), "{out}");
        assert_eq!(identifier(src).as_deref(), Some("1"));
        assert_eq!(landmarks(src, "O/b.opf"), [("cover", "cover", "O/p 1.html".to_string())]);
    }

    #[test]
    fn a_book_without_an_identifier_gets_one() {
        let src = r#"<package><metadata><dc:title>蟹</dc:title><dc:builder>x</dc:builder><dc:identifier opf:scheme="ISBN"></dc:identifier></metadata></package>"#;
        let drawings = BTreeSet::new();
        let out = upgrade(src, &new(&drawings)).unwrap();
        assert!(identifier(&out).is_some_and(|i| i.starts_with("urn:iveq:")), "{out}");
        assert!(!out.contains("builder"));
    }

    #[test]
    fn an_epub_3_package_keeps_what_it_says() {
        let src = r##"<package version="3.0"><metadata><dc:title id="t">蟹</dc:title><meta refines="#t" property="file-as">カニ</meta><meta refines="#a" property="file-as">ニシオ</meta><meta property="dcterms:modified">2015-01-01T00:00:00Z</meta><meta property="schema:accessMode">textual</meta><meta property="access:x">1</meta></metadata><manifest><item id="c" href="c.jpg" properties="cover-image" media-type="image/jpeg"/></manifest></package>"##;
        let drawings = BTreeSet::new();
        let out = upgrade(src, &New { contents: false, ..new(&drawings) }).unwrap();
        assert!(out.contains(r##""#t" property="file-as">Crab &amp; I, The<"##) && out.contains(">ニシオ<"), "{out}");
        assert_eq!(out.matches("dcterms:modified").count(), 1);
        assert_eq!(out.matches("schema:").count(), 1);
        assert!(out.contains("prefix=\"access: ") && !out.contains("iveq-nav"));
    }
}
