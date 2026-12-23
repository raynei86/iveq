//! One chunk: translate, check, and retry only what failed (design section 3.7).

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Run, Stop, new_id},
    lore::{Matched, Matcher},
    names::Names,
    prompt::{Item, ReadOnly, TranslateInput, lore_line, name_line, readings},
    qa::{Problem, check_text, needs_no_translation},
    tidy::{tidy, without_words},
    titles::Titles,
};
use iveq_llm::{
    client::LlmError,
    translate::{Checked, SourceParagraph, check_reply, reply_schema},
};
use iveq_store::repo::{self, ChapterRow, MachineText, NewIssue, ParagraphRow};
use iveq_types::*;
use std::collections::{BTreeMap, VecDeque};

const MAX_LORE: usize = 40;
/// Enough to see who is in the scene. Two were too few: see docs/spikes/dropped-objects.md.
const OVERLAP: usize = 8;
const OVERLAP_TOKENS: u32 = 1000;
const STORY_CHARS: usize = 3500;

pub(crate) fn story(memory: &repo::Memory) -> Option<String> {
    memory.story.as_ref().map(|(_, s)| s.chars().take(STORY_CHARS).collect())
}

/// What is wrong with a paragraph, and the text that has the problem, if any.
pub(crate) type Failures = BTreeMap<String, (Vec<Problem>, Option<String>)>;

/// Everything around the paragraphs that stays the same between tries.
#[derive(Clone, Default)]
pub(crate) struct Context {
    pub story: Option<String>,
    pub recent: Vec<String>,
    pub lore: Matched,
    pub read_only: Vec<ReadOnly>,
    pub names: Names,
}

pub(crate) async fn chunk(e: &Engine, run: &Run, chapter: &ChapterRow, id: &str) -> Result<ChunkStatus, Stop> {
    let all = e.store.read(|db| repo::chapter_paragraphs(db, &chapter.id))?;
    let mine: Vec<&ParagraphRow> = all.iter().filter(|p| p.chunk_id.as_deref() == Some(id)).collect();
    // Finished paragraphs from an interrupted try are kept.
    let mut todo: Vec<ParagraphRow> =
        mine.iter().filter(|p| p.translated.is_none() && !p.human_edited).map(|p| (*p).clone()).collect();
    let (memory, lore, book) =
        e.store.read(|db| Ok((repo::memory(db, chapter.ordinal, 3)?, repo::lore(db)?, repo::all_paragraphs(db)?)))?;
    let names = Names::learn(&book, &lore, run.lang, run.target);
    let sources: Vec<&str> = mine.iter().map(|p| p.source_text.as_str()).collect();
    let matched = Matcher::new(lore).find(&sources, MAX_LORE);
    let first = mine.first().map_or(0, |p| p.ordinal);
    let (overlap, overlap_ids) = overlap(run, &all, first);
    let mut ctx = Context { story: story(&memory), recent: memory.digests, lore: matched, read_only: overlap, names };
    ctx.read_only.extend(mine.iter().filter_map(|p| read_only(run, p)));

    let attempt = new_id("try");
    let ready = without_model(run, &Titles::new(&book), &todo);
    todo.retain(|p| !ready.iter().any(|r| r.id == p.id));
    let lore_ids: Vec<String> = ctx.lore.approved.iter().chain(&ctx.lore.pending).map(|l| l.id.clone()).collect();
    let (c, a, summary) = (id.to_string(), attempt.clone(), memory.story.map(|s| s.0));
    e.store
        .write(move |tx| {
            repo::start_attempt(tx, &c, &a, &overlap_ids, &lore_ids, summary)?;
            repo::save_machine_text(tx, &c, &a, &ready)
        })
        .await?;

    let tried: Vec<String> = todo.iter().map(|p| p.id.clone()).collect();
    let mut failed = Failures::new();
    for round in 0..3 {
        if todo.is_empty() {
            break;
        }
        let items: Vec<Item> = todo.iter().map(|p| item(run, p, failed.get(&p.id))).collect();
        // First together, then only what failed, then one by one.
        let batches: Vec<Vec<Item>> =
            if round < 2 { vec![items] } else { items.into_iter().map(|i| vec![i]).collect() };
        failed.clear();
        for batch in batches {
            match request(e, run, id, &attempt, &ctx, &todo, batch).await? {
                Ok((good, bad)) => {
                    save(e, id, &attempt, &todo, &good).await?;
                    failed.extend(bad);
                }
                Err(error) => {
                    let c = id.to_string();
                    e.store.write(move |tx| repo::finish_chunk(tx, &c, true, Some(error.code()))).await?;
                    return Ok(ChunkStatus::QaFailedDeterministic);
                }
            }
        }
        todo.retain(|p| failed.contains_key(&p.id));
        if !todo.is_empty() {
            let c = id.to_string();
            e.store.write(move |tx| repo::count_retry(tx, &c)).await?;
        }
    }
    finish(e, id, &attempt, &todo, tried, failed).await
}

