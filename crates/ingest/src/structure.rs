//! Works out what each block of a page is, so that the added stylesheet can set it:
//! paragraphs, headings that are only plain text, pictures, and blank lines.

use crate::{
    book::HEADING,
    style::{Classes, has_class},
    xhtml::{TagSpan, is_block},
};
use iveq_types::TargetLang;
use regex::Regex;
use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::LazyLock;

pub type Edit = (Range<usize>, String);

/// A piece of text on the page, in the original language.
pub struct Text<'a> {
    pub span: Range<usize>,
    pub source: &'a str,
    pub translated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Body,
    /// Its place in the order of parts, chapters and sections; 1 is the highest.
    Heading(u8),
    /// A line of signs between two scenes.
    Mark,
    Picture,
    Blank,
    /// Text without an element of its own, tables, lists.
    Other,
}

struct Item {
    kind: Kind,
    /// Position in the list of tags; `None` for text without an element of its own.
    tag: Option<usize>,
    parent: Option<usize>,
    range: Range<usize>,
    text: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Heading {
    /// Position in the list of texts.
    pub text: usize,
    pub at: usize,
    pub rank: u8,
    /// The element that holds it.
    pub tag: usize,
    /// No text stands between the heading before it and this one.
    pub joined: bool,
    /// No text stands before it on the page.
    pub first: bool,
}

pub struct Page {
    items: Vec<Item>,
    /// Most of its lines are sentences, unlike a title page or an imprint.
    prose: bool,
}

pub const PART: u8 = 1;
pub const CHAPTER: u8 = 2;
/// Anything below is a number, which says little as the title of a page.
pub const LOWEST_TITLE: u8 = 7;
const NUMBER: u8 = 9;
/// An afterword or imprint: beside the chapters, never inside a part.
pub const BACK: u8 = 0;
/// More headings in a row than this are a list of chapters.
const LIST: usize = 3;

pub fn normal(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// `labels` are the lines of the table of contents that lead to this page.
pub fn read(src: &str, tags: &[TagSpan], texts: &[Text], labels: &[String]) -> Page {
    let mut holds_block = vec![false; tags.len()];
    for t in tags.iter().filter(|t| is_block(&t.name)) {
        let mut up = t.parent;
        while let Some(p) = up.filter(|p| !holds_block[*p]) {
            holds_block[p] = true;
            up = tags[p].parent;
        }
    }
    let mut items = Vec::new();
    let mut held = vec![false; texts.len()];
    let body = tags.iter().find(|t| t.name == "body").map_or(0..0, |t| t.content.clone());
    for (i, t) in tags.iter().enumerate() {
        if !body.contains(&t.open.start) {
            continue;
        }
        let plain = matches!(t.name.as_str(), "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let loose_break = t.name == "br" && t.parent.is_some_and(|p| holds_block[p]);
        if !(plain && !holds_block[i] || loose_break || t.name == "hr") {
            continue;
        }
        let inside: Vec<usize> = (0..texts.len()).filter(|n| t.content.contains(&texts[*n].span.start)).collect();
        inside.iter().for_each(|n| held[*n] = true);
        let range = t.open.start..t.close.end.max(t.open.end);
        let kind = match inside.as_slice() {
            _ if t.name == "hr" => Kind::Mark,
            [] => without_text(src, tags, i),
            _ if in_list(tags, i) => Kind::Other,
            [n] if t.name.starts_with('h') => {
                Kind::Heading(rank(texts[*n].source).unwrap_or(1 + t.name.as_bytes()[1] - b'0'))
            }
            [n] if is_mark(texts[*n].source) => Kind::Mark,
            [_] => Kind::Body,
            _ => Kind::Other,
        };
        items.push(Item { kind, tag: Some(i), parent: t.parent, range, text: inside.first().copied() });
    }
    for (n, t) in texts.iter().enumerate().filter(|(n, _)| !held[*n]) {
        let parent = tags.iter().rposition(|x| x.content.contains(&t.span.start));
        items.push(Item { kind: Kind::Other, tag: None, parent, range: t.span.clone(), text: Some(n) });
    }
    items.sort_by_key(|i| i.range.start);

    let mut page = Page { prose: false, items };
    page.find_headings(src, tags, texts, labels);
    let headings: Vec<usize> = page.headings().iter().map(|h| h.text).collect();
    let lines = (0..texts.len()).filter(|n| !headings.contains(n)).map(|n| ends_sentence(texts[n].source));
    let (sentences, rest): (Vec<bool>, Vec<bool>) = lines.partition(|ends| *ends);
    page.prose = sentences.len() > rest.len();
    page
}

fn ends_sentence(s: &str) -> bool {
    s.trim_end().ends_with(['。', '」', '』', '！', '？', '…', '―', '—', '）', '.', '!', '?', '"', '”', '♪', '~', '～'])
}

/// A blank line, a picture, or something that has to stay as it is.
fn without_text(src: &str, tags: &[TagSpan], i: usize) -> Kind {
    let t = &tags[i];
    let inner: Vec<&str> =
        tags[i + 1..].iter().take_while(|x| x.open.start < t.content.end).map(|x| x.name.as_str()).collect();
    if inner.iter().any(|n| matches!(*n, "img" | "svg")) {
        return Kind::Picture;
    }
    // A note number has text, but nothing to translate.
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>|&#160;|&nbsp;|&#12288;|&#x3000;").unwrap());
    let empty = TAG.replace_all(&src[t.content.clone()], "").trim().is_empty();
    // An empty box with a class may draw a line or a background.
    let wanted = t.name == "div" && inner.is_empty();
    if empty && !wanted && inner.iter().all(|n| matches!(*n, "br" | "span" | "b" | "i" | "em" | "a" | "strong")) {
        Kind::Blank
    } else {
        Kind::Other
    }
}

fn in_list(tags: &[TagSpan], i: usize) -> bool {
    ancestors(tags, i)
        .any(|t| matches!(t.name.as_str(), "li" | "td" | "th" | "dd" | "dt" | "nav" | "figcaption" | "aside"))
}

fn ancestors(tags: &[TagSpan], i: usize) -> impl Iterator<Item = &TagSpan> {
    std::iter::successors(tags[i].parent, |p| tags[*p].parent).map(|p| &tags[p])
}

fn is_mark(s: &str) -> bool {
    let s = normal(s);
    !s.is_empty() && s.chars().count() <= 12 && s.chars().all(|c| "*＊※◇◆○●◎☆★□■△▲▽▼†‡#＃・♢♦❖✽✦~～─―—-ー".contains(c))
}

/// How high a heading stands, if its words alone show that it is one.
fn rank(source: &str) -> Option<u8> {
    static CHAPTER_LINE: LazyLock<Regex> = LazyLock::new(|| Regex::new(HEADING).unwrap());
    static PART_LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^[\s【\[「]*(第\s*[0-9０-９一二三四五六七八九十百]+\s*[部編篇巻卷]|제\s*\d+\s*[부권]|part\s+[0-9ivx]+\b)").unwrap()
    });
    static NUMBER_LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^[\(（〈<\[【]?([0-9０-９]{1,3}|[一二三四五六七八九十]{1,3}|[ⅠⅡⅢⅣⅤⅥⅦⅧⅨⅩIVX]{1,4})[\)）〉>\]】.．]?$",
        )
        .unwrap()
    });
    static BACK_LINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(あとがき|後書き?|後記|解説|奥付|初出(一覧)?|著者(紹介|略歴)|后记|後記|作者的话|작가의말|작가후기|후기)$").unwrap()
    });
    let s = source.trim();
    let sentence = s.contains(['。', '、', '，']) || s.chars().count() > 40;
    match () {
        _ if NUMBER_LINE.is_match(&normal(s)) => Some(NUMBER),
        _ if BACK_LINE.is_match(&normal(s)) => Some(BACK),
        _ if sentence => None,
        _ if PART_LINE.is_match(s) => Some(PART),
        _ if CHAPTER_LINE.is_match(s) => Some(CHAPTER),
        _ => None,
    }
}

