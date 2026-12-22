//! Anonymous, opt-in release discovery. Never execute a download or trust a returned URL.
use anyhow::{Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::{io::Read, time::Duration};

#[derive(Default)]
pub enum Status {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Version),
    Unavailable,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

fn newer(data: &[u8], installed: &Version) -> Result<Option<Version>> {
    let releases: Vec<Release> = serde_json::from_slice(data)?;
    let beta = !installed.pre.is_empty();
    Ok(releases
        .into_iter()
        .filter(|r| !r.draft && (beta || !r.prerelease) && r.tag_name.len() < 64)
        .filter_map(|r| Version::parse(r.tag_name.strip_prefix('v')?).ok())
        .filter(|v| {
            v.build.is_empty() && (beta || v.pre.is_empty()) && v.cmp_precedence(installed).is_gt()
        })
        .max())
}

pub fn check() -> Result<Option<Version>> {
    let client: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(12)))
        .build()
        .into();
    let mut data = Vec::new();
    const LIMIT: u64 = 2 * 1024 * 1024;
    client
        .get("https://api.github.com/repos/jmariasanchez/voxly/releases?per_page=30")
        .header("User-Agent", "Voxly-Update-Check")
        .call()?
        .into_body()
        .into_reader()
        .take(LIMIT + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= LIMIT, "Release list too large");
    newer(&data, &Version::parse(env!("CARGO_PKG_VERSION"))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_precedence_and_channels() -> Result<()> {
        let data = br#"[
          {"tag_name":"v1.2.10","draft":false,"prerelease":false},
          {"tag_name":"v1.2.9","draft":false,"prerelease":false},
          {"tag_name":"v2.0.0-beta.2","draft":false,"prerelease":true},
          {"tag_name":"v3.0.0","draft":true,"prerelease":false},
          {"tag_name":"v9.0.0/../../redirect","draft":false,"prerelease":false}
        ]"#;
        assert_eq!(
            newer(data, &Version::parse("1.2.0")?)?,
            Some(Version::parse("1.2.10")?)
        );
        assert_eq!(newer(data, &Version::parse("1.2.10")?)?, None);
        assert_eq!(
            newer(data, &Version::parse("2.0.0-beta.1")?)?,
            Some(Version::parse("2.0.0-beta.2")?)
        );
        assert!(newer(b"{}", &Version::parse("1.0.0")?).is_err());
        Ok(())
    }
}
