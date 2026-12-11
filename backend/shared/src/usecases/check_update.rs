use crate::log_err::LogErr;
use crate::net_log::SendLogged;
use std::time::Duration;

use anyhow::Context;
use semver::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize)]
pub struct CheckUpdateResponse {
    pub available: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_url: String,
    /// Indicates if the update can be automatically installed (i.e., not a major version bump).
    pub auto_installable: bool,
    /// Newer Rakuyomi Bridge release, if the installed Bridge is known and
    /// older than the latest release.
    pub bridge: Option<BridgeUpdate>,
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

#[derive(Debug, Serialize)]
pub struct BridgeUpdate {
    pub current_version: String,
    pub latest_version: String,
}

async fn fetch_latest_release(repository: &str) -> anyhow::Result<GitHubRelease> {
    let client = crate::tls::client_builder().build()?;
    let response = client
        .get(format!(
            "https://api.github.com/repos/{repository}/releases/latest"
        ))
        .header("User-Agent", "rakuyomi")
        .timeout(Duration::from_secs(10))
        .send_logged()
        .await
        .context("Failed to fetch latest release")?
        .error_for_status()
        .context("Failed to fetch latest release")?;

    response
        .json::<GitHubRelease>()
        .await
        .context("Failed to parse GitHub API response")
}

/// Compares the installed Bridge version with the latest Bridge release.
/// Returns `None` when the Bridge is up to date or the check fails, so a
/// Bridge problem never blocks the plugin update check.
async fn check_bridge_update(bridge_version: &str) -> Option<BridgeUpdate> {
    let current = Version::parse(bridge_version.trim().trim_start_matches('v')).ok()?;
    let release = fetch_latest_release("Silvia-Ty/rakuyomi_bridge")
        .await
        .log_ok("fetching latest release")?;
    let latest = Version::parse(release.tag_name.trim_start_matches('v')).ok()?;

    (latest > current).then(|| BridgeUpdate {
        current_version: current.to_string(),
        latest_version: latest.to_string(),
    })
}

pub async fn check_update(
    current_version: String,
    bridge_version: Option<String>,
) -> anyhow::Result<CheckUpdateResponse> {
    let current_version = Version::parse(current_version.trim_start_matches("v"))
        .context("Failed to parse current version")?;
    let latest_release = fetch_latest_release("Silvia-Ty/rakuyomi").await?;

    let latest_version = Version::parse(latest_release.tag_name.trim_start_matches('v'))
        .context("Failed to parse latest version")?;
    let available = latest_version > current_version;
    let auto_installable = available && latest_version.major == current_version.major;

    Ok(CheckUpdateResponse {
        available,
        current_version: current_version.to_string(),
        latest_version: latest_version.to_string(),
        release_url: latest_release.html_url,
        auto_installable,
        bridge: match bridge_version {
            Some(version) => check_bridge_update(&version).await,
            None => None,
        },
    })
}
