//! Finds translatable blocks in XHTML and swaps their contents in place.

use crate::IngestError;
use iveq_types::{ParagraphKind, Piece, TokenDef, TokenMap, pieces, validate};
use quick_xml::{Reader, events::Event};
use std::ops::Range;

/// One translatable unit. `span` is the exact byte range it replaces.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: ParagraphKind,
    pub span: Range<usize>,
    pub source_text: String,
    pub token_map: TokenMap,
}

/// Three or more line breaks in one block means they separate paragraphs.
const LINE_BREAKS_AS_PARAGRAPHS: usize = 3;
/// Far beyond any real book; keeps recursion safe on hostile files.
const MAX_DEPTH: usize = 512;

#[derive(Debug)]
enum Node {
    Text {
        span: Range<usize>,
        value: String,
    },
    /// Comments, processing instructions, unknown entities.
    Other {
        span: Range<usize>,
        invisible: bool,
    },
    Elem(Elem),
}

#[derive(Debug)]
struct Elem {
    name: String,
    epub_type: String,
    open: Range<usize>,
    close: Range<usize>,
    kids: Vec<Node>,
}

impl Node {
    fn span(&self) -> Range<usize> {
        match self {
            Node::Text { span, .. } | Node::Other { span, .. } => span.clone(),
            Node::Elem(e) => e.open.start..e.close.end,
        }
    }
}

pub(crate) fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "body"
            | "caption"
            | "center"
            | "col"
            | "colgroup"
            | "dd"
            | "details"
            | "dialog"
            | "dir"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "html"
            | "legend"
            | "li"
            | "main"
            | "menu"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "summary"
            | "table"
            | "tbody"
            | "td"
            | "tfoot"
            | "th"
            | "thead"
            | "tr"
            | "ul"
    )
}

/// Never translated and never entered.
fn is_skipped(name: &str) -> bool {
    matches!(name, "head" | "script" | "style" | "pre" | "template")
}

/// Kept whole, as a single void token.
fn is_opaque(name: &str) -> bool {
    matches!(
        name,
        "img"
            | "br"
            | "wbr"
            | "svg"
            | "math"
            | "code"
            | "kbd"
            | "samp"
            | "audio"
            | "video"
            | "object"
            | "iframe"
            | "canvas"
            | "input"
            | "select"
            | "textarea"
            | "button"
            | "embed"
            | "map"
    ) || is_skipped(name)
}

fn parse(src: &str) -> Result<Vec<Node>, IngestError> {
    // The reader skips a byte-order mark without counting it.
    let mark = if src.starts_with('\u{feff}') { '\u{feff}'.len_utf8() } else { 0 };
    let mut reader = Reader::from_str(&src[mark..]);
    let mut stack: Vec<(Elem, Vec<Node>)> = Vec::new();
    let mut nodes: Vec<Node> = Vec::new();
    loop {
        let start = mark + reader.buffer_position() as usize;
        let fail = |message: String| IngestError::Malformed { at: start, message };
        let event = reader.read_event().map_err(|e| fail(e.to_string()))?;
        let span = start..mark + reader.buffer_position() as usize;
        match event {
            Event::Eof => break,
            Event::Start(ref e) | Event::Empty(ref e) => {
                let elem = Elem {
                    name: e.local_name().as_ref().to_ascii_lowercase(),
                    epub_type: e
                        .try_get_attribute("epub:type")
                        .ok()
                        .flatten()
                        .map(|a| a.value.to_string())
                        .unwrap_or_default(),
                    open: span.clone(),
                    close: span.end..span.end,
                    kids: Vec::new(),
                };
                if stack.len() >= MAX_DEPTH {
                    return Err(fail("nested too deeply".into()));
                }
                if matches!(event, Event::Empty(_)) {
                    nodes.push(Node::Elem(elem));
                } else {
                    stack.push((elem, std::mem::take(&mut nodes)));
                }
            }
            Event::End(_) => {
                let (mut elem, outer) = stack.pop().ok_or_else(|| fail("unexpected closing tag".into()))?;
                elem.close = span;
                elem.kids = std::mem::replace(&mut nodes, outer);
                nodes.push(Node::Elem(elem));
            }
            Event::Text(t) => nodes.push(Node::Text { value: t.html_content().into_owned(), span }),
            Event::CData(t) => nodes.push(Node::Text { value: t.html_content().into_owned(), span }),
            Event::GeneralRef(r) => {
                let raw = &src[span.clone()];
                let _ = r;
                match quick_xml::escape::unescape_with(raw, quick_xml::escape::resolve_html5_entity) {
                    Ok(v) => nodes.push(Node::Text { value: v.into_owned(), span }),
                    Err(_) => nodes.push(Node::Other { span, invisible: false }),
                }
            }
            Event::Comment(_) | Event::PI(_) | Event::Decl(_) | Event::DocType(_) => {
                nodes.push(Node::Other { span, invisible: true })
            }
        }
    }
    match stack.pop() {
        Some((e, _)) => {
            Err(IngestError::Malformed { at: e.open.start, message: format!("<{}> is never closed", e.name) })
        }
        None => Ok(nodes),
    }
}