/// Readers get imperfect but usable text with a warning. In Editor view, or when
/// nothing usable came back, the chunk waits for a person.
async fn finish(
    e: &Engine,
    id: &str,
    attempt: &str,
    todo: &[ParagraphRow],
    tried: Vec<String>,
    failed: Failures,
) -> Result<ChunkStatus, Stop> {
    let hard = failed.values().flat_map(|f| &f.0).any(Problem::is_hard);
    let strict = e.settings.policy == ViewMode::Editor;
    let tokens = failed.values().flat_map(|f| &f.0).any(|p| matches!(p, Problem::Tokens(_)));
    let usable: BTreeMap<String, String> = (failed.iter())
        .filter(|(_, (p, _))| !p.iter().any(Problem::is_hard))
        .filter_map(|(id, (_, text))| Some((id.clone(), text.clone()?)))
        .collect();
    save(e, id, attempt, todo, &usable).await?;
    let issues: Vec<NewIssue> = (failed.iter())
        .flat_map(|(id, (problems, _))| problems.iter().map(move |p| (id, p)))
        .map(|(id, p)| NewIssue {
            paragraph_id: Some(id.clone()),
            category: p.category().into(),
            severity: Severity::Major,
            explanation: p.explain(),
            suggested_revision: None,
            based_on_revision: None,
        })
        .collect();
    let (c, a) = (id.to_string(), attempt.to_string());
    let error = tokens.then_some(ErrorCode::TokensInvalid);
    Ok(e.store.write(move |tx| repo::finish_checks(tx, &c, &a, &tried, &issues, hard, strict, error)).await?)
}

async fn save(
    e: &Engine,
    id: &str,
    attempt: &str,
    rows: &[ParagraphRow],
    texts: &BTreeMap<String, String>,
) -> Result<(), Stop> {
    let items: Vec<MachineText> = (rows.iter())
        .filter_map(|p| {
            let text = texts.get(&p.id)?.clone();
            Some(MachineText { id: p.id.clone(), revision: p.revision, text, origin: TextOrigin::Llm })
        })
        .collect();
    if items.is_empty() {
        return Ok(());
    }
    let revisions: Vec<(String, u32)> = items.iter().map(|i| (i.id.clone(), i.revision + 1)).collect();
    let (c, a) = (id.to_string(), attempt.to_string());
    let saved = e.store.write(move |tx| repo::save_machine_text(tx, &c, &a, &items)).await?.unwrap_or_default();
    for (paragraph_id, revision) in revisions.into_iter().filter(|r| saved.contains(&r.0)) {
        e.emit(AppEvent::ParagraphChanged { paragraph_id, revision });
    }
    Ok(())
}

/// Symbols and numbers are copied. A title that was translated before is used again,
/// so it always reads the same.
fn without_model(run: &Run, titles: &Titles, todo: &[ParagraphRow]) -> Vec<MachineText> {
    let done = todo.iter().filter_map(|p| {
        let text = if needs_no_translation(&p.source_text) {
            without_words(run.target, &p.source_text)
        } else if p.token_map.is_empty() {
            titles.get(&p.source_text)?.clone()
        } else {
            return None;
        };
        Some(MachineText { id: p.id.clone(), revision: p.revision, text, origin: TextOrigin::Memory })
    });
    done.collect()
}

pub(crate) fn overlap(run: &Run, all: &[ParagraphRow], first: u32) -> (Vec<ReadOnly>, Vec<String>) {
    let (mut out, mut size) = (Vec::new(), 0);
    for p in all.iter().rev().filter(|p| p.ordinal < first).take(OVERLAP) {
        let Some(r) = read_only(run, p) else { break };
        size += estimate_tokens(&r.source) + estimate_tokens(&r.translation);
        if size > OVERLAP_TOKENS {
            break;
        }
        out.push(r);
    }
    out.reverse();
    let ids = out.iter().map(|r| r.id.clone()).collect();
    (out, ids)
}

