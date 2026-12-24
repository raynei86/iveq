//! Reading, "Something's off", questions and renaming.

use crate::{App, Fail, Open, PendingRename, new_id};
use iveq_ingest::export::Marks;
use iveq_pipeline::{Engine, Outcome, rename};
use iveq_store::{
    Store, StoreError, annotations,
    repo::{self, NewQuestion, ParagraphRow},
};
use iveq_types::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};
use tokio_util::sync::CancellationToken;

/// A place in the text with its reading, or with the words and text of a note.
type Cut<'a> = (Range<usize>, Option<&'a str>, Option<(&'a str, &'a str)>);

/// Readings and notes of a chapter, by passage.
struct Beside {
    lang: TargetLang,
    readings: BTreeMap<String, Vec<Reading>>,
    notes: BTreeMap<String, Vec<TranslatorNote>>,
    /// The number of the last footnote.
    counted: u32,
}

impl Beside {
    fn load(store: &Store, chapter: &str) -> Result<Self, StoreError> {
        let some = Some(chapter);
        store.read(|db| {
            Ok(Self {
                lang: repo::book(db)?.target_lang,
                readings: annotations::readings(db, some)?,
                notes: annotations::notes(db, some)?,
                counted: 0,
            })
        })
    }

    /// The translation cut where something stands above or behind it.
    fn parts(&mut self, p: &ParagraphRow) -> Vec<ReaderPart> {
        let Some(text) = &p.translated else { return vec![] };
        let pairs = |r: Reading| (r.words, r.reading);
        let readings: Vec<_> = self.readings.remove(&p.id).unwrap_or_default().into_iter().map(pairs).collect();
        let pairs = |n: TranslatorNote| (n.words, n.body);
        let notes: Vec<_> = self.notes.remove(&p.id).unwrap_or_default().into_iter().map(pairs).collect();
        let marks = Marks::find(text, &p.token_map, self.lang, &readings, &notes);
        let mut cuts: Vec<Cut> = Vec::new();
        cuts.extend(marks.readings.into_iter().map(|(at, reading)| (at, Some(reading), None)));
        cuts.extend(marks.notes.into_iter().map(|(at, words, body)| (at..at, None, Some((words, body)))));
        // A number at the end of words with a reading comes after them.
        cuts.sort_by_key(|c| (c.0.start, c.0.end));
        let (mut parts, mut done) = (Vec::new(), 0);
        let part = |text: &str, reading: Option<&str>, note| ReaderPart {
            text: plain_text(text),
            reading: reading.map(Into::into),
            note,
        };
        for (at, reading, note) in cuts {
            if reading.is_some() && done < at.start {
                parts.push(part(&text[done..at.start], None, None));
                done = at.start;
            }
            let note = note.map(|(words, body)| {
                self.counted += 1;
                ReaderFootnote { number: self.counted, words: words.into(), body: body.into() }
            });
            parts.push(part(&text[done..at.end], reading, note));
            done = at.end;
        }
        if !parts.is_empty() && done < text.len() {
            parts.push(part(&text[done..], None, None));
        }
        parts
    }
}

fn readable(p: &ParagraphRow, uncertain: bool, beside: &mut Beside) -> ReaderParagraph {
    ReaderParagraph {
        id: p.id.clone(),
        kind: p.kind,
        text: p.translated.as_deref().map(plain_text),
        parts: beside.parts(p),
        source: plain_text(&p.source_text),
        uncertain,
        locked: p.human_edited,
    }
}

fn prompt_for(kind: QuestionKind, term: &str, target: TargetLang) -> String {
    match kind {
        QuestionKind::Pronouns => format!("Is {term} he, she or they?"),
        QuestionKind::Spelling => format!("Is “{term}” how this name should be written?"),
        QuestionKind::TermChoice => format!("Should this be called “{term}” in {}?", target.name()),
        QuestionKind::SpeechStyle => format!("How does {term} speak?"),
    }
}

