//! How the book itself writes its names, learned from what is already translated.
//! The glossary only grows at the end of a chapter; this works within one, and finds
//! misspelled and wrong names without a model (design 3.10).

use crate::qa::{Problem, is_han};
use iveq_store::repo::ParagraphRow;
use iveq_types::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const SEEN: usize = 3;
/// Spelled like a person's name, but no sign of a mistake.
const NOT_PEOPLE: &[&str] = &[
    "Japanese",
    "Hokkaido",
    "Okinawa",
    "Yokohama",
    "Nagasaki",
    "Hiroshima",
    "Fukuoka",
    "Nagoya",
    "Kamakura",
    "Yokosuka",
    "Kanagawa",
    "Akihabara",
    "Ikebukuro",
    "Shinagawa",
    "Harajuku",
    "Asakusa",
    "Kagoshima",
    "Okayama",
    "Wakayama",
    "Yamanashi",
    "Kanazawa",
];

#[derive(Debug, Clone, PartialEq)]
struct Name {
    source: String,
    written: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Names {
    target: Option<TargetLang>,
    names: Vec<Name>,
    /// Every capitalized word in the translation so far.
    words: HashSet<String>,
}

impl Names {
    pub fn learn(rows: &[ParagraphRow], lore: &[LoreEntry], lang: SourceLang, target: TargetLang) -> Self {
        // Only Japanese has been measured. Its script also makes names easy to find.
        if lang != SourceLang::Ja {
            return Self::default();
        }
        let texts: Vec<(String, String)> = (rows.iter())
            .filter_map(|p| Some((plain_text(&p.source_text), plain_text(p.translated.as_deref()?))))
            .collect();
        match target {
            TargetLang::En => Self::english(&texts),
            TargetLang::ZhHans => Self::chinese(&texts, lore),
        }
    }

    /// Pairs a capitalized word with the source word that appears where it does.
    fn english(texts: &[(String, String)]) -> Self {
        let mut places: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (i, (_, t)) in texts.iter().enumerate() {
            for w in capitalized(t).collect::<BTreeSet<_>>() {
                places.entry(w).or_default().push(i);
            }
        }
        let mut names = Vec::new();
        for (word, at) in places.iter().filter(|(_, at)| at.len() >= SEEN) {
            let mut runs: HashMap<&str, usize> = HashMap::new();
            for i in at {
                for r in source_words(&texts[*i].0).into_iter().collect::<BTreeSet<_>>() {
                    *runs.entry(r).or_default() += 1;
                }
            }
            // A name often stands inside a longer word, such as one with a title.
            let count = |r: &str| at.iter().filter(|i| texts[**i].0.contains(r)).count();
            let best = (runs.iter().filter(|(_, n)| **n >= 2))
                .map(|(r, _)| (count(r), r.chars().count(), *r))
                .max_by_key(|(n, len, r)| {
                    // Between equals, the one that comes first in the sentence.
                    (*n, *len, std::cmp::Reverse((texts[at[0]].0.find(r).unwrap_or(usize::MAX), *r)))
                });
            let Some((together, _, source)) = best else { continue };
            if together < SEEN || together * 10 < at.len() * 7 {
                continue;
            }
            let all = texts.iter().filter(|(s, _)| s.contains(source)).count();
            if together * 10 >= all * 6 {
                names.push(Name { source: source.into(), written: word.to_string() });
            }
        }
        Self { target: Some(TargetLang::En), names, words: places.into_keys().map(String::from).collect() }
    }

    /// Chinese keeps the characters of a name, so its length is known beforehand.
    /// Without spaces, only names from the glossary can be told from other words.
    fn chinese(texts: &[(String, String)], lore: &[LoreEntry]) -> Self {
        let mut names: Vec<Name> = Vec::new();
        for l in lore.iter().filter(|l| l.status != LoreStatus::Rejected && is_name(l.entry_type)) {
            let Some((source, expected)) = beginning(&l.source_term) else { continue };
            if names.iter().any(|n| n.source == source) {
                continue;
            }
            let there: Vec<&String> = texts.iter().filter(|(s, _)| s.contains(&source)).map(|(_, t)| t).collect();
            let mut found: BTreeMap<String, usize> = BTreeMap::new();
            for t in &there {
                let chars: Vec<char> = t.chars().collect();
                let parts = chars.windows(expected.len()).filter(|w| w.iter().all(|c| is_han(*c)));
                for w in parts.map(String::from_iter).collect::<BTreeSet<String>>() {
                    *found.entry(w).or_default() += 1;
                }
            }
            let same = |w: &str| w.chars().zip(&expected).filter(|(a, b)| a == *b).count();
            let best = (found.into_iter())
                .filter(|(_, n)| *n >= SEEN && n * 10 >= there.len() * 6)
                .max_by_key(|(w, n)| (same(w), *n));
            names.extend(best.filter(|(w, _)| same(w) > 0).map(|(written, _)| Name { source, written }));
        }
        Self { target: Some(TargetLang::ZhHans), names, words: HashSet::new() }
    }

