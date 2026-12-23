//! Makes any page a valid EPUB 3 page. Old books are full of HTML that was dropped
//! long ago, and readers judge EPUB 3 files strictly.

use crate::{
    IngestError,
    structure::{Edit, rename},
    xhtml::{TagSpan, is_block, splice_loosely, tag_spans},
};
use iveq_types::TargetLang;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

const XHTML: &str = "http://www.w3.org/1999/xhtml";
const EPUB: &str = "http://www.idpf.org/2007/ops";

/// What may stand in the body of a page.
const KNOWN: &[&str] = &[
    "html",
    "body",
    "a",
    "abbr",
    "address",
    "area",
    "article",
    "aside",
    "audio",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "br",
    "button",
    "canvas",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "data",
    "datalist",
    "dd",
    "del",
    "details",
    "dfn",
    "dialog",
    "div",
    "dl",
    "dt",
    "em",
    "embed",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "i",
    "iframe",
    "img",
    "input",
    "ins",
    "kbd",
    "label",
    "legend",
    "li",
    "link",
    "main",
    "map",
    "mark",
    "math",
    "meta",
    "meter",
    "nav",
    "noscript",
    "object",
    "ol",
    "optgroup",
    "option",
    "output",
    "p",
    "param",
    "picture",
    "pre",
    "progress",
    "q",
    "rb",
    "rp",
    "rt",
    "rtc",
    "ruby",
    "s",
    "samp",
    "script",
    "search",
    "section",
    "select",
    "small",
    "source",
    "span",
    "strong",
    "style",
    "sub",
    "summary",
    "sup",
    "svg",
    "switch",
    "case",
    "default",
    "trigger",
    "table",
    "tbody",
    "td",
    "template",
    "textarea",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "track",
    "u",
    "ul",
    "var",
    "video",
    "wbr",
];

pub fn page(src: &str, title: &str, lang: TargetLang) -> Result<String, IngestError> {
    let src = named_characters(src);
    let tags = tag_spans(&src);
    let Some(html) = tags.iter().position(|t| t.name == "html") else { return Ok(src) };
    let mut edits: Vec<Edit> = Vec::new();
    let start = tags[html].open.start;
    edits.push((0..start, "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n".into()));
    for (name, value) in [("xmlns", XHTML), ("xmlns:epub", EPUB)] {
        let needed = name == "xmlns" || src.contains("epub:");
        if needed && tags[html].attribute(&src, name).is_none() {
            edits.push((start + 5..start + 5, format!(" {name}=\"{value}\"")));
        }
    }
    head(&src, &tags, title, &mut edits);
    let mut ids = BTreeSet::new();
    let mut gone: Vec<std::ops::Range<usize>> = Vec::new();
    for (i, t) in tags.iter().enumerate().skip(html) {
        if gone.iter().any(|g| g.contains(&t.open.start)) || in_head(&tags, i) {
            continue;
        }
        let foreign = ancestors(&tags, i).chain([t]).any(|x| matches!(x.name.as_str(), "svg" | "math"));
        if foreign {
            picture(&src, &tags, t, lang, &mut edits);
            attributes(&src, t, true, &mut ids, &mut edits);
            continue;
        }
        let parent = t.parent.map(|p| &tags[p]);
        let kids = || tags.iter().filter(move |k| k.parent == Some(i));
        let holds_block = || {
            let inside = |k: &&TagSpan| t.content.contains(&k.open.start);
            tags[i + 1..].iter().take_while(inside).any(|k| is_block(&k.name))
        };
        let new_name = match t.name.as_str() {
            "center" => Some("div"),
            "font" | "big" | "tt" => Some("span"),
            "strike" => Some("s"),
            "acronym" => Some("abbr"),
            "dir" | "menu" => Some("ul"),
            "ol" | "ul" if !kids().any(|k| k.name == "li") => Some("div"),
            "p" | "span" if holds_block() => Some("div"),
            // Made-up elements, such as a slip of the keyboard, and a title in the text.
            n if !KNOWN.contains(&n) => Some(if holds_block() || n == "title" { "div" } else { "span" }),
            // Only entries may stand in a list, except in one that is no list at all.
            "li" => None,
            _ if parent.is_some_and(|p| {
                matches!(p.name.as_str(), "ol" | "ul")
                    && tags.iter().any(|k| k.name == "li" && inside_directly(&tags, k, p))
            }) =>
            {
                if t.empty || src[t.content.clone()].trim().is_empty() {
                    let range = t.open.start..t.close.end.max(t.open.end);
                    gone.push(range.clone());
                    edits.push((range, String::new()));
                    continue;
                }
                matches!(t.name.as_str(), "div" | "p" | "span").then_some("li")
            }
            _ => None,
        };
        if let Some(name) = new_name {
            edits.extend(rename(&src, t, name).unwrap_or_default());
        }
        picture(&src, &tags, t, lang, &mut edits);
        attributes(&src, t, false, &mut ids, &mut edits);
    }
    splice_loosely(&src, edits)
}