impl App {
    fn read_paragraph(&self, book: &Open, id: &str) -> Result<ReaderParagraph, Fail> {
        let chapter = id.split('_').next().unwrap_or_default();
        let (p, uncertain) = book.store.read(|db| Ok((repo::find_paragraph(db, id)?, repo::uncertain(db)?)))?;
        let mut beside = Beside::load(&book.store, chapter)?;
        Ok(readable(&p, uncertain.iter().any(|u| u.0 == id), &mut beside))
    }

    pub(crate) fn reader_chapter(&self, id: String) -> Result<ReaderChapter, Fail> {
        let book = self.current()?;
        let mut beside = Beside::load(&book.store, &id)?;
        let (rows, uncertain, chapters) = book
            .store
            .read(|db| Ok((repo::chapter_paragraphs(db, &id)?, repo::uncertain(db)?, repo::chapter_nodes(db)?)))?;
        let at = chapters.iter().position(|c| c.id == id);
        let at = at.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This chapter does not exist."))?;
        let uncertain: BTreeSet<String> = uncertain.into_iter().map(|u| u.0).collect();
        let c = &chapters[at];
        let title = c.translated_title.clone().or(c.title.clone()).unwrap_or_else(|| format!("Chapter {}", c.ordinal));
        Ok(ReaderChapter {
            id,
            title,
            left_out: c.left_out,
            paragraphs: rows.iter().map(|p| readable(p, uncertain.contains(&p.id), &mut beside)).collect(),
            previous_id: at.checked_sub(1).map(|i| chapters[i].id.clone()),
            next_id: chapters.get(at + 1).map(|c| c.id.clone()),
        })
    }

    pub(crate) async fn reader_note(
        &self,
        id: String,
        category: NoteCategory,
        body: Option<String>,
    ) -> Result<NoteOutcome, Fail> {
        let book = self.current()?;
        let p = book.store.read(|db| repo::find_paragraph(db, &id))?;
        let Some(text) = &p.translated else {
            return Err(Fail::new(ErrorCode::NotFound, "This passage has not been translated yet."));
        };
        if category == NoteCategory::WrongName {
            // Names the passage mentions, so the reader only has to pick one.
            let (shown, source) = (plain_text(text), plain_text(&p.source_text));
            let known = book.store.read(repo::lore)?;
            let candidates = (known.into_iter())
                .filter(|l| l.status != LoreStatus::Rejected && l.supersedes_id.is_none())
                .filter_map(|l| Some((l.target_term.clone()?, l)))
                .filter(|(t, l)| shown.contains(t.as_str()) || source.contains(&l.source_term))
                .map(|(current, l)| NameChoice { entry_id: l.id, current, source: l.source_term })
                .collect();
            return Ok(NoteOutcome::Rename { candidates });
        }
        if p.human_edited {
            return Ok(NoteOutcome::NeedsUnlock { paragraph_id: id });
        }
        let said = body.unwrap_or_default().trim().chars().take(1000).collect::<String>();
        if category == NoteCategory::Other && said.is_empty() {
            return Err(Fail::new(ErrorCode::InvalidInput, "Please say what is wrong."));
        }
        let comment = format!("{} {said}", category.instruction()).trim().to_string();
        let versions = book.store.read(|db| repo::history(db, &id))?;
        let previous_version = versions.iter().find(|v| v.text == *text).map(|v| v.id);
        let settings = self.engine_settings(&book.store).await?;
        let (app, name) = (self.clone(), book.id.clone());
        let engine = Engine::new(book.store.clone(), settings, CancellationToken::new(), move |e| app.emit(&name, e));
        let changed = match engine.revise(std::slice::from_ref(&id), &comment).await? {
            Ok(ids) => !ids.is_empty(),
            Err(Outcome::Paused(_, code)) => {
                let code = code.unwrap_or(ErrorCode::Internal);
                return Err(Fail::new(code, "The provider could not do this right now."));
            }
            Err(_) => false,
        };
        let (note, paragraph) = (said, id.clone());
        book.store.write(move |tx| repo::add_note(tx, &paragraph, category, &note)).await?;
        let paragraph = self.read_paragraph(&book, &id)?;
        let changed = changed && paragraph.text != Some(plain_text(text));
        Ok(NoteOutcome::Retranslated { paragraph, changed, previous_version: previous_version.filter(|_| changed) })
    }

