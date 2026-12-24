//! Carries names, story and voice over from earlier volumes that exist only in
//! translation. Runs before the first chapter is translated.
//!
//! The model reads, lists and compares. Code decides what is believable: a name must
//! really occur in the text it is said to come from, and nothing is approved here.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Run, StageModel, Stop, new_id},
    lore::{is_hangul, is_self_reference, normalize},
    prompt::{default_style, parse_reply},
    qa::{is_han, is_traditional},
    series_prompt::{
        self as prompts, EarlierName, GuessReply, MatchReply, ReadReply, RecapReply, ScanReply, VoiceReply,
        guess_schema, match_schema, read_schema, recap_schema, scan_schema, voice_schema,
    },
};
use iveq_ingest::book::Book;
use iveq_store::{
    Store, StoreError, repo,
    series::{self, Volume},
};
use iveq_types::*;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
use tokio::task::JoinSet;

/// Characters of an earlier volume read at once, and of the sample of its voice.
/// Chinese says about the same with a third of the characters.
fn sizes(into: TargetLang) -> (usize, usize) {
    match into {
        TargetLang::En => (24_000, 9_000),
        TargetLang::ZhHans => (9_000, 3_000),
    }
}
/// Characters of the original scanned at once.
const SCAN_CHARS: usize = 7_000;
const GUESS_AT_ONCE: usize = 80;
const MATCH_AT_ONCE: usize = 45;
/// Room for the list of earlier names in each matching request.
const NAMES_TOKENS: u32 = 9_000;
/// Shorter files are not a volume of a novel.
const MIN_CHARS: usize = 500;
const PASSAGE_CHARS: usize = 600;

/// Why a file cannot serve as an earlier volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfit {
    OtherLanguage,
    Traditional,
    Short,
}

/// Prepares an imported book in the language that the new volume is translated into.
pub fn volume(book: &Book, into: TargetLang) -> Result<Volume, Unfit> {
    let expected = match into {
        TargetLang::En => None,
        TargetLang::ZhHans => Some(SourceLang::Zh),
    };
    if book.guessed_lang != expected {
        return Err(Unfit::OtherLanguage);
    }
    let texts: Vec<String> = (book.chapters.iter().flat_map(|c| &c.paragraphs))
        .map(|p| even_quotes(plain_text(&p.block.source_text).trim(), into))
        .filter(|t| !t.is_empty())
        .collect();
    // Its names could not be used in a simplified text.
    if into == TargetLang::ZhHans && is_traditional(&texts.concat()) {
        return Err(Unfit::Traditional);
    }
    let chars: usize = texts.iter().map(|t| t.chars().count()).sum();
    if chars < MIN_CHARS {
        return Err(Unfit::Short);
    }
    Ok(Volume { title: book.title.clone(), parts: split(&texts, sizes(into).0) })
}

/// The quotation marks that translations are stored with, so a sample of the voice
/// does not teach others.
fn even_quotes(text: &str, into: TargetLang) -> String {
    match into {
        TargetLang::En => text.replace(['’', '‘'], "'").replace(['“', '”'], "\""),
        TargetLang::ZhHans => text.replace('「', "“").replace('」', "”").replace('『', "‘").replace('』', "’"),
    }
}

/// Sets which volumes came before this book. They are read when the next run starts.
pub async fn set_volumes(store: &Store, volumes: Vec<Volume>) -> Result<(), StoreError> {
    store.write(move |tx| series::set_volumes(tx, &volumes)).await
}

/// Joins paragraphs into parts of about this size, without dividing one.
fn split(paragraphs: &[String], limit: usize) -> Vec<String> {
    let (mut out, mut size) = (vec![String::new()], 0);
    for p in paragraphs {
        let n = p.chars().count();
        if size > 0 && size + n > limit {
            out.push(String::new());
            size = 0;
        }
        let part = out.last_mut().expect("never empty");
        if size > 0 {
            part.push('\n');
        }
        part.push_str(p);
        size += n;
    }
    out
}

