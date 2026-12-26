//! Replaces this program with a newer release of itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use regex::Regex;
use serde::Serialize;

use crate::adb::{launch, quiet, quote, run, LONG};
use crate::error::{Error, Result};
use crate::net::{Asset, Net, Release};
use crate::report::{Report, Silent};

const REPO: &str = "b3pio/LibreTVTools";
const REPLACED: &str = "replaced";

/// How this copy came to the computer. It decides which file replaces it, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    Setup,
    /// One file that is the whole program: the portable exe or the AppImage.
    File(PathBuf),
    Package(Manager),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Apt,
    Dnf,
    Zypper,
    Pacman,
}

impl Manager {
    const ALL: [Manager; 4] = [Manager::Apt, Manager::Dnf, Manager::Zypper, Manager::Pacman];

    fn install(self) -> &'static [&'static str] {
        match self {
            Manager::Apt => &["apt-get", "install", "-y"],
            Manager::Dnf => &["dnf", "install", "-y"],
            Manager::Zypper => &["zypper", "--non-interactive", "install", "--allow-unsigned-rpm"],
            Manager::Pacman => &["pacman", "-U", "--noconfirm"],
        }
    }

    fn owns(self, exe: &Path) -> bool {
        let (program, option) = match self {
            Manager::Apt => ("dpkg-query", "-S"),
            Manager::Dnf | Manager::Zypper => ("rpm", "-qf"),
            Manager::Pacman => ("pacman", "-Qo"),
        };
        let paths = std::env::var_os("PATH").unwrap_or_default();
        if !std::env::split_paths(&paths).any(|dir| dir.join(self.install()[0]).is_file()) {
            return false;
        }
        let mut question = quiet(Path::new(program));
        question.arg(option).arg(exe);
        run(question, Duration::from_secs(20), &Silent).is_ok_and(|out| out.code == 0)
    }
}

impl Origin {
    /// `None` for a copy that did not come from a release, such as one built from source.
    pub fn detect(exe: &Path, portable: bool) -> Option<Self> {
        if portable {
            return Some(Origin::File(exe.into()));
        }
        if cfg!(windows) {
            return exe.with_file_name("uninstall.exe").is_file().then_some(Origin::Setup);
        }
        // A program started from another AppImage inherits its variables.
        if let (Some(image), Some(mounted)) = (std::env::var_os("APPIMAGE"), std::env::var_os("APPDIR")) {
            if exe.starts_with(mounted) {
                return Some(Origin::File(image.into()));
            }
        }
        Manager::ALL.into_iter().find(|m| m.owns(exe)).map(Origin::Package)
    }

