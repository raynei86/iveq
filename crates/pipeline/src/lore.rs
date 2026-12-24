//! Finds which lorebook entries a passage mentions. No LLM involved.

use aho_corasick::{AhoCorasick, MatchKind};
use iveq_store::{Store, StoreError, repo};
use iveq_types::{LoreEntry, LoreStatus, LoreType, MatchMode, plain_text};
use std::collections::BTreeMap;
use unicode_normalization::UnicodeNormalization;

/// Width, case and composition differences removed.
pub fn normalize(s: &str) -> String {
    s.nfkc().flat_map(char::to_lowercase).collect()
}

/// A first-person word translated as one, such as 僕 as "I". The translator needs no
/// entry for it, and nobody should be asked for its pronouns. The same word used as
/// a name, such as a character called Boku, is kept.
pub(crate) fn is_self_reference(source: &str, target: &str) -> bool {
    const SOURCE: [&str; 20] = [
        "私",
        "わたし",
        "わたくし",
        "あたし",
        "僕",
        "ぼく",
        "ボク",
        "俺",
        "おれ",
        "オレ",
        "自分",
        "わし",
        "我",
        "咱",
        "自己",
        "나",
        "저",
        "내",
        "제",
        "우리",
    ];
    const TARGET: [&str; 6] = ["i", "me", "myself", "oneself", "我", "自己"];
    SOURCE.contains(&source.trim()) && TARGET.contains(&normalize(target.trim()).as_str())
}

pub(crate) fn is_hangul(c: char) -> bool {
    matches!(c, '\u{ac00}'..='\u{d7a3}')
}
pub fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}') || is_hangul(c)
}

pub struct Matcher {
    search: Option<AhoCorasick>,
    /// For each pattern: its entry and how strictly to match it.
    patterns: Vec<(usize, MatchMode)>,
    entries: Vec<LoreEntry>,
}

#[derive(Default, Debug, Clone)]
pub struct Matched {
    pub approved: Vec<LoreEntry>,
    pub pending: Vec<LoreEntry>,
}

impl Matcher {
    pub fn new(entries: Vec<LoreEntry>) -> Self {
        let (mut words, mut patterns) = (Vec::new(), Vec::new());
        for (i, e) in entries.iter().enumerate() {
            let usable = match e.status {
                LoreStatus::Approved => true,
                // A proposed change stays out while the approved entry stands.
                LoreStatus::PendingReview => e.supersedes_id.is_none(),
                LoreStatus::Rejected => false,
            };
            if !usable || e.target_term.is_none() && e.entry_type != LoreType::StyleRule {
                continue;
            }
            for term in std::iter::once(&e.source_term).chain(&e.aliases) {
                let n = normalize(term.trim());
                // One CJK character matches inside countless unrelated words.
                let short = n.chars().count() < 2;
                if !n.is_empty() && (!short || matches!(e.match_mode, MatchMode::Exact | MatchMode::Word)) {
                    words.push(n);
                    patterns.push((i, e.match_mode));
                }
            }
        }
        let search = AhoCorasick::builder().match_kind(MatchKind::LeftmostLongest).build(&words).ok();
        Self { search: search.filter(|_| !words.is_empty()), patterns, entries }
    }

    /// Entries mentioned in the passage, most important first, within a budget.
    pub fn find(&self, sources: &[&str], max_entries: usize) -> Matched {
        let mut hits: BTreeMap<usize, usize> = BTreeMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.status == LoreStatus::Approved
                && (e.match_mode == MatchMode::Always || e.entry_type == LoreType::StyleRule)
            {
                hits.insert(i, usize::MAX);
            }
        }
        for s in sources {
            let text = normalize(&plain_text(s));
            for m in self.search.iter().flat_map(|a| a.find_iter(&text)) {
                let (entry, mode) = self.patterns[m.pattern().as_usize()];
                if boundaries_ok(&text, m.start(), m.end(), mode) {
                    let n = hits.entry(entry).or_default();
                    *n = n.saturating_add(1);
                }
            }
        }
        let mut found: Vec<(&LoreEntry, usize)> = hits.into_iter().map(|(i, n)| (&self.entries[i], n)).collect();
        found.sort_by_key(|(e, n)| {
            (e.status != LoreStatus::Approved, e.entry_type != LoreType::Character, std::cmp::Reverse(*n), e.id.clone())
        });
        let mut out = Matched::default();
        for (e, _) in found.into_iter().take(max_entries) {
            if e.status == LoreStatus::Approved { &mut out.approved } else { &mut out.pending }.push(e.clone());
        }
        out
    }
}