impl Page {
    fn find_headings(&mut self, src: &str, tags: &[TagSpan], texts: &[Text], labels: &[String]) {
        let guess = |n: usize, before: Option<Kind>| -> Option<u8> {
            let i = &self.items[n];
            let (tag, text) = (i.tag?, texts[i.text?].source);
            // A line that is a link belongs to a list of chapters.
            let inside = |t: &&TagSpan| tags[tag].content.contains(&t.open.start);
            if tags.iter().filter(inside).any(|t| t.name == "a" && t.attribute(src, "href").is_some()) {
                return None;
            }
            let listed = text.chars().count() <= 40 && labels.contains(&normal(text));
            // Right after a sentence it is part of the text.
            let apart = !matches!(before, Some(Kind::Body | Kind::Other));
            rank(text).filter(|_| apart).or(listed.then_some(CHAPTER))
        };
        let mut found: Vec<(usize, u8)> = Vec::new();
        let mut row: Vec<(usize, u8)> = Vec::new();
        let mut before = None;
        for n in 0..self.items.len() {
            let kind = self.items[n].kind;
            let rank = if kind == Kind::Body { guess(n, before) } else { None };
            match rank {
                Some(r) => row.push((n, r)),
                None if kind == Kind::Blank => {}
                None => {
                    if row.len() < LIST {
                        found.append(&mut row);
                    }
                    row.clear();
                }
            }
            before = Some(rank.map_or(kind, Kind::Heading));
        }
        if row.len() < LIST {
            found.append(&mut row);
        }
        for (n, r) in found {
            self.items[n].kind = Kind::Heading(r);
        }
    }