fn inside_directly(tags: &[TagSpan], k: &TagSpan, p: &TagSpan) -> bool {
    k.parent.is_some_and(|i| tags[i].open == p.open)
}

fn ancestors(tags: &[TagSpan], i: usize) -> impl Iterator<Item = &TagSpan> {
    std::iter::successors(tags[i].parent, |p| tags[*p].parent).map(|p| &tags[p])
}

fn in_head(tags: &[TagSpan], i: usize) -> bool {
    tags[i].name == "head" || ancestors(tags, i).any(|t| t.name == "head")
}

/// EPUB 3 pages know only the five names of XML, not `&nbsp;`.
fn named_characters(src: &str) -> String {
    static NAMED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&([A-Za-z][A-Za-z0-9]*);").unwrap());
    let read = |c: &regex::Captures| match (&c[1], quick_xml::escape::resolve_html5_entity(&c[1])) {
        ("amp" | "lt" | "gt" | "quot" | "apos", _) => c[0].to_string(),
        (_, Some(v)) => quick_xml::escape::partial_escape(v).into_owned(),
        _ => format!("&amp;{};", &c[1]),
    };
    NAMED.replace_all(src, read).into_owned()
}

fn head(src: &str, tags: &[TagSpan], title: &str, edits: &mut Vec<Edit>) {
    let Some(i) = tags.iter().position(|t| t.name == "head") else {
        if let Some(b) = tags.iter().find(|t| t.name == "body") {
            let text = format!("<head><title>{}</title></head>", escape(title));
            edits.push((b.open.start..b.open.start, text));
        }
        return;
    };
    let inside: Vec<&TagSpan> = tags.iter().filter(|t| t.parent == Some(i)).collect();
    let whole = |t: &TagSpan| t.open.start..t.close.end.max(t.open.end);
    let mut new = format!("<title>{}</title>", escape(title));
    let charset = |t: &&&TagSpan| t.name == "meta" && t.attribute(src, "charset").is_some();
    if !inside.iter().any(|t| charset(&t)) {
        new.insert_str(0, "<meta charset=\"utf-8\"/>");
    }
    for t in &inside {
        let old_charset = t.name == "meta" && t.attribute(src, "http-equiv").is_some();
        if t.name == "title" || old_charset || t.name == "base" {
            edits.push((whole(t), String::new()));
        }
    }
    let h = &tags[i];
    if h.empty {
        edits.push((h.open.clone(), format!("<head>{new}</head>")));
    } else {
        edits.push((h.content.start..h.content.start, new));
    }
}

fn escape(s: &str) -> String {
    quick_xml::escape::partial_escape(s).into_owned()
}

