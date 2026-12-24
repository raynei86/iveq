//! Looks for a newer version on the release page, and installs it when asked. Nothing
//! about the person or their books is sent, and nothing is downloaded before that.

use crate::{App, Fail};
use iveq_types::{AppEvent, ErrorCode, UpdateInfo};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

pub const RELEASES: &str = "https://api.github.com/repos/raynei86/iveq/releases/latest";

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
}

/// `v1.2.3` as numbers. Anything else, such as a beta, is not offered.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let parts: Vec<u32> = version.trim_start_matches('v').split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    (parts.len() == 3).then_some(parts)
}

fn newer(offered: &str, mine: &str) -> Option<UpdateInfo> {
    (numbers(offered)? > numbers(mine)?)
        .then(|| UpdateInfo { version: offered.trim_start_matches('v').into(), can_install: false })
}

impl App {
    /// If the page cannot be reached, only someone who asked hears about it.
    pub(crate) async fn update_check(&self, asked: bool) -> Result<Option<UpdateInfo>, Fail> {
        match self.latest().await {
            Some(tag) => Ok(newer(&tag, env!("CARGO_PKG_VERSION"))
                .map(|u| UpdateInfo { can_install: self.s.host.can_update(), ..u })),
            None if asked => {
                Err(Fail::new(ErrorCode::ProviderUnreachable, "The list of versions could not be reached."))
            }
            None => Ok(None),
        }
    }

    /// Downloads, saves and closes everything, installs and starts again. Never while
    /// something is being paid for, which that would cut off.
    pub(crate) async fn update_install(&self) -> Result<(), Fail> {
        let _one = self
            .s
            .updating
            .try_lock()
            .map_err(|_| Fail::new(ErrorCode::JobActive, "The update is already under way."))?;
        self.nothing_to_cut_off()?;
        let install =
            self.s.host.download_update(self.download_progress()).await.map_err(|e| {
                self.failed(ErrorCode::ProviderUnreachable, "The new version could not be downloaded.", &e)
            })?;
        // Waits for the commands that are running, and lets no new one start. Then
        // whatever was started during the download shows.
        let _closed = self.s.gate.write().await;
        self.nothing_to_cut_off()?;
        self.send(None, AppEvent::UpdateInstalling);
        let open = self.current().ok().map(|o| o.id.clone());
        self.shutdown().await;
        // It may wait for a password.
        let installed = tokio::task::spawn_blocking(install).await.unwrap_or_else(|e| Err(e.to_string()));
        if let Err(e) = installed {
            let fail = self.failed(ErrorCode::Internal, "The new version could not be installed.", &e);
            if let Some(Err(again)) = open.map(|id| self.project_open(id)) {
                self.s.log.add(&format!("update reopen {:?} {}", again.0.code, again.1));
            }
            return Err(fail);
        }
        self.s.host.restart();
        Ok(())
    }

    fn nothing_to_cut_off(&self) -> Result<(), Fail> {
        let busy = self.s.running.lock().unwrap().is_some()
            || self.s.retrying.lock().unwrap().is_some()
            || self.s.asking.lock().unwrap().is_some()
            || self.s.noting.lock().unwrap().is_some()
            || self.s.setup.lock().unwrap().active();
        match busy {
            true => {
                Err(Fail::new(ErrorCode::JobActive, "Stop the translation or wait until it is finished, then update."))
            }
            false => Ok(()),
        }
    }

    /// The updater's own words go to the log, not to the person.
    fn failed(&self, code: ErrorCode, message: &str, detail: &str) -> Fail {
        self.s.log.add(&format!("update {code:?} {detail}"));
        Fail::new(code, message)
    }

    fn download_progress(&self) -> crate::Progress {
        let (app, last) = (self.clone(), Mutex::new(None::<Instant>));
        Box::new(move |done, total| {
            let mut last = last.lock().unwrap();
            if Some(done) == total || last.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
                *last = Some(Instant::now());
                app.send(None, AppEvent::UpdateProgress { done: done as f64, total: total.map(|t| t as f64) });
            }
        })
    }

    async fn latest(&self) -> Option<String> {
        let url = self.s.releases.as_deref()?;
        let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).user_agent("iveq").build().ok()?;
        let r = client.get(url).header("accept", "application/vnd.github+json").send().await.ok()?;
        let found: Release = r.error_for_status().ok()?.json().await.ok()?;
        Some(found.tag_name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_later_finished_version_is_offered() {
        let offered = |v: &str| newer(v, "0.8.2").map(|u| u.version);
        assert_eq!(offered("v0.8.10").as_deref(), Some("0.8.10"));
        assert_eq!(offered("v1.0.0").as_deref(), Some("1.0.0"));
        for v in ["v0.8.2", "v0.8.1", "v0.9.0-beta.1", "nightly", ""] {
            assert_eq!(offered(v), None, "{v}");
        }
    }
}
