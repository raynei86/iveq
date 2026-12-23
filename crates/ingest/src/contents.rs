//! The table of contents: the lines the book has, completed with the headings that
//! were found on its pages.

use crate::{
    append::{esc, link},
    export::{relative, text_of, unescape},
    structure::{BACK, PART},
    xhtml::{TagSpan, tag_spans},
};
use std::ops::Range;

/// A line of the original contents.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub path: String,
    /// The place on the page, after `#`.
    pub anchor: Option<String>,
    pub label: String,
    pub depth: usize,
    /// Where the label stands in the file.
    pub at: Range<usize>,
}

/// A heading on a page, in reading order.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: String,
    pub anchor: String,
    pub label: String,
    pub rank: u8,
    /// Position of its page and on it.
    pub at: (usize, usize),
    /// No text stands between the heading before it and this one.
    pub joined: bool,
    /// No text stands before it on its page.
    pub first: bool,
}

#[derive(Debug, PartialEq)]
pub struct Entry {
    pub path: String,
    pub anchor: Option<String>,
    pub label: String,
    pub inner: Vec<Entry>,
}

fn target(from: &str, href: &str) -> (String, Option<String>) {
    let href = unescape(href);
    let path = crate::epub::resolve(from, &href);
    (path, href.split_once('#').map(|(_, a)| a.to_string()).filter(|a| !a.is_empty()))
}

fn up(tags: &[TagSpan], i: usize) -> impl Iterator<Item = &TagSpan> {
    std::iter::successors(tags[i].parent, |p| tags[*p].parent).map(|p| &tags[p])
}

/// The list inside `<nav epub:type="toc">`.
pub fn nav_list(src: &str, tags: &[TagSpan]) -> Option<Range<usize>> {
    let is_toc = |t: &&TagSpan| {
        t.name == "nav"
            && t.attribute(src, "epub:type").is_some_and(|a| src[a.value].split_whitespace().any(|x| x == "toc"))
    };
    let nav = tags.iter().find(is_toc)?;
    let list = tags.iter().find(|t| t.name == "ol" && !t.empty && nav.content.contains(&t.open.start))?;
    Some(list.content.clone())
}

pub fn nav_lines(path: &str, src: &str) -> Vec<Line> {
    let tags = tag_spans(src);
    let Some(list) = nav_list(src, &tags) else { return Vec::new() };
    let mut out = Vec::new();
    for (i, t) in tags.iter().enumerate().filter(|(_, t)| t.name == "a" && list.contains(&t.open.start)) {
        let Some(href) = t.attribute(src, "href") else { continue };
        let (page, anchor) = target(path, &src[href.value]);
        let depth = up(&tags, i).filter(|x| x.name == "ol").count();
        out.push(Line { path: page, anchor, label: text_of(&src[t.content.clone()]), depth, at: t.content.clone() });
    }
    out
}

pub fn ncx_lines(path: &str, src: &str) -> Vec<Line> {
    let tags = tag_spans(src);
    let mut out = Vec::new();
    for (i, t) in tags.iter().enumerate().filter(|(_, t)| t.name == "navpoint") {
        let own = |name: &str| {
            tags.iter().enumerate().skip(i + 1).find_map(|(k, x)| {
                let holder = up(&tags, k).find(|x| x.name == "navpoint");
                (x.name == name && holder.is_some_and(|h| h.open == t.open)).then_some(x)
            })
        };
        let (Some(text), Some(content)) = (own("text"), own("content")) else { continue };
        let Some(href) = content.attribute(src, "src") else { continue };
        let (page, anchor) = target(path, &src[href.value]);
        let depth = up(&tags, i).filter(|x| x.name == "navpoint").count() + 1;
        out.push(Line {
            path: page,
            anchor,
            label: text_of(&src[text.content.clone()]),
            depth,
            at: text.content.clone(),
        });
    }
    out
}

struct Node {
    entry: Entry,
    rank: u8,
    /// Parts and chapters hold what follows; a cover or an afterword does not.
    holds: bool,
    at: (usize, usize),
}