/// Finds every translatable block, in document order.
pub fn find_blocks(src: &str) -> Result<Vec<Block>, IngestError> {
    let nodes = parse(src)?;
    let mut finder = Finder { src, out: Vec::new() };
    finder.container(&nodes, ParagraphKind::Body);
    Ok(finder.out)
}

/// The text of every element with this local name, for package and NCX files.
pub fn find_labels(src: &str, name: &str, kind: ParagraphKind) -> Result<Vec<Block>, IngestError> {
    fn walk(nodes: &[Node], name: &str, kind: ParagraphKind, f: &mut Finder) {
        for n in nodes {
            if let Node::Elem(e) = n {
                if e.name == name { f.run(&e.kids, kind) } else { walk(&e.kids, name, kind, f) }
            }
        }
    }
    let mut f = Finder { src, out: Vec::new() };
    walk(&parse(src)?, name, kind, &mut f);
    Ok(f.out)
}

/// Where an element's opening tag and contents are, for layout edits.
pub struct TagSpan {
    pub name: String,
    pub open: Range<usize>,
    pub content: Range<usize>,
    /// Empty when the tag closes itself.
    pub close: Range<usize>,
    pub empty: bool,
    /// Position in the same list.
    pub parent: Option<usize>,
}

pub struct AttributeSpan {
    pub value: Range<usize>,
}

impl TagSpan {
    pub fn attribute(&self, src: &str, name: &str) -> Option<AttributeSpan> {
        let tag = &src[self.open.clone()];
        let mut at = tag.find(|c: char| c.is_whitespace())?;
        loop {
            at += tag[at..].find(|c: char| !c.is_whitespace())?;
            let eq = at + tag[at..].find('=')?;
            let start = eq + 1 + tag[eq + 1..].find(['"', '\''])?;
            let quote = tag[start..].chars().next()?;
            let end = start + 1 + tag[start + 1..].find(quote)?;
            if tag[at..eq].trim() == name {
                return Some(AttributeSpan { value: self.open.start + start + 1..self.open.start + end });
            }
            at = end + 1;
        }
    }
}