    pub(crate) fn questions(&self, state: Option<QuestionState>) -> Result<Vec<ReaderQuestion>, Fail> {
        if state.is_some_and(|s| s != QuestionState::Open) {
            return Ok(vec![]);
        }
        let book = self.current()?;
        let target = book.store.read(repo::book)?.target_lang;
        let (open, lore, rows) =
            book.store.read(|db| Ok((repo::open_questions(db)?, repo::lore(db)?, repo::all_paragraphs(db)?)))?;
        let view = |(id, q): (i64, NewQuestion)| {
            let l = lore.iter().find(|l| l.id == q.entry_id)?;
            let term = l.target_term.clone().unwrap_or_default();
            let seen = rows.iter().find(|p| Some(&p.id) == l.evidence_paragraph_id.as_ref());
            // The sentence with the name in it, not the whole paragraph.
            let example = seen.and_then(|p| {
                let text = plain_text(p.translated.as_deref()?);
                let at = text.find(&term)?;
                let start = text[..at]
                    .rfind(['.', '!', '?', '”', '。', '！', '？'])
                    .map_or(0, |i| i + text[i..].chars().next().map_or(1, char::len_utf8));
                let end = text[at..].find(['.', '!', '?', '。', '！', '？']);
                let end = end.map_or(text.len(), |i| at + i + text[at + i..].chars().next().map_or(1, char::len_utf8));
                Some(text[start..end].trim().to_string())
            });
            Some(ReaderQuestion {
                id: id as u32,
                chapter_id: seen.map(|p| p.id.split('_').next().unwrap_or_default().into()).unwrap_or_default(),
                kind: q.kind,
                prompt: prompt_for(q.kind, &term, target),
                term,
                source_term: l.source_term.clone(),
                example,
                options: q.options,
                best_guess: q.best_guess,
                state: QuestionState::Open,
                answer: None,
            })
        };
        Ok(open.into_iter().filter_map(view).collect())
    }

    /// Returns a rename to confirm if the answer changes a name already in the text.
    pub(crate) async fn question_answer(&self, id: i64, answer: String) -> Result<Option<RenamePreview>, Fail> {
        let answer = answer.trim().to_string();
        if answer.is_empty() {
            return Err(Fail::new(ErrorCode::InvalidInput, "Please give an answer."));
        }
        let book = self.current()?;
        let asked = book.store.read(repo::open_questions)?.into_iter().find(|q| q.0 == id);
        let asked = asked.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This question was already answered."))?.1;
        let old = book.store.read(repo::lore)?.into_iter().find(|l| l.id == asked.entry_id).and_then(|l| l.target_term);
        let given = answer.clone();
        book.store.write(move |tx| repo::answer_question(tx, id, &given)).await?;
        let left = book.store.read(repo::open_questions)?.len() as u32;
        self.emit(&book.id, AppEvent::QuestionsChanged { open_count: left });
        let about_name = matches!(asked.kind, QuestionKind::Spelling | QuestionKind::TermChoice);
        match old.filter(|o| about_name && *o != answer) {
            Some(old) => {
                let p = self.rename_preview(Some(asked.entry_id), old, answer)?;
                Ok(Some(p).filter(|p| !p.matches.is_empty()))
            }
            None => Ok(None),
        }
    }

    pub(crate) async fn question_dismiss(&self, id: i64) -> Result<(), Fail> {
        let book = self.current()?;
        book.store.write(move |tx| repo::dismiss_question(tx, id)).await?;
        let left = book.store.read(repo::open_questions)?.len() as u32;
        self.emit(&book.id, AppEvent::QuestionsChanged { open_count: left });
        Ok(())
    }

