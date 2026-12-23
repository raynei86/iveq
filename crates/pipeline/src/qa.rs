//! Checks that need no LLM (design section 3.10).

use iveq_types::{SourceLang, TargetLang, TokenIssue, plain_text};

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Missing,
    Tokens(Vec<TokenIssue>),
    /// `mostly` means the paragraph is essentially still untranslated.
    SourceScript {
        sample: String,
        mostly: bool,
    },
    /// Japanese or traditional forms in a Simplified Chinese text.
    Characters {
        sample: String,
    },
    Length {
        ratio: f32,
    },
    /// The book writes this name differently.
    Name {
        found: String,
        source: String,
        written: String,
    },
}

impl Problem {
    /// Soft problems still leave a readable text; hard ones cannot be exported.
    pub fn is_hard(&self) -> bool {
        matches!(self, Problem::Missing | Problem::Tokens(_) | Problem::SourceScript { mostly: true, .. })
    }

    pub fn category(&self) -> &'static str {
        match self {
            Problem::Missing => "all_paragraphs_present",
            Problem::Tokens(_) => "tokens_valid",
            Problem::SourceScript { .. } | Problem::Characters { .. } => "no_source_script_leak",
            Problem::Length { .. } => "length_ratio_ok",
            Problem::Name { .. } => "names_consistent",
        }
    }

    /// Wording for both the retry prompt and the Editor view.
    pub fn explain(&self) -> String {
        match self {
            Problem::Missing => "This paragraph was missing from the reply.".into(),
            Problem::Tokens(issues) => {
                let list: Vec<String> = issues
                    .iter()
                    .map(|i| match i {
                        TokenIssue::Missing { token } => format!("marker {token} is missing"),
                        TokenIssue::Duplicate { token } => format!("marker {token} appears more than once"),
                        TokenIssue::Unknown { token } => format!("marker {token} does not belong here or has the wrong form"),
                        TokenIssue::Unbalanced { token } => format!("marker {token} is not opened and closed correctly"),
                        TokenIssue::WrongParent { token } => format!("marker {token} moved into or out of another marker"),
                    })
                    .collect();
                format!("Formatting markers are wrong: {}.", list.join("; "))
            }
            Problem::SourceScript { sample, .. } => format!("The text still contains untranslated source text: {sample}"),
            Problem::Characters { sample } => format!("These characters are not Simplified Chinese: {sample}. Use the simplified forms."),
            Problem::Name { found, source, written } => format!("The name “{found}” looks wrong: elsewhere the book writes {source} as “{written}”."),
            Problem::Length { ratio } if *ratio < 1.0 => "The translation looks far too short; something is probably missing.".into(),
            Problem::Length { .. } => "The translation looks far too long or too short for this paragraph; check for missing or invented text.".into(),
        }
    }
}

fn is_source_letter(c: char) -> bool {
    matches!(c,
        '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}' | '\u{ac00}'..='\u{d7a3}' | '\u{1100}'..='\u{11ff}' | '\u{ff66}'..='\u{ff9d}')
}

pub(crate) fn is_han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

/// Letters that show a passage was left in the source language. Chinese shares its
/// characters with Japanese, so there only kana and Korean letters are proof.
fn is_leftover(c: char, target: TargetLang) -> bool {
    is_source_letter(c) && (target == TargetLang::En || !is_han(c)) || target == TargetLang::ZhHans && c == '々'
}

/// Not in the GB2312 character set, but right in Simplified Chinese: rarer words, and
/// characters of names that have no simplified form.
const ALSO_SIMPLIFIED: &str = "啰喆堃镕玥珺犇祎囧瞭咲澪瑠柊槙璃凪辻峠雫榊畑畠栃笹鴫樫椛麿栂";

/// GB2312 holds nearly every simplified character and no traditional or Japanese one.
fn is_other_form(c: char) -> bool {
    let mut buffer = [0; 4];
    let (bytes, _, unknown) = encoding_rs::GBK.encode(c.encode_utf8(&mut buffer));
    let basic = !unknown && matches!(bytes[..], [0xb0..=0xf7, 0xa1..=0xfe]);
    is_han(c) && !basic && !ALSO_SIMPLIFIED.contains(c)
}

/// Whether a Chinese text is written in traditional characters. A simplified one
/// has only a few of them, in names and quotations.
pub(crate) fn is_traditional(text: &str) -> bool {
    let (mut han, mut other) = (0, 0);
    for c in text.chars().filter(|c| is_han(*c)) {
        han += 1;
        other += usize::from(is_other_form(c));
    }
    other * 10 > han
}

/// True when there is nothing for a translator to do, such as `＊＊＊` or `2024`.
pub fn needs_no_translation(source: &str) -> bool {
    !plain_text(source).chars().any(is_source_letter)
}

/// English characters per source character. Measured medians were 2.65 (Japanese),
/// 4.2 (Chinese) and 2.3 (Korean); the limits sit well outside the 5-95% range.
fn length_range(lang: SourceLang, target: TargetLang) -> (f32, f32) {
    match (lang, target) {
        (SourceLang::Ja, TargetLang::En) => (1.4, 5.5),
        (SourceLang::Zh, TargetLang::En) => (2.2, 8.0),
        (SourceLang::Ko, TargetLang::En) => (1.2, 5.0),
        // Measured on one story each: Japanese 0.60-0.90, Korean 0.63-1.07.
        (_, TargetLang::ZhHans) => (0.4, 1.5),
    }
}

