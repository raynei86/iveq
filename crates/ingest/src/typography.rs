//! Punctuation as printed books have it. Works on text with formatting markers, so
//! that quotes match across them. Only the exported file changes, not the saved text.

use iveq_types::{ChineseQuotes, Piece, TokenDef, TokenMap, pieces};

/// Text without its markers, and where each marker belongs.
struct Line {
    chars: Vec<char>,
    /// Markers and the number of characters before them.
    markers: Vec<(usize, String)>,
}

/// Stands for a picture or formula: not a space, not a letter.
const OBJECT: char = '\u{fffc}';

impl Line {
    fn new(text: &str, map: &TokenMap) -> Self {
        let mut l = Line { chars: Vec::new(), markers: Vec::new() };
        for p in pieces(text) {
            match p {
                Piece::Text(t) => l.chars.extend(t.chars()),
                Piece::Open(id) => l.markers.push((l.chars.len(), format!("[[TAG_{id}]]"))),
                Piece::Close(id) => l.markers.push((l.chars.len(), format!("[[/TAG_{id}]]"))),
                Piece::Void(id) => {
                    l.markers.push((l.chars.len(), format!("[[TAG_{id}/]]")));
                    match map.get(id) {
                        Some(TokenDef::Void { label, .. }) if label == "line break" => l.chars.push('\n'),
                        // The number of a note does not come between a word and its quote.
                        Some(TokenDef::Void { label, .. }) if label == "note" || label == "hidden" => {}
                        _ => l.chars.push(OBJECT),
                    }
                }
            }
        }
        l
    }

    /// `new[i]` replaces character `i`.
    fn write(&self, new: &[String]) -> String {
        let mut out = String::new();
        let mut markers = self.markers.iter().peekable();
        for i in 0..=self.chars.len() {
            while let Some((_, m)) = markers.next_if(|m| m.0 == i) {
                out.push_str(m);
            }
            // The stand-ins for markers were never text.
            if i < new.len() && !matches!(self.chars[i], OBJECT | '\n') {
                out.push_str(&new[i]);
            } else if i < new.len() && !self.markers.iter().any(|m| m.0 == i) {
                out.push(self.chars[i]);
            }
        }
        out
    }
}

/// Without spaces before the first word, also behind formatting markers.
pub fn without_indent(text: &str) -> String {
    let line = Line::new(text, &TokenMap::new());
    let start = line.chars.iter().take_while(|c| c.is_whitespace()).count();
    let keep = |(i, c): (usize, &char)| if i < start { String::new() } else { c.to_string() };
    line.write(&line.chars.iter().enumerate().map(keep).collect::<Vec<_>>())
}

pub fn english(text: &str, map: &TokenMap) -> String {
    let line = Line::new(text, map);
    // A line of signs is a decoration, not prose.
    if !line.chars.iter().any(|c| c.is_alphanumeric() || matches!(c, '…' | '.' | '「' | '」' | '"')) {
        return text.to_string();
    }
    // Full-width letters and signs first, one for one.
    let c: Vec<char> = (line.chars.iter())
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5d}' => char::from_u32(*c as u32 - 0xfee0).unwrap_or(*c),
            '\u{3000}' => ' ',
            c => *c,
        })
        .collect();
    let mut out: Vec<String> = c.iter().map(char::to_string).collect();
    dots(&c, &mut out);
    dashes(&c, &mut out);
    quotes(&c, &mut out);
    line.write(&out)
}

fn dots(c: &[char], out: &mut [String]) {
    let mut i = 0;
    while i < c.len() {
        let mut end = i;
        let (mut points, mut signs) = (0, 0);
        while end < c.len() {
            match c[end] {
                '.' => points += 1,
                '…' | '⋯' => signs += 1,
                // ". . ." is one sign, but "Mr. A. B." is not.
                ' ' if points > 0 && end + 1 < c.len() && c[end - 1] == '.' && c[end + 1] == '.' => {}
                _ => break,
            }
            end += 1;
        }
        if signs > 0 || points >= 3 {
            // Four points are a full stop and an ellipsis.
            out[i] = if signs == 0 && points == 4 && i > 0 && c[i - 1].is_alphanumeric() { ".…" } else { "…" }.into();
            out[i + 1..end].iter_mut().for_each(String::clear);
        }
        i = end.max(i + 1);
    }
}

