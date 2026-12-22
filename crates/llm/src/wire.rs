//! How tokens are spelled when talking to a model.
//!
//! Books store `[[TAG_01]]…[[/TAG_01]]`. Models close XML-style pairs more
//! reliably, so requests may use `<t1>…</t1>` instead. The conversion is exact in
//! both directions, and validation always runs on the stored form.

use iveq_types::{Piece, pieces};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wire {
    Stored,
    Xml,
}

impl Wire {
    pub fn encode(self, text: &str) -> String {
        if self == Wire::Stored {
            return text.into();
        }
        pieces(text)
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t.into(),
                Piece::Open(id) => format!("<t{}>", short(id)),
                Piece::Close(id) => format!("</t{}>", short(id)),
                Piece::Void(id) => format!("<t{}/>", short(id)),
            })
            .collect()
    }

    pub fn decode(self, text: &str) -> String {
        if self == Wire::Stored {
            return text.into();
        }
        let (mut out, mut rest) = (String::with_capacity(text.len() * 2), text);
        while let Some(i) = rest.find('<') {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            match tag_at(rest) {
                Some((token, len)) => {
                    out.push_str(&token);
                    rest = &rest[len..];
                }
                None => {
                    out.push('<');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }

    /// Text that already contains something like `<t1>` cannot use the XML form.
    pub fn safe_for(texts: &[&str]) -> Wire {
        let clash = |t: &&str| t.match_indices('<').any(|(i, _)| tag_at(&t[i..]).is_some());
        if texts.iter().any(clash) { Wire::Stored } else { Wire::Xml }
    }
}

fn short(id: &str) -> &str {
    id.strip_prefix('0').unwrap_or(id)
}

fn tag_at(s: &str) -> Option<(String, usize)> {
    let body = s.strip_prefix('<')?;
    let (closing, body) = body.strip_prefix('/').map_or((false, body), |b| (true, b));
    let body = body.strip_prefix('t')?;
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 || digits > 4 {
        return None;
    }
    let (id, tail) = body.split_at(digits);
    let head = 2 + usize::from(closing) + digits;
    let id = format!("{id:0>2}");
    if closing {
        return tail.starts_with('>').then(|| (format!("[[/TAG_{id}]]"), head + 1));
    }
    for (end, void) in [("/>", true), (" />", true), (">", false)] {
        if tail.starts_with(end) {
            return Some((format!("[[TAG_{id}{}]]", if void { "/" } else { "" }), head + end.len()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_exactly_both_ways() {
        let s = "a < b [[TAG_01]]x[[TAG_12/]][[/TAG_01]] [[TAG_100/]] <i> [[TAG_1]]";
        let w = Wire::Xml.encode(s);
        assert_eq!(w, "a < b <t1>x<t12/></t1> <t100/> <i> [[TAG_1]]");
        assert_eq!(Wire::Xml.decode(&w), s);
    }

    #[test]
    fn clashing_book_text_falls_back() {
        assert_eq!(Wire::safe_for(&["a<b", "<table>"]), Wire::Xml);
        assert_eq!(Wire::safe_for(&["ok", "see <t1> here"]), Wire::Stored);
    }
}
