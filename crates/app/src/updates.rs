//! Looks for a newer version on the release page. Nothing about the person or their
//! books is sent, and nothing is downloaded: the window only offers a link.

use crate::{App, Fail};
use iveq_types::{ErrorCode, UpdateInfo};
use std::time::Duration;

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
    (numbers(offered)? > numbers(mine)?).then(|| UpdateInfo { version: offered.trim_start_matches('v').into() })
}

impl App {
    /// If the page cannot be reached, only someone who asked hears about it.
    pub(crate) async fn update_check(&self, asked: bool) -> Result<Option<UpdateInfo>, Fail> {
        match self.latest().await {
            Some(tag) => Ok(newer(&tag, env!("CARGO_PKG_VERSION"))),
            None if asked => {
                Err(Fail::new(ErrorCode::ProviderUnreachable, "The list of versions could not be reached."))
            }
            None => Ok(None),
        }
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
