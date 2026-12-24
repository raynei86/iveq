//! Adding new chapters to a book that is already on the shelf.

use crate::{
    App, Fail, Open,
    books::{blocking, opening, read_book},
    new_id,
};
use iveq_ingest::{
    book::{Book, TextRules},
    compare::{Known, Pieces, Row, compare, diff},
};
use iveq_pipeline::book::add_chapters;
use iveq_store::repo;
use iveq_types::*;
use std::{collections::BTreeSet, sync::Arc};

pub(crate) struct Adding {
    id: String,
    /// The open book this was compared with.
    book: String,
    file: Book,
    known: Vec<Known>,
    /// Plain paragraphs of every chapter the book has.
    have: Vec<Vec<String>>,
}

fn plain(c: &iveq_ingest::book::Chapter) -> Vec<String> {
    c.paragraphs.iter().map(|p| plain_text(&p.block.source_text)).collect()
}

fn language(l: SourceLang) -> &'static str {
    match l {
        SourceLang::Ja => "Japanese",
        SourceLang::Zh => "Chinese",
        SourceLang::Ko => "Korean",
    }
}

impl App {
    fn idle(&self, book: &str) -> Result<(), Fail> {
        match self.is_running(book) {
            true => Err(Fail::new(ErrorCode::JobActive, "Pause the translation first, then add chapters.")),
            false => Ok(()),
        }
    }

    /// Reads a file and says which of its chapters the book does not have.
    pub(crate) async fn chapters_pick(&self) -> Result<Option<AddPreview>, Fail> {
        let open = self.current()?;
        self.idle(&open.id)?;
        let Some(path) = self.s.host.pick_open(crate::Pick::Novel).await else { return Ok(None) };
        let (adding, preview) = blocking(move || {
            let file = read_book(&path, &TextRules::default())?;
            let (info, mut chapters, rows) =
                open.store.read(|db| Ok((repo::book(db)?, repo::chapter_nodes(db)?, repo::every_paragraph(db)?)))?;
            let mut have = vec![Vec::new(); chapters.len()];
            let at: std::collections::HashMap<&str, usize> =
                chapters.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
            for p in &rows {
                if let Some(i) = at.get(p.id.split('_').next().unwrap_or_default()) {
                    have[*i].push(plain_text(&p.source_text));
                }
            }
            // New chapters come after the story, not after the pages that close the book.
            let story = chapters.iter().rposition(|c| c.left_out.is_none()).map_or(0, |i| i + 1);
            let texts: Vec<_> = file.chapters[1..].iter().map(plain).collect();
            let mut known = compare(&have[..story], &texts);
            let squeeze = |c: &[String]| c.concat().split_whitespace().collect::<String>();
            let closing: Vec<String> = have[story..].iter().map(|c| squeeze(c)).collect();
            for (k, text) in known.iter_mut().zip(&texts).filter(|(k, _)| matches!(k, Known::New | Known::Unplaced)) {
                if let Some(i) = closing.iter().position(|c| *c == squeeze(text)) {
                    *k = Known::Same(story + i);
                }
            }
            chapters.truncate(story);
            let mut warnings = file.warnings.clone();
            if let Some(l) = file.guessed_lang.filter(|l| *l != info.source_lang) {
                let (new, old) = (language(l), language(info.source_lang));
                warnings.insert(0, format!("This file looks {new}, but the book is {old}. Is it the right one?"));
            }
            let listed = file.chapters[1..].iter().zip(&known).enumerate().map(|(i, (c, k))| AddedChapter {
                index: i as u32 + 1,
                title: c.title.clone(),
                opening: opening(c),
                left_out: c.left_out,
                characters: plain(c).iter().map(|p| p.chars().count() as u32).sum(),
                state: match k {
                    Known::New => AddedState::New,
                    Known::Same(_) => AddedState::Same,
                    Known::Changed(_) => AddedState::Changed,
                    Known::Unplaced => AddedState::Unplaced,
                },
            });
            let id = new_id("adding");
            let preview = AddPreview {
                preview_id: id.clone(),
                last_chapter: chapters.last().and_then(|c| c.title.clone()),
                chapters: listed.collect(),
                warnings,
            };
            Ok::<_, Fail>((Adding { id, book: open.id.clone(), file, known, have }, preview))
        })
        .await?;
        *self.s.adding.lock().unwrap() = Some(adding);
        Ok(Some(preview))
    }

    /// What changed in a chapter the book already has. Original text only.
    pub(crate) fn chapters_diff(&self, preview: String, index: u32) -> Result<Vec<DiffRow>, Fail> {
        let adding = self.s.adding.lock().unwrap();
        let gone = || Fail::new(ErrorCode::NotFound, "Please choose the file again.");
        let a = adding.as_ref().filter(|a| a.id == preview).ok_or_else(gone)?;
        let i = (index as usize).checked_sub(1).ok_or_else(gone)?;
        let (Some(Known::Changed(n) | Known::Same(n)), Some(new)) = (a.known.get(i), a.file.chapters.get(i + 1)) else {
            return Err(gone());
        };
        let side = |p: Option<Pieces>| {
            p.map(|p| p.into_iter().map(|(text, changed)| DiffPiece { text, changed }).collect::<Vec<_>>())
        };
        Ok((diff(&a.have[*n], &plain(new)).into_iter())
            .map(|r| match r {
                Row::Same(n) => DiffRow { same: n as u32, old: None, new: None },
                Row::Differs(old, new) => DiffRow { same: 0, old: side(old), new: side(new) },
            })
            .collect())
    }

    pub(crate) async fn chapters_add(&self, preview: String, indexes: Vec<u32>) -> Result<u32, Fail> {
        let open = self.current()?;
        self.idle(&open.id)?;
        let adding = {
            let mut slot = self.s.adding.lock().unwrap();
            let a = slot.as_ref().filter(|a| a.id == preview && a.book == open.id);
            let a = a.ok_or_else(|| Fail::new(ErrorCode::NotFound, "Please choose the file again."))?;
            // Only what was offered: anything else is in the book already.
            let offered = |i: &u32| *i > 0 && a.known.get(*i as usize - 1) == Some(&Known::New);
            if indexes.is_empty() || !indexes.iter().all(offered) {
                return Err(Fail::new(ErrorCode::InvalidInput, "Choose at least one new chapter."));
            }
            slot.take().expect("checked above")
        };
        let take: BTreeSet<usize> = indexes.iter().map(|i| *i as usize).collect();
        let count = take.len() as u32;
        add_chapters(&open.store, adding.file, take).await?;
        // The same book with fresh knowledge of its pictures and repeated lines.
        let again = Open {
            id: open.id.clone(),
            store: open.store.clone(),
            title: open.title().into(),
            pictures: Default::default(),
            repeats: Default::default(),
        };
        let again = Arc::new(again);
        // Unless another book was opened meanwhile.
        if let Some(o) = self.s.open.lock().unwrap().as_mut().filter(|o| o.id == again.id) {
            *o = again.clone();
        }
        // Someone who reads along gets the next chapters as usual. If that cannot
        // start, the status bar offers it and says why.
        let _ = self.go_on(again, false).await;
        Ok(count)
    }
}