/// A description for people who cannot see the picture. What it shows is unknown.
fn picture(src: &str, tags: &[TagSpan], t: &TagSpan, lang: TargetLang, edits: &mut Vec<Edit>) {
    let alone = || {
        let holder = std::iter::successors(t.parent, |p| tags[*p].parent).find(|p| is_block(&tags[*p].name));
        static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").unwrap());
        holder.is_none_or(|h| TAG.replace_all(&src[tags[h].content.clone()], "").trim().is_empty())
    };
    let words = |cover: bool| match (lang, cover) {
        (TargetLang::En, true) => "Cover",
        (TargetLang::En, false) => "Illustration",
        (TargetLang::ZhHans, true) => "封面",
        (TargetLang::ZhHans, false) => "插图",
    };
    let cover = |s: &str| s.to_ascii_lowercase().contains("cover");
    match t.name.as_str() {
        "img" => {
            let label = if alone() { words(t.attribute(src, "src").is_some_and(|a| cover(&src[a.value]))) } else { "" };
            match t.attribute(src, "alt") {
                Some(a) if src[a.value.clone()].trim().is_empty() => edits.push((a.value, label.into())),
                Some(_) => {}
                None => edits.push((t.open.start + 4..t.open.start + 4, format!(" alt=\"{label}\""))),
            }
        }
        "svg" if t.attribute(src, "aria-label").is_none() && src[t.content.clone()].contains("image") => {
            let at = t.open.start + src[t.open.clone()].find("svg").unwrap_or(1) + 3;
            let label = words(cover(&src[t.content.clone()]));
            let role = if t.attribute(src, "role").is_none() { " role=\"img\"" } else { "" };
            edits.push((at..at, format!("{role} aria-label=\"{label}\"")));
        }
        _ => {}
    }
}