    /// Names in these passages that the glossary entries sent along do not cover.
    pub fn hints<'a>(&'a self, sources: &[&str], sent: &[&LoreEntry]) -> Vec<(&'a str, &'a str)> {
        let there = |n: &&Name| sources.iter().any(|s| s.contains(&n.source));
        let covered = |n: &Name| sent.iter().any(|l| l.source_term.contains(&n.source));
        (self.names.iter())
            .filter(|n| self.target == Some(TargetLang::En) && is_romanized(&n.written))
            .filter(there)
            .filter(|n| !covered(n))
            .map(|n| (n.source.as_str(), n.written.as_str()))
            .collect()
    }

    pub fn check(&self, source: &str, text: &str) -> Option<Problem> {
        let (source, text) = (plain_text(source), plain_text(text));
        let missing = |n: &&Name| {
            let longer = |m: &Name| m.source != n.source && m.source.contains(&n.source);
            let other = |m: &&Name| longer(m) && source.contains(&m.source) && text.contains(&m.written);
            source.contains(&n.source) && !text.contains(&n.written) && !self.names.iter().any(|m| other(&m))
        };
        self.names.iter().filter(missing).find_map(|n| {
            let found = match self.target? {
                TargetLang::En => self.english_mistake(&n.written, &text)?,
                TargetLang::ZhHans => chinese_mistake(&n.written, &text)?,
            };
            Some(Problem::Name { found, source: n.source.clone(), written: n.written.clone() })
        })
    }

    fn english_mistake(&self, name: &str, text: &str) -> Option<String> {
        let known = |w: &str| self.names.iter().any(|n| n.written == w);
        let near = if name.len() >= 8 { 2 } else { 1 };
        let slip = |w: &&str| !known(w) && distance(w, name) <= near;
        // Another Japanese name that the book has never used before.
        let stranger = |w: &&str| is_romanized(name) && is_romanized(w) && !self.words.contains(*w);
        let words: Vec<&str> = capitalized(text).collect();
        words.iter().find(|w| slip(w)).or(words.iter().find(|w| stranger(w))).map(|w| w.to_string())
    }
}

fn is_name(t: LoreType) -> bool {
    matches!(t, LoreType::Character | LoreType::Location | LoreType::Organization)
}

/// `Senjogahara`, but not `BOX` or `McCoy`.
fn capitalized(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphabetic()).filter(|w| {
        w.len() >= 4
            && w.starts_with(|c: char| c.is_ascii_uppercase())
            && w[1..].bytes().all(|b| b.is_ascii_lowercase())
    })
}

/// Words in kanji or katakana, which is how names are written.
fn source_words(text: &str) -> Vec<&str> {
    let kind = |c: char| match c {
        '々' | 'ヶ' => 1,
        c if is_han(c) => 1,
        '\u{30a1}'..='\u{30fa}' | 'ー' => 2,
        _ => 0,
    };
    let (mut out, mut start, mut now) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        if kind(c) != now {
            let word = &text[start..i];
            let n = word.chars().count();
            if now == 1 && (2..=6).contains(&n) || now == 2 && (3..=12).contains(&n) {
                out.push(word);
            }
            (start, now) = (i, kind(c));
        }
    }
    out
}

/// The first characters of a name in kanji, enough to stand for it, and what they
/// look like in Chinese before simplification: 戦場ヶ原ひたぎ gives 戦場ヶ原 and 戦場原.
fn beginning(term: &str) -> Option<(String, Vec<char>)> {
    let (mut source, mut expected) = (String::new(), Vec::new());
    for c in term.chars() {
        match c {
            'ヶ' if !expected.is_empty() => {}
            '々' => expected.push(*expected.last()?),
            c if is_han(c) => expected.push(c),
            _ => return None,
        }
        source.push(c);
        if expected.len() == 3 {
            return Some((source, expected));
        }
    }
    None
}

/// Three syllables or more in Hepburn spelling, such as `Onizuka` or `Kanbaru`.
fn is_romanized(word: &str) -> bool {
    if NOT_PEOPLE.contains(&word) {
        return false;
    }
    let w = word.to_ascii_lowercase();
    let vowel = |c: Option<u8>| c.is_some_and(|c| b"aiueo".contains(&c));
    let (b, mut i, mut syllables) = (w.as_bytes(), 0, 0);
    while i < b.len() {
        if vowel(b.get(i).copied()) {
            // Long vowels and diphthongs count once.
            syllables += u32::from(i == 0 || !vowel(b.get(i - 1).copied()));
            i += 1;
            continue;
        }
        let rest = &w[i..];
        let double = b.get(i + 1) == Some(&b[i]) && b"kstp".contains(&b[i]);
        let two =
            ["ky", "gy", "ny", "hy", "by", "py", "my", "ry", "ch", "sh", "ts"].iter().any(|s| rest.starts_with(s));
        let step = if double || two && !vowel(b.get(i + 1).copied()) && vowel(b.get(i + 2).copied()) {
            if double { 1 } else { 2 }
        } else if vowel(b.get(i + 1).copied()) && b"kstnhmrgzdbpjfwy".contains(&b[i]) || b[i] == b'n' {
            1
        } else {
            return false;
        };
        i += step;
    }
    syllables >= 3
}

