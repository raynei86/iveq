//! Lines that appear in more than one passage, such as one character quoting
//! another, and whether they were translated alike.

use crate::{App, Fail, Open, books::blocking, find::folded};
use aho_corasick::AhoCorasick;
use iveq_store::{editor, repo};
use iveq_types::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Shorter lines are cries and nods.
const SHORTEST: usize = 4;
/// Up to here, a line has to be a whole quotation twice: as a part of other
/// sentences it is only a common phrase.
const SHORT: usize = 6;
/// A line found in more passages than this is something people always say.
const COMMON: usize = 8;
/// Notes on one passage.
const SHOWN: usize = 2;

pub(crate) struct Line {
    text: String,
    folded: String,
    /// Every passage with this line, in book order.
    places: Vec<String>,
}

/// Repeated lines by passage. The original never changes while a book is open.
pub(crate) type Repeats = HashMap<String, Vec<Line>>;

/// Quoted text with its depth: 0 for speech, more for a quotation inside it.
fn quotes(text: &str) -> Vec<(&str, usize)> {
    let (mut open, mut out): (Vec<(char, usize)>, _) = (vec![], vec![]);
    for (i, c) in text.char_indices() {
        let closing = match c {
            '「' => Some('」'),
            '『' => Some('』'),
            '“' => Some('”'),
            '«' => Some('»'),
            '《' => Some('》'),
            '"' if open.last().is_none_or(|o| o.0 != '"') => Some('"'),
            _ => None,
        };
        if let Some(close) = closing {
            open.push((close, i + c.len_utf8()));
        } else if let Some((_, start)) = open.pop_if(|o| o.0 == c) {
            out.push((&text[start..i], open.len()));
        }
    }
    out
}

/// Takes passages of the story in book order, as plain text.
pub(crate) fn index(passages: &[(String, String)]) -> Repeats {
    // Each line as it was first written, and how many passages quote it in full.
    let mut lines: BTreeMap<String, (&str, usize)> = BTreeMap::new();
    for (_, text) in passages {
        let mut mine: BTreeMap<String, &str> = quotes(text).into_iter().map(|(q, _)| (folded(q), q)).collect();
        if mine.is_empty() {
            mine.insert(folded(text), text);
        }
        for (key, line) in mine.into_iter().filter(|(k, _)| k.chars().count() >= SHORTEST) {
            lines.entry(key).or_insert((line, 0)).1 += 1;
        }
    }
    let lines: Vec<(String, &str)> = (lines.into_iter())
        .filter(|(key, (_, quoted))| *quoted > 1 || key.chars().count() >= SHORT)
        .map(|(key, (line, _))| (key, line))
        .collect();
    let mut places: Vec<Vec<usize>> = vec![vec![]; lines.len()];
    // One pass over the book for all lines together. Too many lines is no reason to fail.
    let Ok(search) = AhoCorasick::new(lines.iter().map(|l| &l.0)) else { return Repeats::new() };
    for (n, (_, text)) in passages.iter().enumerate() {
        for m in search.find_overlapping_iter(&folded(text)) {
            let list = &mut places[m.pattern().as_usize()];
            if list.last() != Some(&n) {
                list.push(n);
            }
        }
    }
    let mut out = Repeats::new();
    for ((key, line), list) in lines.iter().zip(&places) {
        if !(2..=COMMON).contains(&list.len()) {
            continue;
        }
        let places: Vec<String> = list.iter().map(|n| passages[*n].0.clone()).collect();
        for id in &places {
            let line = Line { text: line.trim().into(), folded: key.clone(), places: places.clone() };
            out.entry(id.clone()).or_default().push(line);
        }
    }
    for list in out.values_mut() {
        list.sort_by_key(|l| std::cmp::Reverse(l.folded.chars().count()));
        // A part of a line that is repeated just as often says nothing new.
        let mut kept: Vec<Line> = vec![];
        for l in list.drain(..) {
            if !kept.iter().any(|k| k.places == l.places && k.folded.contains(&l.folded)) {
                kept.push(l);
            }
        }
        kept.truncate(SHOWN);
        *list = kept;
    }
    out
}

/// How a passage translates one of its lines, if that can be told: the line is all
/// of it, or one of its quotations and the translation has equally many.
fn rendering(line: &str, source: &str, translation: &str) -> Option<String> {
    let speech = |text| quotes(text).into_iter().filter(|q| q.1 == 0).map(|q| folded(q.0)).collect::<Vec<_>>();
    let text = if folded(source) == line && speech(source).is_empty() {
        folded(translation)
    } else {
        let (from, to) = (speech(source), speech(translation));
        let at = from.iter().position(|q| q == line).filter(|_| from.len() == to.len())?;
        to[at].clone()
    };
    Some(text).filter(|t| !t.is_empty())
}