    pub fn headings(&self) -> Vec<Heading> {
        let mut out: Vec<Heading> = Vec::new();
        let (mut text_before, mut text_since) = (false, true);
        for i in &self.items {
            match (i.kind, i.text, i.tag) {
                (Kind::Heading(rank), Some(text), Some(tag)) => {
                    out.push(Heading { text, at: i.range.start, rank, tag, joined: !text_since, first: !text_before });
                    text_since = false;
                }
                (Kind::Body | Kind::Other, ..) => (text_before, text_since) = (true, true),
                _ => {}
            }
        }
        out
    }

    /// Runs of blank lines between paragraphs: how many of one line, how many longer,
    /// and how many paragraphs there are.
    pub fn count(&self) -> (usize, usize, usize) {
        let runs = self.breaks();
        let single = runs.iter().filter(|r| r.len() == 1).count();
        (single, runs.len() - single, self.items.iter().filter(|i| i.kind == Kind::Body).count())
    }

    fn runs(&self) -> Vec<Range<usize>> {
        let mut out: Vec<Range<usize>> = Vec::new();
        for (n, i) in self.items.iter().enumerate().filter(|(_, i)| i.kind == Kind::Blank) {
            match out.last_mut().filter(|r| r.end == n && self.items[n - 1].parent == i.parent) {
                Some(r) => r.end = n + 1,
                None => out.push(n..n + 1),
            }
        }
        out
    }

    /// What comes before and after some items under the same parent.
    fn around(&self, r: &Range<usize>) -> (Option<Kind>, Option<Kind>) {
        let parent = self.items[r.start].parent;
        let kind = |n: Option<usize>| n.and_then(|n| self.items.get(n)).filter(|i| i.parent == parent).map(|i| i.kind);
        (kind(r.start.checked_sub(1)), kind(Some(r.end)))
    }

    fn breaks(&self) -> Vec<Range<usize>> {
        let text = |k| matches!(k, Some(Kind::Body));
        let between = |r: &Range<usize>| {
            let (a, b) = self.around(r);
            text(a) && text(b)
        };
        if self.prose { self.runs().into_iter().filter(between).collect() } else { Vec::new() }
    }

