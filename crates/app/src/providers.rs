//! Providers, model choices, cost, and running the translation.

use crate::{App, Fail, Open, Running, keys::name_for, new_id};
use iveq_llm::{
    client::{Chat, ChatRequest, HttpChat},
    cost::Price,
    models,
    translate::{SourceParagraph, check_reply, reply_schema},
};
use iveq_pipeline::{Engine, Outcome, Settings, StageModel, chunk::estimate_tokens};
use iveq_store::{Store, library::Provider, repo, series};
use iveq_types::*;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const STAGES: [Stage; 3] = [Stage::Translator, Stage::Extractor, Stage::Critic];

impl App {
    fn provider(&self, id: &str) -> Result<Provider, Fail> {
        let found = self.s.library.providers()?.into_iter().find(|p| p.id == id);
        found.ok_or_else(|| Fail::new(ErrorCode::NotFound, "This provider was removed."))
    }

    async fn key(&self, p: &Provider) -> Option<String> {
        p.key_ref.as_ref()?;
        let (app, name) = (self.clone(), name_for(&p.id, &p.base_url));
        // Credential stores may wait for the person to unlock them.
        tokio::task::spawn_blocking(move || app.s.keys.get(&name)).await.ok()?
    }

    fn view(p: &Provider) -> ProviderConfig {
        ProviderConfig {
            id: p.id.clone(),
            name: p.name.clone(),
            kind: p.kind,
            base_url: p.base_url.clone(),
            has_key: p.key_ref.as_deref() == Some(&name_for(&p.id, &p.base_url)),
            max_concurrency: p.max_concurrency,
        }
    }

    pub(crate) fn provider_list(&self) -> Result<Vec<ProviderConfig>, Fail> {
        Ok(self.s.library.providers()?.iter().map(Self::view).collect())
    }

    pub(crate) fn provider_save(&self, c: ProviderConfig) -> Result<ProviderConfig, Fail> {
        // Refuses unsafe addresses before anything is stored.
        HttpChat::new(c.kind, &c.base_url, None)?;
        let old = self.s.library.providers()?.into_iter().find(|p| p.id == c.id);
        let id = if c.id.is_empty() { new_id("provider") } else { c.id };
        let name = name_for(&id, &c.base_url);
        let p = Provider {
            key_ref: old.and_then(|o| o.key_ref).filter(|k| *k == name),
            id,
            name: c.name,
            kind: c.kind,
            base_url: c.base_url.trim().trim_end_matches('/').into(),
            max_concurrency: c.max_concurrency.clamp(1, 8),
        };
        self.s.library.save_provider(&p)?;
        self.s.models.lock().unwrap().remove(&p.id);
        Ok(Self::view(&p))
    }

    pub(crate) async fn provider_delete(&self, id: String) -> Result<(), Fail> {
        self.provider_delete_key(id.clone()).await?;
        Ok(self.s.library.delete_provider(&id)?)
    }

