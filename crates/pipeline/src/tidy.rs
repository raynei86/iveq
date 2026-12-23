//! Punctuation and layout that code can set right without asking the model again
//! (design 3.10).

use iveq_types::{Piece, TargetLang, pieces, plain_text};

const QUOTES: &[char] = &['"', '“', '”', '„', '«', '»', '「', '」', '『', '』', '《', '》', '〈', '〉', '\'', '‘', '’'];

/// `text` with the target language's quotation marks, those of a spoken line put back
/// if they were lost, and an indent only where the book has one.
pub(crate) fn tidy(target: TargetLang, source: &str, text: &str) -> String {
    let marks = match target {
        TargetLang::En => ["\"", "\"", "'", "'"],
        TargetLang::ZhHans => ["“", "”", "‘", "’"],
    };
    let mut out = String::with_capacity(text.len());
    for c in strip_indent(text).chars() {
        match "「」『』".chars().position(|q| q == c) {
            Some(i) => out.push_str(marks[i]),
            None => out.push(c),
        }
    }
    if is_speech(source) {
        let plain = plain_text(&out);
        let plain = plain.trim();
        // With a mark on one side only, the sentence may have been built differently.
        if !plain.is_empty() && !plain.starts_with(QUOTES) && !plain.ends_with(QUOTES) {
            out = format!("{}{}{}", marks[0], out.trim(), marks[1]);
        }
    }
    match target {
        // Indents are part of the text in Japanese and Chinese books only.
        TargetLang::En => out,
        TargetLang::ZhHans => indent(source) + &out,
    }
}

/// Text without words, such as `「………」`, is copied rather than translated.
pub(crate) fn without_words(target: TargetLang, source: &str) -> String {
    let text = tidy(target, source, source);
    if target == TargetLang::ZhHans {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut dots = false;
    for c in text.chars() {
        match c {
            '…' if dots => {}
            '…' => out.push_str("..."),
            '！' => out.push('!'),
            '？' => out.push('?'),
            c => out.push(c),
        }
        dots = c == '…';
    }
    out
}

/// One line of speech and nothing else.
fn is_speech(source: &str) -> bool {
    let s = source.trim();
    s.starts_with('「') && s.ends_with('」') && s.matches('「').count() == 1 && s.matches('」').count() == 1
}

fn indent(source: &str) -> String {
    plain_text(source).chars().take_while(|c| *c == '\u{3000}').collect()
}

/// Spaces before the first word go, also behind formatting markers.
fn strip_indent(text: &str) -> String {
    let mut at = 0;
    let mut out = String::with_capacity(text.len());
    for p in pieces(text) {
        let Piece::Text(t) = p else {
            // Markers are copied below, together with the text after them.
            continue;
        };
        let start = t.as_ptr() as usize - text.as_ptr() as usize;
        out.push_str(&text[at..start]);
        let rest = t.trim_start();
        at = start + t.len() - rest.len();
        if !rest.is_empty() {
            break;
        }
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use TargetLang::{En, ZhHans};

    #[test]
    fn quotation_marks_fit_the_language_and_lost_ones_come_back() {
        assert_eq!(tidy(En, "「待て」", "Wait."), "\"Wait.\"");
        assert_eq!(tidy(ZhHans, "「待て」", "等等。"), "“等等。”");
        assert_eq!(
            tidy(En, "「[[TAG_01]]待て[[/TAG_01]]」", "[[TAG_01]]Wait.[[/TAG_01]]"),
            "\"[[TAG_01]]Wait.[[/TAG_01]]\""
        );
        assert_eq!(tidy(ZhHans, "「『猿の手』だ」", "「是『猴爪』。」"), "“是‘猴爪’。”");
        for fine in ["“Wait.”", "\"Wait,\" he said.", "'Wait.'"] {
            assert_eq!(tidy(En, "「待て」", fine), fine);
        }
        // Two lines, a title in a list, and narration are not one line of speech.
        for source in ["「待て」「はい」", "「蟹」『雑誌』", "待て。", "と「彼」は"] {
            assert_eq!(tidy(En, source, "Wait."), "Wait.");
        }
    }

    #[test]
    fn indents_follow_the_book() {
        assert_eq!(tidy(ZhHans, "　彼は来た。", "他来了。"), "　他来了。");
        assert_eq!(tidy(ZhHans, "　彼は来た。", "　　他来了。"), "　他来了。");
        assert_eq!(tidy(ZhHans, "彼は来た。", "　他来了。"), "他来了。");
        assert_eq!(tidy(ZhHans, "[[TAG_01]]　彼[[/TAG_01]]", "[[TAG_01]]　他[[/TAG_01]]"), "　[[TAG_01]]他[[/TAG_01]]");
        assert_eq!(tidy(En, "　彼は来た。", "　He came.　Then"), "He came.　Then");
        assert_eq!(tidy(En, "[[TAG_01/]]　彼", "[[TAG_01/]] He"), "[[TAG_01/]]He");
        assert_eq!(tidy(En, "[[TAG_01/]]", "[[TAG_01/]]"), "[[TAG_01/]]");
    }

    #[test]
    fn silence_is_written_in_the_target_language() {
        assert_eq!(without_words(En, "　「………………」"), "\"...\"");
        assert_eq!(without_words(En, "「……！？」"), "\"...!?\"");
        assert_eq!(without_words(ZhHans, "「…………」"), "“…………”");
        assert_eq!(without_words(En, "＊　＊　＊"), "＊　＊　＊");
        assert_eq!(without_words(En, "[[TAG_01]]2024[[/TAG_01]]"), "[[TAG_01]]2024[[/TAG_01]]");
    }
}