    /// The changes to the page's tags, and which texts are set as paragraphs or
    /// headings, whose indents the stylesheet makes.
    pub fn edits(
        &self,
        src: &str,
        tags: &[TagSpan],
        texts: &[Text],
        classes: &Classes,
        look: &Look,
    ) -> (Vec<Edit>, BTreeSet<usize>) {
        let mut out = Vec::new();
        let mut set = BTreeSet::new();
        let mut before: Option<Kind> = None;
        for i in &self.items {
            if let (Kind::Heading(_), Some(tag)) = (i.kind, i.tag)
                && tags[tag].attribute(src, "id").is_none()
            {
                let at = tags[tag].open.start + 1 + tags[tag].name.len();
                out.push((at..at, format!(" id=\"{}\"", anchor(tag))));
            }
            let translated = i.text.is_some_and(|n| texts[n].translated);
            let first = matches!(before, Some(Kind::Heading(_) | Kind::Mark | Kind::Blank));
            before = Some(i.kind);
            let Some(tag) = i.tag else { continue };
            let t = &tags[tag];
            match i.kind {
                Kind::Heading(rank) if translated => {
                    set.insert(i.text.unwrap_or_default());
                    if t.name.starts_with('h') {
                        out.push(add_class(src, t, "iveq-h"));
                    } else if let Some(names) = rename(src, t, ["h2", "h1", "h2", "h3"][rank.min(3) as usize]) {
                        out.extend(names);
                        out.push(add_class(src, t, "iveq-h iveq-new"));
                    }
                }
                Kind::Body if translated && self.prose => {
                    let n = i.text.unwrap_or_default();
                    let aligned = |t: &TagSpan| {
                        let get = |name| t.attribute(src, name).map(|a| &src[a.value]);
                        get("class").is_some_and(|c| has_class(c, &classes.aligned))
                            || get("style").is_some_and(|s| s.contains("text-align"))
                            || get("align").is_some()
                            || t.name == "center"
                    };
                    let deep = texts[n].source.chars().take_while(|c| *c == '\u{3000}').count() > 2;
                    if aligned(t) || ancestors(tags, tag).any(aligned) {
                        set.insert(n);
                    } else if deep {
                        set.insert(n);
                        out.push(add_class(src, t, "iveq-in"));
                    } else {
                        set.insert(n);
                        let first = first && look.lang == TargetLang::En;
                        out.push(add_class(src, t, if first { "iveq-p iveq-first" } else { "iveq-p" }));
                    }
                }
                Kind::Mark if t.name != "hr" => out.push(add_class(src, t, "iveq-mark")),
                Kind::Picture => out.push(add_class(src, t, "iveq-pic")),
                _ => {}
            }
        }
        if self.prose && look.lang == TargetLang::En {
            // Lines divided by line breaks have no element to indent.
            let loose = texts.iter().enumerate().filter(|(n, t)| t.translated && !set.contains(n));
            let starts = loose.map(|(_, t)| t.span.start).filter(|at| after_break(src, *at));
            out.extend(starts.map(|at| (at..at, "\u{2003}".to_string())));
        }
        let breaks = self.breaks();
        for r in self.runs() {
            let scene = breaks.contains(&r);
            let beside = |k| matches!(k, Some(Kind::Heading(_) | Kind::Picture | Kind::Mark));
            let (a, b) = self.around(&r);
            // On title pages and imprints, blank lines are the layout.
            if !scene && !beside(a) && !beside(b) && !(self.prose && (a.is_none() || b.is_none())) {
                continue;
            }
            let parent = self.items[r.start].parent.map(|p| tags[p].name.as_str());
            if !matches!(parent, Some("body" | "div" | "section" | "article" | "main" | "blockquote")) {
                continue;
            }
            let line = look.line(r.len());
            for (n, i) in self.items[r.clone()].iter().enumerate() {
                let t = &tags[i.tag.unwrap_or_default()];
                let named = tags.iter().any(|x| i.range.contains(&x.open.start) && x.attribute(src, "id").is_some());
                if named && t.name != "br" {
                    // A link may lead here.
                    out.push(add_class(src, t, "iveq-anchor"));
                    if scene && n == 0 {
                        out.push((i.range.end..i.range.end, line.into()));
                    }
                } else {
                    out.push((i.range.clone(), if scene && n == 0 { line.into() } else { String::new() }));
                }
            }
        }
        (out, set)
    }
}

