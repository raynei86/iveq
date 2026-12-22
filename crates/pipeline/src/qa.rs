//! Checks that need no LLM (design section 3.10).

use iveq_types::{SourceLang, TokenIssue, plain_text};

#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    Missing,
    Tokens(Vec<TokenIssue>),
    /// `mostly` means the paragraph is essentially still untranslated.
    SourceScript {
        sample: String,
        mostly: bool,
    },
    Length {
        ratio: f32,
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
            Problem::SourceScript { .. } => "no_source_script_leak",
            Problem::Length { .. } => "length_ratio_ok",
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

/// True when there is nothing for a translator to do, such as `＊＊＊` or `2024`.
pub fn needs_no_translation(source: &str) -> bool {
    !plain_text(source).chars().any(is_source_letter)
}

/// English characters per source character. Measured medians were 2.65 (Japanese),
/// 4.2 (Chinese) and 2.3 (Korean); the limits sit well outside the 5-95% range.
fn length_range(lang: SourceLang) -> (f32, f32) {
    match lang {
        SourceLang::Ja => (1.4, 5.5),
        SourceLang::Zh => (2.2, 8.0),
        SourceLang::Ko => (1.2, 5.0),
    }
}

/// Checks one paragraph whose tokens are already known to be valid.
pub fn check_text(lang: SourceLang, source: &str, text: &str, allowed: &[String]) -> Vec<Problem> {
    let (src, mut out) = (plain_text(source), plain_text(text));
    let mut problems = Vec::new();
    let length = out.chars().count() as f32;
    for a in allowed.iter().filter(|a| a.chars().any(is_source_letter)) {
        out = out.replace(a.as_str(), "");
    }
    let leaked = out.chars().filter(|c| is_source_letter(*c)).count();
    if leaked > 0 {
        let letters = out.chars().filter(|c| c.is_alphabetic()).count();
        let sample = out.chars().filter(|c| is_source_letter(*c)).take(20).collect();
        problems.push(Problem::SourceScript { sample, mostly: leaked * 3 > letters });
    }
    let n = src.chars().filter(|c| !c.is_whitespace()).count();
    if n >= 40 {
        let ratio = length / n as f32;
        let (low, high) = length_range(lang);
        if !(low..=high).contains(&ratio) {
            problems.push(Problem::Length { ratio });
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftover_source_text_is_found_unless_allowed() {
        let c = |t: &str, a: &[String]| check_text(SourceLang::Ja, "短い文。", t, a);
        assert_eq!(c("He said 待て.", &[]), [Problem::SourceScript { sample: "待て".into(), mostly: false }]);
        assert!(c("他说等一下。", &[])[0].is_hard());
        assert!(c("The 気 flowed.", &["気".into()]).is_empty());
        assert!(c("“Wait…” —he said、", &[]).is_empty());
    }

    #[test]
    fn length_is_checked_only_for_longer_paragraphs() {
        let long = "あ".repeat(100);
        assert!(matches!(check_text(SourceLang::Ja, &long, "Too short.", &[])[..], [Problem::Length { .. }]));
        assert!(check_text(SourceLang::Ja, &long, &"word ".repeat(53), &[]).is_empty());
        assert!(check_text(SourceLang::Ja, "うん。", "Yeah, I suppose that is so.", &[]).is_empty());
    }

    #[test]
    fn symbols_numbers_and_english_are_left_alone() {
        assert!(needs_no_translation("[[TAG_01]]＊　＊　＊[[/TAG_01]]"));
        assert!(needs_no_translation("Copyright 2020 A. Writer"));
        assert!(!needs_no_translation("第1章"));
    }
}
