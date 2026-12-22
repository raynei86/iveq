//! Turns messy or non-UTF-8 markup into well-formed UTF-8 XHTML.

use crate::IngestError;
use encoding_rs::Encoding;
use html5ever::{ParseOpts, parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use regex::Regex;
use std::sync::LazyLock;

const MAX_DEPTH: usize = 400;

/// Decodes a document, honouring a byte-order mark or a declared encoding.
/// The flag says whether the text is no longer byte-for-byte the original.
pub fn decode_markup(bytes: Vec<u8>) -> Result<(String, bool), IngestError> {
    static DECLARED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)(?:encoding|charset)\s*=\s*["']?\s*([a-z0-9_\-]+)"#).unwrap());
    let bytes = match String::from_utf8(bytes) {
        Ok(s) => return Ok((s, false)),
        Err(e) => e.into_bytes(),
    };
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).into_owned();
    let encoding = Encoding::for_bom(&bytes)
        .map(|(e, _)| e)
        .or_else(|| DECLARED.captures(&head).and_then(|c| Encoding::for_label(c[1].as_bytes())))
        .unwrap_or_else(|| guess_encoding(&bytes));
    let (text, _, broken) = encoding.decode(&bytes);
    if broken {
        return Err(IngestError::Encoding);
    }
    // The text is UTF-8 from here on, so any old declaration would be wrong.
    Ok((DECLARED.replace(&text, |c: &regex::Captures| c[0].replace(&c[1], "utf-8")).into_owned(), true))
}

pub fn guess_encoding(bytes: &[u8]) -> &'static Encoding {
    let mut d = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    d.feed(bytes, true);
    d.guess(None, chardetng::Utf8Detection::Allow)
}

/// Reparses as a browser would and writes well-formed XHTML.
pub fn repair(src: &str) -> Result<String, IngestError> {
    // HTML ignores `<title/>`-style closing and would swallow what follows.
    static SELF_CLOSED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"<([A-Za-z][\w:.\-]*)((?:\s+(?:[^<>"']|"[^"]*"|'[^']*')*?)?)\s*/>"#).unwrap());
    let src = SELF_CLOSED.replace_all(src, |c: &regex::Captures| {
        if is_void(&c[1].to_ascii_lowercase()) { c[0].to_string() } else { format!("<{}{}></{}>", &c[1], &c[2], &c[1]) }
    });
    let dom = parse_document(RcDom::default(), ParseOpts::default()).one(src.as_ref());
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n");
    for n in dom.document.children.borrow().iter() {
        write(n, &mut out, "", 0)?;
    }
    Ok(out)
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "source"
            | "track"
            | "wbr"
    )
}

fn valid_name(n: &str) -> bool {
    n.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        && n.matches(':').count() <= 1
        && !n.ends_with(':')
}

fn xml_text(s: &str) -> String {
    let ok: String = s
        .chars()
        .filter(|c| matches!(c, '\t' | '\n' | '\r') || (*c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')))
        .collect();
    quick_xml::escape::escape(ok.as_str()).into_owned()
}

fn write(node: &Handle, out: &mut String, parent_ns: &str, depth: usize) -> Result<(), IngestError> {
    if depth > MAX_DEPTH {
        return Err(IngestError::Malformed { at: 0, message: "nested too deeply".into() });
    }
    match &node.data {
        NodeData::Text { contents } => out.push_str(&xml_text(&contents.borrow())),
        NodeData::Element { name, attrs, .. } => {
            let tag = &*name.local;
            // Scripts are never run and often are not valid XML.
            if !valid_name(tag) || tag == "script" {
                return Ok(());
            }
            out.push('<');
            out.push_str(tag);
            if *name.ns != *parent_ns {
                out.push_str(&format!(" xmlns=\"{}\"", name.ns));
            }
            let mut names = vec!["xmlns".to_string()];
            for a in attrs.borrow().iter() {
                let n = match &a.name.prefix {
                    Some(p) if !p.is_empty() => format!("{p}:{}", a.name.local),
                    _ => a.name.local.to_string(),
                };
                let prefix = n.split_once(':').map(|(p, _)| p.to_string());
                let known = prefix.as_deref().is_none_or(|p| matches!(p, "xmlns" | "xml" | "epub" | "xlink"));
                if valid_name(&n) && known && !names.contains(&n) {
                    out.push_str(&format!(" {n}=\"{}\"", xml_text(&a.value)));
                    names.push(n);
                }
            }
            if tag == "html" {
                for (p, ns) in [("epub", "http://www.idpf.org/2007/ops"), ("xlink", "http://www.w3.org/1999/xlink")] {
                    if !names.contains(&format!("xmlns:{p}")) {
                        out.push_str(&format!(" xmlns:{p}=\"{ns}\""));
                    }
                }
            }
            if is_void(tag) {
                out.push_str("/>");
                return Ok(());
            }
            out.push('>');
            for c in node.children.borrow().iter() {
                write(c, out, &name.ns, depth + 1)?;
            }
            out.push_str(&format!("</{tag}>"));
        }
        // Comments and processing instructions carry nothing a reader needs.
        _ => {}
    }
    Ok(())
}
