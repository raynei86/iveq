//! A surname or given name alone must not become the full name.
//!
//! Models match 茅場 to "Kayaba Akihiko" when asked which earlier name it belongs
//! to. That is the right person, but approved like this, the full name would stand
//! wherever the original has only the surname. So code looks for the part that fits.

use crate::{
    lore::normalize,
    series::{Matched, uses},
};
use iveq_store::series::Volume;
use iveq_types::TargetLang;
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

/// Suggests the short form for short names, with the full one as another choice. If
/// it is clear that a name is short but not which part it is, a person has to look.
pub(crate) fn check(found: &mut [Matched], people: &BTreeSet<&str>, volumes: &[Volume], into: TargetLang) {
    // Each term with its reading, by the name it was matched to.
    let all: Vec<(String, Option<String>, String)> =
        found.iter().map(|m| (normalize(&m.name.term), sound(m), m.written.clone())).collect();
    for (i, m) in found.iter_mut().enumerate() {
        if !people.contains(m.written.as_str()) {
            continue;
        }
        let (term, reading, _) = &all[i];
        // The full name in the original, if the new volume has it too.
        let whole = all.iter().find(|(t, _, w)| {
            *w == m.written && t != term && (t.starts_with(term.as_str()) || t.ends_with(term.as_str()))
        });
        let first = whole.map(|w| w.0.starts_with(term.as_str()));
        let part = match into {
            TargetLang::En => {
                let words: Vec<&str> =
                    m.written.split_whitespace().filter(|w| !w.eq_ignore_ascii_case("the")).collect();
                if words.len() < 2 {
                    continue;
                }
                by_sound(&words, reading.as_deref())
                    .or_else(|| by_place(&words, whole.and_then(|w| w.1.as_deref())?, first?))
            }
            TargetLang::ZhHans => first.and_then(|first| in_chinese(&m.written, first, volumes)),
        };
        match part {
            Some(part) => {
                let full = std::mem::replace(&mut m.written, part);
                m.also.retain(|a| *a != m.written);
                m.also.insert(0, full);
            }
            None if whole.is_some() => m.sure = false,
            None => {}
        }
    }
}

/// The only word that sounds like the reading of the term.
fn by_sound(words: &[&str], reading: Option<&str>) -> Option<String> {
    let reading = reading.filter(|r| !r.is_empty())?;
    only(words.iter().filter(|w| romanized(w) == reading))
}

/// The only word at the same end of the reading of the full name.
fn by_place(words: &[&str], whole: &str, first: bool) -> Option<String> {
    only(words.iter().filter(|w| {
        let w = romanized(w);
        w.len() > 1 && if first { whole.starts_with(&w) } else { whole.ends_with(&w) }
    }))
}

fn only<'a>(mut words: impl Iterator<Item = &'a &'a str>) -> Option<String> {
    words.next().filter(|_| words.next().is_none()).map(|w| (*w).into())
}

/// Chinese keeps the order of the original. The part is the longest piece at that end
/// that the volumes use about as often by itself as its own beginning.
fn in_chinese(full: &str, first: bool, volumes: &[Volume]) -> Option<String> {
    let count = |name: &str| volumes.iter().flat_map(|v| &v.parts).map(|p| uses(p, name)).sum::<u32>();
    let chars: Vec<char> = full.chars().collect();
    let within = count(full);
    let pieces: Vec<(String, u32)> = (1..chars.len())
        .map(|n| if first { chars[..n].iter().collect() } else { chars[chars.len() - n..].iter().collect() })
        .map(|p: String| (count(&p).saturating_sub(within), p))
        .map(|(n, p)| (p, n))
        .collect();
    // Two characters or more, as a single one is found in unrelated words.
    let most = pieces.iter().skip(1).map(|p| p.1).max().filter(|n| *n > 0)?;
    pieces.into_iter().skip(1).rfind(|p| p.1 * 2 > most).map(|p| p.0)
}

/// How the term sounds in Latin letters, if that is known.
fn sound(m: &Matched) -> Option<String> {
    let spelled = |s: &&str| s.chars().all(|c| matches!(c, '\u{3041}'..='\u{30ff}'));
    let reading = m.name.reading.as_deref().filter(|r| !r.trim().is_empty());
    Some(romanized(reading.or(Some(m.name.term.as_str()).filter(spelled))?))
}

/// Lower-case letters without accents and long vowels, which are written in many ways.
fn romanized(s: &str) -> String {
    let mut out = String::new();
    let mut doubled = false;
    for c in s.nfkc().collect::<String>().nfc() {
        // Katakana sits 0x60 above hiragana.
        let c = if matches!(c, 'ァ'..='ヶ') { char::from_u32(c as u32 - 0x60).unwrap_or(c) } else { c };
        let small = match c {
            'ゃ' => Some('a'),
            'ゅ' => Some('u'),
            'ょ' => Some('o'),
            'ぁ' => Some('a'),
            'ぃ' => Some('i'),
            'ぅ' => Some('u'),
            'ぇ' => Some('e'),
            'ぉ' => Some('o'),
            _ => None,
        };
        if let Some(vowel) = small {
            out.pop();
            if matches!(c, 'ゃ' | 'ゅ' | 'ょ') && !out.ends_with("sh") && !out.ends_with("ch") && !out.ends_with('j')
            {
                out.push('y');
            }
            out.push(vowel);
        } else if c == 'っ' {
            doubled = true;
        } else if let Some(k) = kana(c) {
            if std::mem::take(&mut doubled) {
                out.extend(k.chars().next());
            }
            out.push_str(k);
        } else {
            out.extend(c.nfd().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_lowercase()));
        }
    }
    for (long, short) in [("ou", "o"), ("oo", "o"), ("oh", "o"), ("uu", "u"), ("aa", "a"), ("ei", "e"), ("tch", "cch")]
    {
        out = out.replace(long, short);
    }
    out
}

