//! What the model wrote, in the language of the interface.

use crate::{App, Fail};
use iveq_pipeline::{Engine, Outcome};
use iveq_types::*;
use tokio_util::sync::CancellationToken;

const MOST: usize = 100;
const LONGEST: usize = 20_000;

/// Emptied even if the window stops waiting for the answer.
struct Slot(App);

impl Drop for Slot {
    fn drop(&mut self) {
        *self.0.s.noting.lock().unwrap() = None;
        self.0.s.ended.notify_waiters();
    }
}

fn stopped(outcome: Outcome) -> Fail {
    match outcome {
        Outcome::Paused(_, Some(ErrorCode::BudgetReached)) => {
            Fail::new(ErrorCode::BudgetReached, "Your spending limit for this book was reached.")
        }
        Outcome::Paused(_, code) => {
            Fail::new(code.unwrap_or(ErrorCode::Internal), "The provider could not do this right now.")
        }
        _ => Fail::new(ErrorCode::InvalidInput, "Stopped."),
    }
}

impl App {
    pub(crate) async fn notes_translate(
        &self,
        texts: Vec<String>,
        into: TargetLang,
    ) -> Result<Vec<Option<String>>, Fail> {
        if texts.len() > MOST || texts.iter().any(|t| t.trim().is_empty() || t.chars().count() > LONGEST) {
            return Err(Fail::new(ErrorCode::InvalidInput, "This text is too long."));
        }
        let (engine, _slot) = self.beside().await?;
        engine.translate_notes(&texts, into).await?.map_err(stopped)
    }

    /// Looks for meaningful readings in a book that is already translated.
    pub(crate) async fn readings_add(&self) -> Result<(), Fail> {
        let (engine, _slot) = self.beside().await?;
        engine.add_readings().await?.map_err(stopped)
    }

    /// Suggests a text for a note. `None` when the model has nothing certain to say.
    pub(crate) async fn note_draft(&self, paragraph: String, words: String) -> Result<Option<String>, Fail> {
        if words.trim().is_empty() || words.chars().count() > 1000 {
            return Err(Fail::new(ErrorCode::InvalidInput, "Mark some words in the translation first."));
        }
        let (engine, _slot) = self.beside().await?;
        engine.draft_note(&paragraph, words.trim()).await?.map_err(stopped)
    }

    /// An engine for small work beside the translation, one at a time.
    async fn beside(&self) -> Result<(Engine, Slot), Fail> {
        let book = self.current()?;
        let settings = self.engine_settings(&book.store).await?;
        let stop = CancellationToken::new();
        {
            let mut slot = self.s.noting.lock().unwrap();
            if slot.is_some() {
                return Err(Fail::new(ErrorCode::JobActive, "Something else is still being written."));
            }
            *slot = Some(stop.clone());
        }
        let slot = Slot(self.clone());
        let (app, name) = (self.clone(), book.id.clone());
        let engine = Engine::new(book.store.clone(), settings, stop, move |e| app.emit(&name, e));
        Ok((engine, slot))
    }

    /// Stops the work and waits until the book is no longer in use.
    pub(crate) async fn notes_end(&self) {
        loop {
            let ended = self.s.ended.notified();
            tokio::pin!(ended);
            ended.as_mut().enable();
            match self.s.noting.lock().unwrap().as_ref() {
                Some(stop) => stop.cancel(),
                None => return,
            }
            ended.await;
        }
    }
}