/// Attributes that EPUB 3 does not know go; those with a look become a style.
fn attributes(src: &str, t: &TagSpan, foreign: bool, ids: &mut BTreeSet<String>, edits: &mut Vec<Edit>) {
    static ONE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)\s+([^\s=/>]+)\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());
    let tag = &src[t.open.clone()];
    let mut style = String::new();
    let mut drop = Vec::new();
    let mut new_id = None;
    let has_id = t.attribute(src, "id").is_some();
    for c in ONE.captures_iter(tag) {
        let whole = c.get(0).map(|m| t.open.start + m.start()..t.open.start + m.end()).unwrap_or(0..0);
        let value = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
        let name = &c[1];
        let number = !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit());
        let length = if number { format!("{value}px") } else { value.to_string() };
        let sized =
            matches!(t.name.as_str(), "img" | "video" | "canvas" | "iframe" | "object" | "embed" | "input" | "svg");
        let gone = match name {
            "id" => {
                let new = ids.insert(value.to_string());
                !new || value.is_empty()
            }
            _ if name.starts_with("amzn") || matches!(name, "recindex" | "filepos" | "ID" | "aid") => {
                if name == "ID" && !has_id && ids.insert(value.to_string()) {
                    new_id = Some(value.to_string());
                }
                true
            }
            // Names of such attributes may not have capitals.
            _ if name.starts_with("data-") && name.chars().any(|c| c.is_ascii_uppercase()) => true,
            _ if foreign => false,
            "align" => {
                style.push_str(&format!("text-align: {value};"));
                true
            }
            "valign" => {
                style.push_str(&format!("vertical-align: {value};"));
                true
            }
            "bgcolor" => {
                style.push_str(&format!("background-color: {value};"));
                true
            }
            "color" if t.name == "font" => {
                style.push_str(&format!("color: {value};"));
                true
            }
            "size" if t.name == "font" => {
                let size = match value {
                    "1" => "x-small",
                    "2" => "small",
                    "4" => "large",
                    "5" => "x-large",
                    "6" | "7" => "xx-large",
                    v if v.starts_with('+') => "larger",
                    v if v.starts_with('-') => "smaller",
                    _ => "medium",
                };
                style.push_str(&format!("font-size: {size};"));
                true
            }
            "width" | "height" if !sized || !number => {
                if !value.is_empty() {
                    style.push_str(&format!("{name}: {length};"));
                }
                true
            }
            "border" => t.name != "table" || !matches!(value, "" | "1"),
            "name" if t.name == "a" => {
                if !has_id && ids.insert(value.to_string()) {
                    new_id = Some(value.to_string());
                }
                true
            }
            "name" => !matches!(
                t.name.as_str(),
                "input" | "select" | "textarea" | "button" | "map" | "object" | "param" | "form"
            ),
            "type" => matches!(t.name.as_str(), "ul" | "li"),
            "size" | "noshade" | "color" => t.name == "hr",
            "face" | "cellpadding" | "cellspacing" | "rules" | "frame" | "summary" | "nowrap" | "clear" | "hspace"
            | "vspace" | "link" | "vlink" | "alink" | "text" | "background" | "compact" | "version" | "longdesc" => {
                true
            }
            _ => false,
        };
        if gone {
            drop.push(whole);
        }
    }
    if t.name == "center" {
        style.push_str("text-align: center;");
    } else if t.name == "big" {
        style.push_str("font-size: larger;");
    } else if t.name == "tt" {
        style.push_str("font-family: monospace;");
    }
    let at = t.open.start + tag.find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).unwrap_or(1);
    edits.extend(drop.into_iter().map(|r| (r, String::new())));
    if let Some(id) = new_id {
        edits.push((at..at, format!(" id=\"{id}\"")));
    }
    if !style.is_empty() {
        match t.attribute(src, "style") {
            Some(a) => edits.push((a.value.start..a.value.start, style)),
            None => edits.push((at..at, format!(" style=\"{style}\""))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(inner: &str) -> String {
        let src = format!("<html><head><title/></head><body>{inner}</body></html>");
        let out = page(&src, "T & t", TargetLang::En).unwrap();
        assert!(!tag_spans(&out).is_empty(), "{out}");
        let (a, b) = (out.find("<body>").unwrap() + 6, out.find("</body>").unwrap());
        out[a..b].to_string()
    }

    #[test]
    fn a_page_gets_the_head_of_epub_3() {
        let src = "<?xml version='1.0'?><!DOCTYPE html PUBLIC \"x\" \"y\">\n<html xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta http-equiv=\"Content-Type\" content=\"text/html\"/><title>一</title><link href=\"a.css\"/></head><body epub:type=\"x\">a&nbsp;&amp;b</body></html>";
        let out = page(src, "T & t", TargetLang::En).unwrap();
        assert_eq!(
            out,
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns:epub=\"http://www.idpf.org/2007/ops\" xmlns=\"http://www.w3.org/1999/xhtml\"><head><meta charset=\"utf-8\"/><title>T &amp; t</title><link href=\"a.css\"/></head><body epub:type=\"x\">a\u{a0}&amp;b</body></html>"
        );
    }

    #[test]
    fn dropped_html_is_replaced() {
        for (from, to) in [
            ("<center>a</center>", "<div style=\"text-align: center;\">a</div>"),
            ("<font color=\"red\" size=\"+1\">a</font>", "<span style=\"color: red;font-size: larger;\">a</span>"),
            ("<p align=\"right\" style=\"margin: 0\">a</p>", "<p style=\"text-align: right;margin: 0\">a</p>"),
            ("<a name=\"x\"></a><a name=\"x\"/>", "<a id=\"x\"></a><a/>"),
            ("<p>a<div>b</div></p>", "<div>a<div>b</div></div>"),
            ("<ol><div> </div></ol>", "<div><div> </div></div>"),
            ("<ol><li value=\"2\">a</li><div></div><div>b</div></ol>", "<ol><li value=\"2\">a</li><li>b</li></ol>"),
            (
                "<img src=\"a\" width=\"50%\" height=\"20\"/>",
                "<img alt=\"Illustration\" style=\"width: 50%;\" src=\"a\" height=\"20\"/>",
            ),
            ("<p><pretty>a</pretty></p><title>b</title>", "<p><span>a</span></p><div>b</div>"),
            ("<p>a<img src=\"a\"/></p>", "<p>a<img alt=\"\" src=\"a\"/></p>"),
            ("<p><img src=\"cover.jpg\" alt=\"\"/></p>", "<p><img src=\"cover.jpg\" alt=\"Cover\"/></p>"),
            ("<p><img src=\"a\" alt=\"A cat\"/></p>", "<p><img src=\"a\" alt=\"A cat\"/></p>"),
        ] {
            assert_eq!(body(from), to);
        }
    }
}
