//! Adds chapters of one book to the end of another. The pages already there keep
//! their exact bytes; only the package file and the contents lists grow.

use crate::{
    IngestError,
    book::{Book, Chapter, Paragraph},
    epub::{Epub, attributes, resolve},
    export::relative,
    xhtml::{Block, find_blocks, find_labels, splice, tag_spans},
};
use iveq_types::ParagraphKind;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Text was put into a file here, so everything after it moved.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    pub path: String,
    pub at: usize,
    pub by: usize,
}

pub struct Appended {
    pub container: Vec<u8>,
    /// All repaired documents, old and new.
    pub repaired: BTreeMap<String, String>,
    pub shifts: Vec<Shift>,
    /// New lines in the table of contents.
    pub labels: Vec<Paragraph>,
    pub chapters: Vec<Chapter>,
}

/// `take` holds positions in `new.chapters`, never 0.
pub fn append(
    container: Vec<u8>,
    mut repaired: BTreeMap<String, String>,
    new: Book,
    take: &BTreeSet<usize>,
) -> Result<Appended, IngestError> {
    let old = Epub::open(container)?;
    let from = Epub::open(new.container)?;
    let base = old.opf_path.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let folder = (1..).map(|n| format!("iveq-added-{n}")).find(|f| !old.opf.contains(f.as_str())).expect("endless");
    let place = |path: &str| format!("{base}{folder}/{path}");

    // Pages with text belong to a chapter; a page of art goes with the next one.
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (n, c) in new.chapters.iter().enumerate() {
        for p in &c.paragraphs {
            owner.entry(p.doc_path.as_str()).or_insert(n);
        }
    }
    let nav = from.nav.as_ref().map(|n| n.0.as_str());
    let pages: Vec<&str> = from
        .documents
        .iter()
        .filter(|d| d.bytes.is_some() && Some(d.path.as_str()) != nav)
        .map(|d| d.path.as_str())
        .collect();
    let wanted = |i: usize| {
        let here = |p: &&str| owner.get(*p).copied();
        let text = here(&pages[i]).or_else(|| pages[i..].iter().find_map(here).filter(|n| *n > 0));
        text.or_else(|| pages[..i].iter().rev().find_map(here)).is_some_and(|n| take.contains(&n))
    };
    let chosen: Vec<&str> = (0..pages.len()).filter(|i| wanted(*i)).map(|i| pages[i]).collect();

    let old_format = attributes(&old.opf, "package", &["version"])?.first().is_some_and(|a| a[0].starts_with('2'));
    let (mut items, mut files) = (Vec::new(), Vec::new());
    let mut ids: HashMap<String, String> = HashMap::new();
    let listed: BTreeSet<&str> = from.documents.iter().map(|d| d.path.as_str()).collect();
    for (i, a) in attributes(&from.opf, "item", &["href", "media-type", "properties"])?.into_iter().enumerate() {
        let path = resolve(&from.opf_path, &a[0]);
        let contents = Some(path.as_str()) == nav || a[1] == "application/x-dtbncx+xml";
        let unused = listed.contains(path.as_str()) && !chosen.contains(&path.as_str());
        if contents || unused || ids.contains_key(&path) || !from.has(&path)? {
            continue;
        }
        let id = format!("{folder}-{i}");
        // The book keeps the cover it has.
        // EPUB 2 does not know the attribute, and the book keeps the cover it has.
        let kept = a[2].split_whitespace().filter(|p| !old_format && *p != "cover-image" && *p != "nav");
        let kept = kept.collect::<Vec<_>>().join(" ");
        let properties = if kept.is_empty() { String::new() } else { format!(" properties=\"{}\"", esc(&kept)) };
        items.push(format!(
            "item id=\"{id}\" href=\"{}\" media-type=\"{}\"{properties}/>",
            link(&format!("{folder}/{path}")),
            esc(&a[1])
        ));
        files.push((path.clone(), place(&path)));
        ids.insert(path, id);
    }
    let mut refs = Vec::new();
    for p in &chosen {
        if let Some(id) = ids.get(*p) {
            refs.push(format!("itemref idref=\"{id}\"/>"));
        }
    }
    let mut shifts = Vec::new();
    let mut edits = Vec::new();
    for t in tag_spans(&old.opf) {
        let list = match t.name.as_str() {
            "manifest" => &items,
            "spine" => &refs,
            _ => continue,
        };
        let prefix = prefix(&old.opf[t.open.clone()], &t.name);
        let text: String = list.iter().map(|x| format!("<{prefix}{x}\n")).collect();
        edits.push((t.content.end, text));
    }
    if edits.len() != 2 || refs.is_empty() {
        return Err(IngestError::InvalidEpub("the list of pages cannot be extended".into()));
    }
    let mut changed = BTreeMap::new();
    let mut insert = |path: &str, src: &str, edits: Vec<(usize, String)>| -> Result<String, IngestError> {
        shifts.extend(edits.iter().map(|(at, t)| Shift { path: path.into(), at: *at, by: t.len() }));
        splice(src, edits.into_iter().map(|(at, t)| (at..at, t)).collect())
    };
    changed.insert(old.opf_path.clone(), insert(&old.opf_path, &old.opf, edits)?);

    // One line in the contents for each new chapter that has a title.
    let titles: Vec<(String, &str)> = (take.iter())
        .filter_map(|n| new.chapters.get(*n))
        .filter_map(|c| Some((c.title.clone()?, c.paragraphs.first()?.doc_path.as_str())))
        .collect();
    let mut labels = Vec::new();
    let mut label = |path: &str, blocks: Vec<Block>, at: usize, by: usize| {
        let inside = blocks.into_iter().filter(|b| b.span.start >= at && b.span.end <= at + by);
        labels.extend(
            inside.map(|b| Paragraph { doc_path: path.into(), block: Block { kind: ParagraphKind::TocLabel, ..b } }),
        );
    };
    if let Some((path, bytes)) = &old.nav {
        let src = repaired.get(path).cloned().or_else(|| String::from_utf8(bytes.clone()).ok()).unwrap_or_default();
        let tags = tag_spans(&src);
        let toc = tags.iter().find(|t| {
            t.name == "nav"
                && t.attribute(&src, "epub:type").is_some_and(|a| src[a.value].split_whitespace().any(|x| x == "toc"))
        });
        let list =
            toc.and_then(|n| tags.iter().find(|t| t.name == "ol" && !t.empty && n.content.contains(&t.open.start)));
        if let Some(at) = list.map(|l| l.content.end) {
            let text: String = (titles.iter())
                .map(|(t, page)| {
                    format!("<li><a href=\"{}\">{}</a></li>\n", link(&relative(path, &place(page))), esc(t))
                })
                .collect();
            let by = text.len();
            let full = insert(path, &src, vec![(at, text)])?;
            label(path, find_blocks(&full)?, at, by);
            changed.insert(path.clone(), full);
        }
    }
    if let Some((path, src)) = &old.ncx
        && let Some(map) = tag_spans(src).into_iter().find(|t| t.name == "navmap" && !t.empty)
    {
        let p = prefix(&src[map.open.clone()], "navMap");
        let last = attributes(src, "navPoint", &["playOrder"])?.iter().filter_map(|a| a[0].parse::<u32>().ok()).max();
        let text: String = (titles.iter().zip(last.unwrap_or(0) + 1..))
            .map(|((t, page), n)| {
                format!(
                    "<{p}navPoint id=\"{folder}-{n}\" playOrder=\"{n}\"><{p}navLabel><{p}text>{}</{p}text></{p}navLabel><{p}content src=\"{}\"/></{p}navPoint>\n",
                    esc(t),
                    link(&relative(path, &place(page)))
                )
            })
            .collect();
        let (at, by) = (map.content.end, text.len());
        let full = insert(path, src, vec![(at, text)])?;
        label(path, find_labels(&full, "text", ParagraphKind::TocLabel)?, at, by);
        changed.insert(path.clone(), full);
    }

    // A repaired file is read from its repaired copy, so that one must grow too.
    for (path, text) in &changed {
        if let Some(r) = repaired.get_mut(path) {
            r.clone_from(text);
        }
    }
    let kept = new.repaired.into_iter().filter(|(p, _)| chosen.contains(&p.as_str()));
    repaired.extend(kept.map(|(p, t)| (place(&p), t)));
    let container = old.join(&changed, &from, &files)?;
    let chapters = (new.chapters.into_iter().enumerate())
        .filter(|(n, _)| take.contains(n))
        .map(|(_, mut c)| {
            c.paragraphs.iter_mut().for_each(|p| p.doc_path = place(&p.doc_path));
            c
        })
        .collect();
    Ok(Appended { container, repaired, shifts, labels, chapters })
}

/// `opf:` in `<opf:manifest>`, so that new elements match.
pub(crate) fn prefix<'a>(tag: &'a str, name: &str) -> &'a str {
    let tag = tag.trim_start_matches('<');
    tag.find(name).map_or("", |i| &tag[..i])
}

pub(crate) fn esc(s: &str) -> String {
    quick_xml::escape::escape(s).into_owned()
}

/// A path as it is written in a link.
pub(crate) fn link(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
