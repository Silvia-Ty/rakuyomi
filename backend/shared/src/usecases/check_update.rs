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

/// Parses a version like `1.51`, or `1.50.2` as released before. Returns the
/// text without its `v` as well: that is how the version is shown and how the
/// download address is built.
fn parse_version(text: &str) -> Result<(Version, String), semver::Error> {
    let text = text.trim().trim_start_matches('v');
    let full = if text.split('.').count() == 2 {
        format!("{text}.0")
    } else {
        text.to_string()
    };
    Ok((Version::parse(&full)?, text.to_string()))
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
    let (current, current_version) = parse_version(bridge_version).ok()?;
    let release = fetch_latest_release("Silvia-Ty/rakuyomi_bridge")
        .await
        .log_ok("fetching latest release")?;
    let (latest, latest_version) = parse_version(&release.tag_name).ok()?;

    (latest > current).then_some(BridgeUpdate {
        current_version,
        latest_version,
    })
}

pub async fn check_update(
    current_version: String,
    bridge_version: Option<String>,
) -> anyhow::Result<CheckUpdateResponse> {
    let (current, current_version) =
        parse_version(&current_version).context("Failed to parse current version")?;
    let latest_release = fetch_latest_release("Silvia-Ty/rakuyomi").await?;

    let (latest, latest_version) =
        parse_version(&latest_release.tag_name).context("Failed to parse latest version")?;
    let available = latest > current;
    let auto_installable = available && latest.major == current.major;

    Ok(CheckUpdateResponse {
        available,
        current_version,
        latest_version,
        release_url: latest_release.html_url,
        auto_installable,
        bridge: match bridge_version {
            Some(version) => check_bridge_update(&version).await,
            None => None,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_with_two_and_three_parts_compare() {
        let version = |text: &str| parse_version(text).unwrap().0;
        assert!(version("v1.51") > version("1.50.2"));
        assert!(version("v1.100") > version("v1.99"));
        assert!(version("v3.4") > version("3.3.2"));
        assert_eq!(version("1.51"), version("v1.51"));
        assert_eq!(parse_version("v1.51").unwrap().1, "1.51");
        assert!(parse_version("latest").is_err());
    }
}
