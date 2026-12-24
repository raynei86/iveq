//! Models that run on this computer: checking it, setting one up, and choosing it.

use crate::{App, Fail, Pick};
use iveq_llm::{
    client::{Chat, ChatRequest, HttpChat},
    translate::{RULES, SourceParagraph, check_reply, reply_schema},
};
use iveq_local::{LocalError, hardware::Hardware, is_model_file, own_file, own_id};
use iveq_store::library::Provider;
use iveq_types::*;
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

const ID: &str = "local";

#[derive(Default)]
pub(crate) struct Setup {
    shown: Option<LocalSetup>,
    stop: Option<CancellationToken>,
    hardware: Option<Hardware>,
    /// The last file picked in the file dialog. The page cannot name files itself.
    picked: Option<String>,
}

impl Setup {
    /// Whether a model is being downloaded or tried.
    pub(crate) fn active(&self) -> bool {
        self.stop.is_some()
    }
}

impl From<LocalError> for Fail {
    fn from(e: LocalError) -> Self {
        let code = match &e {
            LocalError::Offline(_) => ErrorCode::ProviderUnreachable,
            LocalError::DiskFull(_) => ErrorCode::DiskFull,
            LocalError::Io(e) if e.kind() == std::io::ErrorKind::StorageFull => ErrorCode::DiskFull,
            LocalError::Io(_) => ErrorCode::Storage,
            LocalError::NotReady => ErrorCode::NotFound,
            LocalError::Unsupported => ErrorCode::InvalidInput,
            LocalError::Damaged | LocalError::Stopped | LocalError::Start(_) => ErrorCode::Internal,
        };
        let text = match e {
            LocalError::NotReady => "The model file is missing. Set up the model again.".into(),
            e => {
                let text = e.to_string();
                text[..1].to_uppercase() + &text[1..]
            }
        };
        Self::new(code, text)
    }
}

/// Decimal gigabytes, as shops and Windows' download pages count.
fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

impl App {
    /// With `check`, first gets the small engine, which then examines this computer.
    pub(crate) async fn local_state(&self, check: bool) -> Result<LocalState, Fail> {
        let local = &self.s.local;
        if check && !local.engine_ready() {
            local.install_engine(&CancellationToken::new(), &|_| {}).await?;
        }
        let known = self.s.setup.lock().unwrap().hardware.clone();
        let hardware = match known {
            None if local.engine_ready() => Some(local.hardware().await?),
            known => known,
        };
        let active = self.active_model()?;
        let mut setup = self.s.setup.lock().unwrap();
        setup.hardware.clone_from(&hardware);
        let mut models: Vec<LocalModel> = local
            .catalog
            .models
            .iter()
            .map(|m| LocalModel {
                id: m.id.clone(),
                name: m.name.clone(),
                about: m.about.clone(),
                size_gb: gb(m.file.size),
                fits: hardware.as_ref().map(|h| h.runs(m)),
                downloaded: local.has(m),
                own: false,
            })
            .collect();
        let mut own: Vec<&String> = active.iter().chain(&setup.picked).filter(|m| own_file(m).is_some()).collect();
        own.dedup();
        models.extend(own.into_iter().map(|id| own_model(id, hardware.as_ref())));
        Ok(LocalState {
            supported: local.catalog.engine.is_some(),
            recommended: hardware.as_ref().and_then(|h| h.choose(&local.catalog.models)).map(|m| m.id.clone()),
            hardware: hardware.map(|h| LocalHardware {
                gpu_gb: h.gpu.as_ref().map_or(0.0, |g| g.mib as f64 / 1024.0),
                gpu_shared: h.gpu.as_ref().is_some_and(|g| g.shared),
                gpu: h.gpu.map(|g| g.name),
                memory_gb: h.memory_mib as f64 / 1024.0,
                free_disk_gb: gb(local.free_disk()),
            }),
            models,
            active,
            setup: setup.shown.clone(),
        })
    }