pub(crate) async fn prepare(e: &Engine, run: &Arc<Run>) -> Result<(), Stop> {
    let (volumes, rows, known, info) =
        e.store.read(|db| Ok((series::volumes(db)?, repo::all_paragraphs(db)?, repo::lore(db)?, repo::book(db)?)))?;
    let originals: Vec<String> = rows.iter().map(|p| plain_text(&p.source_text)).collect();
    let scans = split(&originals, SCAN_CHARS);
    let reads: usize = volumes.iter().map(|v| v.parts.len()).sum();
    // The number of comparisons is only known later, so they count as one step.
    let progress = Progress { e, total: (reads + volumes.len() + scans.len() + 3) as u32 };

    let into = info.target_lang;
    let (earlier, recap) = read(e, run, into, &volumes, &progress).await?;
    let voice = voice(e, run, into, &volumes).await?;
    let reads = reads + volumes.len();
    progress.at(reads + 1);
    let names = scan(e, run, into, scans, reads + 1, &progress).await?;
    let names = search(e, run, into, &earlier, names, &originals).await?;
    progress.at(progress.total as usize - 1);
    let found = compare(e, run, into, &volumes, &earlier, names).await?;

    let entries = proposals(&rows, &known, &volumes, &earlier, found);
    let policy_pause = e.settings.pause_after_first_chapter && !entries.is_empty();
    let job = run.job.clone().filter(|_| policy_pause);
    let lang = info.source_lang;
    let pending = e
        .store
        .write(move |tx| {
            series::finish(tx, &entries, recap.as_deref())?;
            let mut style = info.style.unwrap_or_else(|| default_style(lang, into));
            if let Some((voice, passages)) = voice.filter(|_| style.voice.is_none()) {
                (style.voice, style.passages) = (Some(voice), passages);
                repo::set_style(tx, &style)?;
            }
            if let Some(job) = &job {
                // Same transaction, so a crash here cannot skip the review.
                repo::set_job(tx, job, JobState::Paused, Some(PauseReason::SeriesReview), None)?;
            }
            Ok(repo::lore(tx)?.iter().filter(|l| l.status == LoreStatus::PendingReview).count() as u32)
        })
        .await?;
    progress.at(progress.total as usize);
    e.emit(AppEvent::SummaryChanged { chapter_id: chapter_id(0) });
    e.emit(AppEvent::LoreChanged { pending_count: pending });
    if policy_pause { Err(Stop::Pause(PauseReason::SeriesReview, None)) } else { Ok(()) }
}

struct Progress<'a> {
    e: &'a Engine,
    total: u32,
}

impl Progress<'_> {
    fn at(&self, done: usize) {
        self.e.emit(AppEvent::SeriesProgress { done: (done as u32).min(self.total), total: self.total });
    }
}

struct Request {
    key: String,
    system: String,
    input: Value,
    output_tokens: u32,
    schema: (&'static str, Value),
    thinking: bool,
}

/// One saved step. `None` means the model gave no usable answer; the book can still
/// be translated without it, so that is saved too.
async fn ask<T: DeserializeOwned + Serialize>(e: &Engine, run: &Run, r: Request) -> Result<Option<T>, Stop> {
    let bad = |e: serde_json::Error| Stop::Store(StoreError::Corrupt(e.to_string()));
    if let Some(saved) = e.store.read(|db| series::step(db, &r.key))? {
        return serde_json::from_value(saved).map_err(bad);
    }
    let mut with: StageModel = e.settings.extractor.clone();
    if r.thinking {
        (with.thinking, with.temperature) = (true, None);
    }
    let attempt = new_id("ser");
    let mut answer = None;
    for _ in 0..3 {
        let sent = e.call_with(
            run,
            &with,
            Stage::Extractor,
            None,
            &attempt,
            &r.system,
            &r.input,
            r.output_tokens,
            r.schema.clone(),
        );
        match sent.await? {
            Ok(reply) => answer = parse_reply::<T>(&reply.text),
            Err(_) => break,
        }
        if answer.is_some() {
            break;
        }
    }
    let saved = serde_json::to_value(&answer).map_err(bad)?;
    e.store.write(move |tx| series::save_step(tx, &r.key, &saved)).await?;
    Ok(answer)
}

/// Several steps at once. Answers come back in the order of the requests.
async fn ask_all<T: DeserializeOwned + Serialize + Send + 'static>(
    e: &Engine,
    run: &Arc<Run>,
    requests: Vec<Request>,
    mut done: impl FnMut(usize),
) -> Result<Vec<Option<T>>, Stop> {
    let mut out: Vec<Option<T>> = requests.iter().map(|_| None).collect();
    let mut waiting = requests.into_iter().enumerate();
    let mut running = JoinSet::new();
    let mut finished = 0;
    loop {
        while running.len() < e.settings.reviews_at_once.max(1)
            && let Some((i, r)) = waiting.next()
        {
            let (e, run) = (e.clone(), run.clone());
            running.spawn(async move { ask::<T>(&e, &run, r).await.map(|a| (i, a)) });
        }
        match running.join_next().await {
            None => return Ok(out),
            Some(Ok(r)) => {
                let (i, answer) = r?;
                out[i] = answer;
                finished += 1;
                done(finished);
            }
            Some(Err(e)) => std::panic::resume_unwind(e.into_panic()),
        }
    }
}

