//! Readings that say something else than the words below them, such as 単独 read as
//! "solo". Printed novels in Chinese keep them; those that only tell how a word is
//! pronounced are dropped. The translation itself never changes here.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Outcome, Run, Stop, new_id},
    prompt::{RUBY, RubyInput, RubyItem, RubyReplies, RubyWord, parse_reply, ruby_schema},
};
use iveq_store::{
    Store, StoreError,
    annotations::{self, NewReading},
    repo::{self, ParagraphRow},
};
use iveq_types::*;

const BATCH: usize = 25;
const BATCH_TOKENS: u32 = 4_000;
const LONGEST: usize = 24;

/// Words with a reading that may add meaning. Hiragana nearly always tells only the
/// pronunciation: 3,553 of 3,615 readings in one novel.
pub fn candidates(p: &ParagraphRow) -> Vec<(&str, &str)> {
    let shown = matches!(
        p.kind,
        ParagraphKind::Body
            | ParagraphKind::Heading
            | ParagraphKind::ListItem
            | ParagraphKind::TableCell
            | ParagraphKind::Caption
            | ParagraphKind::Footnote
    );
    let mut out: Vec<(&str, &str)> = Vec::new();
    for t in p.token_map.values().filter(|_| shown) {
        let TokenDef::Ruby { base, reading, .. } = t else { continue };
        let kana = |c: char| matches!(c, '\u{3040}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}');
        let hiragana = reading.chars().any(|c| matches!(c, '\u{3041}'..='\u{309f}'));
        let says = reading.chars().any(char::is_alphanumeric) && !hiragana;
        // Kana above Latin letters or kana is pronunciation again.
        let spelled = !base.chars().any(crate::qa::is_han) && reading.chars().any(kana);
        if says && !spelled && !out.contains(&(base, reading)) {
            out.push((base, reading));
        }
    }
    out
}

/// Passages that still have readings to look at.
pub fn waiting(store: &Store) -> Result<Vec<ParagraphRow>, StoreError> {
    let book = store.read(repo::book)?;
    if (book.source_lang, book.target_lang) != (SourceLang::Ja, TargetLang::ZhHans) {
        return Ok(vec![]);
    }
    let mut rows = store.read(annotations::unchecked)?;
    rows.retain(|p| !candidates(p).is_empty());
    Ok(rows)
}

impl Engine {
    /// Looks for readings in a book that is already translated.
    pub async fn add_readings(&self) -> Result<Result<(), Outcome>, StoreError> {
        let work = async { find(self, &self.facts(None)?, None).await };
        match work.await {
            Ok(()) => Ok(Ok(())),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }
}

/// In one chapter, or in the whole book.
pub(crate) async fn find(e: &Engine, run: &Run, chapter: Option<&str>) -> Result<(), Stop> {
    let mut rows = waiting(&e.store)?;
    rows.retain(|p| chapter.is_none_or(|c| p.id.split("_p").next() == Some(c)));
    let mut rows = rows.as_slice();
    while !rows.is_empty() {
        let mut size = 0;
        let fits = |p: &&ParagraphRow| {
            size += estimate_tokens(&p.source_text) + estimate_tokens(p.translated.as_deref().unwrap_or_default());
            size <= BATCH_TOKENS
        };
        let n = rows.iter().take(BATCH).take_while(fits).count().max(1);
        let (batch, rest) = rows.split_at(n);
        ask(e, run, batch).await?;
        rows = rest;
    }
    Ok(())
}

async fn ask(e: &Engine, run: &Run, rows: &[ParagraphRow]) -> Result<(), Stop> {
    let paragraphs: Vec<RubyItem> = (rows.iter())
        .map(|p| RubyItem {
            id: p.id.clone(),
            source: plain_text(&p.source_text),
            translation: plain_text(p.translated.as_deref().unwrap_or_default()),
            readings: (candidates(p).into_iter().zip(1..))
                .map(|((base, reading), n)| RubyWord { n, base: base.into(), reading: reading.into() })
                .collect(),
        })
        .collect();
    let count: usize = paragraphs.iter().map(|p| p.readings.len()).sum();
    let input = RubyInput { paragraphs };
    let schema = ("readings", ruby_schema());
    let output = 500 + 80 * count as u32;
    let reply = e.call(run, Stage::Extractor, None, &new_id("ruby"), RUBY, &input, output, schema).await?;
    // Without a usable answer the passages wait for the next run.
    let Some(reply) = reply.ok().and_then(|r| parse_reply::<RubyReplies>(&r.text)) else { return Ok(()) };
    let found: Vec<NewReading> = (reply.readings.into_iter())
        .filter_map(|r| {
            let p = rows.iter().find(|p| p.id == r.paragraph_id)?;
            let source = candidates(p).get((r.n as usize).checked_sub(1)?)?.0.to_string();
            let (words, reading) = (bare(&r.words?), bare(&r.reading?));
            let text = p.translated.as_deref()?;
            let fits = usable(&words, &reading) && !said(text, &reading) && find_words(text, &words).is_some();
            fits.then_some(NewReading { paragraph: p.id.clone(), source, words, reading })
        })
        .collect();
    let checked: Vec<(String, u32)> = rows.iter().map(|p| (p.id.clone(), p.revision)).collect();
    Ok(e.store.write(move |tx| annotations::save(tx, &checked, &found)).await?)
}

/// Without the brackets or quotes that stand around a term.
fn bare(s: &str) -> String {
    s.trim_matches(|c: char| !c.is_alphanumeric()).to_string()
}

/// When the passage says it already, it is no second meaning, or a mix-up.
fn said(text: &str, reading: &str) -> bool {
    plain_text(text).to_lowercase().contains(&reading.to_lowercase())
}

/// Short, in the script of the book, and not the same thing twice.
pub fn usable(words: &str, reading: &str) -> bool {
    let kana = |c: char| matches!(c, '\u{3041}'..='\u{30fa}' | '\u{ff66}'..='\u{ff9d}');
    let same = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    // 圆盾 above 小圆盾 tells a reader nothing.
    let synonym = reading.chars().any(|c| crate::qa::is_han(c) && words.contains(c));
    !synonym
        && !same(words).is_empty()
        && !same(reading).is_empty()
        && same(words) != same(reading)
        && words.chars().count() <= LONGEST
        && reading.chars().count() <= LONGEST
        && !reading.contains(kana)
        && !reading.contains(['\n', '[', ']'])
}

#[cfg(test)]
mod tests {
    use super::usable;

    #[test]
    fn only_short_readings_that_add_something_are_used() {
        assert!(usable("单人", "Solo") && usable("杀人", "PK"));
        assert!(!usable("圆盾", "小圆盾") && usable("世界", "游戏"));
        assert!(super::said("公会《[[TAG_01]]泰坦[[/TAG_01]]之手》", "泰坦之手") && !super::said("公会", "Guild"));
        assert_eq!(super::bare("《转移》"), "转移");
        assert!(!usable("PK", "pk") && !usable("单人", "ソロ") && !usable("单人", " ") && !usable("", "Solo"));
        assert!(!usable("单人", &"长".repeat(30)));
    }
}
