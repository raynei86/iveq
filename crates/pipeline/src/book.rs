//! Moving books in and out of storage.

use crate::chunk;
use iveq_ingest::{
    IngestError,
    append::append,
    book::{Book, Chapter, Paragraph, hash_hex},
    export::{ExportParagraph, ExportSettings, export},
};
use iveq_store::{Store, StoreError, annotations, repo};
use iveq_types::*;
use std::collections::BTreeSet;

#[derive(Debug, thiserror::Error)]
pub enum BookError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Ingest(#[from] IngestError),
    #[error("{0} passage(s) are not ready")]
    NotReady(usize),
}

/// `excluded` chapters keep their place and text, and stay in the original language.
pub async fn save_new(
    store: &Store,
    id: &str,
    lang: (SourceLang, TargetLang),
    book: Book,
    excluded: &[u32],
) -> Result<(), StoreError> {
    let new = repo::NewBook {
        id: id.into(),
        title: book.title,
        source_lang: lang.0,
        target_lang: lang.1,
        format: book.format,
        container: book.container,
        repaired: book.repaired,
        chapters: (book.chapters.into_iter().enumerate())
            .map(|(n, c)| {
                let why = excluded.contains(&(n as u32)).then(|| c.left_out.unwrap_or(LeftOut::Chosen));
                repo::NewChapter { left_out: why, ..stored(c) }
            })
            .collect(),
    };
    store.write(move |tx| repo::create_book(tx, &new)).await
}

fn stored(c: Chapter) -> repo::NewChapter {
    repo::NewChapter {
        title: c.title,
        paragraphs: c.paragraphs.into_iter().map(stored_paragraph).collect(),
        left_out: None,
    }
}

fn stored_paragraph(p: Paragraph) -> repo::NewParagraph {
    repo::NewParagraph {
        kind: p.block.kind,
        source_hash: hash_hex(p.block.source_text.as_bytes()),
        source_text: p.block.source_text,
        token_map: p.block.token_map,
        doc_path: p.doc_path,
        span: p.block.span,
    }
}

/// Puts chapters of another file at the end. `take` holds positions in
/// `file.chapters`. Everything is saved in one step.
pub async fn add_chapters(store: &Store, file: Book, take: BTreeSet<usize>) -> Result<(), BookError> {
    let (container, repaired) = store.read(repo::source_files)?;
    let a = tokio::task::spawn_blocking(move || append(container, repaired, file, &take))
        .await
        .expect("adding does not panic")?;
    let more = repo::MoreChapters {
        container: a.container,
        repaired: a.repaired,
        shifts: a.shifts.into_iter().map(|s| (s.path, s.at, s.by)).collect(),
        labels: a.labels.into_iter().map(stored_paragraph).collect(),
        chapters: a.chapters.into_iter().map(stored).collect(),
    };
    store
        .write(move |tx| {
            let divided = repo::progress(tx)?.1 > 0;
            for n in repo::append_chapters(tx, &more)? {
                let ps = repo::chapter_paragraphs(tx, &chapter_id(n))?;
                let ps: Vec<(String, String)> = ps.into_iter().map(|p| (p.id, p.source_text)).collect();
                // Before the first run nothing is divided yet; that run does it.
                if divided {
                    repo::create_chunks(tx, n, &chunk::group(&ps, chunk::TARGET_TOKENS))?;
                }
            }
            Ok(())
        })
        .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExportMode {
    /// Every chunk must have been approved.
    Approved,
    /// One confirmation from a reader accepts all finished text.
    AcceptAsReader,
    /// Unfinished text stays in the source language and the title says "Draft".
    Draft,
}

/// Chunks that stop an export, with the reason.
pub fn blockers(store: &Store, mode: ExportMode) -> Result<Vec<(String, ChunkStatus)>, StoreError> {
    store.read(|db| {
        let mut out = Vec::new();
        for c in repo::chapters_to_translate(db)? {
            let chunks = repo::chunks(db, &c.id)?;
            if chunks.is_empty() && !repo::chapter_paragraphs(db, &c.id)?.is_empty() {
                out.push((c.id.clone(), ChunkStatus::Pending));
            }
            for k in chunks {
                let ok = match mode {
                    ExportMode::Approved => k.status == ChunkStatus::Approved,
                    ExportMode::AcceptAsReader => {
                        matches!(k.status, ChunkStatus::Approved | ChunkStatus::Translated | ChunkStatus::QaFlaggedLlm)
                    }
                    ExportMode::Draft => true,
                };
                if !ok {
                    out.push((k.id, k.status));
                }
            }
        }
        Ok(out)
    })
}

/// Without `quotes`, Chinese text gets the marks that suit where the book is from.
pub async fn export_book(
    store: &Store,
    mode: ExportMode,
    layout: bool,
    quotes: Option<ChineseQuotes>,
) -> Result<Vec<u8>, BookError> {
    let stopped = blockers(store, mode)?.len();
    if stopped > 0 {
        return Err(BookError::NotReady(stopped));
    }
    let (container, repaired, paragraphs, book, mut readings, mut notes) = store.read(|db| {
        let (container, repaired) = repo::source_files(db)?;
        Ok((
            container,
            repaired,
            repo::all_paragraphs(db)?,
            repo::book(db)?,
            annotations::readings(db, None)?,
            annotations::notes(db, None)?,
        ))
    })?;
    let paragraphs: Vec<ExportParagraph> = (paragraphs.into_iter())
        .map(|p| ExportParagraph {
            doc_path: p.doc_path,
            span: p.span,
            source_text: p.source_text,
            token_map: p.token_map,
            translated: p.translated,
            readings: (readings.remove(&p.id).unwrap_or_default().into_iter()).map(|r| (r.words, r.reading)).collect(),
            notes: (notes.remove(&p.id).unwrap_or_default().into_iter()).map(|n| (n.words, n.body)).collect(),
        })
        .collect();
    let settings = ExportSettings {
        lang: book.target_lang,
        layout,
        draft: mode == ExportMode::Draft,
        // The format allows no parts of a second here.
        modified: format!("{}Z", &repo::now()[..19]),
        quotes: quotes.unwrap_or(ChineseQuotes::usual(book.source_lang)),
    };
    let bytes = tokio::task::spawn_blocking(move || export(container, &repaired, &paragraphs, &settings))
        .await
        .expect("export does not panic")?;
    if mode == ExportMode::AcceptAsReader {
        // Recorded as the reader's acceptance, never as a review.
        store
            .write(|tx| {
                tx.execute(
                    "UPDATE chunks SET status='approved', approved_via='reader_accepted', approved_at=?1 WHERE status IN ('translated','qa_flagged_llm')",
                    [repo::now()],
                )?;
                Ok(())
            })
            .await?;
    }
    Ok(bytes)
}