// ---------------------------------------------------------------- the earlier volumes

/// The names in the earlier volumes, and the story they tell.
async fn read(
    e: &Engine,
    run: &Run,
    into: TargetLang,
    volumes: &[Volume],
    progress: &Progress<'_>,
) -> Result<(Vec<EarlierName>, Option<String>), Stop> {
    let mut names: BTreeMap<String, EarlierName> = BTreeMap::new();
    let (mut story, mut done) = (None::<String>, 0);
    for (v, volume) in volumes.iter().enumerate() {
        let mut events: Vec<String> = vec![];
        for (n, part) in volume.parts.iter().enumerate() {
            progress.at(done);
            // Only names in this part, so the list stays short in a long series.
            let known: Vec<Value> = (names.values())
                .filter(|k| part.contains(&k.name))
                .map(|k| json!({"name": k.name, "about": k.about}))
                .collect();
            let request = Request {
                key: format!("read:{v}:{n}"),
                system: prompts::read(into).into(),
                input: json!({"known": known, "just_before": events.last(), "text": part}),
                output_tokens: 7000,
                schema: ("series_read", read_schema()),
                thinking: false,
            };
            done += 1;
            let Some(reply) = ask::<ReadReply>(e, run, request).await? else { continue };
            for mut k in reply.entries {
                k.name = even_quotes(k.name.trim().trim_matches(BRACKETS), into);
                // A name the text does not contain was made up.
                if !k.name.is_empty() && uses(&part.to_lowercase(), &k.name.to_lowercase()) > 0 {
                    names.insert(k.name.clone(), k);
                }
            }
            events.extend(Some(reply.part_summary).filter(|s| !s.trim().is_empty()));
        }
        progress.at(done);
        done += 1;
        if events.is_empty() {
            continue;
        }
        // Merging is a step of its own: asked to do both, models forget the beginning.
        let request = Request {
            key: format!("recap:{v}"),
            system: prompts::recap(into).into(),
            input: json!({"earlier": story, "volume": events}),
            output_tokens: 2500,
            schema: ("series_recap", recap_schema()),
            thinking: false,
        };
        let recap = ask::<RecapReply>(e, run, request).await?.map(|r| r.story_so_far.trim().to_string());
        story = recap.filter(|s| !s.is_empty()).or(story);
    }
    Ok((tidy(names.into_values().collect(), volumes, into), story))
}

/// Marks around a name that are not part of it.
const BRACKETS: [char; 13] = ['«', '»', '"', '“', '”', '「', '」', '『', '』', '《', '》', '〈', '〉'];

/// How often a name stands by itself in a text. Chinese has no spaces, so there
/// every place counts.
pub(crate) fn uses(text: &str, name: &str) -> u32 {
    let joins = |edge: Option<char>, next: Option<char>| {
        next.is_some_and(|n| n.is_alphanumeric() && !is_han(n)) && !edge.is_some_and(is_han)
    };
    let free = |(at, m): &(usize, &str)| {
        !joins(name.chars().next(), text[..*at].chars().next_back())
            && !joins(name.chars().next_back(), text[at + m.len()..].chars().next())
    };
    if name.is_empty() { 0 } else { text.match_indices(name).filter(free).count() as u32 }
}

/// Drops misspelled versions of common names, and ordinary words used in passing.
fn tidy(names: Vec<EarlierName>, volumes: &[Volume], into: TargetLang) -> Vec<EarlierName> {
    let all: String = volumes.iter().flat_map(|v| &v.parts).map(|p| p.clone() + "\n").collect();
    let lower = all.to_lowercase();
    let counted: Vec<(EarlierName, u32)> = (names.into_iter())
        .map(|k| {
            let n = uses(&all, &k.name).max(uses(&lower, &k.name.to_lowercase()).min(1));
            (k, n)
        })
        .collect();
    // One character more or less makes another Chinese name, so none counts as a slip.
    let typo = |k: &EarlierName, n: u32| {
        into == TargetLang::En
            && k.name.chars().count() > 5
            && !k.name.chars().any(|c| c.is_ascii_digit())
            && counted.iter().any(|(o, m)| o.name != k.name && n * 5 <= *m && distance(&k.name, &o.name) <= 2)
    };
    // Chinese has no capital letters to tell a name by, only what the model says it is.
    let ordinary = |k: &EarlierName| match into {
        TargetLang::En => !k.name.chars().any(char::is_uppercase),
        TargetLang::ZhHans => k.kind == "term",
    };
    let passing = |k: &EarlierName, n: u32| n < 3 && ordinary(k);
    let mut kept: Vec<(EarlierName, u32)> =
        counted.iter().filter(|(k, n)| !typo(k, *n) && !passing(k, *n)).cloned().collect();
    kept.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
    kept.into_iter().map(|(k, _)| k).collect()
}

