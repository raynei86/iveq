//! Moving books in and out of storage.

use iveq_ingest::{
    IngestError,
    book::{Book, hash_hex},
    export::{ExportParagraph, ExportSettings, export},
};
use iveq_store::{Store, StoreError, repo};
use iveq_types::*;

#[derive(Debug, thiserror::Error)]
pub enum BookError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Ingest(#[from] IngestError),
    #[error("{0} passage(s) are not ready")]
    NotReady(usize),
}

/// `excluded` chapters keep their place and stay in the original language.
pub async fn save_new(
    store: &Store,
    id: &str,
    lang: SourceLang,
    book: Book,
    excluded: &[u32],
) -> Result<(), StoreError> {
    let new = repo::NewBook {
        id: id.into(),
        title: book.title,
        source_lang: lang,
        format: book.format,
        container: book.container,
        repaired: book.repaired,
        chapters: (book.chapters.into_iter().enumerate())
            .map(|(n, c)| repo::NewChapter {
                title: c.title,
                paragraphs: (c.paragraphs.into_iter())
                    .filter(|_| !excluded.contains(&(n as u32)))
                    .map(|p| repo::NewParagraph {
                        kind: p.block.kind,
                        source_hash: hash_hex(p.block.source_text.as_bytes()),
                        source_text: p.block.source_text,
                        token_map: p.block.token_map,
                        doc_path: p.doc_path,
                        span: p.block.span,
                    })
                    .collect(),
            })
            .collect(),
    };
    store.write(move |tx| repo::create_book(tx, &new)).await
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

pub async fn export_book(store: &Store, mode: ExportMode, english_layout: bool) -> Result<Vec<u8>, BookError> {
    let stopped = blockers(store, mode)?.len();
    if stopped > 0 {
        return Err(BookError::NotReady(stopped));
    }
    let (container, repaired, paragraphs) = store.read(|db| {
        let (container, repaired) = repo::source_files(db)?;
        Ok((container, repaired, repo::all_paragraphs(db)?))
    })?;
    let paragraphs: Vec<ExportParagraph> = (paragraphs.into_iter())
        .map(|p| ExportParagraph {
            doc_path: p.doc_path,
            span: p.span,
            source_text: p.source_text,
            token_map: p.token_map,
            translated: p.translated,
        })
        .collect();
    let settings = ExportSettings { english_layout, draft: mode == ExportMode::Draft };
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
