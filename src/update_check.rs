use anyhow::{Context, Result};
use semver::Version;
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
struct CratesResponse {
    #[serde(rename = "crate")]
    package: CrateInfo,
}

#[derive(Deserialize)]
struct CrateInfo {
    newest_version: String,
}

pub async fn available_version() -> Result<Option<Version>> {
    let response = reqwest::Client::builder()
        .user_agent(concat!(
            "env-vault/",
            env!("CARGO_PKG_VERSION"),
            " (+https://github.com/eprislac/env-vault)"
        ))
        .timeout(Duration::from_secs(4))
        .build()?
        .get("https://crates.io/api/v1/crates/env-vault")
        .send()
        .await?
        .error_for_status()?
        .json::<CratesResponse>()
        .await?;

    newer_version(env!("CARGO_PKG_VERSION"), &response.package.newest_version)
}

fn newer_version(current: &str, latest: &str) -> Result<Option<Version>> {
    let current = Version::parse(current).context("invalid current env-vault version")?;
    let latest = Version::parse(latest).context("crates.io returned an invalid version")?;
    Ok((latest > current).then_some(latest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_only_newer_semver_releases() {
        assert_eq!(
            newer_version("0.1.1", "0.1.2").unwrap(),
            Some(Version::new(0, 1, 2))
        );
        assert_eq!(newer_version("0.1.1", "0.1.1").unwrap(), None);
        assert_eq!(newer_version("0.1.2", "0.1.1").unwrap(), None);
    }

    #[test]
    fn stable_release_is_newer_than_a_prerelease() {
        assert_eq!(
            newer_version("1.0.0-rc.1", "1.0.0").unwrap(),
            Some(Version::new(1, 0, 0))
        );
    }
}