/// Letters to change, add or drop to turn one word into the other.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut next = vec![i + 1];
        for (j, y) in b.iter().enumerate() {
            next.push((next[j] + 1).min(row[j + 1] + 1).min(row[j] + usize::from(x != *y)));
        }
        row = next;
    }
    row[b.len()]
}

async fn voice(
    e: &Engine,
    run: &Run,
    into: TargetLang,
    volumes: &[Volume],
) -> Result<Option<(String, Vec<String>)>, Stop> {
    // The middle of the latest volume is neither a title page nor an afterword.
    let Some(part) = volumes.last().and_then(|v| v.parts.get(v.parts.len() / 2)) else { return Ok(None) };
    let mut size = 0;
    let sample: Vec<(String, &str)> = (part.lines())
        .take_while(|l| {
            size += l.chars().count();
            size <= sizes(into).1
        })
        .enumerate()
        .map(|(i, l)| (format!("p{}", i + 1), l))
        .collect();
    let paragraphs: Vec<Value> = sample.iter().map(|(id, text)| json!({"id": id, "text": text})).collect();
    let request = Request {
        key: "voice".into(),
        system: prompts::voice(into).into(),
        input: json!({"paragraphs": paragraphs}),
        output_tokens: 600,
        schema: ("series_voice", voice_schema()),
        thinking: false,
    };
    let reply = ask::<VoiceReply>(e, run, request).await?.filter(|r| !r.voice.trim().is_empty());
    Ok(reply.map(|r| {
        let passages = (r.passages.iter().take(2))
            .filter_map(|id| sample.iter().find(|s| s.0 == *id))
            .map(|(_, text)| text.chars().take(PASSAGE_CHARS).collect())
            .collect();
        (r.voice.trim().into(), passages)
    }))
}

// ---------------------------------------------------------------- the new volume

#[derive(Debug, Clone, Default)]
pub(crate) struct Name {
    pub term: String,
    pub reading: Option<String>,
    pub kind: String,
    pub about: Vec<String>,
}

async fn scan(
    e: &Engine,
    run: &Arc<Run>,
    into: TargetLang,
    parts: Vec<String>,
    before: usize,
    progress: &Progress<'_>,
) -> Result<Vec<Name>, Stop> {
    let system = prompts::scan(run.lang, into);
    let requests = (parts.iter().enumerate())
        .map(|(n, text)| Request {
            key: format!("scan:{n}"),
            system: system.clone(),
            input: json!({"text": text}),
            output_tokens: 6000,
            schema: ("series_scan", scan_schema()),
            thinking: false,
        })
        .collect();
    let replies = ask_all::<ScanReply>(e, run, requests, |n| progress.at(before + n)).await?;
    let mut names: Vec<Name> = Vec::new();
    for (text, reply) in parts.iter().zip(replies) {
        let text = normalize(text);
        for n in reply.into_iter().flat_map(|r| r.names) {
            let term = bare(&n.term, run.lang, into);
            let key = normalize(&term);
            if key.is_empty() || !text.contains(&key) {
                continue;
            }
            let at = names.iter().position(|o| normalize(&o.term) == key).unwrap_or_else(|| {
                names.push(Name { term, reading: n.reading, kind: n.kind, about: vec![] });
                names.len() - 1
            });
            if !n.about.is_empty() && names[at].about.len() < 3 {
                names[at].about.push(n.about);
            }
        }
    }
    Ok(names)
}

/// Without brackets, and without a Japanese honorific at the end.
fn bare(term: &str, lang: SourceLang, into: TargetLang) -> String {
    let t = term.trim().trim_matches(['《', '》', '「', '」', '『', '』', '<', '>']);
    let titles: &[&str] = match (lang, into) {
        (SourceLang::Ja, TargetLang::En) => &["さん", "くん", "君", "様", "氏"],
        // The model matches 朽木先輩 to 朽木, and that entry would drop the title from the text.
        (SourceLang::Ja, TargetLang::ZhHans) => &["さん", "くん", "君", "様", "氏", "先輩", "先生"],
        _ => &[],
    };
    let cut = titles.iter().find_map(|h| t.strip_suffix(h)).filter(|s| !s.is_empty());
    cut.unwrap_or(t).into()
}