/// What holds for the whole book.
pub struct Look {
    pub lang: TargetLang,
    /// Blank runs of this length and more get a line, shorter ones only space.
    pub line_from: usize,
}

impl Look {
    /// Authors who use one blank line and several mean two kinds of break. Where
    /// blank lines are frequent they are only a pause.
    pub fn new(lang: TargetLang, single: usize, longer: usize, paragraphs: usize) -> Self {
        let rare = (single + longer) * 30 < paragraphs;
        let line_from = match () {
            _ if single > 0 && longer > 0 => 2,
            _ if rare => 1,
            _ => usize::MAX,
        };
        Self { lang, line_from }
    }

    fn line(&self, blanks: usize) -> &'static str {
        if blanks >= self.line_from { "<hr class=\"iveq-break iveq-line\"/>" } else { "<hr class=\"iveq-break\"/>" }
    }
}

/// The name of a heading without one, for the contents.
pub fn anchor(tag: usize) -> String {
    format!("iveq-{tag}")
}

fn after_break(src: &str, at: usize) -> bool {
    let before = src[..at].trim_end();
    before.ends_with('>') && before.rfind('<').is_some_and(|i| before[i..].starts_with("<br"))
}

pub fn add_class(src: &str, t: &TagSpan, class: &str) -> Edit {
    match t.attribute(src, "class") {
        Some(a) => (a.value.end..a.value.end, format!(" {class}")),
        None => {
            let name = src[t.open.clone()].find(|c: char| c.is_whitespace() || matches!(c, '>' | '/')).unwrap_or(1);
            let at = t.open.start + name;
            (at..at, format!(" class=\"{class}\""))
        }
    }
}