/// `place` gives the position of a line in the book. A contents list that already has
/// levels is somebody's work and stays as it is.
pub fn complete(lines: &[Line], found: &[Found], place: impl Fn(&Line) -> Option<(usize, usize)>) -> Vec<Entry> {
    let nested = lines.iter().any(|l| l.depth > lines[0].depth);
    if nested || found.is_empty() {
        return nest(lines.iter().map(|l| (l.depth, entry(l))).collect());
    }
    let mut used = vec![false; found.len()];
    let mut nodes: Vec<Node> = Vec::new();
    let mut last = (0, 0);
    for l in lines {
        let at = place(l).unwrap_or(last);
        last = last.max(at);
        // The line leads to the heading, or to the start of its page.
        let same = |f: &Found| f.path == l.path && f.at >= at;
        let hit = (0..found.len()).find(|n| same(&found[*n])).filter(|n| {
            let f = &found[*n];
            !used[*n] && (f.at == at || f.first || l.anchor.as_deref() == Some(&f.anchor) || close(found, *n, at))
        });
        let mut rank = PART;
        if let Some(n) = hit {
            rank = found[n].rank;
            used[n] = true;
            // The rest of a title on two lines.
            for (f, u) in found.iter().zip(&mut used).skip(n + 1).take_while(|(f, _)| f.joined && f.rank == rank) {
                *u = f.joined;
            }
        }
        let holds = hit.is_some() && rank != BACK;
        nodes.push(Node { entry: entry(l), rank: if rank == BACK { PART } else { rank }, holds, at });
    }
    for n in 0..found.len() {
        if used[n] {
            continue;
        }
        let f = &found[n];
        let mut label = f.label.clone();
        for (g, u) in found.iter().zip(&mut used).skip(n + 1).take_while(|(g, _)| g.joined && g.rank == f.rank) {
            label = format!("{label} {}", g.label);
            *u = true;
        }
        let rank = if f.rank == BACK { PART } else { f.rank };
        let e = Entry { path: f.path.clone(), anchor: Some(f.anchor.clone()), label, inner: Vec::new() };
        nodes.push(Node { entry: e, rank, holds: f.rank != BACK, at: f.at });
    }
    nodes.sort_by_key(|n| n.at);
    let mut open: Vec<(u8, bool)> = Vec::new();
    let with_depth = nodes.into_iter().map(|n| {
        while open.last().is_some_and(|(rank, holds)| *rank >= n.rank || !holds) {
            open.pop();
        }
        open.push((n.rank, n.holds));
        (open.len(), n.entry)
    });
    nest(with_depth.collect())
}

/// Whether nothing but other headings stands between a place and a heading.
fn close(found: &[Found], n: usize, at: (usize, usize)) -> bool {
    let run = (0..=n).rev().take_while(|m| *m == n || found[*m + 1].joined).last().unwrap_or(n);
    found[run].at <= at
}

fn entry(l: &Line) -> Entry {
    Entry { path: l.path.clone(), anchor: l.anchor.clone(), label: l.label.clone(), inner: Vec::new() }
}

fn nest(list: Vec<(usize, Entry)>) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut levels: Vec<usize> = Vec::new();
    for (depth, e) in list {
        while levels.last().is_some_and(|d| *d >= depth) {
            levels.pop();
        }
        let mut into = &mut out;
        for _ in 0..levels.len() {
            into = &mut into.last_mut().expect("a level has an entry").inner;
        }
        into.push(e);
        levels.push(depth);
    }
    out
}

fn href(from: &str, e: &Entry) -> String {
    let anchor = e.anchor.as_ref().map(|a| format!("#{}", esc(a))).unwrap_or_default();
    format!("{}{anchor}", link(&relative(from, &e.path)))
}

/// Lines for a list in the contents page.
pub fn write_nav(from: &str, entries: &[Entry]) -> String {
    let line = |e: &Entry| {
        let inner =
            if e.inner.is_empty() { String::new() } else { format!("\n<ol>{}</ol>\n", write_nav(from, &e.inner)) };
        format!("\n<li><a href=\"{}\">{}</a>{inner}</li>", href(from, e), esc(&e.label))
    };
    entries.iter().map(line).collect::<String>() + "\n"
}

/// The same for the older contents file; `p` is the prefix of its tags.
pub fn write_ncx(from: &str, entries: &[Entry], p: &str, number: &mut usize) -> String {
    let mut out = String::from("\n");
    for e in entries {
        *number += 1;
        out.push_str(&format!(
            "<{p}navPoint id=\"iveq-{number}\" playOrder=\"{number}\"><{p}navLabel><{p}text>{}</{p}text></{p}navLabel><{p}content src=\"{}\"/>",
            esc(&e.label),
            href(from, e)
        ));
        if !e.inner.is_empty() {
            out.push_str(&write_ncx(from, &e.inner, p, number));
        }
        out.push_str(&format!("</{p}navPoint>\n"));
    }
    out
}