fn dashes(c: &[char], out: &mut [String]) {
    let long = |x: char| matches!(x, '—' | '―' | '─');
    let mut i = 0;
    while i < c.len() {
        let end = i + c[i..].iter().take_while(|x| long(**x) || matches!(x, '-' | '–')).count();
        if end == i {
            i += 1;
            continue;
        }
        let run = &c[i..end];
        let spaced = i > 1 && c[i - 1] == ' ' && c.get(end) == Some(&' ');
        let around = |f: fn(&char) -> bool| i > 1 && f(&c[i - 2]) && c.get(end + 1).is_some_and(f);
        let dash = run.iter().any(|x| long(*x))
            || (run.len() == 2 || run.len() == 3) && run.iter().all(|x| *x == '-')
            || run == ['–'] && spaced && !around(char::is_ascii_digit);
        if dash {
            out[i] = "—".into();
            out[i + 1..end].iter_mut().for_each(String::clear);
            // A dash that starts a line, as before a signature, keeps its space.
            if i > 0 && c[..i].iter().any(|x| x.is_alphanumeric()) {
                if c[i - 1] == ' ' {
                    out[i - 1].clear();
                }
                if c.get(end) == Some(&' ') {
                    out[end].clear();
                }
            }
        }
        i = end;
    }
}

/// Words that start with a left-out letter, where the mark is not a quote.
const CUT: &[&str] = &[
    "em", "til", "till", "cause", "tis", "twas", "twere", "twill", "bout", "round", "n", "cuz", "kay", "ere", "nother",
    "sup", "scuse",
];

fn quotes(c: &[char], out: &mut [String]) {
    let mut open: Vec<char> = Vec::new();
    // The last character written, with straight marks already turned into real ones.
    let mut before = ' ';
    for i in 0..c.len() {
        let next = c.get(i + 1).copied().unwrap_or(' ');
        let starts = before.is_whitespace() || matches!(before, '(' | '[' | '{' | '“' | '‘' | '/' | OBJECT);
        let dash = matches!(before, '—' | '–' | '-' | '―' | '─');
        let left = !next.is_whitespace() && (starts || dash && (next.is_alphanumeric() || matches!(next, '\'' | '…')));
        let new = match c[i] {
            '"' if before.is_ascii_digit() && !open.contains(&'“') => '″',
            // A mark with spaces on both sides belongs to whatever is open.
            '"' if left || starts && !open.contains(&'“') => '“',
            '"' => '”',
            '\'' => {
                let word: String = c[i + 1..].iter().take_while(|x| x.is_alphabetic()).collect();
                let cut = CUT.contains(&word.to_lowercase().as_str()) && (word == "n" || !closes_later(&c[i + 1..]));
                if left && !next.is_ascii_digit() && !cut { '‘' } else { '’' }
            }
            '「' => '“',
            '」' => '”',
            '『' if open.contains(&'“') => '‘',
            '『' => '“',
            '』' if open.last() == Some(&'‘') => '’',
            '』' => '”',
            other => other,
        };
        match new {
            '“' | '‘' => open.push(new),
            '”' => while open.pop().is_some_and(|q| q != '“') {},
            '’' if open.last() == Some(&'‘') && !next.is_alphanumeric() => {
                open.pop();
            }
            _ => {}
        }
        if new != c[i] {
            out[i] = new.to_string();
        }
        before = new;
    }
}

/// Whether the next single mark that is no apostrophe ends a quote opened here.
fn closes_later(rest: &[char]) -> bool {
    let end = rest.iter().position(|c| *c == '"').unwrap_or(rest.len());
    let between = |i: usize| rest.get(i + 1).is_some_and(|n| n.is_alphanumeric());
    let next = (1..end).find(|i| rest[*i] == '\'' && !(between(*i) && rest[i - 1].is_alphanumeric()));
    next.is_some_and(|i| !rest[i - 1].is_whitespace())
}