/// A scan overlooks short and common-looking names. So the model also guesses how
/// each earlier name was written, and guesses that are in the text are added.
async fn search(
    e: &Engine,
    run: &Arc<Run>,
    into: TargetLang,
    earlier: &[EarlierName],
    mut names: Vec<Name>,
    originals: &[String],
) -> Result<Vec<Name>, Stop> {
    let system = prompts::guess(run.lang, into);
    let requests = (earlier.chunks(GUESS_AT_ONCE).enumerate())
        .map(|(n, some)| {
            let list: Vec<Value> = some.iter().map(|k| json!({"name": k.name, "about": k.about})).collect();
            Request {
                key: format!("guess:{n}"),
                system: system.clone(),
                input: json!({"names": list}),
                output_tokens: 9000,
                schema: ("series_guess", guess_schema()),
                thinking: false,
            }
        })
        .collect();
    let replies = ask_all::<GuessReply>(e, run, requests, |_| {}).await?;
    let texts: Vec<String> = originals.iter().map(|t| normalize(t)).collect();
    let mut seen: BTreeSet<String> = names.iter().map(|n| normalize(&n.term)).collect();
    for spelling in replies.into_iter().flatten().flat_map(|r| r.names).flat_map(|g| g.spellings) {
        let term = bare(&spelling, run.lang, into);
        let key = normalize(&term);
        if worth_searching(&key) && !seen.contains(&key) && texts.iter().any(|t| stands_alone(&key, t)) {
            seen.insert(key);
            names.push(Name { term, ..Name::default() });
        }
    }
    Ok(names)
}

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '々')
}
fn is_katakana(c: char) -> bool {
    matches!(c, 'ァ'..='ヺ' | 'ー')
}

/// A single letter or syllable would be found everywhere; a single kanji may be a name.
fn worth_searching(term: &str) -> bool {
    let mut chars = term.chars();
    match (chars.next(), chars.next()) {
        (Some(only), None) => is_kanji(only),
        (Some(_), Some(_)) => !term.is_ascii(),
        _ => false,
    }
}

/// Whether the term occurs in the text and is not just a piece of a longer word.
fn stands_alone(term: &str, text: &str) -> bool {
    let (Some(first), Some(last)) = (term.chars().next(), term.chars().next_back()) else { return false };
    let single = term.chars().count() == 1;
    let joins = |edge: char, next: Option<char>| {
        next.is_some_and(|n| is_katakana(edge) && is_katakana(n) || single && is_kanji(n))
    };
    text.match_indices(term).any(|(at, m)| {
        let (before, after) = (text[..at].chars().next_back(), text[at + m.len()..].chars().next());
        // Korean particles attach on the right, so only the left side is checked.
        !(joins(first, before) || joins(last, after) || is_hangul(first) && before.is_some_and(is_hangul))
    })
}

// ---------------------------------------------------------------- comparing

pub(crate) struct Matched {
    pub name: Name,
    pub written: String,
    pub also: Vec<String>,
    pub sure: bool,
}

async fn compare(
    e: &Engine,
    run: &Arc<Run>,
    into: TargetLang,
    volumes: &[Volume],
    earlier: &[EarlierName],
    names: Vec<Name>,
) -> Result<Vec<Matched>, Stop> {
    let mut out = Vec::new();
    // Names in Latin letters stay as they are, so no model is needed.
    let same_letters = |n: &Name| {
        use unicode_normalization::UnicodeNormalization;
        let t: String = n.term.nfkc().collect();
        let known = t.is_ascii()
            && t.chars().filter(char::is_ascii_alphabetic).count() > 1
            && volumes.iter().flat_map(|v| &v.parts).any(|p| uses(p, &t) > 0);
        known.then_some(t)
    };
    let (fixed, open): (Vec<_>, Vec<_>) = names.into_iter().map(|n| (same_letters(&n), n)).partition(|n| n.0.is_some());
    out.extend(fixed.into_iter().filter_map(|(t, name)| Some(Matched { name, written: t?, also: vec![], sure: true })));
    if earlier.is_empty() || open.is_empty() {
        return Ok(out);
    }

    let originals: Vec<String> =
        e.store.read(repo::all_paragraphs)?.iter().map(|p| plain_text(&p.source_text)).collect();
    let list_before = earlier_names(earlier);
    let system = prompts::matching(run.lang, into);
    let open: Vec<Name> = open.into_iter().map(|n| n.1).collect();
    let requests = (open.chunks(MATCH_AT_ONCE).enumerate())
        .map(|(n, some)| {
            let list: Vec<Value> = (some.iter())
                .map(|n| {
                    json!({"term": n.term, "reading": n.reading, "about": n.about, "examples": examples(&n.term, &originals)})
                })
                .collect();
            Request {
                key: format!("match:{n}"),
                system: system.clone(),
                input: json!({"earlier_names": list_before, "new_names": list}),
                output_tokens: 6000,
                schema: ("series_match", match_schema(into)),
                // Without it, nicknames are often given for real names.
                thinking: true,
            }
        })
        .collect();
    let replies = ask_all::<MatchReply>(e, run, requests, |_| {}).await?;
    let listed = |s: &str| {
        let exact = earlier.iter().find(|k| k.name == s.trim());
        let same = exact.or_else(|| earlier.iter().find(|k| plain(&k.name) == plain(s))).map(|k| k.name.clone());
        same.or_else(|| short_form(s.trim(), earlier, volumes).filter(|_| into == TargetLang::ZhHans))
    };
    let mut open: BTreeMap<String, Name> = open.into_iter().map(|n| (normalize(&n.term), n)).collect();
    for f in replies.into_iter().flatten().flat_map(|r| r.matches) {
        // The first answer for a term counts; anything not on the lists is ignored.
        let Some(written) = f.name.as_deref().and_then(listed) else { continue };
        let Some(name) = open.remove(&normalize(f.term.trim())) else { continue };
        let also = f.also.iter().filter_map(|a| listed(a)).filter(|a| *a != written).collect();
        out.push(Matched { name, written, also, sure: f.certainty == "sure" });
    }
    let people: BTreeSet<&str> = earlier.iter().filter(|k| k.kind == "character").map(|k| k.name.as_str()).collect();
    crate::short_names::check(&mut out, &people, volumes, into);
    Ok(out)
}