/// A new name in both tags; `None` for names with a prefix.
pub fn rename(src: &str, t: &TagSpan, name: &str) -> Option<Vec<Edit>> {
    let old = t.name.len();
    let (open, close) = (t.open.start + 1, t.close.start + 2);
    if t.empty || !src[open..].to_ascii_lowercase().starts_with(&t.name) {
        return None;
    }
    Some(vec![(open..open + old, name.into()), (close..close + old, name.into())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::xhtml::{find_blocks, splice, tag_spans};
    use iveq_types::plain_text;

    /// The page after the changes, with its original text, and its headings.
    fn run(body: &str, labels: &[&str], line_from: usize) -> (String, Vec<(String, u8)>) {
        let src = format!("<html><body>{body}</body></html>");
        let blocks = find_blocks(&src).unwrap();
        let plain: Vec<String> = blocks.iter().map(|b| plain_text(&b.source_text)).collect();
        let texts: Vec<Text> = (blocks.iter().zip(&plain))
            .map(|(b, s)| Text { span: b.span.clone(), source: s, translated: true })
            .collect();
        let tags = tag_spans(&src);
        let labels: Vec<String> = labels.iter().map(|l| normal(l)).collect();
        let page = read(&src, &tags, &texts, &labels);
        let mut classes = Classes::default();
        classes.read(
            "/* .p { text-align: center } */ .r, .vrtl .m { text-align: right; } .t .main { text-align: center }",
        );
        let (edits, _) = page.edits(&src, &tags, &texts, &classes, &Look { lang: TargetLang::En, line_from });
        let out = splice(&src, edits).unwrap();
        let inner = out.strip_prefix("<html><body>").unwrap().strip_suffix("</body></html>").unwrap().to_string();
        (inner, page.headings().into_iter().map(|h| (plain[h.text].clone(), h.rank)).collect())
    }

    #[test]
    fn plain_headings_are_found_and_blank_lines_around_them_go() {
        let blank = "<p><br/></p>";
        let (page, found) = run(
            &format!(
                "<p>第一章　蟹</p>{blank}<p class=\"x\">００１</p>{blank}{blank}<p>朝だ。</p><p>２</p><p>夜だ。</p>"
            ),
            &[],
            1,
        );
        assert_eq!(found, [("第一章　蟹".into(), CHAPTER), ("００１".into(), NUMBER)]);
        assert_eq!(
            page,
            "<h2 id=\"iveq-2\" class=\"iveq-h iveq-new\">第一章　蟹</h2><h3 id=\"iveq-5\" class=\"x iveq-h iveq-new\">００１</h3><p class=\"iveq-p iveq-first\">朝だ。</p><p class=\"iveq-p\">２</p><p class=\"iveq-p\">夜だ。</p>"
        );
    }

    #[test]
    fn only_clear_cases_become_headings() {
        let found = |body: &str, labels: &[&str]| run(body, labels, 1).1;
        assert_eq!(found("<p>旅立ち</p><p>朝だ。</p>", &["旅 立ち"]), [("旅立ち".into(), CHAPTER)]);
        assert_eq!(found("<p>第一部　春</p><p>朝だ。</p>", &[]), [("第一部　春".into(), PART)]);
        assert_eq!(found("<h1>前</h1><h2>後</h2>", &[]), [("前".into(), 2), ("後".into(), 3)]);
        for none in [
            "<p>旅立ち</p><p>朝だ。</p>",
            // A sentence, a list of chapters, and a link to one.
            "<p>第一章の扉が、開いた。</p>",
            "<p>第一章　春</p><p>第二章　夏</p><p>第三章　秋</p>",
            "<p><a href=\"x\">第一章</a></p>",
            "<table><tr><td><p>１</p></td></tr></table>",
        ] {
            assert_eq!(found(none, &[]), [], "{none}");
        }
    }

    #[test]
    fn blank_lines_between_paragraphs_become_a_break() {
        let (a, b, blank) = ("<p>朝だ。</p>", "<p>夜だ。</p>", "<p>　<br/></p>");
        let line = |body: &str, from| run(body, &[], from).0;
        let page = line(&format!("{blank}{a}{blank}{b}{blank}{blank}{a}{blank}"), 2);
        assert_eq!(page.matches("<hr class=\"iveq-break\"/>").count(), 1, "{page}");
        assert_eq!(page.matches("iveq-line").count(), 1, "{page}");
        assert!(page.starts_with("<p class=\"iveq-p iveq-first\">") && !page.contains("<br/>"), "{page}");
        // A link may lead to a blank line.
        let page = line(&format!("{a}<p id=\"x\"><br/></p>{b}"), 1);
        assert!(page.contains("<p class=\"iveq-anchor\" id=\"x\"><br/></p><hr"), "{page}");
        // On a title page they are the layout.
        let title = format!("<p>化け物</p>{blank}<p>作者</p>{blank}<p>出版社</p>");
        assert_eq!(line(&title, 1), title);
        // Not blank: a note number, and a box that may draw a line.
        for kept in ["<p><sup><a href=\"n\">1</a></sup></p>", "<div class=\"line\"></div>"] {
            assert!(line(&format!("{a}{kept}{b}"), 1).contains(kept), "{kept}");
        }
    }

    #[test]
    fn other_blocks_keep_their_place() {
        let (page, _) = run(
            "<p class=\"r\">右だ。</p><div class=\"m\"><p>右だ。</p></div><div class=\"main\"><p>朝だ。</p></div><p>　　　詩だ。</p><p><img src=\"a\"/></p><p>＊　＊</p><p>夜だ。</p>",
            &[],
            1,
        );
        for want in [
            "<p class=\"r\">右",
            "<div class=\"m\"><p>右",
            "<div class=\"main\"><p class=\"iveq-p\">朝",
            "<p class=\"iveq-in\">",
            "<p class=\"iveq-pic\"><img",
            "<p class=\"iveq-mark\">＊",
            "<p class=\"iveq-p iveq-first\">夜",
        ] {
            assert!(page.contains(want), "{want} not in {page}");
        }
        let (page, _) = run("<div>朝だ。<br/>昼だ。<br/>夕だ。<br/>夜だ。</div>", &[], 1);
        assert_eq!(page.matches('\u{2003}').count(), 3, "{page}");
    }
}
