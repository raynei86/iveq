//! The critic, and Reader view's single automatic fix (design 3.11 and 3.12).

use crate::{
    engine::{Engine, Run, Stop},
    lore::Matcher,
    prompt::{CRITIC, CriticInput, CriticReply, Item, critic_schema, lore_line, parse_reply, readings},
    qa::needs_no_translation,
    translate::{Context, read_only, request},
};
use iveq_store::repo::{self, MachineText, NewIssue, ParagraphRow, ReviewResult};
use iveq_types::*;
use std::collections::BTreeMap;

/// Reviews one translated chunk. A failed review never holds up the book.
pub(crate) async fn chunk(e: &Engine, run: &Run, chapter: &str, id: &str) -> Result<(), Stop> {
    let (rows, lore, attempt, fixed) = e.store.read(|db| {
        let mut rows = repo::chapter_paragraphs(db, chapter)?;
        rows.retain(|p| p.chunk_id.as_deref() == Some(id));
        let sources: Vec<&str> = rows.iter().map(|p| p.source_text.as_str()).collect();
        let lore = Matcher::new(repo::lore(db)?).find(&sources, 40);
        let (attempt, fixed): (Option<String>, u32) =
            db.query_row("SELECT attempt_id,auto_fix_count FROM chunks WHERE id=?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        Ok((rows, lore, attempt.unwrap_or_default(), fixed))
    })?;
    let ctx = Context { lore, ..Context::default() };
    let Some(mut issues) = critique(e, run, id, &attempt, &ctx, &rows).await? else {
        let c = id.to_string();
        e.store.write(move |tx| repo::set_critic(tx, &c, CriticState::Error)).await?;
        e.chunk_changed(id, ChunkStatus::Translated, CriticState::Error, 0);
        return Ok(());
    };
    let mut result = ReviewResult { issues: vec![], fixes: vec![], tried_fix: false };
    if e.settings.policy == ViewMode::Reader && fixed == 0 && issues.iter().any(is_major) {
        result.tried_fix = true;
        for (revised, remarks) in fix(e, run, id, &attempt, &ctx, &rows, &issues).await? {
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

fn is_major(i: &NewIssue) -> bool {
    i.severity == Severity::Major
}
fn about(i: &NewIssue, paragraph: &str) -> bool {
    i.paragraph_id.as_deref() == Some(paragraph)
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
    let input = CriticInput { glossary: ctx.lore.approved.iter().map(lore_line).collect(), paragraphs };
    for _ in 0..2 {
        let schema = ("review", critic_schema());
        let reply = e.call(run, Stage::Critic, Some(chunk), attempt, CRITIC, &input, 4000, schema).await?;
        let Ok(reply) = reply else { return Ok(None) };
        if let Some(r) = parse_reply::<CriticReply>(&reply.text) {
            return Ok(Some(r.issues.into_iter().filter_map(|i| known(run, rows, i)).collect()));
        }
    }
    Ok(None)
}

/// Drops remarks about unknown paragraphs or categories, and unusable suggestions.
fn known(run: &Run, rows: &[ParagraphRow], i: crate::prompt::CriticIssue) -> Option<NewIssue> {
    let p = rows.iter().find(|p| p.id == i.paragraph_id)?;
    let category = i.category.parse::<IssueCategory>().ok()?;
    let suggested_revision = (i.suggested_revision)
        .map(|s| run.wire.decode(&s))
        .filter(|s| !s.trim().is_empty() && validate(&p.source_text, s).is_empty());
    Some(NewIssue {
        paragraph_id: Some(i.paragraph_id),
        category: category.as_str().into(),
        severity: if i.severity == "minor" { Severity::Minor } else { Severity::Major },
        explanation: i.explanation,
        suggested_revision,
        based_on_revision: Some(p.revision),
    })
}

/// Translates the seriously flagged paragraphs again with the remarks, and has the
/// result reviewed. Nothing is saved here. Returned rows carry the new text and
/// the revision it would get.
async fn fix(
    e: &Engine,
    run: &Run,
    chunk: &str,
    attempt: &str,
    ctx: &Context,
    rows: &[ParagraphRow],
    issues: &[NewIssue],
) -> Result<Vec<(ParagraphRow, Vec<NewIssue>)>, Stop> {
    let mut remarks: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for i in issues.iter().filter(|i| is_major(i)) {
        remarks.entry(i.paragraph_id.as_deref().unwrap_or_default()).or_default().push(i.explanation.clone());
    }
    let flagged: Vec<ParagraphRow> =
        rows.iter().filter(|p| !p.human_edited && remarks.contains_key(p.id.as_str())).cloned().collect();
    if flagged.is_empty() {
        return Ok(vec![]);
    }
    let items = flagged.iter().map(|p| Item {
        id: p.id.clone(),
        text: run.wire.encode(&p.source_text),
        readings: readings(&p.token_map),
        previous: p.translated.as_deref().map(|t| run.wire.encode(t)),
        problems: vec![],
        reviewer_comments: remarks[p.id.as_str()].clone(),
    });
    let mut around = ctx.clone();
    around.read_only =
        rows.iter().filter(|p| !flagged.iter().any(|f| f.id == p.id)).filter_map(|p| read_only(run, p)).collect();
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
    let Some(second) = critique(e, run, chunk, attempt, ctx, &revised).await? else { return Ok(vec![]) };
    let mut second = second;
    Ok(revised
        .into_iter()
        .map(|p| {
            let mine: Vec<NewIssue> = second.extract_if(.., |i| about(i, &p.id)).collect();
            (p, mine)
        })
        .collect())
}