/// A surname or given name of which only the full name was listed, if the volumes
/// also use it alone. In Chinese, the full name in its place would read badly.
fn short_form(s: &str, earlier: &[EarlierName], volumes: &[Volume]) -> Option<String> {
    let count = |name: &str| volumes.iter().flat_map(|v| &v.parts).map(|p| uses(p, name)).sum::<u32>();
    let full = full_name(s, earlier)?;
    (count(s) > count(&full.name)).then(|| s.into())
}

fn full_name<'a>(s: &str, earlier: &'a [EarlierName]) -> Option<&'a EarlierName> {
    earlier.iter().find(|k| !s.is_empty() && k.name != s && (k.name.starts_with(s) || k.name.ends_with(s)))
}

/// For comparing names: without case, a title or "the".
fn plain(s: &str) -> String {
    let s = s.trim().trim_matches(BRACKETS).replace(['’', '‘'], "'").to_lowercase();
    ["the ", "mr. ", "mrs. ", "ms. "].iter().find_map(|t| s.strip_prefix(t)).unwrap_or(&s).into()
}

/// The list sent with every comparison. When it gets long, the rarest names lose
/// their description first, and only then their place.
fn earlier_names(names: &[EarlierName]) -> Vec<Value> {
    let mut left = NAMES_TOKENS;
    let mut out = Vec::new();
    for k in names {
        let full = json!({"name": k.name, "same_as": k.same_as, "about": k.about});
        let short = json!({"name": k.name});
        let Some((v, cost)) =
            [full, short].into_iter().map(|v| (estimate_tokens(&v.to_string()), v)).find_map(|(n, v)| {
                // Keep room for the names still to come.
                let reserve = if v.get("about").is_some() { NAMES_TOKENS / 4 } else { 0 };
                (n + reserve <= left).then_some((v, n))
            })
        else {
            break;
        };
        left -= cost;
        out.push(v);
    }
    out
}

/// Up to two sentences that contain the name.
fn examples(term: &str, originals: &[String]) -> Vec<String> {
    (originals.iter().filter(|t| t.contains(term)))
        .flat_map(|t| t.split_inclusive(['。', '！', '？', '」', '”', '.', '!', '?']))
        .filter(|s| s.contains(term))
        .take(2)
        .map(|s| s.trim().chars().take(110).collect())
        .collect()
}

// ---------------------------------------------------------------- the result

