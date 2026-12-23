//! A title reads the same wherever the book repeats it: on the cover pages, in the
//! contents and above its chapter (design 3.7).

use crate::{engine::new_id, lore::normalize};
use iveq_store::repo::ParagraphRow;
use iveq_types::*;
use std::collections::{BTreeMap, BTreeSet};

/// In this many places a title is worth a question to the reader.
const OFTEN: usize = 3;
const MOST: usize = 5;

fn key(source: &str) -> String {
    normalize(&plain_text(source)).chars().filter(|c| !c.is_whitespace()).collect()
}

/// Headings and what the contents list, whatever the pages call them.
fn all_titles(rows: &[ParagraphRow]) -> BTreeSet<String> {
    let titles = rows.iter().filter(|p| matches!(p.kind, ParagraphKind::Heading | ParagraphKind::TocLabel));
    titles.map(|p| key(&p.source_text)).filter(|k| !k.is_empty()).collect()
}

pub(crate) struct Titles(BTreeMap<String, String>);

impl Titles {
    pub fn new(rows: &[ParagraphRow]) -> Self {
        let titles = all_titles(rows);
        let mut out: BTreeMap<String, (u8, String)> = BTreeMap::new();
        for p in rows {
            let (k, Some(t)) = (key(&p.source_text), &p.translated) else { continue };
            if !titles.contains(&k) {
                continue;
            }
            // A person's wording comes first, then that of the chapter itself.
            let rank = if p.human_edited { 2 } else { u8::from(p.kind == ParagraphKind::Heading) };
            if out.get(&k).is_none_or(|o| rank > o.0) {
                out.insert(k, (rank, plain_text(t).trim().to_string()));
            }
        }
        Self(out.into_iter().map(|(k, (_, t))| (k, t)).collect())
    }

    pub fn get(&self, source: &str) -> Option<&String> {
        self.0.get(&key(source))
    }
}

/// Titles found all over the book, as glossary entries for a person to confirm.
pub(crate) fn to_confirm(rows: &[ParagraphRow], known: &[LoreEntry], target: TargetLang) -> Vec<LoreEntry> {
    let titles = all_titles(rows);
    let mut places: BTreeMap<String, Vec<&ParagraphRow>> = BTreeMap::new();
    // The contents labels of the file itself are not a page.
    for p in rows.iter().filter(|p| !matches!(p.kind, ParagraphKind::TocLabel | ParagraphKind::Metadata)) {
        let k = key(&p.source_text);
        if titles.contains(&k) {
            places.entry(k).or_default().push(p);
        }
    }
    let mut seen: BTreeSet<String> =
        known.iter().flat_map(|l| std::iter::once(&l.source_term).chain(&l.aliases)).map(|t| normalize(t)).collect();
    let mut out = Vec::new();
    for at in places.into_values().filter(|at| at.len() >= OFTEN) {
        let Some((p, translated)) = at.iter().find_map(|p| Some((*p, p.translated.as_deref()?))) else { continue };
        let (source, translated) = (plain_text(&p.source_text), plain_text(translated));
        let (source, translated) = without_number(source.trim(), translated.trim());
        if source == translated || crate::qa::needs_no_translation(source) || !seen.insert(normalize(source)) {
            continue;
        }
        let entry = LoreEntry {
            id: new_id("lore"),
            entry_type: LoreType::Term,
            source_term: source.into(),
            target_term: Some(translated.into()),
            aliases: vec![],
            pronouns: None,
            speech_style: None,
            notes: Some(if target == TargetLang::ZhHans { "标题" } else { "A title" }.into()),
            match_mode: MatchMode::Auto,
            status: LoreStatus::PendingReview,
            supersedes_id: None,
            origin: LoreOrigin::Extract,
            evidence_paragraph_id: Some(p.id.clone()),
            revision: 0,
        };
        out.push(entry);
    }
    out.sort_by(|a: &LoreEntry, b| a.evidence_paragraph_id.cmp(&b.evidence_paragraph_id));
    out.truncate(MOST);
    out
}

/// 第一話　蟹 and `Chapter 1: The Crab` become 蟹 and `The Crab`, so that the title is
/// also recognized without its number.
fn without_number<'a>(source: &'a str, translated: &'a str) -> (&'a str, &'a str) {
    let whole = (source, translated);
    let Some((number, name)) = source.split_once(char::is_whitespace) else { return whole };
    if !number.starts_with('第') || number.chars().count() > 6 {
        return whole;
    }
    let rest = match translated.split_once(':') {
        Some((_, rest)) => rest,
        None if translated.starts_with('第') => translated.split_once(char::is_whitespace).map_or("", |s| s.1),
        None => "",
    };
    if rest.trim().is_empty() { whole } else { (name.trim(), rest.trim()) }
}

#[cfg(test)]
mod tests {
    use super::without_number;

    #[test]
    fn numbers_are_left_out_only_if_both_sides_have_one() {
        assert_eq!(without_number("第一話　蟹", "Chapter 1: The Crab"), ("蟹", "The Crab"));
        assert_eq!(without_number("第一話　蟹", "第1话 螃蟹"), ("蟹", "螃蟹"));
        for (a, b) in [("第一話　蟹", "The Crab"), ("雨の　夜", "Rain: Night"), ("蟹", "The Crab")] {
            assert_eq!(without_number(a, b), (a, b));
        }
    }
}
