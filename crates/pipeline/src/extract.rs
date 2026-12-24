//! After each chapter: the running summary, and new names for the lorebook.

use crate::{
    chunk::estimate_tokens,
    engine::{Engine, Run, Stop, new_id},
    lore::{is_self_reference, normalize},
    prompt::{ExtractEntry, ExtractInput, ExtractReply, ReadOnly, extractor, extractor_schema, parse_reply},
    titles,
};
use iveq_store::repo::{self, ChapterRow, NewQuestion, ParagraphRow};
use iveq_types::*;
use std::collections::BTreeSet;

/// Shorter chapters are title pages, copyright notices and the like.
const MIN_TOKENS: u32 = 150;
/// Longer chapters are read in parts.
const PART_TOKENS: u32 = 10_000;
const REBUILD_EVERY: u32 = 10;
const FIRST_QUESTIONS: usize = 10;
const LATER_QUESTIONS: usize = 3;

pub(crate) async fn chapter(e: &Engine, run: &Run, ch: &ChapterRow) -> Result<(), Stop> {
    let rebuild = ch.ordinal.is_multiple_of(REBUILD_EVERY);
    let (rows, memory, known, first) = e.store.read(|db| {
        let first: bool =
            db.query_row("SELECT NOT EXISTS(SELECT 1 FROM chapters WHERE extract_state='done')", [], |r| r.get(0))?;
        let mut memory = repo::memory(db, ch.ordinal, if rebuild { 10_000 } else { 3 })?;
        if rebuild && let Some(recap) = iveq_store::series::recap(db)? {
            memory.digests.insert(0, format!("Earlier volumes: {recap}"));
        }
        Ok((repo::chapter_paragraphs(db, &ch.id)?, memory, repo::lore(db)?, first))
    })?;
    let total: u32 = rows.iter().map(|p| estimate_tokens(&p.source_text)).sum();
    if total < MIN_TOKENS {
        return set_state(e, &ch.id, "skipped").await;
    }

    let attempt = new_id("ext");
    // Starting again from the digests now and then stops small errors piling up.
    let mut story = if rebuild { None } else { memory.story.map(|s| s.1) };
    let (mut digests, mut found) = (Vec::new(), Vec::new());
    for (n, part) in parts(&rows).into_iter().enumerate() {
        let names: Vec<String> = (known.iter())
            .filter(|l| l.status != LoreStatus::Rejected)
            .map(|l| format!("{} = {}", l.source_term, l.target_term.as_deref().unwrap_or("?")))
            .collect();
        let input = ExtractInput {
            earlier_chapters: if n == 0 { memory.digests.clone() } else { digests.clone() },
            previous_story_so_far: story.clone(),
            known_terms: names,
            chapter: part,
        };
        let Some(reply) = ask(e, run, &attempt, &input).await? else {
            // The previous summary simply stays in use; the next run tries again.
            return set_state(e, &ch.id, "failed").await;
        };
        digests.push(reply.chapter_digest);
        story = Some(reply.story_so_far);
        found.extend(reply.entries);
    }

    let mut entries = accept(&rows, &known, found);
    let limit = if first { FIRST_QUESTIONS } else { LATER_QUESTIONS };
    // The first time, titles that the book repeats are asked about as well.
    let titles =
        if first { titles::to_confirm(&e.store.read(repo::all_paragraphs)?, &known, run.target) } else { vec![] };
    let new = |l: &LoreEntry| !titles.iter().any(|t| normalize(&t.source_term) == normalize(&l.source_term));
    entries.retain(new);
    let mut questions = questions(&rows, &entries, limit - titles.len());
    questions.extend(titles.iter().map(question));
    entries.extend(titles);
    let pause = (first && e.settings.pause_after_first_chapter && !entries.is_empty()).then_some({
        match e.settings.policy {
            ViewMode::Reader => PauseReason::QuestionsAfterChapterOne,
            ViewMode::Editor => PauseReason::TermReviewAfterChapterOne,
        }
    });
    let (id, job, digest) = (ch.id.clone(), run.job.clone(), digests.join(" "));
    let (pending, open) = e
        .store
        .write(move |tx| {
            for l in &entries {
                repo::add_lore(tx, l)?;
            }
            for q in &questions {
                repo::add_question(tx, &id, q)?;
            }
            repo::save_summary(tx, &id, SummaryKind::ChapterDigest, &digest, false)?;
            repo::save_summary(tx, &id, SummaryKind::StorySoFar, story.as_deref().unwrap_or_default(), false)?;
            repo::set_extract_state(tx, &id, "done")?;
            if let (Some(_), Some(job)) = (pause, &job) {
                // Same transaction, so a crash here cannot skip the pause.
                repo::set_job(tx, job, JobState::Paused, pause, None)?;
            }
            let pending = repo::lore(tx)?.iter().filter(|l| l.status == LoreStatus::PendingReview).count();
            Ok((pending as u32, repo::open_questions(tx)?.len() as u32))
        })
        .await?;
    e.emit(AppEvent::SummaryChanged { chapter_id: ch.id.clone() });
    e.emit(AppEvent::LoreChanged { pending_count: pending });
    e.emit(AppEvent::QuestionsChanged { open_count: open });
    match pause {
        Some(p) => Err(Stop::Pause(p, None)),
        None => Ok(()),
    }
}