/// Turns matches into glossary entries that wait for a person.
fn proposals(
    rows: &[repo::ParagraphRow],
    known: &[LoreEntry],
    volumes: &[Volume],
    earlier: &[EarlierName],
    found: Vec<Matched>,
) -> Vec<(LoreEntry, SeriesMatch)> {
    // Never a second entry for something a person or an earlier run already has.
    let taken: BTreeSet<String> =
        known.iter().flat_map(|l| std::iter::once(&l.source_term).chain(&l.aliases)).map(|t| normalize(t)).collect();
    let texts: Vec<(&str, String)> =
        rows.iter().map(|p| (p.id.as_str(), normalize(&plain_text(&p.source_text)))).collect();
    let mut out = Vec::new();
    for m in found {
        let term = normalize(&m.name.term);
        if taken.contains(&term) || is_self_reference(&m.name.term, &options(volumes, &m.written, &m.also)[0].name) {
            continue;
        }
        let options = options(volumes, &m.written, &m.also);
        let about = earlier.iter().find(|k| k.name == options[0].name).or_else(|| full_name(&options[0].name, earlier));
        let kind = [Some(&m.name.kind), about.map(|k| &k.kind)].into_iter().flatten().find_map(|k| k.parse().ok());
        let entry = LoreEntry {
            id: new_id("lore"),
            entry_type: kind.filter(|k| *k != LoreType::StyleRule).unwrap_or(LoreType::Term),
            source_term: m.name.term,
            target_term: Some(options[0].name.clone()),
            aliases: vec![],
            pronouns: about.and_then(|k| k.pronouns.clone()).filter(|p| !p.trim().is_empty()),
            speech_style: None,
            notes: about.map(|k| k.about.clone()).filter(|a| !a.trim().is_empty()),
            // A single character is only looked for when told so.
            match_mode: if term.chars().count() == 1 { MatchMode::Exact } else { MatchMode::Auto },
            status: LoreStatus::PendingReview,
            supersedes_id: None,
            origin: LoreOrigin::Prescan,
            evidence_paragraph_id: texts.iter().find(|t| t.1.contains(&term)).map(|t| t.0.into()),
            revision: 0,
        };
        let entry_id = entry.id.clone();
        out.push((entry, SeriesMatch { entry_id, sure: m.sure, options }));
    }
    out
}