    pub(crate) fn rename_preview(
        &self,
        entry: Option<String>,
        from: String,
        to: String,
    ) -> Result<RenamePreview, Fail> {
        let (from, to) = (from.trim().to_string(), to.trim().to_string());
        if from.is_empty() || to.is_empty() || to.contains("[[") {
            return Err(Fail::new(ErrorCode::InvalidInput, "Please enter both names."));
        }
        let plan = rename::preview(&self.current()?.store, &from, &to)?;
        let preview_id = new_id("rename");
        let clean = |m: &RenameMatch| RenameMatch {
            paragraph_id: m.paragraph_id.clone(),
            before: plain_text(&m.before),
            after: plain_text(&m.after),
        };
        let view = RenamePreview {
            preview_id: preview_id.clone(),
            from,
            to: to.clone(),
            matches: plan.matches.iter().map(clean).collect(),
            locked_skipped: plan.locked_skipped,
        };
        let mut renames = self.s.renames.lock().unwrap();
        renames.clear();
        renames.insert(preview_id, PendingRename { plan, entry, to });
        Ok(view)
    }

    pub(crate) async fn rename_apply(&self, id: String) -> Result<String, Fail> {
        let book = self.current()?;
        let r = self.s.renames.lock().unwrap().remove(&id);
        let r = r.ok_or_else(|| Fail::new(ErrorCode::NotFound, "Please check the changes again."))?;
        let known = book.store.read(repo::lore)?;
        let before = r
            .entry
            .and_then(|e| known.into_iter().find(|l| l.id == e))
            .map(|l| (l.id, l.target_term.unwrap_or_default()));
        if let Some((entry, _)) = before.clone() {
            // Chapters still to come use the new name too.
            book.store.write(move |tx| repo::set_target(tx, &entry, &r.to)).await?;
        }
        let batch = rename::apply(&book.store, r.plan).await?;
        self.s.renamed.lock().unwrap().insert(batch.clone(), before);
        Ok(batch)
    }

    pub(crate) async fn rename_undo(&self, id: String) -> Result<(), Fail> {
        let book = self.current()?;
        let entry = self.s.renamed.lock().unwrap().remove(&id).flatten();
        rename::undo(&book.store, id).await?;
        if let Some((entry, target)) = entry {
            book.store.write(move |tx| repo::set_target(tx, &entry, &target)).await?;
        }
        Ok(())
    }

    pub(crate) fn uncertain(&self) -> Result<Vec<UncertainPassage>, Fail> {
        let book = self.current()?;
        let (list, rows) = book.store.read(|db| Ok((repo::uncertain(db)?, repo::all_paragraphs(db)?)))?;
        let mut out: Vec<UncertainPassage> = Vec::new();
        for (id, reason) in list {
            if let Some(last) = out.last_mut().filter(|l| l.paragraph_id == id) {
                last.reason = format!("{} {reason}", last.reason);
                continue;
            }
            let text = rows.iter().find(|p| p.id == id).and_then(|p| p.translated.as_deref()).map(plain_text);
            out.push(UncertainPassage {
                chapter_id: id.split('_').next().unwrap_or_default().into(),
                text: text.unwrap_or_default(),
                paragraph_id: id,
                reason,
            });
        }
        Ok(out)
    }

    pub(crate) fn history(&self, id: String) -> Result<Vec<ParagraphVersion>, Fail> {
        let list = self.current()?.store.read(|db| repo::history(db, &id))?;
        Ok(list.into_iter().map(|v| ParagraphVersion { text: plain_text(&v.text), ..v }).collect())
    }

    pub(crate) async fn unlock(&self, id: String) -> Result<(), Fail> {
        let book = self.current()?;
        let sql = "UPDATE paragraphs SET human_edited=0 WHERE id=?1";
        Ok(book.store.write(move |tx| Ok(tx.execute(sql, [id]).map(|_| ())?)).await?)
    }

    pub(crate) async fn restore(&self, version: u32) -> Result<ReaderParagraph, Fail> {
        let book = self.current()?;
        let id = book.store.write(move |tx| repo::restore_version(tx, version)).await?;
        let p = self.read_paragraph(&book, &id)?;
        let revision = book.store.read(|db| repo::find_paragraph(db, &id))?.revision;
        self.emit(&book.id, AppEvent::ParagraphChanged { paragraph_id: id, revision });
        Ok(p)
    }
}