/// Every element in document order; empty when the document is malformed.
pub fn tag_spans(src: &str) -> Vec<TagSpan> {
    fn walk(nodes: &[Node], parent: Option<usize>, out: &mut Vec<TagSpan>) {
        for n in nodes {
            if let Node::Elem(e) = n {
                let here = out.len();
                out.push(TagSpan {
                    name: e.name.clone(),
                    open: e.open.clone(),
                    content: e.open.end..e.close.start,
                    close: e.close.clone(),
                    empty: e.close.is_empty(),
                    parent,
                });
                walk(&e.kids, Some(here), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&parse(src).unwrap_or_default(), None, &mut out);
    out
}

struct Finder<'a> {
    src: &'a str,
    out: Vec<Block>,
}

fn contains_block(nodes: &[Node]) -> bool {
    nodes
        .iter()
        .any(|n| matches!(n, Node::Elem(e) if !is_opaque(&e.name) && (is_block(&e.name) || contains_block(&e.kids))))
}

fn kind_of(e: &Elem, inherited: ParagraphKind) -> ParagraphKind {
    if e.epub_type.split_whitespace().any(|t| matches!(t, "footnote" | "endnote" | "rearnote")) {
        return ParagraphKind::Footnote;
    }
    match e.name.as_str() {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => ParagraphKind::Heading,
        _ if inherited == ParagraphKind::Footnote => inherited,
        "li" | "dt" | "dd" => ParagraphKind::ListItem,
        "td" | "th" => ParagraphKind::TableCell,
        "figcaption" | "caption" => ParagraphKind::Caption,
        _ => inherited,
    }
}

impl Finder<'_> {
    /// Handles mixed content: inline runs become blocks, block children are entered.
    fn container(&mut self, nodes: &[Node], kind: ParagraphKind) {
        let mut run = 0;
        for (i, n) in nodes.iter().enumerate() {
            let Node::Elem(e) = n else { continue };
            let skipped = is_skipped(&e.name);
            if skipped || is_block(&e.name) || (!is_opaque(&e.name) && contains_block(&e.kids)) {
                self.run(&nodes[run..i], kind);
                if !skipped {
                    self.container(&e.kids, kind_of(e, kind));
                }
                run = i + 1;
            }
        }
        self.run(&nodes[run..], kind);
    }

    fn run(&mut self, mut nodes: &[Node], kind: ParagraphKind) {
        // Lift markup that wraps or borders the whole run out of the LLM's sight.
        loop {
            while let [first, rest @ ..] = nodes
                && !has_text(first)
            {
                nodes = rest;
            }
            while let [rest @ .., last] = nodes
                && !has_text(last)
            {
                nodes = rest;
            }
            match nodes {
                [Node::Elem(e)] if !is_opaque(&e.name) && e.name != "ruby" => nodes = &e.kids,
                _ => break,
            }
        }
        if nodes.is_empty() {
            return;
        }
        let is_br = |n: &Node| matches!(n, Node::Elem(e) if e.name == "br");
        let breaks = nodes.iter().filter(|n| is_br(n)).count();
        if breaks >= LINE_BREAKS_AS_PARAGRAPHS {
            for part in nodes.split(is_br) {
                self.run(part, kind);
            }
            return;
        }
        let mut w = Writer { src: self.src, text: String::new(), map: TokenMap::new(), next: 1 };
        w.nodes(nodes);
        // Outer whitespace stays in the document rather than in the text.
        let (first, last) = (nodes[0].span(), nodes[nodes.len() - 1].span());
        let lead = match &nodes[0] {
            Node::Text { .. } => leading_ws(&self.src[first.clone()]),
            _ => 0,
        };
        let trail = match &nodes[nodes.len() - 1] {
            Node::Text { .. } => trailing_ws(&self.src[last.clone()]),
            _ => 0,
        };
        self.out.push(Block {
            kind,
            span: first.start + lead..last.end - trail,
            source_text: w.text.trim_matches(ws).to_string(),
            token_map: w.map,
        });
    }
}

/// XML whitespace only. The ideographic space is meaningful in CJK prose.
fn ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n')
}
fn leading_ws(s: &str) -> usize {
    s.len() - s.trim_start_matches(ws).len()
}
fn trailing_ws(s: &str) -> usize {
    s.len() - s.trim_end_matches(ws).len()
}

fn has_text(n: &Node) -> bool {
    match n {
        Node::Text { value, .. } => value.chars().any(|c| !c.is_whitespace()),
        Node::Other { .. } => false,
        Node::Elem(e) => !is_opaque(&e.name) && !is_note_marker(e) && e.kids.iter().any(has_text),
    }
}

/// `<a epub:type="noteref">` or a link holding nothing but a short superscript.
fn is_note_marker(e: &Elem) -> bool {
    if e.epub_type.split_whitespace().any(|t| t == "noteref") {
        return true;
    }
    let mut text = String::new();
    collect_text(&e.kids, &mut text);
    let text = text.trim();
    let has = |name: &str| e.name == name || e.kids.iter().any(|k| matches!(k, Node::Elem(k) if k.name == name));
    has("a") && has("sup") && !text.is_empty() && text.chars().count() <= 6
}

fn collect_text(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text { value, .. } => out.push_str(value),
            Node::Elem(e) => collect_text(&e.kids, out),
            Node::Other { .. } => {}
        }
    }
}

struct Writer<'a> {
    src: &'a str,
    text: String,
    map: TokenMap,
    next: u32,
}

