//! Questions about one passage, answered by the model that checks translations.

use crate::{App, Fail, find::elsewhere};
use iveq_pipeline::{Engine, Outcome, ask::Question};
use iveq_store::editor;
use iveq_types::*;
use tokio_util::sync::CancellationToken;

const LONGEST: usize = 1000;
const PLACES: usize = 6;

fn short(s: &str) -> String {
    s.trim().chars().take(LONGEST).collect()
}

impl App {
    pub(crate) async fn passage_ask(
        &self,
        paragraph: String,
        marked: Option<String>,
        question: String,
    ) -> Result<PassageQuestion, Fail> {
        let question = short(&question);
        if question.is_empty() {
            return Err(Fail::new(ErrorCode::InvalidInput, "Please enter a question."));
        }
        let book = self.current()?;
        let settings = self.engine_settings(&book.store).await?;
        let stop = CancellationToken::new();
        {
            let mut slot = self.s.asking.lock().unwrap();
            if slot.is_some() {
                return Err(Fail::new(ErrorCode::JobActive, "Another question is still being answered."));
            }
            *slot = Some(stop.clone());
        }
        // Emptied even if the window stops waiting for the answer.
        struct Slot(App);
        impl Drop for Slot {
            fn drop(&mut self) {
                *self.0.s.asking.lock().unwrap() = None;
                self.0.s.ended.notify_waiters();
            }
        }
        let _slot = Slot(self.clone());
        let marked = marked.map(|m| short(&m)).filter(|m| !m.is_empty());
        let places = match &marked {
            Some(m) => elsewhere(book.store.read(editor::in_order)?, m, &paragraph, PLACES),
            None => vec![],
        };
        let (app, name) = (self.clone(), book.id.clone());
        let engine = Engine::new(book.store.clone(), settings, stop, move |e| app.emit(&name, e));
        match engine.ask(Question { paragraph, marked, question, elsewhere: places }).await? {
            Ok(Some(answer)) => {
                self.touched(&book, &answer.paragraph_id)?;
                Ok(answer)
            }
            Ok(None) => Err(Fail::new(ErrorCode::Internal, "The model gave no usable answer. Please try again.")),
            Err(Outcome::Paused(_, Some(ErrorCode::BudgetReached))) => {
                Err(Fail::new(ErrorCode::BudgetReached, "Your spending limit for this book was reached."))
            }
            Err(Outcome::Paused(_, code)) => {
                Err(Fail::new(code.unwrap_or(ErrorCode::Internal), "The provider could not do this right now."))
            }
            Err(_) => Err(Fail::new(ErrorCode::InvalidInput, "Stopped.")),
        }
    }

    pub(crate) async fn passage_question_delete(&self, id: u32) -> Result<(), Fail> {
        let book = self.current()?;
        let paragraph = book.store.write(move |tx| editor::delete_answer(tx, id)).await?;
        self.touched(&book, &paragraph).map(|_| ())
    }

    pub(crate) fn passage_ask_stop(&self) {
        if let Some(stop) = self.s.asking.lock().unwrap().as_ref() {
            stop.cancel();
        }
    }

    /// Stops a question and waits until the book is no longer in use.
    pub(crate) async fn passage_ask_end(&self) {
        loop {
            let ended = self.s.ended.notified();
            tokio::pin!(ended);
            ended.as_mut().enable();
            match self.s.asking.lock().unwrap().as_ref() {
                Some(stop) => stop.cancel(),
                None => return,
            }
            ended.await;
        }
    }
}
