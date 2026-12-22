//! Grouping paragraphs into requests, and estimating their size.

use iveq_types::plain_text;

pub const TARGET_TOKENS: u32 = 1500;
const MAX_FACTOR: f32 = 1.6;
const MAX_PARAGRAPHS: usize = 40;

/// A provider-neutral guess: about one token per CJK character and one per 3.5
/// other characters. It leans high, which is the safe direction.
pub fn estimate_tokens(text: &str) -> u32 {
    let (mut wide, mut narrow) = (0u32, 0u32);
    for c in text.chars() {
        if c >= '\u{1100}' { wide += 1 } else { narrow += 1 }
    }
    wide + (narrow as f32 / 3.5).ceil() as u32
}

/// `***`, `◇◇◇` and similar lines that separate scenes.
pub fn is_scene_break(source: &str) -> bool {
    let t = plain_text(source);
    !t.trim().is_empty() && !t.chars().any(char::is_alphanumeric)
}

/// Splits paragraph sizes into consecutive groups without dividing a paragraph.
/// Input is (id, source text); a scene break ends a group that is half full.
pub fn group(paragraphs: &[(String, String)], target: u32) -> Vec<Vec<String>> {
    let limit = (target as f32 * MAX_FACTOR) as u32;
    let (mut out, mut current, mut size) = (Vec::new(), Vec::new(), 0);
    for (id, source) in paragraphs {
        let n = estimate_tokens(source);
        let full = size >= target || size + n > limit || current.len() >= MAX_PARAGRAPHS;
        if !current.is_empty() && (full || (size * 2 >= target && is_scene_break(source))) {
            out.push(std::mem::take(&mut current));
            size = 0;
        }
        current.push(id.clone());
        size += n;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(sizes: &[usize]) -> Vec<(String, String)> {
        sizes
            .iter()
            .enumerate()
            .map(|(i, n)| (i.to_string(), if *n == 0 { "◇◇◇".into() } else { "あ".repeat(*n) }))
            .collect()
    }

    #[test]
    fn keeps_order_and_never_splits_a_paragraph() {
        let ps = p(&[700, 700, 700, 5000, 10, 10]);
        let g = group(&ps, 1500);
        assert_eq!(g.concat(), ps.iter().map(|p| p.0.clone()).collect::<Vec<_>>());
        assert_eq!(g.iter().map(Vec::len).collect::<Vec<_>>(), [3, 1, 2]);
    }

    #[test]
    fn prefers_scene_breaks_and_caps_paragraph_count() {
        assert_eq!(group(&p(&[900, 0, 300]), 1500).len(), 2);
        assert_eq!(group(&p(&[1; 90]), 1500).iter().map(Vec::len).collect::<Vec<_>>(), [40, 40, 10]);
    }
}
