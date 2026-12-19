//! Check GitHub Releases for a newer Thasia. Thasia is unsigned and has no
//! installer, so the result only points the user at the release page.

use serde::Deserialize;
use std::time::Duration;

/// Latest-release endpoint of the Thasia repository.
pub const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/LuMiSxh/Thasia/releases/latest";

const USER_AGENT: &str = concat!("Thasia/", env!("CARGO_PKG_VERSION"));
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A release newer than the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppUpdateInfo {
    /// Version without the `v` tag prefix.
    pub version: String,
    pub release_url: String,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateCheckError {
    #[error("could not reach GitHub: {0}")]
    Request(#[from] reqwest::Error),
    #[error("could not read release metadata: {0}")]
    Payload(#[from] serde_json::Error),
}

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    html_url: String,
}

/// Check the running version (`CARGO_PKG_VERSION`) against the latest release.
pub async fn check_for_update() -> Result<Option<AppUpdateInfo>, UpdateCheckError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(REQUEST_TIMEOUT)
        .build()?;
    check_latest_release(&client, LATEST_RELEASE_URL, env!("CARGO_PKG_VERSION")).await
}

/// Fetch the latest release from `releases_url` and return it when it is newer
/// than `current`.
pub async fn check_latest_release(
    client: &reqwest::Client,
    releases_url: &str,
    current: &str,
) -> Result<Option<AppUpdateInfo>, UpdateCheckError> {
    let body = client
        .get(releases_url)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    newer_release(&body, current)
}

/// Map a GitHub release payload to an update when its tag is newer than `current`.
fn newer_release(body: &str, current: &str) -> Result<Option<AppUpdateInfo>, UpdateCheckError> {
    let release: GitHubRelease = serde_json::from_str(body)?;
    Ok(
        is_newer_version(current, &release.tag_name).then(|| AppUpdateInfo {
            version: release.tag_name.trim_start_matches('v').to_owned(),
            release_url: release.html_url,
        }),
    )
}

/// Whether `candidate` is a newer `major.minor.patch` than `current`. A leading
/// `v` is ignored and a stable release outranks a pre-release of the same
/// triple. Anything unparsable is never newer.
#[must_use]
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    matches!(
        (Version::parse(current), Version::parse(candidate)),
        (Some(current), Some(candidate)) if candidate > current
    )
}

/// Field order is the comparison order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    stable: bool,
}

impl Version {
    fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches('v');
        let without_build = trimmed.split_once('+').map_or(trimmed, |(core, _)| core);
        let (core, stable) = match without_build.split_once('-') {
            Some((core, _)) => (core, false),
            None => (without_build, true),
        };
        let mut parts = core.split('.');
        let version = Self {
            major: parts.next()?.parse().ok()?,
            minor: parts.next()?.parse().ok()?,
            patch: parts.next()?.parse().ok()?,
            stable,
        };
        parts.next().is_none().then_some(version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_tags_win_with_or_without_the_v_prefix() {
        assert!(is_newer_version("0.7.0", "v0.7.1"));
        assert!(is_newer_version("0.7.0", "0.8.0"));
        assert!(is_newer_version("0.9.0", "v0.10.0"));
        assert!(is_newer_version("0.7.0", "v1.0.0"));
    }

    #[test]
    fn equal_older_and_prerelease_tags_are_not_updates() {
        assert!(!is_newer_version("0.7.0", "v0.7.0"));
        assert!(!is_newer_version("0.7.0", "v0.6.9"));
        assert!(!is_newer_version("0.7.0", "v0.7.0-rc.1"));
        assert!(!is_newer_version("0.7.1+build.5", "v0.7.1"));
    }

    #[test]
    fn a_stable_release_outranks_its_prerelease() {
        assert!(is_newer_version("0.8.0-beta.1", "v0.8.0"));
        assert!(is_newer_version("0.7.0", "v0.8.0-beta.1"));
    }

    #[test]
    fn unparsable_tags_are_never_newer() {
        assert!(!is_newer_version("0.7.0", "nightly"));
        assert!(!is_newer_version("0.7.0", "v1.0"));
        assert!(!is_newer_version("0.7.0", "v1.0.0.0"));
        assert!(!is_newer_version("garbage", "v1.0.0"));
    }

    const RELEASE: &str = r#"{
        "tag_name": "v0.8.0",
        "html_url": "https://github.com/LuMiSxh/Thasia/releases/tag/v0.8.0",
        "name": "Thasia 0.8.0",
        "draft": false
    }"#;

    #[test]
    fn a_newer_release_maps_to_update_info() {
        let update = newer_release(RELEASE, "0.7.0").unwrap();
        assert_eq!(
            update,
            Some(AppUpdateInfo {
                version: "0.8.0".to_owned(),
                release_url: "https://github.com/LuMiSxh/Thasia/releases/tag/v0.8.0".to_owned(),
            })
        );
    }

    #[test]
    fn the_current_release_maps_to_no_update() {
        assert_eq!(newer_release(RELEASE, "0.8.0").unwrap(), None);
    }

    #[test]
    fn a_payload_without_a_tag_is_an_error() {
        assert!(matches!(
            newer_release(r#"{"message":"Not Found"}"#, "0.7.0"),
            Err(UpdateCheckError::Payload(_))
        ));
    }
}