    fn active_model(&self) -> Result<Option<String>, Fail> {
        let stage = self.s.library.stage(Stage::Translator)?;
        Ok(stage.filter(|s| s.0.provider_id == ID).map(|s| s.0.model))
    }

    pub(crate) async fn local_pick_file(&self) -> Result<Option<LocalModel>, Fail> {
        let Some(path) = self.s.host.pick_open(Pick::Model).await else { return Ok(None) };
        if path.to_str().is_none() || !is_model_file(&path) {
            let m = "This is not a model iveq can use. Choose a file ending in .gguf.";
            return Err(Fail::new(ErrorCode::UnsupportedFile, m));
        }
        let id = own_id(&path);
        let mut setup = self.s.setup.lock().unwrap();
        setup.picked = Some(id.clone());
        Ok(Some(own_model(&id, setup.hardware.as_ref())))
    }

    /// Starts getting and trying a model. Progress arrives as `local.changed` events.
    pub(crate) fn local_setup(&self, id: String) -> Result<(), Fail> {
        if self.s.running.lock().unwrap().is_some() {
            return Err(Fail::new(ErrorCode::JobActive, "Pause the translation before changing the model."));
        }
        let active = self.active_model()?;
        let stop = CancellationToken::new();
        {
            let mut setup = self.s.setup.lock().unwrap();
            if setup.stop.is_some() {
                return Err(Fail::new(ErrorCode::JobActive, "Another model is being set up."));
            }
            let chosen_by_user = setup.picked.as_ref() == Some(&id) || active.as_ref() == Some(&id);
            if self.s.local.model(&id).is_none() && !(own_file(&id).is_some() && chosen_by_user) {
                return Err(Fail::new(ErrorCode::NotFound, "Unknown model."));
            }
            setup.stop = Some(stop.clone());
        }
        let app = self.clone();
        tokio::spawn(async move {
            let result = app.set_up(&id, &stop).await;
            app.s.setup.lock().unwrap().stop = None;
            let done =
                |step| LocalSetup { model_id: id.clone(), step, done: 0.0, total: 0.0, novel_hours: None, error: None };
            app.show_setup(match result {
                Ok(hours) => LocalSetup { novel_hours: Some(hours), ..done(LocalStep::Ready) },
                Err(_) if stop.is_cancelled() => done(LocalStep::Stopped),
                Err(f) => LocalSetup { error: Some(f.0), ..done(LocalStep::Failed) },
            });
        });
        Ok(())
    }

    fn show_setup(&self, now: LocalSetup) {
        self.s.setup.lock().unwrap().shown = Some(now.clone());
        self.send(None, AppEvent::LocalChanged { setup: now });
    }