pub fn depth(entries: &[Entry]) -> usize {
    entries.iter().map(|e| 1 + depth(&e.inner)).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::CHAPTER;

    fn line(path: &str, label: &str) -> Line {
        Line { path: path.into(), anchor: None, label: label.into(), depth: 1, at: 0..0 }
    }
    fn found(page: usize, at: usize, label: &str, rank: u8) -> Found {
        let path = format!("{page}");
        Found {
            path,
            anchor: format!("h{at}"),
            label: label.into(),
            rank,
            at: (page, at),
            joined: false,
            first: at == 1,
        }
    }
    fn show(entries: &[Entry]) -> String {
        let one =
            |e: &Entry| if e.inner.is_empty() { e.label.clone() } else { format!("{}({})", e.label, show(&e.inner)) };
        entries.iter().map(one).collect::<Vec<_>>().join(" ")
    }
    fn place(l: &Line) -> Option<(usize, usize)> {
        l.path.parse().ok().map(|p| (p, 0))
    }

    #[test]
    fn missing_headings_are_added_in_their_place() {
        let lines =
            [line("0", "Cover"), line("1", "Crab"), line("2", "001"), line("4", "Snail"), line("6", "Afterword")];
        let headings = [
            found(1, 1, "Chapter 1", CHAPTER),
            found(2, 1, "001", 9),
            found(2, 500, "002", 9),
            found(3, 1, "003", 9),
            found(4, 1, "Chapter 2", CHAPTER),
            found(5, 1, "001", 9),
            found(6, 1, "Afterword", BACK),
        ];
        assert_eq!(show(&complete(&lines, &headings, place)), "Cover Crab(001 002 003) Snail(001) Afterword");
        // Numbers do not belong to a cover, and chapters belong to a part.
        let headings = [found(1, 1, "1", 9), found(2, 1, "2", 9)];
        assert_eq!(show(&complete(&lines[..1], &headings, place)), "Cover 1 2");
        let headings = [
            found(1, 1, "Part 1", PART),
            found(2, 1, "A", CHAPTER),
            found(3, 1, "Part 2", PART),
            found(4, 1, "B", CHAPTER),
        ];
        assert_eq!(show(&complete(&[], &headings, place)), "Part 1(A) Part 2(B)");
    }

    #[test]
    fn titles_on_two_lines_are_one_entry_and_levels_stay() {
        let second = Found { joined: true, first: true, ..found(1, 9, "The Crab", CHAPTER) };
        let headings = [found(1, 1, "Chapter 1", CHAPTER), second];
        assert_eq!(show(&complete(&[], &headings, place)), "Chapter 1 The Crab");
        assert_eq!(show(&complete(&[line("1", "One")], &headings, place)), "One");
        let nested = [line("1", "a"), Line { depth: 2, ..line("2", "b") }, line("3", "c")];
        assert_eq!(show(&complete(&nested, &headings, place)), "a(b) c");
    }

    #[test]
    fn both_files_are_read_and_written() {
        let nav = "<html><nav epub:type=\"toc\"><ol><li><a href=\"a%20b.xhtml#x\">A <ruby>b<rt>r</rt></ruby></a><ol><li><a href=\"c.xhtml\">C</a></li></ol></li></ol></nav></html>";
        let lines = nav_lines("t/nav.xhtml", nav);
        assert_eq!(
            (lines[0].path.as_str(), lines[0].anchor.as_deref(), lines[0].label.as_str()),
            ("t/a b.xhtml", Some("x"), "A b")
        );
        let entries = complete(&lines, &[], |_| None);
        let mut n = 0;
        let ncx = format!("<ncx><navMap>{}</navMap></ncx>", write_ncx("t/toc.ncx", &entries, "", &mut n));
        let again = ncx_lines("t/toc.ncx", &ncx);
        assert_eq!(n, 2);
        assert_eq!(complete(&again, &[], |_| None), entries);
        assert!(write_nav("nav.xhtml", &entries).contains("href=\"t/a%20b.xhtml#x\""));
        assert_eq!(depth(&entries), 2);
    }
}