/// Chunks with translated text that mention this entry, in reading order. These are
/// the ones a change to it may affect.
pub fn impact(store: &Store, entry: &LoreEntry) -> Result<Vec<String>, StoreError> {
    let status = LoreStatus::Approved;
    let target_term = Some(entry.target_term.clone().unwrap_or_default());
    let matcher = Matcher::new(vec![LoreEntry { status, target_term, ..entry.clone() }]);
    let mut rows = store.read(repo::all_paragraphs)?;
    rows.retain(|p| p.translated.is_some() && !matcher.find(&[&p.source_text], 1).approved.is_empty());
    let mut out: Vec<String> = rows.into_iter().filter_map(|p| p.chunk_id).collect();
    out.sort_by_key(|id| (id.len(), id.clone()));
    out.dedup();
    Ok(out)
}

fn boundaries_ok(text: &str, start: usize, end: usize, mode: MatchMode) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    let first = text[start..end].chars().next().unwrap_or(' ');
    let last = text[start..end].chars().next_back().unwrap_or(' ');
    let joins = |a: char, b: char| a.is_alphanumeric() && b.is_alphanumeric() && !is_cjk(a) && !is_cjk(b);
    if before.is_some_and(|b| joins(b, first)) || after.is_some_and(|a| joins(last, a)) {
        return false;
    }
    match mode {
        MatchMode::Exact => true,
        // Korean particles attach on the right, so only the left side is checked.
        _ if is_hangul(first) => !before.is_some_and(is_hangul),
        MatchMode::Word => !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric),
        _ => true,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use iveq_types::LoreOrigin;

    pub fn entry(id: &str, source: &str, target: &str, status: LoreStatus) -> LoreEntry {
        LoreEntry {
            id: id.into(),
            entry_type: LoreType::Term,
            source_term: source.into(),
            target_term: Some(target.into()),
            aliases: vec![],
            pronouns: None,
            speech_style: None,
            notes: None,
            match_mode: MatchMode::Auto,
            status,
            supersedes_id: None,
            origin: LoreOrigin::Human,
            evidence_paragraph_id: None,
            revision: 0,
        }
    }

    fn ids(entries: Vec<LoreEntry>, text: &str) -> Vec<String> {
        let m = Matcher::new(entries).find(&[text], 40);
        m.approved.iter().chain(&m.pending).map(|e| e.id.clone()).collect()
    }
    fn ok(id: &str, s: &str) -> LoreEntry {
        entry(id, s, "x", LoreStatus::Approved)
    }

    #[test]
    fn longest_name_wins_and_tokens_do_not_hide_names() {
        let both = || vec![ok("a", "黒崎"), ok("b", "黒崎一護")];
        assert_eq!(ids(both(), "黒崎一護が来た"), ["b"]);
        assert_eq!(ids(both(), "黒[[TAG_01]]崎[[/TAG_01]]さん"), ["a"]);
    }

    #[test]
    fn width_and_case_are_ignored() {
        assert_eq!(ids(vec![ok("a", "ガルド"), ok("b", "Alice")], "ｶﾞﾙﾄﾞとＡＬＩＣＥ"), ["a", "b"]);
    }

    #[test]
    fn single_characters_need_an_explicit_mode() {
        let mut e = ok("a", "王");
        assert!(ids(vec![e.clone()], "王が言った").is_empty());
        e.match_mode = MatchMode::Exact;
        assert_eq!(ids(vec![e], "王が言った"), ["a"]);
    }

    #[test]
    fn korean_particles_match_but_word_middles_do_not() {
        assert_eq!(ids(vec![ok("a", "김첨지")], "김첨지는 웃었다"), ["a"]);
        assert!(ids(vec![ok("a", "지수")], "저수지수문").is_empty());
        assert!(ids(vec![ok("a", "art")], "the party").is_empty());
    }

    #[test]
    fn rejected_and_superseding_entries_stay_out() {
        let mut change = entry("c", "黒崎", "Kurozaki", LoreStatus::PendingReview);
        change.supersedes_id = Some("a".into());
        let all = vec![
            ok("a", "黒崎"),
            change,
            entry("r", "一護", "x", LoreStatus::Rejected),
            entry("p", "朽木", "Kuchiki", LoreStatus::PendingReview),
        ];
        let m = Matcher::new(all).find(&["黒崎と一護と朽木"], 40);
        assert_eq!((m.approved[0].id.as_str(), m.pending[0].id.as_str()), ("a", "p"));
        assert_eq!(m.approved.len() + m.pending.len(), 2);
    }
}