    async fn set_up(&self, id: &str, stop: &CancellationToken) -> Result<f64, Fail> {
        let local = &self.s.local;
        let step =
            |step, done, total| LocalSetup { model_id: id.into(), step, done, total, novel_hours: None, error: None };
        let last = Mutex::new(None::<Instant>);
        let progress = |kind: LocalStep, total: u64| {
            let last = &last;
            move |done: u64| {
                let mut last = last.lock().unwrap();
                if done == total || last.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                    *last = Some(Instant::now());
                    self.show_setup(step(kind, done as f64, total as f64));
                }
            }
        };
        let engine = local.catalog.engine.as_ref().map_or(0, |e| e.size);
        local.install_engine(stop, &progress(LocalStep::Engine, engine)).await?;
        if let Some(m) = local.model(id) {
            local.install_model(m, stop, &progress(LocalStep::Model, m.file.size)).await?;
        }
        self.show_setup(step(LocalStep::Starting, 0.0, 0.0));
        let hours = tokio::select! {
            () = stop.cancelled() => Err(LocalError::Stopped.into()),
            r = self.try_model(id) => r,
        };
        if hours.is_err() {
            // Not leaving a model in memory that nobody uses.
            local.stop().await;
        }
        let hours = hours?;
        self.s.library.save_provider(&Provider {
            id: ID.into(),
            name: "On this computer".into(),
            kind: ProviderKind::Local,
            base_url: "local".into(),
            key_ref: None,
            max_concurrency: 1,
        })?;
        for stage in [Stage::Translator, Stage::Extractor, Stage::Critic] {
            // Thinking multiplies the output, which is far too slow on most computers.
            self.stage_settings_set(StageSettings {
                stage,
                provider_id: ID.into(),
                model: id.into(),
                temperature: None,
                thinking: false,
            })?;
        }
        Ok(hours)
    }

    /// Translates a few sentences, and from that tells how long a novel would take.
    async fn try_model(&self, id: &str) -> Result<f64, Fail> {
        let at = self.s.local.start(id).await?;
        let chat = HttpChat::new(ProviderKind::Local, &at.url, Some(at.key))?;
        let sent: Vec<SourceParagraph> = [
            "雨が静かに降っていた。古い駅のホームには、傘を持たない少女が一人だけ立っていた。",
            "「もう最後の電車は出ましたよ」と駅員が声をかけた。",
            "少女は振り返り、少し困ったように笑った。「知っています。人を待っているだけですから」",
            "駅員は時計を見て、それから黙って自分の傘を差し出した。",
        ]
        .iter()
        .enumerate()
        .map(|(i, text)| SourceParagraph { id: format!("ch01_p{:03}", i + 1), text: (*text).into() })
        .collect();
        let request = ChatRequest {
            model: id.into(),
            system: RULES.into(),
            user: serde_json::json!({"translate": sent}).to_string(),
            temperature: None,
            thinking: false,
            max_tokens: 1200,
            estimated_input: 0,
            schema_name: "translation",
            schema: reply_schema(),
        };
        let r = chat.chat(&request).await?;
        if !check_reply(&sent, &r.text).is_ok_and(|c| c.good.len() == sent.len()) {
            let m = "This model did not follow the instructions. Choose another one.";
            return Err(Fail::new(ErrorCode::InvalidInput, m));
        }
        // Real runs wrote about 450,000 tokens for a 225,000-character novel, without thinking.
        let seconds_per_token = r.latency_ms.max(1) as f64 / 1000.0 / r.usage.output.max(1) as f64;
        Ok(450_000.0 * seconds_per_token / 3600.0)
    }

    pub(crate) fn local_cancel(&self) {
        if let Some(stop) = &self.s.setup.lock().unwrap().stop {
            stop.cancel();
        }
    }

    pub(crate) async fn local_remove(&self, id: String) -> Result<(), Fail> {
        if self.active_model()?.as_ref() == Some(&id) {
            return Err(Fail::new(ErrorCode::InvalidInput, "This model is in use. Choose another one first."));
        }
        if self.s.setup.lock().unwrap().stop.is_some() {
            return Err(Fail::new(ErrorCode::JobActive, "A model is being set up."));
        }
        // Only files iveq downloaded. The user's own files are never deleted.
        let model = self.s.local.model(&id).ok_or_else(|| Fail::new(ErrorCode::NotFound, "Unknown model."))?;
        Ok(self.s.local.remove_model(model)?)
    }
}

fn own_model(id: &str, hardware: Option<&Hardware>) -> LocalModel {
    let path = own_file(id).unwrap_or(Path::new(""));
    let size = std::fs::metadata(path).ok().map(|m| m.len());
    // The file, plus context and working space, as for the models we know.
    let needs = (size.unwrap_or(0) >> 20) * 11 / 10 + 1500;
    LocalModel {
        id: id.into(),
        name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
        about: "Your own file.".into(),
        size_gb: gb(size.unwrap_or(0)),
        fits: hardware.map(|h| h.runs_size(needs, needs < 7000)),
        downloaded: size.is_some(),
        own: true,
    }
}
