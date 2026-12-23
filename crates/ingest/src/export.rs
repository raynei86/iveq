//! Export: translated text goes back into the exact places it came from.

use crate::{
    IngestError,
    epub::Epub,
    typography,
    xhtml::{restore, splice, tag_spans},
};
use iveq_types::{ChineseQuotes, TargetLang, TokenMap};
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

// EPUBCheck rejects the `direction` property, so it must not be added here.
/// What an export in one language needs. `zh-CN` is what most reading apps know.
struct Layout {
    tag: &'static str,
    id: &'static str,
    draft: &'static str,
    /// Fonts of a Japanese book may lack simplified characters.
    fonts: &'static str,
}

fn layout(lang: TargetLang) -> Layout {
    match lang {
        TargetLang::En => Layout { tag: "en", id: "iveq-english", draft: "[Draft] ", fonts: "" },
        TargetLang::ZhHans => Layout {
            tag: "zh-CN",
            id: "iveq-chinese",
            draft: "【草稿】",
            fonts: "html, body, body * {\n  font-family: \"Songti SC\", \"Noto Serif CJK SC\", \"Source Han Serif SC\", SimSun, serif !important;\n}\n",
        },
    }
}

const CSS: &str = "html, body, body * {\n  writing-mode: horizontal-tb !important;\n  -webkit-writing-mode: horizontal-tb !important;\n  -epub-writing-mode: horizontal-tb !important;\n  text-orientation: mixed !important;\n}\n";

type Edits = BTreeMap<String, Vec<(Range<usize>, String)>>;

pub fn export(
    container: Vec<u8>,
    repaired: &BTreeMap<String, String>,
    paragraphs: &[ExportParagraph],
    options: &ExportSettings,
) -> Result<Vec<u8>, IngestError> {
    let epub = Epub::open(container)?;
    let l = layout(options.lang);
    let css = format!("{}.css", l.id);
    let mut edits: Edits = BTreeMap::new();
    let mut stray = Vec::new();
    for p in paragraphs {
        let Some(t) = &p.translated else { continue };
        let t = match options.lang {
            _ if !options.layout => t.clone(),
            TargetLang::En => typography::english(t, &p.token_map),
            TargetLang::ZhHans => typography::chinese(t, &p.token_map, options.quotes),
        };
        if options.layout && options.lang == TargetLang::En {
            stray.push((p.doc_path.clone(), p.span.start));
        }
        let mut text = restore(&p.source_text, &p.token_map, &t)?;
        if options.draft && p.doc_path == epub.opf_path {
            text = format!("{}{text}", l.draft);
        }
        edits.entry(p.doc_path.clone()).or_default().push((p.span.clone(), text));
    }
    let mut added = BTreeMap::new();
    let mut paths: BTreeSet<String> = edits.keys().chain(repaired.keys()).cloned().collect();
    if options.layout {
        paths.extend(epub.documents.iter().filter(|d| d.bytes.is_some()).map(|d| d.path.clone()));
        paths.insert(epub.opf_path.clone());
        added.insert(sibling(&epub.opf_path, &css), format!("{CSS}{}", l.fonts));
    }
    let mut changed = BTreeMap::new();
    for path in paths {
        let original = match repaired.get(&path) {
            Some(t) => t.clone(),
            None => match epub.read(&path)?.map(String::from_utf8) {
                Some(Ok(t)) => t,
                // Unreadable pages were reported at import and stay as they are.
                _ => continue,
            },
        };
        let mut list = edits.remove(&path).unwrap_or_default();
        for (_, start) in stray.iter().filter(|s| s.0 == path) {
            list.extend(indent_before(&original, *start).into_iter().map(|r| (r, String::new())));
        }
        let is_page = epub.documents.iter().any(|d| d.path == path) || epub.nav.as_ref().is_some_and(|n| n.0 == path);
        if options.layout && (is_page || path == epub.opf_path) {
            let extra = if path == epub.opf_path {
                opf_layout(&original, &l)
            } else {
                page_layout(&original, &path, &epub.opf_path, &l)
            };
            list.extend(extra);
        }
        changed.insert(path, splice(&original, list)?);
    }
    epub.write(&changed, &added)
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

fn opf_layout(src: &str, l: &Layout) -> Vec<(Range<usize>, String)> {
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

fn page_layout(src: &str, path: &str, opf_path: &str, l: &Layout) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    for t in tag_spans(src) {
        match t.name.as_str() {
            "html" => {
                for name in ["xml:lang", "lang"] {
                    match t.attribute(src, name) {
                        Some(a) => out.push((a.value, l.tag.into())),
                        None => out.push((t.open.start + 5..t.open.start + 5, format!(" {name}=\"{}\"", l.tag))),
                    }
                }
            }
            "head" if !t.empty => {
                let href = relative(path, &sibling(opf_path, &format!("{}.css", l.id)))
                    .replace('&', "&amp;")
                    .replace(' ', "%20");
                let link = format!("<link rel=\"stylesheet\" type=\"text/css\" href=\"{href}\"/>");
                out.push((t.content.end..t.content.end, link));
                break;
            }
            _ => {}
        }
    }
    out
}