impl Open {
    fn repeated(&self) -> Result<&Repeats, Fail> {
        if let Some(r) = self.repeats.get() {
            return Ok(r);
        }
        // Titles appear again in the table of contents by nature.
        let story = |p: &repo::ParagraphRow| {
            !p.id.starts_with("ch00_") && matches!(p.kind, ParagraphKind::Body | ParagraphKind::ListItem)
        };
        let rows = self.store.read(editor::in_order)?;
        let passages: Vec<_> = rows.into_iter().filter(story).map(|p| (p.id, plain_text(&p.source_text))).collect();
        let found = index(&passages);
        Ok(self.repeats.get_or_init(|| found))
    }

    fn note_repeats(&self, parts: &mut [ChunkView]) -> Result<(), Fail> {
        let all = self.repeated()?;
        let wanted: BTreeSet<&String> = (parts.iter().flat_map(|k| &k.paragraphs))
            .filter_map(|p| all.get(&p.id))
            .flat_map(|lines| lines.iter().flat_map(|l| &l.places))
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let texts: HashMap<String, (String, Option<String>)> = self.store.read(|db| {
            (wanted.into_iter())
                .map(|id| {
                    let p = repo::find_paragraph(db, id)?;
                    Ok((p.id, (plain_text(&p.source_text), p.translated.as_deref().map(plain_text))))
                })
                .collect()
        })?;
        let said = |line: &Line, id: &String| {
            let (source, translation) = texts.get(id)?;
            rendering(&line.folded, source, translation.as_deref()?)
        };
        for p in parts.iter_mut().flat_map(|k| &mut k.paragraphs) {
            for l in all.get(&p.id).into_iter().flatten() {
                let mine = said(l, &p.id);
                let differs = mine.is_some()
                    && l.places.iter().filter_map(|id| said(l, id)).any(|other| Some(&other) != mine.as_ref());
                p.repeats.push(Repeat { line: l.text.clone(), others: l.places.len() as u32 - 1, differs });
            }
        }
        Ok(())
    }
}

impl App {
    pub(crate) async fn chapter_view(&self, id: String) -> Result<Vec<ChunkView>, Fail> {
        let open = self.current()?;
        blocking(move || {
            let mut parts = open.store.read(|db| editor::chapter_view(db, &id))?;
            open.note_repeats(&mut parts)?;
            Ok(parts)
        })
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(passages: &[&str]) -> Vec<Vec<(String, usize)>> {
        let list: Vec<_> = passages.iter().enumerate().map(|(i, t)| (i.to_string(), t.to_string())).collect();
        let all = index(&list);
        let lines = |i: usize| all.get(&i.to_string()).into_iter().flatten();
        (0..list.len()).map(|i| lines(i).map(|l| (l.text.clone(), l.places.len())).collect()).collect()
    }

    #[test]
    fn a_line_is_noted_wherever_someone_repeats_it() {
        let line = |n| vec![("必ず、戻る……".to_string(), n)];
        let all = found(&[
            "「必ず、戻る……」と朽木は言った。",
            "「あの人は『必ず戻る』って言ったのよ」",
            "雨が降っていた。",
            "必ず戻る、という言葉を思い出した。",
        ]);
        assert_eq!(all, [line(3), line(3), vec![], line(3)]);
        // A refrain without quotation marks.
        assert_eq!(found(&["桜の下で待っています。", "　桜の下で、待っています"])[1][0].1, 2);
    }

    #[test]
    fn common_phrases_and_fragments_stay_quiet() {
        assert!(found(&["「はい」", "「はい」"]).iter().all(Vec::is_empty), "too short");
        assert!(found(&["「ありがとう」"; 9]).iter().all(Vec::is_empty), "said all the time");
        assert!(found(&["「わかった」", "「それでやっとわかったよ」"]).iter().all(Vec::is_empty), "part of a sentence");
        let both = found(&["「雨は止まない。だから行こう」"; 2]);
        assert_eq!(both[0].len(), 1);
        let nested = "「『桜の下で待つ』と彼は確かに言った」";
        assert_eq!(found(&[nested, nested])[0].len(), 1, "one note for the whole line");
    }

    #[test]
    fn translations_are_compared_only_when_the_line_can_be_told_apart() {
        let said = |source, text| rendering(&folded("必ず戻る"), source, text);
        assert_eq!(said("「必ず戻る」と言った。", "“I’ll be back,” he said.").unwrap(), folded("I'll be back"));
        assert_eq!(
            said("「ああ」彼は頷く。「必ず戻る」", "\"Yes.\" He nodded. \"I will return.\"").unwrap(),
            "i will return"
        );
        assert_eq!(said("「必ず戻る」と言った。", "“I’ll be,” he said, “back.”"), None);
        assert_eq!(said("「彼は『必ず戻る』と」", "“He said ‘I’ll be back’.”"), None);
        assert_eq!(said("必ず戻る。", "He would return.").unwrap(), "he would return");
    }
}