/// One character lost, added or replaced inside the name. The end does not count:
/// a shorter form of a name is not a mistake.
fn chinese_mistake(name: &str, text: &str) -> Option<String> {
    let (name, text): (Vec<char>, Vec<char>) = (name.chars().collect(), text.chars().collect());
    let has = |w: &[char]| text.windows(w.len()).any(|x| x == w);
    for i in 0..name.len() - 1 {
        let mut less = name.clone();
        less.remove(i);
        if has(&less) {
            return Some(less.into_iter().collect());
        }
    }
    let more = text.windows(name.len() + 1).find(|x| {
        (1..name.len()).any(|i| x[..i] == name[..i] && x[i + 1..] == name[i..]) && x.iter().all(|c| is_han(*c))
    });
    more.map(|x| x.iter().collect())
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (last + usize::from(x != *y)).min(row[j] + 1).min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(all: &[(&str, &str)]) -> Vec<(String, String)> {
        all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn a_name_is_learned_and_other_spellings_are_found() {
        let n = Names::english(&texts(&[
            ("八九寺は言った。", "Hachikuji said."),
            ("「八九寺」", "\"Hachikuji.\""),
            ("八九寺真宵は笑った。", "Hachikuji Mayoi laughed."),
            ("彼女は笑った。", "She laughed."),
            ("戦場ヶ原先輩だ。", "It was Senjogahara."),
            ("戦場ヶ原と神原。", "Senjogahara and Kanbaru."),
            ("戦場ヶ原。", "Senjogahara."),
        ]));
        let found = |s: &str, t: &str| match n.check(s, t) {
            Some(Problem::Name { found, .. }) => Some(found),
            _ => None,
        };
        assert_eq!(found("八九寺は拗ねた。", "Onizuka sulked.").as_deref(), Some("Onizuka"));
        assert_eq!(found("戦場ヶ原は笑った。", "Sensjogahara laughed.").as_deref(), Some("Sensjogahara"));
        // A pronoun, a known name and an English word are no mistakes.
        for t in ["She sulked.", "Mayoi sulked.", "Hachikuji-chan sulked.", "Japanese is hard, she said."] {
            assert_eq!(found("八九寺は拗ねた。", t), None, "{t}");
        }
        // Without the name in the source there is nothing to compare with.
        assert_eq!(found("鬼塚は拗ねた。", "Onizuka sulked."), None);
        assert_eq!(n.hints(&["八九寺が来た。"], &[]), [("八九寺", "Hachikuji")]);
    }

    #[test]
    fn chinese_names_are_compared_with_the_glossary() {
        let entry = |source: &str| LoreEntry {
            id: source.into(),
            entry_type: LoreType::Character,
            source_term: source.into(),
            target_term: None,
            aliases: vec![],
            pronouns: None,
            speech_style: None,
            notes: None,
            match_mode: MatchMode::Auto,
            status: LoreStatus::PendingReview,
            supersedes_id: None,
            origin: LoreOrigin::Extract,
            evidence_paragraph_id: None,
            revision: 0,
        };
        let rows = texts(&[
            ("阿良々木先輩と戦場ヶ原", "阿良良木前辈和战场原"),
            ("阿良々木くん、戦場ヶ原だ", "阿良良木同学，是战场原"),
            ("阿良々木と戦場ヶ原", "阿良良木与战场原"),
        ]);
        let n = Names::chinese(&rows, &[entry("阿良々木暦"), entry("戦場ヶ原ひたぎ")]);
        let found = |s: &str, t: &str| n.check(s, t).is_some();
        assert!(found("阿良々木先輩", "良良木前辈") && found("戦場ヶ原", "战原") && found("戦場ヶ原", "战场上原"));
        assert!(!found("阿良々木先輩", "阿良良木前辈") && !found("戦場ヶ原", "她") && !found("戦場ヶ原", "战场"));
        assert!(!found("良々々木さん", "良良良木同学"), "a pun in the source");
    }

    #[test]
    fn japanese_names_are_told_from_english_words() {
        for w in ["Onizuka", "Kanbaru", "Araragi", "Hachikuji", "Senjogahara", "Kyosuke", "Hattori"] {
            assert!(is_romanized(w), "{w}");
        }
        for w in ["Japanese", "Mister", "Akira2", "American", "Shinto", "Faustian", "However", "Because"] {
            assert!(!is_romanized(w), "{w}");
        }
    }
}