/// Checks one paragraph whose tokens are already known to be valid.
pub fn check_text(lang: SourceLang, target: TargetLang, source: &str, text: &str, allowed: &[String]) -> Vec<Problem> {
    let (src, mut out) = (plain_text(source), plain_text(text));
    let mut problems = Vec::new();
    let length = out.chars().count() as f32;
    for a in allowed.iter().filter(|a| a.chars().any(is_source_letter)) {
        out = out.replace(a.as_str(), "");
    }
    let leaked = out.chars().filter(|c| is_leftover(*c, target)).count();
    if leaked > 0 {
        let letters = out.chars().filter(|c| c.is_alphabetic()).count();
        let sample = out.chars().filter(|c| is_leftover(*c, target)).take(20).collect();
        problems.push(Problem::SourceScript { sample, mostly: leaked * 3 > letters });
    }
    if target == TargetLang::ZhHans && leaked == 0 {
        problems.extend(chinese(&src, &out));
    }
    let n = src.chars().filter(|c| !c.is_whitespace()).count();
    if n >= 40 {
        let ratio = length / n as f32;
        let (low, high) = length_range(lang, target);
        if !(low..=high).contains(&ratio) {
            problems.push(Problem::Length { ratio });
        }
    }
    problems
}

fn chinese(src: &str, out: &str) -> Option<Problem> {
    let han = out.chars().filter(|c| is_han(*c)).count();
    // A line of this length without any kana may be real Chinese, so it stays soft.
    if han >= COPIED_CHARS && src.trim() == out.trim() {
        let sample = out.chars().take(20).collect();
        return Some(Problem::SourceScript { sample, mostly: false });
    }
    let mut other: Vec<char> = out.chars().filter(|c| is_other_form(*c)).collect();
    let copied = other.iter().any(|c| src.contains(*c));
    let many = other.len() >= 3 && other.len() * 20 > han;
    other.sort_unstable();
    other.dedup();
    (copied || many).then(|| Problem::Characters { sample: other.into_iter().take(20).collect() })
}

/// Shorter ones, such as a name or 第一章, are often the same in both languages.
const COPIED_CHARS: usize = 8;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftover_source_text_is_found_unless_allowed() {
        let c = |t: &str, a: &[String]| check_text(SourceLang::Ja, TargetLang::En, "短い文。", t, a);
        assert_eq!(c("He said 待て.", &[]), [Problem::SourceScript { sample: "待て".into(), mostly: false }]);
        assert!(c("他说等一下。", &[])[0].is_hard());
        assert!(c("The 気 flowed.", &["気".into()]).is_empty());
        assert!(c("“Wait…” —he said、", &[]).is_empty());
    }

    #[test]
    fn length_is_checked_only_for_longer_paragraphs() {
        let long = "あ".repeat(100);
        assert!(matches!(
            check_text(SourceLang::Ja, TargetLang::En, &long, "Too short.", &[])[..],
            [Problem::Length { .. }]
        ));
        assert!(check_text(SourceLang::Ja, TargetLang::En, &long, &"word ".repeat(53), &[]).is_empty());
        assert!(check_text(SourceLang::Ja, TargetLang::En, "うん。", "Yeah, I suppose that is so.", &[]).is_empty());
    }

    #[test]
    fn chinese_text_is_not_mistaken_for_the_source() {
        let c = |s: &str, t: &str| check_text(SourceLang::Ja, TargetLang::ZhHans, s, t, &[]);
        assert_eq!(c("黒崎は門の下で待っていた。", "黑崎在门下等着。"), []);
        assert_eq!(c("了解。", "了解。"), []);
        assert_eq!(c("小鳥遊咲と榊と栂", "小鸟游咲和榊和栂，啰啰嗦嗦"), []);
        assert!(c("黒崎は待っていた。", "黒崎は待っていた。")[0].is_hard());
        assert_eq!(c("黒崎は待っていた。", "黒崎等着。"), [Problem::Characters { sample: "黒".into() }]);
        assert_eq!(c("佐々木だ。", "是佐々木。"), [Problem::SourceScript { sample: "々".into(), mostly: false }]);
        assert!(matches!(c("彼は待っていた。", "他們還在門下等著。")[..], [Problem::Characters { .. }]));
        let copied = "大日本帝国陸軍第三師団司令部";
        assert_eq!(c(copied, copied)[0].category(), "no_source_script_leak");
        let long = "あ".repeat(100);
        assert_eq!(c(&long, &"他".repeat(70)), []);
        assert!(matches!(c(&long, "太短了。")[..], [Problem::Length { .. }]));
        let ko = |t: &str| check_text(SourceLang::Ko, TargetLang::ZhHans, "김첨지는 웃었다.", t, &[]);
        assert_eq!(ko("金佥知笑了。"), []);
        assert!(ko("김첨지 笑了。").len() == 1);
    }

    #[test]
    fn symbols_numbers_and_english_are_left_alone() {
        assert!(needs_no_translation("[[TAG_01]]＊　＊　＊[[/TAG_01]]"));
        assert!(needs_no_translation("Copyright 2020 A. Writer"));
        assert!(!needs_no_translation("第1章"));
    }
}