fn kana(c: char) -> Option<&'static str> {
    const ROWS: [(&str, [&str; 5]); 15] = [
        ("あいうえお", ["a", "i", "u", "e", "o"]),
        ("かきくけこ", ["ka", "ki", "ku", "ke", "ko"]),
        ("がぎぐげご", ["ga", "gi", "gu", "ge", "go"]),
        ("さしすせそ", ["sa", "shi", "su", "se", "so"]),
        ("ざじずぜぞ", ["za", "ji", "zu", "ze", "zo"]),
        ("たちつてと", ["ta", "chi", "tsu", "te", "to"]),
        ("だぢづでど", ["da", "ji", "zu", "de", "do"]),
        ("なにぬねの", ["na", "ni", "nu", "ne", "no"]),
        ("はひふへほ", ["ha", "hi", "fu", "he", "ho"]),
        ("ばびぶべぼ", ["ba", "bi", "bu", "be", "bo"]),
        ("ぱぴぷぺぽ", ["pa", "pi", "pu", "pe", "po"]),
        ("まみむめも", ["ma", "mi", "mu", "me", "mo"]),
        ("らりるれろ", ["ra", "ri", "ru", "re", "ro"]),
        ("やゆよわを", ["ya", "yu", "yo", "wa", "o"]),
        ("んゔゎゐゑ", ["n", "v", "wa", "i", "e"]),
    ];
    ROWS.iter().find_map(|(row, sounds)| row.chars().position(|k| k == c).map(|n| sounds[n]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::series::Name;

    /// Term, reading and the earlier name the model chose.
    fn run(found: &[(&str, &str, &str)], text: &str, into: TargetLang) -> Vec<(String, bool)> {
        let mut all: Vec<Matched> = (found.iter())
            .map(|(term, reading, written)| Matched {
                name: Name {
                    term: (*term).into(),
                    reading: Some((*reading).into()).filter(|r: &String| !r.is_empty()),
                    ..Name::default()
                },
                written: (*written).into(),
                also: vec![],
                sure: true,
            })
            .collect();
        let people: BTreeSet<&str> = found.iter().map(|f| f.2).filter(|n| !n.starts_with("The ")).collect();
        let volumes = [Volume { title: "v".into(), parts: vec![text.into()] }];
        check(&mut all, &people, &volumes, into);
        all.into_iter().map(|m| (m.written, m.sure)).collect()
    }
    fn english(found: &[(&str, &str, &str)]) -> Vec<(String, bool)> {
        run(found, "", TargetLang::En)
    }
    fn is(s: &str, sure: bool) -> (String, bool) {
        (s.into(), sure)
    }

    #[test]
    fn a_surname_or_given_name_gets_the_word_that_sounds_like_it() {
        let found = [
            ("茅場", "かやば", "Kayaba Akihiko"),
            ("茅場晶彦", "かやば あきひこ", "Kayaba Akihiko"),
            // Found by searching, so without a reading. The full name tells.
            ("明日奈", "", "Yuuki Asuna"),
            ("結城明日奈", "ゆうきあすな", "Yuuki Asuna"),
            ("リュウノスケ", "", "Ryuunosuke Sato"),
            ("佐藤", "さとう", "Ryuunosuke Satō"),
            ("明瑞", "míngruì", "Zhou Mingrui"),
        ];
        let want = ["Kayaba", "Kayaba Akihiko", "Asuna", "Yuuki Asuna", "Ryuunosuke", "Satō", "Mingrui"];
        assert_eq!(english(&found), want.map(|w| is(w, true)));
    }

    #[test]
    fn a_short_name_that_cannot_be_placed_needs_a_person() {
        let found = [("朽木", "", "Rukia Kuchiki"), ("朽木ルキア", "", "Rukia Kuchiki")];
        assert_eq!(english(&found), [is("Rukia Kuchiki", false), is("Rukia Kuchiki", true)]);
        // Neither a full name nor something that is no person is touched.
        let found = [
            ("黒の剣士", "くろのけんし", "Black Swordsman"),
            ("軍", "ぐん", "The Army"),
            ("グリームアイズ", "", "the Gleameyes"),
            ("ザ・グリームアイズ", "", "the Gleameyes"),
        ];
        let want = ["Black Swordsman", "The Army", "the Gleameyes", "the Gleameyes"];
        assert_eq!(english(&found), want.map(|w| is(w, true)));
    }

    #[test]
    fn chinese_names_are_cut_where_the_volumes_cut_them() {
        let text = "战场原黑仪来了。战场原看着我。战场原不说话。战场上没有人。黑仪笑了。";
        let found =
            [("戦場ヶ原", "", "战场原黑仪"), ("ひたぎ", "", "战场原黑仪"), ("戦場ヶ原ひたぎ", "", "战场原黑仪")];
        let want = ["战场原", "黑仪", "战场原黑仪"].map(|w| is(w, true));
        assert_eq!(run(&found, text, TargetLang::ZhHans), want);
        let never = run(&found, "战场原黑仪来了。", TargetLang::ZhHans);
        assert_eq!(never, [is("战场原黑仪", false), is("战场原黑仪", false), is("战场原黑仪", true)]);
    }

    #[test]
    fn kana_become_latin_letters() {
        let names = ["きょうこ", "ジュン", "ちゃちゃ", "はっとり", "さとう", "シャルロット", "Kyōko"];
        assert_eq!(names.map(romanized), ["kyoko", "jun", "chacha", "hattori", "sato", "sharurotto", "kyoko"]);
    }
}
