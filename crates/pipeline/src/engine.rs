//! Runs a whole book. Every step is saved before the next begins, so stopping at
//! any moment, including a power cut, loses at most the requests in flight.

use crate::{chunk, extract, prompt, review, ruby, series, translate};
use iveq_llm::{
    client::{Chat, ChatReply, ChatRequest, LlmError},
    cost::{self, Price},
    wire::Wire,
};
use iveq_store::{
    Store, StoreError,
    repo::{self, ChapterRow},
};
use iveq_types::*;
use jiff::Timestamp;
use serde_json::Value;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const NETWORK_TRIES: u32 = 6;
const FAILURES_BEFORE_PAUSE: u32 = 3;

#[derive(Clone)]
pub struct StageModel {
    pub chat: Arc<dyn Chat>,
    pub model: String,
    pub thinking: bool,
    pub temperature: Option<f32>,
    pub price: Option<Price>,
}

#[derive(Clone)]
pub struct Settings {
    pub translator: StageModel,
    pub extractor: StageModel,
    /// `None` skips the review for meaning.
    pub critic: Option<StageModel>,
    /// Reader view fixes serious remarks once and keeps going; Editor view leaves
    /// every decision to the person. Fixed for the length of a run.
    pub policy: ViewMode,
    pub pause_after_first_chapter: bool,
    /// Stop a few chapters after the one being read, unless the book is set to be
    /// translated as a whole.
    pub follow_reader: bool,
    pub spending_limit_micros: Option<i64>,
    /// Send nothing while DeepSeek charges more, except what a person asks for.
    pub off_peak: bool,
    /// Replaced in tests.
    pub clock: fn() -> Timestamp,
    pub chunk_tokens: u32,
    pub reviews_at_once: usize,
    /// First network retry delay; it doubles each time.
    pub backoff: Duration,
}

