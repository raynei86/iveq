//! Which chapters of a file a book already has, and what changed in them.

use similar::{Algorithm, DiffTag, capture_diff_slices};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Known {
    New,
    /// Position of the matching chapter in the book.
    Same(usize),
    Changed(usize),
    /// Among chapters the book has, but like none of them.
    Unplaced,
}

/// Lines this short are scene breaks and cries that every chapter shares.
const TELLING_CHARS: usize = 5;

fn telling(chapter: &[String]) -> impl Iterator<Item = &String> {
    chapter.iter().filter(|p| p.chars().count() >= TELLING_CHARS)
}

fn squeeze(chapter: &[String]) -> impl Iterator<Item = String> {
    // Files from different sources differ in spacing without being different.
    chapter.iter().map(|p| p.chars().filter(|c| !c.is_whitespace()).collect())
}

/// Chapters are given as lists of plain paragraphs, in reading order.
pub fn compare(book: &[Vec<String>], file: &[Vec<String>]) -> Vec<Known> {
    let book: Vec<Vec<String>> = book.iter().map(|c| squeeze(c).collect()).collect();
    let file: Vec<Vec<String>> = file.iter().map(|c| squeeze(c).collect()).collect();
    let mut lines: HashMap<&str, Vec<usize>> = HashMap::new();
    for (n, c) in book.iter().enumerate() {
        for p in telling(c) {
            let list = lines.entry(p).or_default();
            if list.last() != Some(&n) {
                list.push(n);
            }
        }
    }
    let mut out: Vec<Known> = (file.iter())
        .map(|c| {
            let mut votes: HashMap<usize, usize> = HashMap::new();
            for n in telling(c).filter_map(|p| lines.get(p.as_str())).flatten() {
                *votes.entry(*n).or_default() += 1;
            }
            let same = votes.keys().copied().filter(|n| book[*n] == *c).min();
            // The earlier chapter wins a tie, so the answer never varies.
            let best = votes.into_iter().max_by_key(|(n, v)| (*v, std::cmp::Reverse(*n)));
            match (same, best) {
                (Some(n), _) => Known::Same(n),
                (None, Some((n, v))) if v * 4 >= telling(c).count() + telling(&book[n]).count() => Known::Changed(n),
                _ => Known::New,
            }
        })
        .collect();
    // New chapters follow the known ones. A copyright page that every volume
    // repeats must not pull a whole volume to the known side, so length counts.
    let weight = |i: usize| file[i].iter().map(|p| p.chars().count() as i64).sum::<i64>().max(1);
    let (mut sum, mut best, mut split) = (0, 0, 0);
    for (i, k) in out.iter().enumerate() {
        sum += if *k == Known::New { -weight(i) } else { weight(i) };
        if sum > best {
            (best, split) = (sum, i + 1);
        }
    }
    for k in &mut out[..split] {
        if *k == Known::New {
            *k = Known::Unplaced;
        }
    }
    out
}

/// A piece of a paragraph, and whether the other side lacks it.
pub type Pieces = Vec<(String, bool)>;

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// This many paragraphs are the same.
    Same(usize),
    /// One paragraph on each side; `None` where a side has none.
    Differs(Option<Pieces>, Option<Pieces>),
}

pub fn diff(old: &[String], new: &[String]) -> Vec<Row> {
    let mut out = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, old, new) {
        if op.tag() == DiffTag::Equal {
            out.push(Row::Same(op.old_range().len()));
            continue;
        }
        let (a, b) = (&old[op.old_range()], &new[op.new_range()]);
        for i in 0..a.len().max(b.len()) {
            out.push(match (a.get(i), b.get(i)) {
                (Some(a), Some(b)) => {
                    let (a, b) = letters(a, b);
                    Row::Differs(Some(a), Some(b))
                }
                (a, b) => Row::Differs(a.map(|t| vec![(t.clone(), true)]), b.map(|t| vec![(t.clone(), true)])),
            });
        }
    }
    out
}

fn letters(old: &str, new: &str) -> (Pieces, Pieces) {
    let (a, b): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (mut left, mut right): (Pieces, Pieces) = (vec![], vec![]);
    let mut same = 0;
    for op in capture_diff_slices(Algorithm::Myers, &a, &b) {
        let differs = op.tag() != DiffTag::Equal;
        if !differs {
            same += op.old_range().len();
        }
        for (side, text) in [(&mut left, &a[op.old_range()]), (&mut right, &b[op.new_range()])] {
            if !text.is_empty() {
                side.push((text.iter().collect(), differs));
            }
        }
    }
    // Paragraphs with little in common are easier to read as a whole.
    if same * 3 < a.len().max(b.len()) {
        return (vec![(old.into(), true)], vec![(new.into(), true)]);
    }
    (left, right)
}