/// Every translation of a name with its latest volume and how often that volume uses
/// it. The most used one of the latest volume comes first.
fn options(volumes: &[Volume], written: &str, also: &[String]) -> Vec<SeriesOption> {
    let count = |name: &str| {
        let in_volume = |v: &Volume| v.parts.iter().map(|p| uses(p, name)).sum::<u32>();
        let latest = volumes.iter().enumerate().rev().map(|(n, v)| (n as u32 + 1, in_volume(v))).find(|v| v.1 > 0);
        let (volume, uses) = latest.unwrap_or((volumes.len() as u32, 0));
        SeriesOption { name: name.into(), volume, uses }
    };
    let mut out = vec![count(written)];
    for a in also {
        if !out.iter().any(|o| o.name == *a) {
            out.push(count(a));
        }
    }
    // A full name and its short form are not two translations; keep the model's choice.
    let part_of = |a: &str, b: &str| plain(a).contains(&plain(b)) || plain(b).contains(&plain(a));
    if out[1..].iter().all(|o| !part_of(&o.name, written)) {
        out.sort_by_key(|o| std::cmp::Reverse((o.volume, o.uses)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn english(names: &[&str]) -> Vec<EarlierName> {
        names.iter().map(|n| EarlierName { name: (*n).into(), ..EarlierName::default() }).collect()
    }
    fn volumes(texts: &[&str]) -> Vec<Volume> {
        texts.iter().map(|t| Volume { title: "v".into(), parts: vec![(*t).into()] }).collect()
    }

    #[test]
    fn short_names_are_only_found_as_whole_words() {
        assert!(stands_alone("軍", "かつて軍の部隊が") && !stands_alone("軍", "将軍と軍団"));
        assert!(stands_alone("コル", "入手したコルのうち") && !stands_alone("コル", "プロトコルとコルク"));
        assert!(stands_alone("김첨지", "그날 김첨지는") && !stands_alone("첨지", "김첨지는"));
        assert!(worth_searching("軍") && worth_searching("コル"));
        assert!(!worth_searching("ひ") && !worth_searching("HP") && !worth_searching(""));
    }

    #[test]
    fn misspellings_and_ordinary_words_are_dropped() {
        let text = "Aincrad Aincrad Aincrad Aincrad Aincrad Aincard tea money 74th floor 75th floor";
        let v = volumes(&[&format!("{text} {}", "75th floor ".repeat(9))]);
        let kept = tidy(english(&["Aincrad", "Aincard", "tea money", "74th Floor", "75th Floor"]), &v, TargetLang::En);
        let mut names: Vec<&str> = kept.iter().map(|k| k.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["74th Floor", "75th Floor", "Aincrad"]);
    }

    #[test]
    fn chinese_names_need_neither_spaces_nor_capital_letters() {
        assert_eq!(uses("桐乃看着黑猫，黑猫也看着桐乃。", "黑猫"), 2);
        assert_eq!((uses("他登录SAO时，SAOX也在", "SAO"), uses("Anna and Ann", "Ann")), (1, 1));
        let v = volumes(&["桐乃和桐子说人生咨询。桐乃！桐乃！桐乃！桐乃！桐乃！桐乃！桐乃！桐乃！桐乃！便当。"]);
        let mut names = english(&["桐乃", "桐子", "人生咨询", "便当"]);
        (names[2].kind, names[3].kind) = ("item".into(), "term".into());
        let kept: BTreeSet<String> = tidy(names, &v, TargetLang::ZhHans).into_iter().map(|k| k.name).collect();
        assert_eq!(kept, ["桐乃", "桐子", "人生咨询"].map(String::from).into(), "桐子 is not a misspelling");
    }

    #[test]
    fn a_chinese_surname_is_not_given_the_full_name() {
        let v = volumes(&["黑崎一护来了。黑崎坐下，黑崎不说话。朽木露琪亚走了。"]);
        let names = english(&["黑崎一护", "朽木露琪亚"]);
        assert_eq!(short_form("黑崎", &names, &v).as_deref(), Some("黑崎"));
        assert_eq!(short_form("朽木", &names, &v), None, "never used alone");
        assert_eq!((short_form("崎一", &names, &v), short_form("", &names, &v)), (None, None));
    }

    #[test]
    fn only_volumes_in_the_language_of_the_translation_fit() {
        use iveq_ingest::book::{TextRules, import_text};
        let fits = |text: &str, into| {
            let text = format!("{text}\n\n").repeat(60);
            volume(&import_text(text.as_bytes(), "v", &TextRules::default()).unwrap(), into)
        };
        let (en, zh) = (TargetLang::En, TargetLang::ZhHans);
        let (english, chinese) = ("Kirino looked at him and said nothing.", "桐乃看着他：「你在说什么呀，笨蛋。」");
        assert_eq!(fits(english, en).unwrap().parts.len(), 1);
        assert_eq!((fits(english, zh), fits(chinese, en)), (Err(Unfit::OtherLanguage), Err(Unfit::OtherLanguage)));
        assert_eq!(fits("桐乃は彼を見て、何も言わなかった。", zh), Err(Unfit::OtherLanguage));
        assert_eq!(fits("桐乃看著他說：「你們在說什麼啊，這個笨蛋。」", zh), Err(Unfit::Traditional));
        assert!(fits(chinese, zh).unwrap().parts[0].contains("桐乃看着他：“你在说什么呀，笨蛋。”"));
        let short = import_text("桐乃看着他，什么也没有说出口。".as_bytes(), "v", &TextRules::default()).unwrap();
        assert_eq!(volume(&short, zh), Err(Unfit::Short));
    }

    #[test]
    fn the_latest_volume_decides_between_two_translations() {
        let v = volumes(&["Yedo kid, Yedo kid, Yedo kid.", "A Tokyo kid and a Yedo kid. That Tokyo kid!"]);
        let order = |english: &str, also: &str| -> Vec<(String, u32, u32)> {
            options(&v, english, &[also.into()]).into_iter().map(|o| (o.name, o.volume, o.uses)).collect()
        };
        let want = [("Tokyo kid".to_string(), 2, 2), ("Yedo kid".to_string(), 2, 1)];
        assert_eq!(order("Yedo kid", "Tokyo kid"), want);
        // A short form is not another translation, however common it is.
        let v = volumes(&["Kayaba Akihiko spoke. Kayaba left. Kayaba!"]);
        assert_eq!(options(&v, "Kayaba Akihiko", &["Kayaba".into()])[0].name, "Kayaba Akihiko");
    }

    #[test]
    fn a_long_list_of_names_stays_within_its_budget() {
        let mut names = english(&[]);
        for i in 0..2000 {
            names.push(EarlierName {
                name: format!("Name{i}"),
                about: "A long description. ".repeat(8),
                ..EarlierName::default()
            });
        }
        let list = earlier_names(&names);
        let size: u32 = list.iter().map(|v| estimate_tokens(&v.to_string())).sum();
        assert!(size <= NAMES_TOKENS && list.len() > 200, "{size} for {}", list.len());
        assert!(list[0]["about"].is_string() && list.last().unwrap()["about"].is_null());
    }

    #[test]
    fn honorifics_and_brackets_are_not_part_of_a_name() {
        let bare = |t: &str, l| super::bare(t, l, TargetLang::En);
        assert_eq!(bare("《二刀流》", SourceLang::Ja), "二刀流");
        assert_eq!(bare("朽木先輩", SourceLang::Ja), "朽木先輩");
        assert_eq!(super::bare("朽木先輩", SourceLang::Ja, TargetLang::ZhHans), "朽木");
        assert_eq!((bare("キリト君", SourceLang::Ja).as_str(), bare("君", SourceLang::Ja).as_str()), ("キリト", "君"));
        assert_eq!(bare("商君", SourceLang::Zh), "商君");
    }
}
