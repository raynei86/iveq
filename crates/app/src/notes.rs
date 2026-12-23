//! What the model wrote, in the language of the interface.

use crate::{App, Fail};
use iveq_pipeline::{Engine, Outcome};
use iveq_types::*;
use tokio_util::sync::CancellationToken;

const MOST: usize = 100;
const LONGEST: usize = 20_000;

impl App {
    pub(crate) async fn notes_translate(
        &self,
        texts: Vec<String>,
        into: TargetLang,
    ) -> Result<Vec<Option<String>>, Fail> {
        if texts.len() > MOST || texts.iter().any(|t| t.trim().is_empty() || t.chars().count() > LONGEST) {
            return Err(Fail::new(ErrorCode::InvalidInput, "This text is too long."));
        }
        let book = self.current()?;
        let settings = self.engine_settings(&book.store).await?;
        let stop = CancellationToken::new();
        {
            let mut slot = self.s.noting.lock().unwrap();
            if slot.is_some() {
                return Err(Fail::new(ErrorCode::JobActive, "Other notes are still being translated."));
            }
            *slot = Some(stop.clone());
        }
        // Emptied even if the window stops waiting for the answer.
        struct Slot(App);
        impl Drop for Slot {
            fn drop(&mut self) {
                *self.0.s.noting.lock().unwrap() = None;
                self.0.s.ended.notify_waiters();
            }
        }
        let _slot = Slot(self.clone());
        let (app, name) = (self.clone(), book.id.clone());
        let engine = Engine::new(book.store.clone(), settings, stop, move |e| app.emit(&name, e));
        match engine.translate_notes(&texts, into).await? {
            Ok(done) => Ok(done),
            Err(Outcome::Paused(_, Some(ErrorCode::BudgetReached))) => {
                Err(Fail::new(ErrorCode::BudgetReached, "Your spending limit for this book was reached."))
            }
            Err(Outcome::Paused(_, code)) => {
                Err(Fail::new(code.unwrap_or(ErrorCode::Internal), "The provider could not do this right now."))
            }
            Err(_) => Err(Fail::new(ErrorCode::InvalidInput, "Stopped.")),
        }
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
