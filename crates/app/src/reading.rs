//! What reading needs besides the text: the place in the book, and its pictures.

use crate::{App, Fail, Open, books::blocking};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use iveq_ingest::{epub, pictures};
use iveq_store::repo;
use iveq_types::*;
use std::{collections::HashMap, sync::Arc};

/// Anything smaller is decoration, or a rare character drawn as a picture.
const SMALLEST: u32 = 100;
/// Pictures in the middle of a sentence are nearly always such characters.
const SMALLEST_IN_TEXT: u32 = 300;

pub(crate) struct Placed {
    chapter: String,
    /// The paragraph it follows; `None` puts it before the text.
    after: Option<String>,
    file: String,
    in_text: bool,
}

fn place(open: &Open) -> Result<Vec<Placed>, Fail> {
    let ((container, repaired), rows) =
        open.store.read(|db| Ok((repo::source_files(db)?, repo::paragraph_places(db)?)))?;
    // Few people open a copyright page, so pictures around it belong to the story.
    let first = rows.iter().find(|r| !r.left_out).or(rows.first());
    let Some(first) = first.map(|r| r.chapter.clone()) else { return Ok(vec![]) };
    let mut by_page: HashMap<String, Vec<repo::ParagraphPlace>> = HashMap::new();
    for r in rows {
        by_page.entry(r.doc_path.clone()).or_default().push(r);
    }
    let (mut out, mut last) = (Vec::new(), None::<(String, String)>);
    for (page, found) in pictures::pages(container, &repaired)? {
        let text = by_page.get(&page).map_or(&[][..], Vec::as_slice);
        for p in found {
            let before = text.iter().rev().find(|r| r.span.start <= p.at);
            let (chapter, after) = match (before, text.first(), &last) {
                (Some(r), _, _) => (r.chapter.clone(), Some(r.id.clone())),
                (None, Some(r), _) => (r.chapter.clone(), None),
                // A page with nothing but art ends the chapter before it.
                (None, None, Some((c, id))) => (c.clone(), Some(id.clone())),
                (None, None, None) => (first.clone(), None),
            };
            let in_text = before.is_some_and(|r| p.at < r.span.end);
            out.push(Placed { chapter, after, file: p.file, in_text });
        }
        if let Some(r) = text.last().filter(|r| !r.left_out) {
            last = Some((r.chapter.clone(), r.id.clone()));
        }
    }
    Ok(out)
}

impl Open {
    fn placed(&self) -> Result<&[Placed], Fail> {
        if let Some(p) = self.pictures.get() {
            return Ok(p);
        }
        let found = place(self)?;
        Ok(self.pictures.get_or_init(|| found))
    }
}

impl App {
    /// Remembers the passage at the top of the page.
    pub(crate) async fn place_set(&self, paragraph: String) -> Result<(), Fail> {
        Ok(self.current()?.store.write(move |tx| repo::set_place(tx, &paragraph)).await?)
    }

    pub(crate) async fn chapter_pictures(&self, chapter: String) -> Result<Vec<ReaderPicture>, Fail> {
        let open: Arc<Open> = self.current()?;
        blocking(move || {
            let here: Vec<&Placed> = open.placed()?.iter().filter(|p| p.chapter == chapter).collect();
            if here.is_empty() {
                return Ok(vec![]);
            }
            let files: Vec<&str> = here.iter().map(|p| p.file.as_str()).collect();
            let bytes = epub::read_files(&open.store.read(repo::source_files)?.0, &files)?;
            let shown = here.iter().zip(bytes).filter_map(|(p, b)| {
                let (width, height, _) = pictures::measure(&b?)?;
                let smallest = if p.in_text { SMALLEST_IN_TEXT } else { SMALLEST };
                (width.max(height) >= smallest).then(|| ReaderPicture {
                    file: p.file.clone(),
                    after: p.after.clone(),
                    width,
                    height,
                })
            });
            Ok(shown.collect())
        })
        .await
    }

    /// The picture itself, as an address the page can show.
    pub(crate) async fn picture_get(&self, file: String) -> Result<String, Fail> {
        let open: Arc<Open> = self.current()?;
        blocking(move || {
            let missing = || Fail::new(ErrorCode::NotFound, "This picture is not in the book.");
            if !open.placed()?.iter().any(|p| p.file == file) {
                return Err(missing());
            }
            let container = open.store.read(repo::source_files)?.0;
            let bytes = epub::read_files(&container, &[&file])?.remove(0).ok_or_else(missing)?;
            let (_, _, media) = pictures::measure(&bytes).ok_or_else(missing)?;
            Ok(format!("data:{media};base64,{}", STANDARD.encode(bytes)))
        })
        .await
    }
}