    pub(crate) async fn provider_set_key(&self, id: String, key: String, storage: KeyStorage) -> Result<(), Fail> {
        let mut p = self.provider(&id)?;
        let key = key.trim().to_string();
        if key.is_empty() || key.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(Fail::new(ErrorCode::KeyInvalid, "This does not look like an API key."));
        }
        let name = name_for(&p.id, &p.base_url);
        let (app, n) = (self.clone(), name.clone());
        tokio::task::spawn_blocking(move || app.s.keys.set(&n, &key, storage)).await.expect("no panic")?;
        p.key_ref = Some(name);
        Ok(self.s.library.save_provider(&p)?)
    }

    pub(crate) async fn provider_delete_key(&self, id: String) -> Result<(), Fail> {
        let mut p = self.provider(&id)?;
        if self.s.running.lock().unwrap().as_ref().is_some_and(|r| r.providers.contains(&id)) {
            return Err(Fail::new(ErrorCode::JobActive, "Pause the translation first."));
        }
        if let Some(name) = p.key_ref.take() {
            let app = self.clone();
            tokio::task::spawn_blocking(move || app.s.keys.delete(&name)).await.expect("no panic")?;
            self.s.library.save_provider(&p)?;
        }
        Ok(())
    }

    async fn chat(&self, p: &Provider, model: &str) -> Result<HttpChat, Fail> {
        if p.kind == ProviderKind::Local {
            let at = self.s.local.start(model).await?;
            return Ok(HttpChat::new(p.kind, &at.url, Some(at.key))?);
        }
        let key = self.key(p).await;
        if key.is_none() && matches!(p.kind, ProviderKind::Opencode | ProviderKind::OpencodeGo | ProviderKind::Deepseek)
        {
            return Err(Fail::new(ErrorCode::KeyMissing, "Please enter your API key."));
        }
        Ok(HttpChat::new(p.kind, &p.base_url, key)?)
    }

    pub(crate) async fn provider_models(&self, id: String) -> Result<Vec<ModelInfo>, Fail> {
        let p = self.provider(&id)?;
        let key = self.key(&p).await;
        let list = models::list(p.kind, &p.base_url, key.as_deref()).await?;
        self.s.models.lock().unwrap().insert(id, list.clone());
        Ok(list)
    }

    /// Translates one short sentence, which proves key, credit and model at once.
    pub(crate) async fn provider_test(&self, id: String, model: String) -> Result<ProviderTest, Fail> {
        let p = self.provider(&id)?;
        let failed = |f: Fail| ProviderTest {
            ok: false,
            latency_ms: 0,
            structured_output: None,
            context_tokens: None,
            error: Some(f.0),
        };
        let chat = match self.chat(&p, &model).await {
            Ok(c) => c,
            Err(f) => return Ok(failed(f)),
        };
        let sent = [SourceParagraph { id: "ch01_p001".into(), text: "雨が静かに降っていた。".into() }];
        let request = ChatRequest {
            model,
            system: iveq_llm::translate::RULES.into(),
            user: serde_json::json!({"translate": sent}).to_string(),
            temperature: None,
            thinking: false,
            max_tokens: 300,
            estimated_input: 0,
            schema_name: "translation",
            schema: reply_schema(),
        };
        Ok(match chat.chat(&request).await {
            Err(e) => failed(e.into()),
            Ok(r) => match check_reply(&sent, &r.text) {
                Ok(c) if c.good.len() == 1 => ProviderTest {
                    ok: true,
                    latency_ms: r.latency_ms as u32,
                    structured_output: Some(chat.reply_format()),
                    context_tokens: None,
                    error: None,
                },
                _ => failed(Fail::new(ErrorCode::InvalidInput, "This model did not follow the instructions.")),
            },
        })
    }

    pub(crate) fn stage_settings(&self) -> Result<Vec<StageSettings>, Fail> {
        let mut out = Vec::new();
        for s in STAGES {
            out.extend(self.s.library.stage(s)?.map(|x| x.0));
        }
        Ok(out)
    }

    pub(crate) fn stage_settings_set(&self, s: StageSettings) -> Result<(), Fail> {
        let models = self.s.models.lock().unwrap();
        let info = models.get(&s.provider_id).and_then(|l| l.iter().find(|m| m.id == s.model));
        let local = matches!(self.provider(&s.provider_id)?.kind, ProviderKind::Ollama | ProviderKind::Local);
        let price = match info {
            _ if local => Some([0.0, 0.0, 0.0, 1.0]),
            Some(m) => m
                .input_price
                .zip(m.output_price)
                .map(|(i, o)| [i, m.cached_price.unwrap_or(i), o, m.peak_factor.unwrap_or(1.0)]),
            // Keep the price we knew when only another setting changes.
            None => self.s.library.stage(s.stage)?.filter(|x| x.0.model == s.model).and_then(|x| x.1.price),
        };
        Ok(self.s.library.save_stage(&s, price)?)
    }

    async fn stage_model(&self, stage: Stage) -> Result<StageModel, Fail> {
        let none = || Fail::new(ErrorCode::KeyMissing, "Please choose who does the translating first.");
        let (s, extra) = self.s.library.stage(stage)?.ok_or_else(none)?;
        let p = self.provider(&s.provider_id)?;
        let price = extra.price.map(|[input, cached, output, peak]| Price {
            input,
            cached,
            output,
            // Only DeepSeek's own hours are known; elsewhere the base price is used.
            deepseek_peak: if p.kind == ProviderKind::Deepseek { peak } else { 1.0 },
        });
        let chat: Arc<dyn Chat> = Arc::new(self.chat(&p, &s.model).await?);
        Ok(StageModel { chat, model: s.model, thinking: s.thinking, temperature: s.temperature, price })
    }

    pub(crate) async fn engine_settings(&self, store: &Store) -> Result<Settings, Fail> {
        let mut settings = Settings::new(self.stage_model(Stage::Translator).await?);
        settings.extractor = self.stage_model(Stage::Extractor).await?;
        settings.critic = match self.s.library.stage(Stage::Critic)? {
            Some(_) => Some(self.stage_model(Stage::Critic).await?),
            None => None,
        };
        let book = store.read(repo::settings)?;
        settings.policy = book.view.unwrap_or(ViewMode::Reader);
        settings.spending_limit_micros = book.spending_limit_micros;
        settings.follow_reader = true;
        // The person was told that names may then be wrong. They stay open to answer later.
        settings.pause_after_first_chapter = !book.whole_book;
        settings.off_peak = book.off_peak;
        settings.clock = self.s.clock;
        Ok(settings)
    }

    /// Ratios measured on real runs in three languages (docs/spikes/m2-live.md).
    pub(crate) fn cost_estimate(&self) -> Result<CostEstimate, Fail> {
        let book = self.current()?;
        let (mut left, mut chapters) = (0u64, std::collections::BTreeSet::new());
        for p in book.store.read(repo::all_paragraphs)? {
            if p.translated.is_none() {
                left += u64::from(estimate_tokens(&p.source_text));
                chapters.insert(p.id.split('_').next().unwrap_or_default().to_string());
            }
        }
        let mut total = 0.0;
        let (mut peak, mut can_wait) = (1.0f64, false);
        let earlier = if book.store.read(series::waiting)? { book.store.read(series::volumes)? } else { vec![] };
        let mut assumptions = vec![match earlier.len() {
            0 => "Estimated from the length of the book.".to_string(),
            1 => "Estimated from the length of the book and the earlier volume.".into(),
            n => format!("Estimated from the length of the book and the {n} earlier volumes."),
        }];
        if !earlier.is_empty()
            && let Some((_, extra)) = self.s.library.stage(Stage::Extractor)?
            && let Some([i, _, o, _]) = extra.price
        {
            // Measured in docs/spikes/series-matching.md: reading, scanning, comparing.
            let before: u32 = earlier.iter().flat_map(|v| &v.parts).map(|p| estimate_tokens(p)).sum();
            let (before, original) = (f64::from(before), left as f64);
            let comparisons = (original / 30_000.0).ceil() + 1.0;
            total += (before * 1.3 + original * 1.2 + comparisons * 10_000.0) * i;
            total += (before * 0.35 + original * 0.3 + comparisons * 4_000.0) * o;
        }
        for (stage, input, output) in
            [(Stage::Translator, 1.9, 0.75), (Stage::Extractor, 1.7, 0.25), (Stage::Critic, 2.8, 1.0)]
        {
            let Some((s, extra)) = self.s.library.stage(stage)? else { continue };
            let Some([i, _, o, p]) = extra.price else {
                assumptions.push("The price of this model is not known, so the real cost may differ.".into());
                continue;
            };
            let thinking = if s.thinking { 5.0 } else { 0.0 };
            total += left as f64 * (input * i + (output + thinking) * o);
            peak = peak.max(p);
            can_wait |= p > 1.0 && self.provider(&s.provider_id)?.kind == ProviderKind::Deepseek;
        }
        assumptions.dedup();
        let count = chapters.len().max(1) as f64;
        Ok(CostEstimate {
            per_chapter_micros: (total / count) as i64,
            low_micros: (total * 0.7) as i64,
            high_micros: (total * 1.4 * peak) as i64,
            peak_factor: peak,
            can_wait,
            assumptions,
        })
    }

    pub(crate) fn jobs(&self) -> Result<Vec<JobView>, Fail> {
        Ok(self.s.running.lock().unwrap().iter().map(|r| r.view.clone()).collect())
    }

    pub(crate) async fn job_start(&self, kind: JobKind, scope: JobScope) -> Result<String, Fail> {
        if kind != JobKind::Translate {
            return Err(Fail::new(ErrorCode::InvalidInput, "This is not available in this version."));
        }
        let book = self.current()?;
        let limit = scope.spending_limit_micros;
        book.store
            .write(move |tx| {
                let mut s = repo::settings(tx)?;
                s.spending_limit_micros = limit;
                s.whole_book = scope.whole_book.unwrap_or(s.whole_book);
                s.off_peak = scope.wait_for_off_peak.unwrap_or(s.off_peak);
                repo::save_settings(tx, &s)
            })
            .await?;
        self.job_run(book, true).await
    }

    /// Starts, continues, or tries failed passages again.
    pub(crate) async fn job_resume(&self) -> Result<String, Fail> {
        let book = self.current()?;
        // Pressed twice, or on a button from just before the run began. It is what they want.
        let id = self.s.running.lock().unwrap().as_ref().filter(|r| r.book.id == book.id).map(|r| r.view.id.clone());
        match id {
            Some(id) => Ok(id),
            None => self.job_run(book, true).await,
        }
    }

    /// The person opened a chapter. Translation goes on by itself only if it had
    /// stopped to wait for them; `jump` asks for everything up to this chapter.
    pub(crate) async fn reading_at(&self, chapter: String, jump: bool) -> Result<bool, Fail> {
        let book = self.current()?;
        // Saved before looking for a run. A run looks at it again as it ends.
        let further = book.store.write(move |tx| repo::read_to(tx, &chapter, jump)).await?;
        self.go_on(book, jump).await?;
        Ok(further)
    }

    /// Continues if the last run stopped to wait for the reader, or if `asked`.
    pub(crate) async fn go_on(&self, book: Arc<Open>, asked: bool) -> Result<(), Fail> {
        if self.s.running.lock().unwrap().is_some() {
            return Ok(());
        }
        let go = book.store.read(|db| {
            // A whole book waits like this only after chapters were added. How much
            // to spend on those is for the person to say.
            let waited = !repo::settings(db)?.whole_book
                && repo::unfinished_job(db)?
                    .is_some_and(|j| j.1 == JobState::Paused && j.2 == Some(PauseReason::ReadAhead));
            Ok((waited || asked) && repo::pending_ahead(db)?)
        })?;
        if go {
            match self.job_run(book, false).await {
                Err(e) if e.0.code != ErrorCode::JobActive => return Err(e),
                _ => {}
            }
        }
        Ok(())
    }

    async fn job_run(&self, book: Arc<Open>, retry_failed: bool) -> Result<String, Fail> {
        let settings = self.engine_settings(&book.store).await?;
        let retry = retry_failed && settings.policy == ViewMode::Reader;
        let (cancel, id) = (CancellationToken::new(), new_id("run"));
        let used = |s: Stage| Ok::<_, Fail>(self.s.library.stage(s)?.map(|s| s.0.provider_id));
        let used = [used(Stage::Translator)?, used(Stage::Extractor)?, used(Stage::Critic)?];
        let providers = used.into_iter().flatten().collect();
        {
            let mut running = self.s.running.lock().unwrap();
            if let Some(r) = running.as_ref() {
                let which = if r.book.id == book.id {
                    "This book is already being translated."
                } else {
                    "Another book is still being translated. Pause it first."
                };
                return Err(Fail::new(ErrorCode::JobActive, which));
            }
            let (done, total) = book.store.read(repo::progress)?;
            let view = JobView {
                id: id.clone(),
                kind: JobKind::Translate,
                state: JobState::Running,
                policy: settings.policy,
                done,
                total,
                pause_reason: None,
                error_code: None,
                waiting_until: None,
            };
            *running = Some(Running { book: book.clone(), providers, cancel: cancel.clone(), view });
            self.s.host.working(true);
        }
        let app = self.clone();
        tokio::spawn(async move {
            let (listener, name) = (app.clone(), book.id.clone());
            let engine = Engine::new(book.store.clone(), settings, cancel, move |e| listener.engine_event(&name, e));
            let last;
            let mut result = match book.store.write(move |tx| if retry { repo::reset_failed(tx) } else { Ok(0) }).await
            {
                Ok(_) => engine.run().await,
                Err(e) => Err(e),
            };
            let name = book.id.clone();
            loop {
                {
                    // Holding the lock, so a chapter opened just now is not missed.
                    let mut running = app.s.running.lock().unwrap();
                    let waits = matches!(result, Ok(Outcome::Paused(PauseReason::ReadAhead, _)));
                    if !(waits && book.store.read(repo::pending_ahead).unwrap_or(false)) {
                        app.s.host.working(false);
                        last = running.take().map(|r| r.view);
                        // Closed before anyone hears that the run is over: Windows cannot
                        // delete a book whose file is still open.
                        drop((engine, book));
                        break;
                    }
                }
                result = engine.run().await;
            }
            app.s.ended.notify_waiters();
            // Sent after the slot is free, so the page can start again at once.
            if let Some(mut view) = last {
                view.waiting_until = None;
                (view.state, view.pause_reason, view.error_code) = match result {
                    Ok(Outcome::Finished { .. }) => (JobState::Succeeded, None, None),
                    Ok(Outcome::Paused(p, e)) => (JobState::Paused, Some(p), e),
                    Ok(Outcome::Cancelled) => (JobState::Paused, Some(PauseReason::User), None),
                    Err(e) => (JobState::Paused, Some(PauseReason::Storage), Some(e.code())),
                };
                if let Some(code) = view.error_code {
                    app.s.log.add(&format!("run {:?} {code:?}", view.pause_reason));
                }
                app.emit(&name, AppEvent::JobState { job: view });
            }
        });
        Ok(id)
    }

    fn engine_event(&self, book: &str, mut e: AppEvent) {
        if let Some(r) = self.s.running.lock().unwrap().as_mut() {
            match &mut e {
                AppEvent::JobState { job } => {
                    job.id = r.view.id.clone();
                    (r.view.done, r.view.total) = (job.done, job.total);
                    r.view.waiting_until = job.waiting_until.clone();
                    // The final state is sent once the run has really ended.
                    if job.state != JobState::Running {
                        return;
                    }
                }
                AppEvent::JobProgress { job_id, done, total, .. } => {
                    *job_id = r.view.id.clone();
                    (r.view.done, r.view.total) = (*done, *total);
                }
                AppEvent::JobBackoff { job_id, .. } | AppEvent::JobUsage { job_id, .. } => {
                    *job_id = r.view.id.clone();
                }
                _ => {}
            }
        }
        self.emit(book, e);
    }

    /// Asks the run to stop and waits until it has. With an `id`, only that run.
    pub(crate) async fn job_pause(&self, id: Option<String>) {
        loop {
            let ended = self.s.ended.notified();
            tokio::pin!(ended);
            // Registered before looking, so an end in between is not missed.
            ended.as_mut().enable();
            match self.s.running.lock().unwrap().as_ref() {
                Some(r) if id.as_ref().is_none_or(|id| *id == r.view.id) => r.cancel.cancel(),
                _ => return,
            }
            ended.await;
        }
    }
}
