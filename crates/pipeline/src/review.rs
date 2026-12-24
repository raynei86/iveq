//! The critic, and Reader view's single automatic fix (design 3.11 and 3.12).

use crate::{
    engine::{Engine, Run, Stop},
    lore::{Matcher, is_cjk, normalize},
    names::Names,
    prompt::{CriticInput, CriticReply, Item, critic, critic_schema, lore_line, parse_reply, readings},
    qa::needs_no_translation,
    tidy::tidy,
    translate::{self, Context, read_only, request},
};
use iveq_store::{
    editor,
    repo::{self, MachineText, NewIssue, ParagraphRow, ReviewResult},
};
use iveq_types::*;
use std::collections::BTreeMap;

/// Reviews one translated chunk. A failed review never holds up the book.
pub(crate) async fn chunk(e: &Engine, run: &Run, chapter: &str, id: &str) -> Result<(), Stop> {
    let (rows, attempt, fixed) = e.store.read(|db| {
        let mut rows = repo::chapter_paragraphs(db, chapter)?;
        rows.retain(|p| p.chunk_id.as_deref() == Some(id));
        let (attempt, fixed): (Option<String>, u32) =
            db.query_row("SELECT attempt_id,auto_fix_count FROM chunks WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok((rows, attempt.unwrap_or_default(), fixed))
    })?;
    let ctx = surroundings(e, run, id, &rows)?;
    let Some(mut issues) = critique(e, run, id, &attempt, &ctx, &rows).await? else {
        let c = id.to_string();
        e.store.write(move |tx| repo::set_critic(tx, &c, CriticState::Error)).await?;
        e.chunk_changed(id, ChunkStatus::Translated, CriticState::Error, 0);
        return Ok(());
    };
    let mut result = ReviewResult { issues: vec![], fixes: vec![], tried_fix: false };
    if e.settings.policy == ViewMode::Reader && fixed == 0 && issues.iter().any(is_major) {
        result.tried_fix = true;
        let mut serious = Remarks::new();
        for i in issues.iter().filter(|i| is_major(i)) {
            serious.entry(i.paragraph_id.clone().unwrap_or_default()).or_default().push(i.explanation.clone());
        }
        for (revised, remarks) in fix(e, run, id, &attempt, &ctx, &rows, &serious).await? {
            // Without a second opinion the first text stays.
            let Some(remarks) = remarks else { continue };
            let count = |list: &[NewIssue]| list.iter().filter(|i| is_major(i) && about(i, &revised.id)).count();
            // Keep the new text only when the critic likes it better.
            if count(&remarks) < count(&issues) {
                issues.retain(|i| !about(i, &revised.id));
                issues.extend(remarks);
                result.fixes.push(MachineText {
                    id: revised.id,
                    revision: revised.revision - 1,
                    text: revised.translated.unwrap_or_default(),
                    origin: TextOrigin::Llm,
                });
            }
        }
    }
    let open = issues.len() as u32;
    result.issues = issues;
    let c = id.to_string();
    if let Some(status) = e.store.write(move |tx| repo::apply_review(tx, &c, &attempt, result)).await? {
        let flagged = status == ChunkStatus::QaFlaggedLlm;
        e.chunk_changed(id, status, if flagged { CriticState::Flagged } else { CriticState::Passed }, open);
    }
    Ok(())
}

/// What the translator knew about the scene. Without it, neither the critic nor a
/// second translation can tell whom a sentence without an object is about.
pub(crate) fn surroundings(e: &Engine, run: &Run, chunk: &str, rows: &[ParagraphRow]) -> Result<Context, Stop> {
    let sources: Vec<&str> = rows.iter().map(|p| p.source_text.as_str()).collect();
    let (all, memory, lore, book) = e.store.read(|db| {
        let sql = "SELECT c.id,c.ordinal FROM chunks k JOIN chapters c ON c.id=k.chapter_id WHERE k.id=?1";
        let (chapter, ordinal): (String, u32) = db.query_row(sql, [chunk], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok((
            repo::chapter_paragraphs(db, &chapter)?,
            repo::memory(db, ordinal, 3)?,
            repo::lore(db)?,
            repo::all_paragraphs(db)?,
        ))
    })?;
    let names = Names::learn(&book, &lore, run.lang, run.target);
    let lore = Matcher::new(lore).find(&sources, 40);
    let first = rows.first().map_or(0, |p| p.ordinal);
    let (read_only, _) = translate::overlap(run, &all, first);
    Ok(Context { story: translate::story(&memory), recent: memory.digests, lore, read_only, names })
}

pub(crate) type Remarks = BTreeMap<String, Vec<String>>;

/// Applies a person's remarks. The new text replaces the old whatever the critic
/// thinks of it, but what the critic finds is still shown.
pub(crate) async fn revise(e: &Engine, run: &Run, remarks: Remarks) -> Result<Vec<String>, Stop> {
    let all = e.store.read(repo::all_paragraphs)?;
    let mut by_chunk: BTreeMap<String, Remarks> = BTreeMap::new();
    for (id, r) in remarks {
        if let Some(chunk) = all.iter().find(|p| p.id == id && p.translated.is_some()).and_then(|p| p.chunk_id.clone())
        {
            by_chunk.entry(chunk).or_default().insert(id, r);
        }
    }
    let mut changed = Vec::new();
    for (chunk, remarks) in by_chunk {
        let mut rows: Vec<ParagraphRow> =
            all.iter().filter(|p| p.chunk_id.as_deref() == Some(&chunk)).cloned().collect();
        rows.sort_by_key(|p| p.ordinal);
        let ctx = surroundings(e, run, &chunk, &rows)?;
        let attempt = e.store.read(|db| {
            Ok(db.query_row("SELECT attempt_id FROM chunks WHERE id=?1", [&chunk], |r| r.get::<_, Option<String>>(0))?)
        })?;
        let attempt = attempt.unwrap_or_default();
        let (mut fixes, mut issues) = (Vec::new(), Vec::new());
        for (p, found) in fix(e, run, &chunk, &attempt, &ctx, &rows, &remarks).await? {
            let text = p.translated.unwrap_or_default();
            fixes.push(MachineText { id: p.id, revision: p.revision - 1, text, origin: TextOrigin::Llm });
            issues.extend(found.unwrap_or_default());
        }
        let saved = e.store.write(move |tx| repo::apply_revision(tx, &chunk, &attempt, &fixes, issues)).await?;
        for (id, revision) in saved {
            e.emit(AppEvent::ParagraphChanged { paragraph_id: id.clone(), revision });
            changed.push(id);
        }
    }
    Ok(changed)
}

/// Brings text in line with terms and pronouns that were decided after it was
/// written. Only Reader view does this by itself.
pub(crate) async fn refresh_stale(e: &Engine, run: &Run) -> Result<(), Stop> {
    if e.settings.policy != ViewMode::Reader {
        return Ok(());
    }
    let (rows, lore, stale) = e.store.read(|db| Ok((repo::all_paragraphs(db)?, repo::lore(db)?, repo::stale(db)?)))?;
    let approved = Matcher::new(lore.into_iter().filter(|l| l.status == LoreStatus::Approved).collect());
    for chunk in stale {
        let remarks: Remarks = (rows.iter())
            .filter(|p| p.chunk_id.as_deref() == Some(&chunk) && !p.human_edited)
            .filter(|p| !approved.find(&[&p.source_text], 1).approved.is_empty())
            .map(|p| (p.id.clone(), vec![FOLLOW_GLOSSARY.to_string()]))
            .collect();
        revise(e, run, remarks).await?;
        e.store.write(move |tx| repo::clear_stale(tx, &chunk)).await?;
    }
    Ok(())
}

fn is_major(i: &NewIssue) -> bool {
    i.severity == Severity::Major
}
fn about(i: &NewIssue, paragraph: &str) -> bool {
    i.paragraph_id.as_deref() == Some(paragraph)
}

const FOLLOW_GLOSSARY: &str = "Names and pronouns must follow the glossary. Keep everything else as it is.";
pub(crate) const AGAIN: &str = "Translate this again. The earlier version was not good enough.";

/// Does one part over because a person asked. Comments say what to change; without
/// any, outdated or doubtful paragraphs are redone, and otherwise all of them.
/// Locked paragraphs never change. Returns how many paragraphs did.
pub(crate) async fn retry(e: &Engine, run: &Run, id: &str) -> Result<usize, Stop> {
    let (r, lore) = e.store.read(|db| Ok((editor::redo(db, id)?, repo::lore(db)?)))?;
    if matches!(r.status, ChunkStatus::Pending | ChunkStatus::Translating) {
        return Ok(0);
    }
    let missing = r.paragraphs.iter().any(|p| p.translated.is_none());
    let mut remarks = Remarks::new();
    for (_, p, text) in &r.comments {
        remarks.entry(p.clone()).or_default().push(text.clone());
    }
    for (p, text) in r.doubtful {
        remarks.entry(p).or_default().push(text);
    }
    if r.stale {
        let approved = Matcher::new(lore.into_iter().filter(|l| l.status == LoreStatus::Approved).collect());
        for p in r.paragraphs.iter().filter(|p| !approved.find(&[&p.source_text], 1).approved.is_empty()) {
            remarks.entry(p.id.clone()).or_default().push(FOLLOW_GLOSSARY.into());
        }
    }
    if remarks.is_empty() && !missing && !r.stale {
        for p in r.paragraphs.iter().filter(|p| !needs_no_translation(&p.source_text)) {
            remarks.insert(p.id.clone(), vec![AGAIN.into()]);
        }
    }
    let open = |p: &&ParagraphRow| !p.human_edited && remarks.contains_key(&p.id);
    let wanted = r.paragraphs.iter().filter(open).count();
    let changed = if wanted > 0 { revise(e, run, remarks).await? } else { vec![] };
    let done: Vec<u32> = r.comments.iter().filter(|c| changed.contains(&c.1)).map(|c| c.0).collect();
    // Outdated text that could not be redone stays marked.
    let (c, up_to_date) = (id.to_string(), r.stale && changed.len() == wanted);
    e.store
        .write(move |tx| {
            editor::comments_applied(tx, &done)?;
            if up_to_date { repo::clear_stale(tx, &c) } else { Ok(()) }
        })
        .await?;
    let mut count = changed.len();
    if missing {
        let chapter = e.store.read(repo::chapters_to_translate)?.into_iter().find(|c| c.id == r.chapter);
        if let Some(chapter) = chapter {
            translate::chunk(e, run, &chapter, id).await?;
            let now = e.store.read(|db| editor::redo(db, id))?.paragraphs;
            let filled = |p: &&ParagraphRow| p.translated.is_none();
            count += r.paragraphs.iter().filter(filled).count() - now.iter().filter(filled).count();
        }
    }
    // Text that has only now passed the checks has not been reviewed for meaning.
    let new = "SELECT status='translated' AND critic_state='not_run' AND chapter_id<>'ch00' FROM chunks WHERE id=?1";
    if e.settings.critic.is_some() && e.store.read(|db| Ok(db.query_row(new, [id], |r| r.get::<_, bool>(0))?))? {
        chunk(e, run, &r.chapter, id).await?;
    }
    Ok(count)
}

/// `None` means the critic gave no usable answer.
async fn critique(
    e: &Engine,
    run: &Run,
    chunk: &str,
    attempt: &str,
    ctx: &Context,
    rows: &[ParagraphRow],
) -> Result<Option<Vec<NewIssue>>, Stop> {
    let paragraphs: Vec<_> =
        rows.iter().filter(|p| !needs_no_translation(&p.source_text)).filter_map(|p| read_only(run, p)).collect();
    if paragraphs.is_empty() {
        return Ok(Some(vec![]));
    }
    let input = CriticInput {
        story_so_far: ctx.story.clone(),
        glossary: ctx.lore.approved.iter().map(|l| lore_line(l, run.target)).collect(),
        context: ctx.read_only.clone(),
        paragraphs,
    };
    for _ in 0..2 {
        let schema = ("review", critic_schema());
        let reply = e.call(run, Stage::Critic, Some(chunk), attempt, critic(run.target), &input, 4000, schema).await?;
        let Ok(reply) = reply else { return Ok(None) };
        if let Some(r) = parse_reply::<CriticReply>(&reply.text) {
            return Ok(Some(r.issues.into_iter().filter_map(|i| known(run, rows, i)).collect()));
        }
    }
    Ok(None)
}

/// Drops remarks about unknown paragraphs or categories, those that find nothing
/// wrong, and unusable suggestions.
fn known(run: &Run, rows: &[ParagraphRow], mut i: crate::prompt::CriticIssue) -> Option<NewIssue> {
    let mut p = rows.iter().find(|p| p.id == i.paragraph_id)?;
    if i.suggested_revision.is_none() && finds_nothing(&i.explanation) {
        return None;
    }
    if let Some(other) = really_about(rows, p, &i.explanation) {
        // The suggestion was written for the wrong paragraph.
        (p, i.suggested_revision) = (other, None);
    }
    let category = i.category.parse::<IssueCategory>().ok()?;
    let suggested_revision = (i.suggested_revision)
        .map(|s| tidy(run.target, &p.source_text, &run.wire.decode(&s)))
        .filter(|s| !s.trim().is_empty() && validate(&p.source_text, s).is_empty());
    Some(NewIssue {
        paragraph_id: Some(p.id.clone()),
        category: category.as_str().into(),
        severity: if i.severity == "minor" { Severity::Minor } else { Severity::Major },
        explanation: i.explanation,
        suggested_revision,
        based_on_revision: Some(p.revision),
    })
}

/// Critics sometimes argue with themselves and end with "No issue."
fn finds_nothing(explanation: &str) -> bool {
    let text = explanation.trim().trim_end_matches(['.', '。', '!', '！']);
    let last = text.rsplit(['.', '。', '!', '！', ';', '；']).next().unwrap_or(text).to_lowercase();
    let english = ["no issue", "no error", "no real error", "not an error", "no change needed"];
    let chinese = ["没有问题", "没有错误", "并无错误", "不算错误", "无需修改", "不构成错误"];
    english.iter().chain(&chinese).any(|s| last.contains(s))
}

/// Critics sometimes name a neighbor of the paragraph they mean. Words quoted from the
/// original show which one it is, if only one paragraph has them.
fn really_about<'a>(rows: &'a [ParagraphRow], named: &ParagraphRow, explanation: &str) -> Option<&'a ParagraphRow> {
    // Some rightly compare a paragraph with the one before or after it.
    let text = explanation.to_lowercase();
    if ["next", "previous", "following", "preceding", "下一", "上一", "前一", "后一"].iter().any(|w| text.contains(w))
    {
        return None;
    }
    let letters = |s: &str| -> String { normalize(s).chars().filter(|c| c.is_alphanumeric()).collect() };
    let quotes: Vec<String> = (explanation.split(['"', '“', '”', '「', '」', '『', '』', '‘', '’']))
        .map(letters)
        .filter(|q| q.chars().filter(|c| is_cjk(*c)).count() >= QUOTED_CHARS)
        .collect();
    let source = |p: &ParagraphRow| letters(&plain_text(&p.source_text));
    let mine = source(named) + &letters(&plain_text(named.translated.as_deref().unwrap_or_default()));
    if quotes.iter().any(|q| mine.contains(q)) {
        return None;
    }
    let mut found = rows.iter().filter(|p| quotes.iter().any(|q| source(p).contains(q)));
    found.next().filter(|_| found.next().is_none())
}