async fn set_state(e: &Engine, chapter: &str, state: &'static str) -> Result<(), Stop> {
    let id = chapter.to_string();
    Ok(e.store.write(move |tx| repo::set_extract_state(tx, &id, state)).await?)
}

async fn ask(e: &Engine, run: &Run, attempt: &str, input: &ExtractInput) -> Result<Option<ExtractReply>, Stop> {
    for _ in 0..2 {
        let schema = ("chapter_notes", extractor_schema());
        match e.call(run, Stage::Extractor, None, attempt, extractor(run.target), input, 6000, schema).await? {
            Ok(r) => {
                if let Some(r) = parse_reply::<ExtractReply>(&r.text).filter(|r| !r.story_so_far.trim().is_empty()) {
                    return Ok(Some(r));
                }
            }
            Err(_) => return Ok(None),
        }
    }
    Ok(None)
}

fn parts(rows: &[ParagraphRow]) -> Vec<Vec<ReadOnly>> {
    let (mut out, mut current, mut size) = (Vec::new(), Vec::new(), 0);
    for p in rows {
        let Some(t) = &p.translated else { continue };
        size += estimate_tokens(&p.source_text);
        current.push(ReadOnly { id: p.id.clone(), source: plain_text(&p.source_text), translation: plain_text(t) });
        if size >= PART_TOKENS {
            out.push(std::mem::take(&mut current));
            size = 0;
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Code, not the model, decides what is believable: the term must really occur in
/// the chapter, and anything already known or rejected is dropped, as are the words
/// people use for themselves.
fn accept(rows: &[ParagraphRow], known: &[LoreEntry], found: Vec<ExtractEntry>) -> Vec<LoreEntry> {
    let texts: Vec<(&str, String)> =
        rows.iter().map(|p| (p.id.as_str(), normalize(&plain_text(&p.source_text)))).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for f in found {
        let term = normalize(f.source_term.trim());
        let target = f.target_term.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        let (Some(target), Ok(entry_type)) = (target, f.entry_type.parse::<LoreType>()) else { continue };
        let inside = |id: &str| texts.iter().any(|t| t.0 == id && t.1.contains(&term));
        let evidence = if inside(&f.evidence_paragraph_id) {
            Some(f.evidence_paragraph_id)
        } else {
            texts.iter().find(|t| t.1.contains(&term)).map(|t| t.0.to_string())
        };
        if term.is_empty()
            || entry_type == LoreType::StyleRule
            || is_self_reference(&f.source_term, &target)
            || evidence.is_none()
            || !seen.insert(term.clone())
        {
            continue;
        }
        let same = |l: &&LoreEntry| std::iter::once(&l.source_term).chain(&l.aliases).any(|t| normalize(t) == term);
        let existing: Vec<&LoreEntry> = known.iter().filter(same).collect();
        let approved = existing.iter().find(|l| l.status == LoreStatus::Approved);
        let supersedes_id = match approved {
            // An approved entry only gets a proposal, and only one at a time.
            Some(a) if a.target_term.as_deref() != Some(&target) && existing.len() == 1 => Some(a.id.clone()),
            _ if !existing.is_empty() => continue,
            _ => None,
        };
        let aliases = (f.aliases.into_iter())
            .filter(|a| {
                let a = normalize(a.trim());
                !a.is_empty() && a != term && texts.iter().any(|t| t.1.contains(&a))
            })
            .collect();
        out.push(LoreEntry {
            id: new_id("lore"),
            entry_type,
            source_term: f.source_term.trim().into(),
            target_term: Some(target),
            aliases,
            pronouns: f.pronouns.filter(|p| !p.trim().is_empty()),
            speech_style: f.speech_style.filter(|p| !p.trim().is_empty()),
            notes: f.reason,
            match_mode: MatchMode::Auto,
            status: LoreStatus::PendingReview,
            supersedes_id,
            origin: LoreOrigin::Extract,
            evidence_paragraph_id: evidence,
            revision: 0,
        });
    }
    out
}

/// One question for each of the most frequent new entries.
fn questions(rows: &[ParagraphRow], entries: &[LoreEntry], limit: usize) -> Vec<NewQuestion> {
    let text: String = rows.iter().map(|p| normalize(&plain_text(&p.source_text)) + "\n").collect();
    let mut ranked: Vec<&LoreEntry> = entries.iter().filter(|l| l.supersedes_id.is_none()).collect();
    ranked.sort_by_key(|l| {
        let n = text.matches(&normalize(&l.source_term)).count();
        (l.entry_type != LoreType::Character, std::cmp::Reverse(n))
    });
    ranked.into_iter().take(limit).map(question).collect()
}

fn question(l: &LoreEntry) -> NewQuestion {
    let term = l.target_term.clone().unwrap_or_default();
    let (kind, options, best_guess) = match (l.entry_type, &l.pronouns) {
        (LoreType::Character, None) => {
            let all = ["he/him", "she/her", "they/them"].map(String::from);
            (QuestionKind::Pronouns, all.to_vec(), all[2].clone())
        }
        (LoreType::Character, Some(_)) => (QuestionKind::Spelling, vec![term.clone()], term),
        _ => (QuestionKind::TermChoice, vec![term.clone()], term),
    };
    NewQuestion { entry_id: l.id.clone(), kind, options, best_guess }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(source: &str, target: &str) -> bool {
        let row = ParagraphRow {
            id: "p1".into(),
            chunk_id: None,
            ordinal: 0,
            kind: ParagraphKind::Body,
            source_text: format!("{source}は黙っていた。"),
            source_hash: String::new(),
            token_map: Default::default(),
            doc_path: String::new(),
            span: 0..0,
            translated: None,
            human_edited: false,
            revision: 0,
        };
        let found = ExtractEntry {
            entry_type: "character".into(),
            source_term: source.into(),
            target_term: Some(target.into()),
            aliases: vec![],
            pronouns: None,
            speech_style: None,
            evidence_paragraph_id: "p1".into(),
            reason: None,
        };
        !accept(&[row], &[], vec![found]).is_empty()
    }

    #[test]
    fn the_narrators_word_for_themselves_is_no_name() {
        assert!(!kept("自分", "我"));
        assert!(!kept("僕", "I"));
        assert!(!kept("俺", "me"));
        // A character who is called Boku has a name.
        assert!(kept("僕", "Boku"));
        assert!(kept("黒崎", "Kurosaki"));
    }
}
