use std::path::Path;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::adb::Device;
use crate::error::{Error, Result};
use crate::install::Options;
use crate::net::Net;
use crate::report::Report;

const CATALOG: &str = include_str!("../assets/catalog.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub summary: String,
    pub package: String,
    pub source: Source,
    pub homepage: String,
    /// Permissions the app needs that it cannot ask for on the TV.
    #[serde(default)]
    pub grants: Vec<String>,
    /// Special access the app needs, such as installing other apps. See `access.rs`.
    #[serde(default)]
    pub access: Vec<String>,
    /// What to do on the TV afterwards.
    #[serde(default)]
    pub next: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
    /// An app that has to go first. It is put back when the install fails.
    #[serde(default)]
    pub replaces: Option<String>,
    /// Earlier package names of the same app that should no longer be used.
    #[serde(default)]
    pub retired: Vec<Retired>,
    /// Shell script that starts the app's service after installing.
    #[serde(default)]
    pub start: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Retired {
    pub package: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Source {
    /// `asset` is a regular expression; `{abi}` stands for the TV's processor, then "universal".
    Github {
        repo: String,
        asset: String,
        #[serde(default)]
        prerelease: bool,
    },
    Fdroid,
    /// `project` is the path on gitlab.com. Files are release links or uploads linked in the release notes.
    Gitlab {
        project: String,
        asset: String,
    },
    /// `page` is the app's page on itch.io. A group in `asset` marks the version in the file name.
    Itch {
        page: String,
        asset: String,
    },
    Url {
        url: String,
    },
    Play,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub version: String,
    pub file: String,
    pub url: String,
    pub size: Option<u64>,
    pub published: Option<String>,
    pub sha256: Option<String>,
}

pub fn entries() -> Vec<Entry> {
    serde_json::from_str(CATALOG).expect("the built-in catalogue is valid")
}

pub fn entry(id: &str) -> Result<Entry> {
    entries().into_iter().find(|e| e.id == id).ok_or_else(|| Error::msg("That app is not in the list."))
}

impl Entry {
    /// Finds the exact file that Install would download. `None` for Play Store apps.
    pub fn resolve(&self, net: &Net, abis: &[String]) -> Result<Option<Download>> {
        match &self.source {
            Source::Github { repo, asset, prerelease } => {
                let (release, file) = net.find_asset(repo, &asset_patterns(asset, abis)?, *prerelease)?;
                Ok(Some(Download {
                    version: release.tag_name,
                    url: file.browser_download_url.clone(),
                    size: Some(file.size),
                    published: release.published_at,
                    sha256: file.sha256().map(String::from),
                    file: file.name,
                }))
            }
            Source::Fdroid => self.resolve_fdroid(net).map(Some),
            Source::Gitlab { project, asset } => resolve_gitlab(net, project, asset).map(Some),
            Source::Itch { page, asset } => resolve_itch(net, page, asset).map(Some),
            Source::Url { url } => Ok(Some(Download {
                version: String::new(),
                file: url.rsplit('/').next().unwrap_or("app.apk").into(),
                url: url.clone(),
                size: None,
                published: None,
                sha256: None,
            })),
            Source::Play => Ok(None),
        }
    }

    fn resolve_fdroid(&self, net: &Net) -> Result<Download> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Index {
            suggested_version_code: i64,
            packages: Vec<Version>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Version {
            version_name: String,
            version_code: i64,
        }
        let url = format!("https://f-droid.org/api/v1/packages/{}", self.package);
        let index: Index = serde_json::from_str(&net.text(&url)?)?;
        let version = index
            .packages
            .into_iter()
            .find(|v| v.version_code == index.suggested_version_code)
            .ok_or_else(|| Error::msg("F-Droid lists no version of this app."))?;
        let file = format!("{}_{}.apk", self.package, version.version_code);
        Ok(Download {
            version: version.version_name,
            url: format!("https://f-droid.org/repo/{file}"),
            file,
            size: None,
            published: None,
            sha256: None,
        })
    }

    pub fn install(
        &self,
        device: &Device,
        net: &Net,
        work: &Path,
        options: Options,
        report: &dyn Report,
    ) -> Result<()> {
        match self.resolve(net, &device.abis()?)? {
            Some(download) => {
                let folder = tempfile::tempdir_in(work)?;
                let target = folder.path().join("app.apk");
                let url = match self.source {
                    Source::Itch { .. } => itch_link(net, &download.url)?,
                    _ => download.url,
                };
                let file = net.download(&url, &target, download.sha256.as_deref(), report)?;
                report.progress(None);
                report.log("Installing on the TV.");
                self.put_on(device, &file, options, report)?;
            }
            None => self.install_from_play(device, report)?,
        }
        if !device.is_installed(&self.package)? {
            return Err(Error::msg(format!("The install finished, but {} is not on the TV.", self.package)));
        }
        for permission in &self.grants {
            if let Err(error) = device.set_permission(&self.package, permission, true) {
                report.log(&format!("{permission} was not granted: {error}"));
            }
        }
        for id in &self.access {
            if let Err(error) = device.set_access(&self.package, id, true) {
                report.log(&format!("{id} was not allowed: {error}"));
            }
        }
        if self.start.is_some() {
            self.start_service(device, report)?;
        }
        Ok(())
    }

    pub fn start_service(&self, device: &Device, report: &dyn Report) -> Result<()> {
        let script = self.start.as_deref().ok_or_else(|| Error::msg("This app has no service to start."))?;
        report.log("Starting its service.");
        let out = crate::adb::checked(device.script(script)?)?;
        report.log(out.trim());
        Ok(())
    }

    fn put_on(&self, device: &Device, file: &Path, options: Options, report: &dyn Report) -> Result<()> {
        let files = [file.to_path_buf()];
        let Some(old) = self.replaces.as_deref().filter(|p| device.is_installed(p).unwrap_or(false)) else {
            return device.install_files(&files, options, report);
        };
        let preinstalled = device.apps()?.iter().any(|a| a.package == old && a.system);
        report.log(&format!("Removing {old} first."));
        device.uninstall(old, preinstalled)?;
        device.install_files(&files, options, report).map_err(|error| {
            let state = if preinstalled && device.put_back(old).is_ok() {
                "The original app was put back."
            } else {
                "The original app is gone. Reinstall it from the Play Store."
            };
            Error::msg(format!("{error} {state}"))
        })
    }

    /// The Play Store has no remote install, so the user confirms on the TV while this waits.
    fn install_from_play(&self, device: &Device, report: &dyn Report) -> Result<()> {
        if device.is_installed(&self.package)? {
            return Ok(());
        }
        device
            .open_link(&format!("market://details?id={}", self.package))
            .map_err(|_| Error::msg("This TV has no Play Store. Install Aurora Store from App stores, then get the app there."))?;
        report.waiting(Some("The app's Play Store page is open on the TV. Choose Install there."));
        report.progress(None);
        let give_up = Instant::now() + Duration::from_secs(10 * 60);
        while !device.is_installed(&self.package)? {
            for _ in 0..12 {
                report.check()?;
                std::thread::sleep(Duration::from_millis(250));
            }
            if Instant::now() > give_up {
                return Err(Error::msg("It was not installed within 10 minutes."));
            }
        }
        report.waiting(None);
        Ok(())
    }
}

fn resolve_gitlab(net: &Net, project: &str, asset: &str) -> Result<Download> {
    #[derive(Deserialize)]
    struct Project {
        id: u64,
    }
    #[derive(Deserialize)]
    struct Release {
        tag_name: String,
        #[serde(default)]
        released_at: Option<String>,
        #[serde(default)]
        upcoming_release: bool,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        assets: Assets,
    }
    #[derive(Deserialize, Default)]
    struct Assets {
        #[serde(default)]
        links: Vec<Link>,
    }
    #[derive(Deserialize)]
    struct Link {
        name: String,
        url: String,
        #[serde(default)]
        direct_asset_url: Option<String>,
    }
    let api = format!("https://gitlab.com/api/v4/projects/{}", project.replace('/', "%2F"));
    let id = serde_json::from_str::<Project>(&net.text(&api)?)?.id;
    let releases: Vec<Release> = serde_json::from_str(&net.text(&format!("{api}/releases?per_page=10"))?)?;
    let pattern = Regex::new(asset).map_err(|e| Error::msg(e.to_string()))?;
    for release in releases.into_iter().filter(|r| !r.upcoming_release) {
        let links = release.assets.links.into_iter().map(|l| (l.name, l.direct_asset_url.unwrap_or(l.url)));
        let notes = uploads(id, release.description.as_deref().unwrap_or(""));
        if let Some((file, url)) = links.chain(notes).find(|(name, _)| pattern.is_match(name)) {
            return Ok(Download { version: release.tag_name, file, url, size: None, published: release.released_at, sha256: None });
        }
    }
    Err(Error::msg(format!("gitlab.com/{project} has no download for this device.")))
}

/// Files attached to release notes are linked as `[name](/uploads/<hash>/<name>)`.
fn uploads(project_id: u64, notes: &str) -> Vec<(String, String)> {
    let link = Regex::new(r"\]\((/uploads/[0-9a-f]+/([^)\s/]+))\)").expect("valid pattern");
    link.captures_iter(notes).map(|c| (c[2].to_string(), format!("https://gitlab.com/-/project/{project_id}{}", &c[1]))).collect()
}

/// itch.io's API needs an account, so the files are read from the app's page.
fn resolve_itch(net: &Net, page: &str, asset: &str) -> Result<Download> {
    let pattern = Regex::new(asset).map_err(|e| Error::msg(e.to_string()))?;
    itch_file(&net.text(page)?, page, &pattern)
        .ok_or_else(|| Error::msg(format!("{} has no download for this device.", page.trim_start_matches("https://"))))
}

fn itch_file(html: &str, page: &str, pattern: &Regex) -> Option<Download> {
    let upload = Regex::new(r#"(?s)data-upload_id="(\d+)".*?class="name" title="([^"]+)""#).expect("valid pattern");
    let file = upload.captures_iter(html).find_map(|found| {
        let version = pattern.captures(&found[2])?.get(1).map_or("", |m| m.as_str()).to_string();
        let url = format!("{page}/file/{}", &found[1]);
        Some(Download { version, file: found[2].to_string(), url, size: None, published: None, sha256: None })
    });
    file
}

/// Does what the Download button on the page does. The link in the answer soon stops working.
fn itch_link(net: &Net, file: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Answer {
        url: Option<String>,
    }
    let answer: Answer = serde_json::from_str(&net.post(file)?)?;
    answer.url.ok_or_else(|| Error::msg("itch.io gave no download link. Try again later, or download the app from its page."))
}

fn asset_patterns(asset: &str, abis: &[String]) -> Result<Vec<Regex>> {
    let build = |p: &str| Regex::new(p).map_err(|e| Error::msg(e.to_string()));
    if !asset.contains("{abi}") {
        return Ok(vec![build(asset)?]);
    }
    abis.iter()
        .map(String::as_str)
        .chain(["universal"])
        .map(|abi| build(&asset.replace("{abi}", &regex::escape(abi))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_is_well_formed() {
        let list = entries();
        let mut ids: Vec<_> = list.iter().map(|e| &e.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), list.len());
        for e in &list {
            crate::apps::valid_package(&e.package).unwrap();
            assert!(e.homepage.starts_with("https://"), "{}", e.id);
            match &e.source {
                Source::Github { asset, .. } => drop(asset_patterns(asset, &["arm64-v8a".into()]).unwrap()),
                Source::Url { url } => assert!(url.starts_with("https://")),
                Source::Gitlab { asset, .. } | Source::Itch { asset, .. } => drop(Regex::new(asset).unwrap()),
                _ => {}
            }
            for id in &e.access {
                assert!(crate::access::is_known(id), "{}: {id}", e.id);
            }
        }
    }

    #[test]
    fn gitlab_release_notes_link_their_files() {
        let notes = "Changelog\n\n[AuroraStore-4.8.5.apk](/uploads/4607a6c0/AuroraStore-4.8.5.apk)\n\n[AuroraStore-hw-4.8.5.apk](/uploads/788a955f/AuroraStore-hw-4.8.5.apk)";
        let files = uploads(6922885, notes);
        assert_eq!(files[0], ("AuroraStore-4.8.5.apk".into(), "https://gitlab.com/-/project/6922885/uploads/4607a6c0/AuroraStore-4.8.5.apk".into()));
        let pattern = Regex::new("^AuroraStore-[0-9.]+\\.apk$").unwrap();
        assert_eq!(files.iter().filter(|(name, _)| pattern.is_match(name)).count(), 1);
    }

    #[test]
    fn itch_pages_list_their_files() {
        let row = |id: u32, name: &str| {
            format!(r#"<a href="javascript:void(0);" class="button download_btn" data-upload_id="{id}">Download</a><div class="upload_name"><strong class="name" title="{name}">{name}</strong></div>"#)
        };
        let html = [row(7, "manual.pdf"), row(21638215, "JonbobTV-1.3-release.apk")].join("\n");
        let page = "https://jonboblevy.itch.io/jonbobtv";
        let file = itch_file(&html, page, &Regex::new(r"^JonbobTV-([0-9.]+)-release\.apk$").unwrap()).unwrap();
        assert_eq!((file.version.as_str(), file.file.as_str()), ("1.3", "JonbobTV-1.3-release.apk"));
        assert_eq!(file.url, format!("{page}/file/21638215"));
        assert!(itch_file(&html, page, &Regex::new(r"\.exe$").unwrap()).is_none());
    }

    /// Needs the internet: `cargo test -p tvcore -- --ignored every_download`
    #[test]
    #[ignore]
    fn every_download_exists_for_a_tv_processor() {
        let net = Net::default();
        let mut missing = Vec::new();
        for abis in [["arm64-v8a", "armeabi-v7a"], ["armeabi-v7a", "armeabi"]] {
            let abis = abis.map(String::from);
            for e in entries() {
                match e.resolve(&net, &abis) {
                    Ok(Some(d)) => println!("{:<24} {:<12} sha256:{:<5} {}", e.id, d.version, d.sha256.is_some(), d.url),
                    Ok(None) => {}
                    Err(error) => missing.push(format!("{} on {abis:?}: {error}", e.id)),
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