/// Shorter quotes occur in several paragraphs by chance.
const QUOTED_CHARS: usize = 6;

/// Translates paragraphs again with remarks, and has the result reviewed. Nothing
/// is saved here. Returned rows carry the new text and the revision it would get;
/// the review is `None` if the critic is off or gave no usable answer.
async fn fix(
    e: &Engine,
    run: &Run,
    chunk: &str,
    attempt: &str,
    ctx: &Context,
    rows: &[ParagraphRow],
    remarks: &Remarks,
) -> Result<Vec<(ParagraphRow, Option<Vec<NewIssue>>)>, Stop> {
    let flagged: Vec<ParagraphRow> =
        rows.iter().filter(|p| !p.human_edited && remarks.contains_key(&p.id)).cloned().collect();
    if flagged.is_empty() {
        return Ok(vec![]);
    }
    let items = flagged.iter().map(|p| Item {
        id: p.id.clone(),
        text: run.wire.encode(&p.source_text),
        readings: readings(&p.token_map),
        previous: p.translated.as_deref().map(|t| run.wire.encode(t)),
        problems: vec![],
        reviewer_comments: remarks[&p.id].clone(),
    });
    let mut around = ctx.clone();
    let rest = rows.iter().filter(|p| !flagged.iter().any(|f| f.id == p.id));
    around.read_only.extend(rest.filter_map(|p| read_only(run, p)));
    let Ok((good, _)) = request(e, run, chunk, attempt, &around, &flagged, items.collect()).await? else {
        return Ok(vec![]);
    };
    let revised: Vec<ParagraphRow> = (flagged.into_iter())
        .filter_map(|mut p| {
            p.translated = Some(good.get(&p.id)?.clone());
            p.revision += 1;
            Some(p)
        })
        .collect();
    let mut second = match e.settings.critic {
        Some(_) => critique(e, run, chunk, attempt, &around, &revised).await?,
        None => None,
    };
    Ok(revised
        .into_iter()
        .map(|p| {
            let mine = second.as_mut().map(|s| s.extract_if(.., |i| about(i, &p.id)).collect());
            (p, mine)
        })
        .collect())
}