    fn file(&self) -> Regex {
        let ending = match self {
            Origin::Setup => r"-setup\.exe",
            Origin::File(_) if cfg!(windows) => r"-portable\.exe",
            Origin::File(_) => r"_amd64\.AppImage",
            Origin::Package(Manager::Apt) => r"_amd64\.deb",
            Origin::Package(Manager::Dnf | Manager::Zypper) => r"\.x86_64\.rpm",
            Origin::Package(Manager::Pacman) => r"-x86_64\.pkg\.tar\.zst",
        };
        Regex::new(&format!(r"^[\w.-]+{ending}$")).unwrap()
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub notes: String,
    pub page: String,
    /// Bytes to download. `None` when this copy has to be replaced by hand.
    pub size: Option<u64>,
    /// The computer asks for the password of an administrator.
    pub password: bool,
    #[serde(skip)]
    asset: Option<Asset>,
}

/// The newest release, when it is newer than `current`.
pub fn find(net: &Net, current: &str, origin: Option<&Origin>) -> Result<Option<Update>> {
    Ok(newest(net.releases(REPO)?, current, origin))
}

fn newest(releases: Vec<Release>, current: &str, origin: Option<&Origin>) -> Option<Update> {
    let (version, release) = releases
        .into_iter()
        .filter(|r| !r.prerelease)
        .filter_map(|r| Some((numbers(&r.tag_name)?, r)))
        .max_by(|a, b| a.0.cmp(&b.0))?;
    if version <= numbers(current)? {
        return None;
    }
    let asset = origin.and_then(|origin| {
        let file = origin.file();
        release.assets.into_iter().find(|a| file.is_match(&a.name) && a.sha256().is_some())
    });
    Some(Update {
        version: release.tag_name.trim_start_matches('v').into(),
        notes: release.body.unwrap_or_default().replace("\r\n", "\n").trim().into(),
        page: format!("https://github.com/{REPO}/releases/tag/{}", release.tag_name),
        size: asset.as_ref().map(|a| a.size),
        password: matches!(origin, Some(Origin::Package(_))),
        asset,
    })
}

fn numbers(version: &str) -> Option<Vec<u64>> {
    version.trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect()
}

impl Update {
    pub fn download(&self, origin: &Origin, net: &Net, folder: &Path, report: &dyn Report) -> Result<PathBuf> {
        let by_hand = || Error::msg(format!("This copy cannot replace itself. Download the new version from {}", self.page));
        let asset = self.asset.as_ref().ok_or_else(by_hand)?;
        let target = match origin {
            Origin::File(own) => beside(own, "new"),
            _ => folder.join(&asset.name),
        };
        net.download(&asset.browser_download_url, &target, asset.sha256(), report).map_err(|error| match error {
            Error::Io(e) if e.kind() == std::io::ErrorKind::PermissionDenied => by_hand(),
            error => error,
        })
    }
}

/// Puts the download in place. After this the program has to restart, or for [`Origin::Setup`] to close,
/// because the installer replaces it and starts it again.
pub fn apply(origin: &Origin, download: &Path, report: &dyn Report) -> Result<()> {
    match origin {
        Origin::File(own) => swap(own, download),
        Origin::Setup => {
            let mut setup = quiet(download);
            setup.args(["/P", "/UPDATE", "/R"]);
            Ok(launch(setup)?)
        }
        Origin::Package(manager) => {
            let install = manager.install();
            let mut command = quiet(Path::new("pkexec"));
            command.args(install).arg(download);
            let out = run(command, LONG, &Silent);
            if let Ok(out) = &out {
                report.log(&format!("{}\n{}", out.text(), out.stderr));
            }
            if out.is_ok_and(|out| out.code == 0) {
                return Ok(());
            }
            let file = quote(&download.to_string_lossy());
            Err(Error::msg(format!("The update is downloaded but was not installed. In a terminal: sudo {} {file}", install.join(" "))))
        }
    }
}

fn beside(own: &Path, ending: &str) -> PathBuf {
    let mut name = own.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(ending);
    own.with_file_name(name)
}

/// Windows cannot overwrite or delete a program that runs, but it can rename it.
fn swap(own: &Path, fresh: &Path) -> Result<()> {
    fs::set_permissions(fresh, fs::metadata(own)?.permissions())?;
    let old = beside(own, REPLACED);
    fs::rename(own, &old)?;
    if let Err(error) = fs::rename(fresh, own) {
        fs::rename(&old, own)?;
        return Err(error.into());
    }
    let _ = fs::remove_file(old);
    Ok(())
}

/// Removes what the last update left behind. The old program can take a moment to close.
pub fn tidy(own: &Path, folder: &Path) {
    let old = beside(own, REPLACED);
    for _ in 0..10 {
        let _ = fs::remove_file(&old);
        let _ = fs::remove_dir_all(folder);
        if !old.exists() && !folder.exists() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 6] = [
        "LibreTVTools-9-portable.exe",
        "LibreTVTools-9-setup.exe",
        "libre-tv-tools-9-1-x86_64.pkg.tar.zst",
        "libre-tv-tools-9-1.x86_64.rpm",
        "libre-tv-tools_9_amd64.AppImage",
        "libre-tv-tools_9_amd64.deb",
    ];

    fn release(tag: &str, prerelease: bool) -> Release {
        let assets = FILES.map(|name| Asset {
            name: name.into(),
            size: 7,
            browser_download_url: String::new(),
            digest: Some("sha256:00".into()),
        });
        Release { tag_name: tag.into(), published_at: None, body: Some("Fixes\r\n".into()), prerelease, assets: assets.into() }
    }

    #[test]
    fn only_a_higher_number_is_an_update() {
        let list = || vec![release("v0.9.0", false), release("v0.10.0", false), release("v0.11.0", true), release("nightly", false)];
        let update = newest(list(), "0.9.1", Some(&Origin::Setup)).unwrap();
        assert_eq!((update.version.as_str(), update.notes.as_str()), ("0.10.0", "Fixes"));
        assert!(newest(list(), "0.10.0", Some(&Origin::Setup)).is_none());
        assert!(newest(list(), "1.0.0", Some(&Origin::Setup)).is_none());
        assert!(newest(Vec::new(), "0.1.0", None).is_none());
    }

    #[test]
    fn every_copy_gets_its_own_file() {
        let own = Origin::File("x".into());
        let packages = Manager::ALL.map(Origin::Package);
        let picked = |origin: &Origin| newest(vec![release("v9", false)], "0.1.0", Some(origin)).unwrap().asset.unwrap().name;
        assert_eq!(picked(&Origin::Setup), FILES[1]);
        assert_eq!(picked(&own), if cfg!(windows) { FILES[0] } else { FILES[4] });
        assert_eq!(packages.each_ref().map(picked), [FILES[5], FILES[3], FILES[3], FILES[2]]);
        let from_source = newest(vec![release("v9", false)], "0.1.0", None).unwrap();
        assert!(from_source.size.is_none() && from_source.download(&own, &Net::default(), Path::new("."), &Silent).is_err());
    }

    #[test]
    fn a_file_without_a_checksum_is_not_used() {
        let mut bare = release("v9", false);
        bare.assets.iter_mut().for_each(|a| a.digest = None);
        assert!(newest(vec![bare], "0.1.0", Some(&Origin::Setup)).unwrap().asset.is_none());
    }

    #[test]
    fn one_file_programs_are_swapped() {
        let folder = tempfile::tempdir().unwrap();
        let own = folder.path().join("My TV.AppImage");
        let fresh = beside(&own, "new");
        fs::write(&own, "old").unwrap();
        fs::write(&fresh, "new").unwrap();
        apply(&Origin::File(own.clone()), &fresh, &Silent).unwrap();
        assert_eq!(fs::read_to_string(&own).unwrap(), "new");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        assert!(apply(&Origin::File(own.clone()), &fresh, &Silent).is_err());
        assert_eq!(fs::read_to_string(&own).unwrap(), "new");
    }
}