impl Settings {
    pub fn new(translator: StageModel) -> Self {
        let critic = StageModel { thinking: true, temperature: None, ..translator.clone() };
        Self {
            extractor: translator.clone(),
            critic: Some(critic),
            translator,
            policy: ViewMode::Reader,
            pause_after_first_chapter: true,
            follow_reader: false,
            spending_limit_micros: None,
            off_peak: false,
            clock: Timestamp::now,
            chunk_tokens: chunk::TARGET_TOKENS,
            reviews_at_once: 3,
            backoff: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// `failed` chunks still need another try or a person.
    Finished {
        failed: u32,
    },
    Paused(PauseReason, Option<ErrorCode>),
    Cancelled,
}

/// Why work cannot go on. Problems with a single passage are not in here.
pub(crate) enum Stop {
    Cancelled,
    Pause(PauseReason, Option<ErrorCode>),
    Store(StoreError),
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Self {
        Stop::Store(e)
    }
}

type Events = Arc<dyn Fn(AppEvent) + Send + Sync>;

#[derive(Clone)]
pub struct Engine {
    pub(crate) store: Store,
    pub(crate) settings: Arc<Settings>,
    events: Events,
    cancel: CancellationToken,
    /// Held by the one request that waits for cheaper hours on behalf of all.
    waiting: Arc<tokio::sync::Mutex<()>>,
}

/// Facts about the book that hold for a whole run.
pub(crate) struct Run {
    /// Absent for small corrections made outside a job.
    pub job: Option<String>,
    pub lang: SourceLang,
    pub target: TargetLang,
    pub wire: Wire,
    pub system: String,
}

/// Unique across restarts, so a late result can never match a newer attempt.
pub(crate) fn new_id(prefix: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = jiff::Timestamp::now().as_nanosecond();
    format!("{prefix}_{nanos:x}_{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

impl Engine {
    pub fn new(
        store: Store,
        settings: Settings,
        cancel: CancellationToken,
        events: impl Fn(AppEvent) + Send + Sync + 'static,
    ) -> Self {
        Self { store, settings: Arc::new(settings), events: Arc::new(events), cancel, waiting: Arc::default() }
    }

    pub(crate) fn emit(&self, e: AppEvent) {
        (self.events)(e);
    }

    /// Translates everything that is still pending, or continues after a stop.
    pub async fn run(&self) -> Result<Outcome, StoreError> {
        let scope = serde_json::json!({"policy": self.settings.policy});
        let job = self
            .store
            .write(move |tx| {
                repo::recover(tx)?;
                repo::open_job(tx, &new_id("job"), &scope)
            })
            .await?;
        let mut reviews = JoinSet::new();
        let result = self.work(&job, &mut reviews).await;
        reviews.shutdown().await;
        let (outcome, state, pause, error) = match result {
            Ok(failed) => (Outcome::Finished { failed }, JobState::Succeeded, None, None),
            Err(Stop::Cancelled) => (Outcome::Cancelled, JobState::Paused, Some(PauseReason::User), None),
            Err(Stop::Pause(p, e)) => (Outcome::Paused(p, e), JobState::Paused, Some(p), e),
            Err(Stop::Store(e)) => {
                // Best effort: the disk may be the problem.
                let id = job.clone();
                let code = e.code();
                let _ = self
                    .store
                    .write(move |tx| repo::set_job(tx, &id, JobState::Paused, Some(PauseReason::Storage), Some(code)))
                    .await;
                return Err(e);
            }
        };
        let id = job.clone();
        self.store
            .write(move |tx| {
                repo::set_job(tx, &id, state, pause, error)?;
                repo::recover(tx)
            })
            .await?;
        self.emit_job(&job, state, pause, error, None)?;
        Ok(outcome)
    }

    async fn work(&self, job: &str, reviews: &mut JoinSet<Result<(), Stop>>) -> Result<u32, Stop> {
        self.divide(self.store.read(repo::chapters_to_translate)?).await?;
        let mut run = Arc::new(self.facts(Some(job.into()))?);
        self.emit_job(job, JobState::Running, None, None, None)?;
        if self.store.read(iveq_store::series::waiting)? {
            series::prepare(self, &run).await?;
            // The voice of the earlier volumes is part of the instructions.
            run = Arc::new(self.facts(Some(job.into()))?);
        }
        // Answers given since the last run may change text that already exists.
        review::refresh_stale(self, &run).await?;
        let mut in_a_row = 0;
        for chapter in self.store.read(repo::chapters_to_translate)? {
            // Read every time, because the person reads on during the run.
            if self.settings.follow_reader
                && let Some(through) = self.store.read(repo::translate_through)?
                && chapter.ordinal > through
                && self.store.read(|db| repo::chapter_pending(db, &chapter.id))?
            {
                review::refresh_stale(self, &run).await?;
                return Err(Stop::Pause(PauseReason::ReadAhead, None));
            }
            for c in self.store.read(|db| repo::chunks(db, &chapter.id))? {
                if self.cancel.is_cancelled() {
                    return Err(Stop::Cancelled);
                }
                let mut status = c.status;
                if status == ChunkStatus::Pending {
                    status = translate::chunk(self, &run, &chapter, &c.id).await?;
                    self.progress(job, &c.id, status)?;
                    in_a_row = if status == ChunkStatus::QaFailedDeterministic { in_a_row + 1 } else { 0 };
                    if in_a_row >= FAILURES_BEFORE_PAUSE {
                        return Err(Stop::Pause(PauseReason::RepeatedFailures, None));
                    }
                }
                // A review that failed in an earlier run gets another chance.
                let unchecked = matches!(c.critic_state, CriticState::NotRun | CriticState::Error);
                let wanted = status == ChunkStatus::Translated && unchecked;
                if wanted && self.settings.critic.is_some() && chapter.ordinal > 0 {
                    if reviews.len() >= self.settings.reviews_at_once {
                        finish(reviews.join_next().await)?;
                    }
                    let (engine, run, chapter) = (self.clone(), run.clone(), chapter.id.clone());
                    reviews.spawn(async move { review::chunk(&engine, &run, &chapter, &c.id).await });
                }
            }
            // The chapter notes should describe the corrected text.
            while let Some(r) = reviews.join_next().await {
                finish(Some(r))?;
            }
            if chapter.ordinal > 0 && !chapter.extracted {
                extract::chapter(self, &run, &chapter).await?;
            }
            ruby::find(self, &run, Some(&chapter.id)).await?;
        }
        review::refresh_stale(self, &run).await?;
        ruby::find(self, &run, None).await?;
        Ok(self.store.read(repo::failed)?)
    }

    /// Translates some paragraphs of one chunk again because a person asked, and
    /// returns those that changed. Works while a job is running.
    pub async fn revise(
        &self,
        paragraphs: &[String],
        comment: &str,
    ) -> Result<Result<Vec<String>, Outcome>, StoreError> {
        let run = match self.facts(None) {
            Ok(r) => r,
            Err(Stop::Store(e)) => return Err(e),
            Err(_) => unreachable!("reading facts can only fail in storage"),
        };
        let remarks = paragraphs.iter().map(|p| (p.clone(), vec![comment.to_string()])).collect();
        match review::revise(self, &run, remarks).await {
            Ok(changed) => Ok(Ok(changed)),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }

    /// Does whole parts over because a person asked. Works while a job is running.
    /// Returns how many paragraphs changed.
    pub async fn retry(&self, chunks: &[String]) -> Result<Result<usize, Outcome>, StoreError> {
        let work = async {
            let run = self.facts(None)?;
            let mut changed = 0;
            for id in chunks {
                changed += review::retry(self, &run, id).await?;
                let now = self.store.read(|db| repo::chunk_state(db, id))?;
                self.chunk_changed(id, now.0, now.1, now.2);
            }
            Ok(changed)
        };
        match work.await {
            Ok(changed) => Ok(Ok(changed)),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }

    /// Translates a page that was left out, because a person asked. Works while a job is
    /// running: jobs pass over the page until all of it is translated. If that fails or is
    /// stopped, it stays left out, and the next try goes on from there. `Finished` is the
    /// outcome when the model could not do some of it.
    pub async fn translate_page(&self, chapter: &str) -> Result<Result<(), Outcome>, StoreError> {
        let result = self.page(chapter).await;
        let id = chapter.to_string();
        let translated = self.store.write(move |tx| repo::take_in(tx, &id)).await?;
        match result {
            Ok(()) if translated => Ok(Ok(())),
            Ok(()) => Ok(Err(Outcome::Finished { failed: 1 })),
            Err(Stop::Store(e)) => Err(e),
            Err(Stop::Cancelled) => Ok(Err(Outcome::Cancelled)),
            Err(Stop::Pause(p, e)) => Ok(Err(Outcome::Paused(p, e))),
        }
    }

    async fn page(&self, id: &str) -> Result<(), Stop> {
        let (chapter, _) = self.store.read(|db| repo::chapter(db, id))?;
        self.divide(vec![chapter.clone()]).await?;
        let c = chapter.id.clone();
        self.store.write(move |tx| repo::begin_again(tx, &c)).await?;
        let run = self.facts(None)?;
        // Small doubts become remarks, as for readers. In the Editor view they would make the
        // part wait for a person, who cannot get at it while the page is left out.
        let mut lenient = self.clone();
        Arc::make_mut(&mut lenient.settings).policy = ViewMode::Reader;
        for c in self.store.read(|db| repo::chunks(db, id))?.iter().filter(|c| c.status == ChunkStatus::Pending) {
            if self.cancel.is_cancelled() {
                return Err(Stop::Cancelled);
            }
            let status = translate::chunk(&lenient, &run, &chapter, &c.id).await?;
            if status == ChunkStatus::Translated && self.settings.critic.is_some() {
                review::chunk(self, &run, id, &c.id).await?;
            }
        }
        ruby::find(self, &run, Some(id)).await
    }

    pub(crate) fn facts(&self, job: Option<String>) -> Result<Run, Stop> {
        // With the pages that are left out, since they may be translated later.
        let (info, paragraphs) = self.store.read(|db| Ok((repo::book(db)?, repo::every_paragraph(db)?)))?;
        let sources: Vec<&str> = paragraphs.iter().map(|p| p.source_text.as_str()).collect();
        // One spelling for the whole book keeps the cached prompt prefix identical.
        let wire = Wire::safe_for(&sources);
        let style = info.style.unwrap_or_else(|| prompt::default_style(info.source_lang, info.target_lang));
        let system = prompt::translator_system(&style, info.source_lang, info.target_lang, wire);
        Ok(Run { job, lang: info.source_lang, target: info.target_lang, wire, system })
    }

    async fn divide(&self, chapters: Vec<ChapterRow>) -> Result<(), Stop> {
        let target = self.settings.chunk_tokens;
        self.store
            .write(move |tx| {
                for c in chapters {
                    let ps: Vec<(String, String)> =
                        repo::chapter_paragraphs(tx, &c.id)?.into_iter().map(|p| (p.id, p.source_text)).collect();
                    repo::create_chunks(tx, c.ordinal, &chunk::group(&ps, target))?;
                }
                Ok(())
            })
            .await?;
        Ok(())
    }

    /// One request, with waiting and retrying for network trouble. The inner error
    /// is about this text only; anything that affects the whole job is a `Stop`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn call(
        &self,
        run: &Run,
        stage: Stage,
        chunk: Option<&str>,
        attempt: &str,
        system: &str,
        user: &impl serde::Serialize,
        output_tokens: u32,
        schema: (&'static str, Value),
    ) -> Result<Result<ChatReply, LlmError>, Stop> {
        let with = match stage {
            Stage::Translator => &self.settings.translator,
            Stage::Extractor => &self.settings.extractor,
            Stage::Critic => self.settings.critic.as_ref().unwrap_or(&self.settings.translator),
        };
        self.call_with(run, with, stage, chunk, attempt, system, user, output_tokens, schema).await
    }

    /// The same, with a model setup that differs from the one chosen for the stage.
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn call_with(
        &self,
        run: &Run,
        with: &StageModel,
        stage: Stage,
        chunk: Option<&str>,
        attempt: &str,
        system: &str,
        user: &impl serde::Serialize,
        output_tokens: u32,
        schema: (&'static str, Value),
    ) -> Result<Result<ChatReply, LlmError>, Stop> {
        let user = serde_json::to_string(user).expect("prompt data serializes");
        let request = ChatRequest {
            model: with.model.clone(),
            system: system.into(),
            estimated_input: chunk::estimate_tokens(system) + chunk::estimate_tokens(&user),
            user,
            temperature: with.temperature,
            thinking: with.thinking,
            // Thinking counts as output.
            max_tokens: output_tokens + if with.thinking { 16_000 } else { 0 },
            schema_name: schema.0,
            schema: schema.1,
        };
        for attempt_no in 1.. {
            if let (Some(job), Some(price)) = (&run.job, &with.price)
                && price.deepseek_peak > 1.0
            {
                self.cheaper_hours(job).await?;
            }
            if let Some(limit) = self.settings.spending_limit_micros
                && self.store.read(repo::spent)? >= limit
            {
                return Err(Stop::Pause(PauseReason::SpendingLimit, Some(ErrorCode::BudgetReached)));
            }
            let result = tokio::select! {
                r = with.chat.chat(&request) => r,
                () = self.cancel.cancelled() => return Err(Stop::Cancelled),
            };
            self.record(run, stage, chunk, attempt, with, &result).await?;
            let error = match result {
                Ok(r) => return Ok(Ok(r)),
                Err(e) => e,
            };
            let code = Some(error.code());
            match &error {
                LlmError::Refused | LlmError::ContextTruncated => return Ok(Err(error)),
                LlmError::KeyInvalid => return Err(Stop::Pause(PauseReason::KeyProblem, code)),
                LlmError::NoCredit => return Err(Stop::Pause(PauseReason::NoCredit, code)),
                LlmError::BadRequest(_) => return Err(Stop::Pause(PauseReason::RepeatedFailures, code)),
                LlmError::RateLimited(_) | LlmError::Unreachable(_) if attempt_no >= NETWORK_TRIES => {
                    return Err(Stop::Pause(PauseReason::ProviderUnreachable, code));
                }
                LlmError::RateLimited(asked) => self.wait(run, attempt_no, *asked, error.code()).await?,
                LlmError::Unreachable(_) => self.wait(run, attempt_no, None, error.code()).await?,
            }
        }
        unreachable!("the loop only ends by returning")
    }

    /// Returns once DeepSeek's busy hours are over, if the person wants to wait for that.
    async fn cheaper_hours(&self, job: &str) -> Result<(), Stop> {
        let clock = self.settings.clock;
        if !self.settings.off_peak || !cost::is_deepseek_peak(clock()) {
            return Ok(());
        }
        let _turn = tokio::select! {
            turn = self.waiting.lock() => turn,
            () = self.cancel.cancelled() => return Err(Stop::Cancelled),
        };
        let mut told = false;
        loop {
            let now = clock();
            let Some(end) = cost::deepseek_peak_end(now) else { break };
            if !told {
                self.emit_job(job, JobState::Running, None, None, Some(end))?;
                told = true;
            }
            // In short steps, because timers stand still while the computer sleeps.
            let left = Duration::from_millis((end.as_millisecond() - now.as_millisecond()).max(1) as u64);
            tokio::select! {
                () = tokio::time::sleep(left.min(Duration::from_secs(30))) => {}
                () = self.cancel.cancelled() => return Err(Stop::Cancelled),
            }
        }
        if told {
            self.emit_job(job, JobState::Running, None, None, None)?;
        }
        Ok(())
    }

    async fn wait(&self, run: &Run, attempt: u32, asked: Option<Duration>, reason: ErrorCode) -> Result<(), Stop> {
        let mut delay = self.settings.backoff * 2u32.pow(attempt - 1);
        // Spread requests out so parallel ones do not all return together.
        delay += delay.mul_f64(f64::from(jiff::Timestamp::now().subsec_microsecond() % 1000) / 4000.0);
        if let Some(a) = asked {
            delay = delay.max(a.min(Duration::from_secs(300)));
        }
        let at = jiff::Timestamp::now() + delay;
        self.emit(AppEvent::JobBackoff {
            job_id: run.job.clone().unwrap_or_default(),
            provider_id: String::new(),
            resume_at: at.to_string(),
            reason,
        });
        tokio::select! {
            () = tokio::time::sleep(delay) => Ok(()),
            () = self.cancel.cancelled() => Err(Stop::Cancelled),
        }
    }

    async fn record(
        &self,
        run: &Run,
        stage: Stage,
        chunk: Option<&str>,
        attempt: &str,
        with: &StageModel,
        result: &Result<ChatReply, LlmError>,
    ) -> Result<(), Stop> {
        let ok = result.as_ref().ok();
        let usage = ok.map(|r| r.usage).unwrap_or_default();
        let cost = with.price.map(|p| p.cost_micros(&usage, (self.settings.clock)()));
        let call = repo::Call {
            job_id: run.job.clone(),
            chunk_id: chunk.map(Into::into),
            attempt_id: attempt.into(),
            stage,
            model: with.model.clone(),
            prompt_version: prompt::VERSION,
            input_tokens: usage.input,
            cached_tokens: usage.cached,
            output_tokens: usage.output,
            estimated: usage.estimated,
            cost_micros: cost,
            latency_ms: ok.map_or(0, |r| r.latency_ms),
            outcome: match result {
                Ok(r) if r.truncated => "truncated".into(),
                Ok(_) => "ok".into(),
                Err(e) => e.code().as_str().into(),
            },
            raw_response: ok.filter(|r| r.truncated).map(|r| r.text.clone()),
        };
        self.store.write(move |tx| repo::record_call(tx, &call)).await?;
        if ok.is_some() {
            self.emit(AppEvent::JobUsage {
                job_id: run.job.clone().unwrap_or_default(),
                input_tokens: usage.input,
                cached_tokens: usage.cached,
                output_tokens: usage.output,
                cost_micros: cost.unwrap_or(0),
                estimated: usage.estimated || cost.is_none(),
            });
        }
        Ok(())
    }

    fn progress(&self, job: &str, chunk: &str, status: ChunkStatus) -> Result<(), Stop> {
        let (done, total) = self.store.read(repo::progress)?;
        self.emit(AppEvent::JobProgress { job_id: job.into(), done, total, current_chunk_id: Some(chunk.into()) });
        self.chunk_changed(chunk, status, CriticState::NotRun, 0);
        Ok(())
    }

    pub(crate) fn chunk_changed(&self, id: &str, status: ChunkStatus, critic_state: CriticState, open_issues: u32) {
        self.emit(AppEvent::ChunkChanged { chunk_id: id.into(), status, critic_state, open_issues });
    }

    fn emit_job(
        &self,
        id: &str,
        state: JobState,
        pause_reason: Option<PauseReason>,
        error_code: Option<ErrorCode>,
        waiting_until: Option<Timestamp>,
    ) -> Result<(), StoreError> {
        let (done, total) = self.store.read(repo::progress)?;
        let policy = self.settings.policy;
        let kind = JobKind::Translate;
        let waiting_until = waiting_until.map(|t| t.to_string());
        self.emit(AppEvent::JobState {
            job: JobView { id: id.into(), kind, state, policy, done, total, pause_reason, error_code, waiting_until },
        });
        Ok(())
    }
}

fn finish(r: Option<Result<Result<(), Stop>, tokio::task::JoinError>>) -> Result<(), Stop> {
    match r {
        Some(Ok(r)) => r,
        Some(Err(e)) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
        _ => Ok(()),
    }
}
