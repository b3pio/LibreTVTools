use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::report::Report;

const FRESH: Duration = Duration::from_secs(15 * 60);

/// Every request the app makes goes through here: HTTPS only, certificates checked.
pub struct Net {
    agent: ureq::Agent,
    /// GitHub allows 60 anonymous requests an hour, so answers are kept for a while.
    cache: Mutex<HashMap<String, (Instant, String)>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
    #[serde(default)]
    pub digest: Option<String>,
}

impl Asset {
    pub fn sha256(&self) -> Option<&str> {
        self.digest.as_deref()?.strip_prefix("sha256:")
    }
}

impl Default for Net {
    fn default() -> Self {
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .user_agent("tv-tools")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(45 * 60)))
            .build();
        Self { agent: config.into(), cache: Mutex::default() }
    }
}

impl Net {
    pub fn text(&self, url: &str) -> Result<String> {
        if let Some((at, text)) = self.cache.lock().unwrap().get(url) {
            if at.elapsed() < FRESH {
                return Ok(text.clone());
            }
        }
        let text = match self.agent.get(url).call() {
            Ok(mut response) => response.body_mut().read_to_string()?,
            Err(ureq::Error::StatusCode(403 | 429)) if url.contains("api.github.com") => {
                return Err(Error::msg("GitHub allows 60 version checks an hour and they are used up. Try again later."))
            }
            Err(error) => return Err(explain(url, error)),
        };
        self.cache.lock().unwrap().insert(url.into(), (Instant::now(), text.clone()));
        Ok(text)
    }

    /// Not cached: a repeated POST is meant to give a new answer.
    pub fn post(&self, url: &str) -> Result<String> {
        Ok(self.agent.post(url).send_empty().map_err(|e| explain(url, e))?.body_mut().read_to_string()?)
    }

    pub fn releases(&self, repo: &str) -> Result<Vec<Release>> {
        Ok(serde_json::from_str(&self.text(&format!("https://api.github.com/repos/{repo}/releases?per_page=30"))?)?)
    }

    /// The newest release that has a file matching one of `patterns`; earlier patterns win.
    /// `prerelease` lets test versions count too.
    pub fn find_asset(&self, repo: &str, patterns: &[Regex], prerelease: bool) -> Result<(Release, Asset)> {
        pick_asset(self.releases(repo)?, patterns, prerelease)
            .ok_or_else(|| Error::msg(format!("github.com/{repo} has no download for this device.")))
    }

    /// Downloads to `target`. The file only appears there once it is complete and matches `sha256`.
    pub fn download(&self, url: &str, target: &Path, sha256: Option<&str>, report: &dyn Report) -> Result<PathBuf> {
        report.log(&format!("Downloading {}", url.split('?').next().unwrap_or(url)));
        let response = self.agent.get(url).call().map_err(|e| explain(url, e))?;
        let total = response.body().content_length();
        let mut body = response.into_body().into_reader();
        let folder = target.parent().ok_or_else(|| Error::msg("No folder to download to."))?;
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        let mut hash = Sha256::new();
        let mut chunk = vec![0; 256 * 1024];
        let mut done = 0u64;
        loop {
            report.check()?;
            let n = body.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            file.write_all(&chunk[..n])?;
            hash.update(&chunk[..n]);
            done += n as u64;
            report.progress(total.filter(|t| *t > 0).map(|t| done as f64 / t as f64));
        }
        if total.is_some_and(|t| t != done) {
            return Err(Error::msg("The download stopped before it was complete."));
        }
        if let Some(expected) = sha256 {
            let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(Error::msg(
                    "The downloaded file does not match the checksum its publisher gives, so it was deleted.",
                ));
            }
            report.log("Checksum matches.");
        }
        file.persist(target).map_err(|e| e.error)?;
        Ok(target.to_path_buf())
    }
}

fn explain(url: &str, error: ureq::Error) -> Error {
    let host = url.split('/').nth(2).unwrap_or(url);
    match error {
        ureq::Error::HostNotFound => Error::msg(format!(
            "{host} could not be found. Check the internet connection, or whether your DNS filter blocks it."
        )),
        ureq::Error::StatusCode(code @ 500..) => {
            Error::msg(format!("{host} has a problem on its side (error {code}). Try again in a few minutes."))
        }
        ureq::Error::StatusCode(code) => Error::msg(format!("{host} answered with error {code}.")),
        other => Error::msg(format!("{host} could not be reached: {other}")),
    }
}

fn pick_asset(releases: Vec<Release>, patterns: &[Regex], prerelease: bool) -> Option<(Release, Asset)> {
    releases.into_iter().filter(|r| prerelease || !r.prerelease).find_map(|release| {
        let asset = patterns.iter().find_map(|p| release.assets.iter().find(|a| p.is_match(&a.name)))?.clone();
        Some((release, asset))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, prerelease: bool, names: &[&str]) -> Release {
        let assets = names
            .iter()
            .map(|n| Asset { name: n.to_string(), size: 1, browser_download_url: String::new(), digest: None })
            .collect();
        Release { tag_name: tag.into(), published_at: None, body: None, prerelease, assets }
    }

    #[test]
    fn first_release_with_a_fitting_file_wins() {
        let list = || {
            vec![
                release("3b", true, &["x_arm64.apk"]),
                release("2", false, &["notes.txt"]),
                release("1", false, &["x_universal.apk", "x_arm64.apk"]),
            ]
        };
        let patterns = [Regex::new(r"arm64\.apk$").unwrap(), Regex::new(r"universal\.apk$").unwrap()];
        let (r, a) = pick_asset(list(), &patterns, false).unwrap();
        assert_eq!((r.tag_name.as_str(), a.name.as_str()), ("1", "x_arm64.apk"));
        assert_eq!(pick_asset(list(), &patterns, true).unwrap().0.tag_name, "3b");
        assert_eq!(pick_asset(list().split_off(1), &patterns, true).unwrap().0.tag_name, "1");
        assert!(pick_asset(list(), &[Regex::new("mips").unwrap()], false).is_none());
    }
}