/// Quotation marks of Chinese text in the form the person chose, and digits and Latin
/// letters in their normal width.
pub fn chinese(text: &str, map: &TokenMap, style: ChineseQuotes) -> String {
    let line = Line::new(text, map);
    let c = &line.chars;
    let mut open = false;
    let latin = |x: Option<&char>| x.is_some_and(char::is_ascii_alphanumeric);
    let out: Vec<String> = (0..c.len())
        .map(|i| {
            let mark = match c[i] {
                '"' => {
                    open = !open;
                    if open { 0 } else { 1 }
                }
                '“' | '「' => 0,
                '”' | '」' => 1,
                '‘' | '『' => 2,
                // The same sign is an apostrophe inside foreign words.
                '’' if i > 0 && latin(c.get(i - 1)) && latin(c.get(i + 1)) => return "’".into(),
                '’' | '』' => 3,
                x @ ('０'..='９' | 'Ａ'..='Ｚ' | 'ａ'..='ｚ') => {
                    return char::from_u32(x as u32 - 0xfee0).unwrap_or(x).to_string();
                }
                x => return x.to_string(),
            };
            let marks = match style {
                ChineseQuotes::Corner => ["「", "」", "『", "』"],
                ChineseQuotes::Curly => ["“", "”", "‘", "’"],
            };
            marks[mark].into()
        })
        .collect();
    line.write(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(s: &str) -> String {
        english(s, &TokenMap::new())
    }

    #[test]
    fn quotes_curl_the_right_way() {
        for (from, to) in [
            (r#""Wait," he said. "Don't go.""#, "“Wait,” he said. “Don’t go.”"),
            (r#""She said 'no.'""#, "“She said ‘no.’”"),
            (r#"'"Yes," he said.'"#, "‘“Yes,” he said.’"),
            (r#""I—" She stopped."#, "“I—” She stopped."),
            (r#"He—"wait"—left."#, "He—“wait”—left."),
            (r#"Get 'em, 'til the '90s, rock 'n' roll"#, "Get ’em, ’til the ’90s, rock ’n’ roll"),
            (r#"the dogs' bowl, Araragi's"#, "the dogs’ bowl, Araragi’s"),
            (r#"("Hm.")"#, "(“Hm.”)"),
            ("“Already ‘fine,’” it’s", "“Already ‘fine,’” it’s"),
            ("「………」", "“…”"),
            ("「『A』だ」 『B』", "“‘A’だ” “B”"),
            (r#"5'10" tall"#, "5’10″ tall"),
            (r#""...What?""#, "“…What?”"),
            (r#""'Round here' is a name.""#, "“‘Round here’ is a name.”"),
        ] {
            assert_eq!(en(from), to);
        }
    }

    #[test]
    fn dashes_and_dots_have_one_form() {
        for (from, to) in [
            ("our third year — yet I", "our third year—yet I"),
            ("so——and―― then -- no", "so—and—then—no"),
            ("a well-known one-to-one", "a well-known one-to-one"),
            ("1–2, 3 – 4, and – well – yes", "1–2, 3 – 4, and—well—yes"),
            ("— Anonymous", "— Anonymous"),
            ("Well... I… see……", "Well… I… see…"),
            ("The end....", "The end.…"),
            ("No. . . . Yes", "No.… Yes"),
            ("Mr. A. B. Smith", "Mr. A. B. Smith"),
            ("００１　Ｃａｆｅ！", "001 Cafe!"),
            ("＊　＊　＊", "＊　＊　＊"),
            ("――――", "――――"),
        ] {
            assert_eq!(en(from), to);
        }
    }

    #[test]
    fn markers_do_not_break_a_quote() {
        let void = |label: &str| TokenDef::Void { raw: "<x/>".into(), label: label.into() };
        let map: TokenMap = [
            ("02".to_string(), void("line break")),
            ("03".to_string(), void("note")),
            ("04".to_string(), void("image")),
        ]
        .into();
        for (from, to) in [
            (r#""[[TAG_01]]Wait[[/TAG_01]]," he"#, "“[[TAG_01]]Wait[[/TAG_01]],” he"),
            (r#"[[TAG_01]]"Wait."[[/TAG_01]]"#, "[[TAG_01]]“Wait.”[[/TAG_01]]"),
            (r#"No.[[TAG_02/]]"Yes.""#, "No.[[TAG_02/]]“Yes.”"),
            (r#""No.[[TAG_03/]]" He"#, "“No.[[TAG_03/]]” He"),
            (r#"so[[TAG_01]] — [[/TAG_01]]no"#, "so[[TAG_01]]—[[/TAG_01]]no"),
            (r#"[[TAG_04/]]A"#, "[[TAG_04/]]A"),
        ] {
            assert_eq!(english(from, &map), to);
        }
    }

    #[test]
    fn chinese_quotes_follow_the_choice() {
        let zh = |s: &str, q| chinese(s, &TokenMap::new(), q);
        let (curly, corner) = ("“是‘猴爪’。”It’s《书》", "「是『猴爪』。」It’s《书》");
        assert_eq!(zh(curly, ChineseQuotes::Corner), corner);
        assert_eq!(zh(corner, ChineseQuotes::Curly), curly);
        assert_eq!(zh(corner, ChineseQuotes::Corner), corner);
        assert_eq!(zh("００１　Ａ班！", ChineseQuotes::Corner), "001　A班！");
        assert_eq!(zh("\"好\"", ChineseQuotes::Corner), "「好」");
        assert_eq!(zh("[[TAG_01]]“好”[[/TAG_01]]", ChineseQuotes::Corner), "[[TAG_01]]「好」[[/TAG_01]]");
    }
}