pub(crate) fn read_only(run: &Run, p: &ParagraphRow) -> Option<ReadOnly> {
    let translation = run.wire.encode(p.translated.as_deref()?);
    Some(ReadOnly { id: p.id.clone(), source: run.wire.encode(&p.source_text), translation })
}

fn item(run: &Run, p: &ParagraphRow, before: Option<&(Vec<Problem>, Option<String>)>) -> Item {
    Item {
        id: p.id.clone(),
        text: run.wire.encode(&p.source_text),
        readings: readings(&p.token_map),
        previous: before.and_then(|b| b.1.as_ref()).map(|t| run.wire.encode(t)),
        problems: before.map(|b| b.0.iter().map(Problem::explain).collect()).unwrap_or_default(),
        reviewer_comments: vec![],
    }
}

type Texts = BTreeMap<String, String>;

/// Sends paragraphs and sorts the results. A request that turns out too large is
/// halved until it fits.
pub(crate) async fn request(
    e: &Engine,
    run: &Run,
    chunk: &str,
    attempt: &str,
    ctx: &Context,
    rows: &[ParagraphRow],
    items: Vec<Item>,
) -> Result<Result<(Texts, Failures), LlmError>, Stop> {
    let allowed: Vec<String> = ctx.lore.approved.iter().filter_map(|l| l.target_term.clone()).collect();
    let lore: Vec<&LoreEntry> = ctx.lore.approved.iter().chain(&ctx.lore.pending).collect();
    let sources: Vec<&str> = rows.iter().map(|p| p.source_text.as_str()).collect();
    let names = ctx.names.hints(&sources, &lore);
    let (mut good, mut bad) = (Texts::new(), Failures::new());
    let mut queue = VecDeque::from([items]);
    while let Some(mut batch) = queue.pop_front() {
        let sent: Vec<(&ParagraphRow, SourceParagraph)> = (batch.iter())
            .filter_map(|i| rows.iter().find(|p| p.id == i.id))
            .map(|p| (p, SourceParagraph { id: p.id.clone(), text: p.source_text.clone() }))
            .collect();
        let size: u32 = batch.iter().map(|i| estimate_tokens(&i.text)).sum();
        let input = TranslateInput {
            story_so_far: ctx.story.clone(),
            recent_chapters: ctx.recent.clone(),
            glossary: ctx.lore.approved.iter().map(|l| lore_line(l, run.target)).collect(),
            unconfirmed_suggestions: (ctx.lore.pending.iter().map(|l| lore_line(l, run.target)))
                .chain(names.iter().map(|(source, written)| name_line(source, written, run.target)))
                .collect(),
            read_only: ctx.read_only.clone(),
            translate: batch.clone(),
        };
        let output = size * 5 / 2 + 40 * batch.len() as u32 + 500;
        let schema = ("translation", reply_schema());
        let reply = e.call(run, Stage::Translator, Some(chunk), attempt, &run.system, &input, output, schema).await?;
        let too_large = matches!(&reply, Ok(r) if r.truncated) || matches!(reply, Err(LlmError::ContextTruncated));
        if too_large && batch.len() > 1 {
            let rest = batch.split_off(batch.len() / 2);
            queue.push_front(rest);
            queue.push_front(batch);
            continue;
        }
        let reply = match reply {
            Ok(r) => r,
            Err(error) => return Ok(Err(error)),
        };
        let paragraphs: Vec<SourceParagraph> = sent.iter().map(|s| s.1.clone()).collect();
        // Tokens are checked in their stored form.
        let mut checked =
            check_reply(&paragraphs, &run.wire.decode(&reply.text)).unwrap_or_else(|_| Checked::default());
        for (p, _) in sent {
            match checked.good.remove(&p.id) {
                Some(text) => {
                    let text = tidy(run.target, &p.source_text, &text);
                    let mut problems = check_text(run.lang, run.target, &p.source_text, &text, &allowed);
                    problems.extend(ctx.names.check(&p.source_text, &text));
                    if problems.is_empty() {
                        good.insert(p.id.clone(), text);
                    } else {
                        bad.insert(p.id.clone(), (problems, Some(text)));
                    }
                }
                None => {
                    let problem = checked.damaged.remove(&p.id).map_or(Problem::Missing, Problem::Tokens);
                    bad.insert(p.id.clone(), (vec![problem], None));
                }
            }
        }
    }
    Ok(Ok((good, bad)))
}