impl Writer<'_> {
    fn id(&mut self) -> String {
        let id = format!("{:02}", self.next);
        self.next += 1;
        id
    }

    fn void(&mut self, span: Range<usize>, label: &str) {
        let id = self.id();
        self.text.push_str(&format!("[[TAG_{id}/]]"));
        self.map.insert(id, TokenDef::Void { raw: self.src[span].into(), label: label.into() });
    }

    fn plain(&mut self, value: &str) {
        // Text that already looks like a token is protected as a token itself.
        for p in pieces(value) {
            let lit = match p {
                Piece::Text(t) => {
                    // Source line wrapping is layout, not content.
                    for c in t.chars() {
                        if !ws(c) {
                            self.text.push(c);
                        } else if !self.text.ends_with(' ') {
                            self.text.push(' ');
                        }
                    }
                    continue;
                }
                Piece::Open(id) => format!("[[TAG_{id}]]"),
                Piece::Close(id) => format!("[[/TAG_{id}]]"),
                Piece::Void(id) => format!("[[TAG_{id}/]]"),
            };
            let id = self.id();
            self.text.push_str(&format!("[[TAG_{id}/]]"));
            self.map.insert(id, TokenDef::Void { raw: lit, label: "literal text".into() });
        }
    }

    fn nodes(&mut self, nodes: &[Node]) {
        for n in nodes {
            match n {
                Node::Text { value, .. } => self.plain(value),
                Node::Other { span, invisible } => {
                    self.void(span.clone(), if *invisible { "hidden" } else { "symbol" })
                }
                Node::Elem(e) if e.name == "ruby" => self.ruby(e),
                Node::Elem(e) if is_note_marker(e) => self.void(n.span(), "note"),
                Node::Elem(e) if !has_text(n) => self.void(n.span(), label(&e.name)),
                Node::Elem(e) => {
                    let id = self.id();
                    self.text.push_str(&format!("[[TAG_{id}]]"));
                    self.nodes(&e.kids);
                    self.text.push_str(&format!("[[/TAG_{id}]]"));
                    let def = TokenDef::Pair {
                        open: self.src[e.open.clone()].into(),
                        close: self.src[e.close.clone()].into(),
                    };
                    self.map.insert(id, def);
                }
            }
        }
    }

    fn ruby(&mut self, e: &Elem) {
        let (mut base, mut reading) = (String::new(), String::new());
        split_ruby(&e.kids, &mut base, &mut reading);
        let base = base.trim_matches(ws).to_string();
        self.plain(&base);
        let id = format!("ruby{:02}", self.map.len() + 1);
        let raw = self.src[e.open.start..e.close.end].into();
        self.map.insert(id, TokenDef::Ruby { base, reading: reading.trim_matches(ws).into(), raw });
    }
}

fn split_ruby(nodes: &[Node], base: &mut String, reading: &mut String) {
    for n in nodes {
        match n {
            Node::Text { value, .. } => base.push_str(value.trim_matches(ws)),
            Node::Elem(e) if e.name == "rp" => {}
            Node::Elem(e) if matches!(e.name.as_str(), "rt" | "rtc") => collect_text(&e.kids, reading),
            Node::Elem(e) => split_ruby(&e.kids, base, reading),
            Node::Other { .. } => {}
        }
    }
}

fn label(name: &str) -> &'static str {
    match name {
        "img" | "svg" => "image",
        "br" => "line break",
        "math" => "formula",
        "code" | "kbd" | "samp" => "code",
        _ => "markup",
    }
}

/// Turns tokenized text back into markup. Refuses anything not fully accounted for.
pub fn restore(source_text: &str, map: &TokenMap, text: &str) -> Result<String, IngestError> {
    let issues = validate(source_text, text);
    if !issues.is_empty() {
        return Err(IngestError::Tokens(issues));
    }
    write(map, text)
}

/// The same for text that was checked before something was added to it.
pub(crate) fn write(map: &TokenMap, text: &str) -> Result<String, IngestError> {
    let mut out = String::with_capacity(text.len() * 2);
    for p in pieces(text) {
        match p {
            Piece::Text(t) => out.push_str(&quick_xml::escape::partial_escape(t)),
            Piece::Open(id) | Piece::Close(id) | Piece::Void(id) => match (p, map.get(id)) {
                (Piece::Open(_), Some(TokenDef::Pair { open, .. })) => out.push_str(open),
                (Piece::Close(_), Some(TokenDef::Pair { close, .. })) => out.push_str(close),
                (Piece::Void(_), Some(TokenDef::Void { raw, .. })) => out.push_str(raw),
                _ => return Err(IngestError::Tokens(vec![iveq_types::TokenIssue::Unknown { token: id.into() }])),
            },
        }
    }
    Ok(out)
}

/// The same for changes that only improve the layout: one that gets in the way of an
/// earlier one is left out, because the book matters more than its looks.
pub(crate) fn splice_loosely(src: &str, mut edits: Vec<(Range<usize>, String)>) -> Result<String, IngestError> {
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut at = 0;
    edits.retain(|(r, _)| {
        let fits = r.start >= at && r.end >= r.start;
        if fits {
            at = r.end;
        }
        fits
    });
    splice(src, edits)
}

/// Replaces the given byte ranges. Everything else is copied untouched.
pub fn splice(src: &str, mut edits: Vec<(Range<usize>, String)>) -> Result<String, IngestError> {
    // What is put in at a place comes before what replaces the text there.
    edits.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = String::with_capacity(src.len());
    let mut at = 0;
    for (r, new) in edits {
        if r.start < at || r.end < r.start {
            return Err(IngestError::BadSpans);
        }
        out.push_str(src.get(at..r.start).ok_or(IngestError::BadSpans)?);
        out.push_str(&new);
        at = r.end;
    }
    out.push_str(src.get(at..).ok_or(IngestError::BadSpans)?);
    Ok(out)
}
