use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::adb::Device;
use crate::apps::{valid_package, App};
use crate::error::{Error, Result};
use crate::install::Options;
use crate::report::Report;

const MANIFEST: &str = "backup.json";
/// Written by Android TV Tools 4: one `name   /package/` line per Play Store app.
const OLD_LIST: &str = "Apps Play Store";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedApp {
    pub package: String,
    pub label: String,
    pub version_name: String,
    pub installer: String,
    pub files: usize,
    pub size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Manifest {
    created: String,
    device: String,
    apps: Vec<SavedApp>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backup {
    pub name: String,
    pub path: PathBuf,
    pub created: String,
    pub device: String,
    pub apps: Vec<SavedApp>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub done: Vec<String>,
    pub skipped: Vec<String>,
    pub failed: Vec<String>,
}

/// Saves the APK files of each app. App data stays on the TV: Android does not give it to ADB.
pub fn create(device: &Device, device_name: &str, root: &Path, apps: &[App], report: &dyn Report) -> Result<Outcome> {
    let now = chrono::Local::now();
    let folder = crate::files::free_name(root, &format!("Backup_{}", now.format("%Y-%m-%d_%H-%M")));
    fs::create_dir_all(&folder)?;
    let mut manifest = Manifest { created: now.to_rfc3339(), device: device_name.into(), apps: Vec::new() };
    let mut outcome = Outcome::default();
    let mut stopped = None;
    for (i, app) in apps.iter().enumerate() {
        report.progress(Some(i as f64 / apps.len() as f64));
        let target = folder.join(valid_package(&app.package)?);
        match device.extract(&app.package, &target, report) {
            Ok(files) => {
                report.log(&format!("Saved {}", app.label));
                outcome.done.push(app.label.clone());
                manifest.apps.push(SavedApp {
                    package: app.package.clone(),
                    label: app.label.clone(),
                    version_name: app.version_name.clone(),
                    installer: app.installer.clone(),
                    files: files.len(),
                    size: folder_size(&target),
                });
            }
            Err(error) => {
                // Half an app looks like a good backup later on.
                let _ = fs::remove_dir_all(&target);
                if matches!(error, Error::Cancelled | Error::Offline) {
                    stopped = Some(error);
                    break;
                }
                report.log(&format!("Could not save {}: {error}", app.label));
                outcome.failed.push(app.label.clone());
            }
        }
    }
    if manifest.apps.is_empty() {
        let _ = fs::remove_dir(&folder);
    } else {
        fs::write(folder.join(MANIFEST), serde_json::to_vec_pretty(&manifest)?)?;
    }
    stopped.map_or(Ok(outcome), Err)
}

/// Newest first. Also reads the folders made by Android TV Tools 4.
pub fn list(root: &Path) -> Result<Vec<Backup>> {
    let Ok(folders) = fs::read_dir(root) else { return Ok(Vec::new()) };
    let mut backups: Vec<Backup> = folders
        .flatten()
        .filter(|f| f.path().is_dir() && f.file_name().to_string_lossy().to_lowercase().starts_with("backup_"))
        .filter_map(|f| read(&f.path()).ok())
        .filter(|b| !b.apps.is_empty())
        .collect();
    backups.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(backups)
}

fn read(folder: &Path) -> Result<Backup> {
    let manifest: Manifest = fs::read(folder.join(MANIFEST)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let old_names = fs::read(folder.join(OLD_LIST)).map(|b| parse_old_list(&String::from_utf8_lossy(&b))).unwrap_or_default();
    let mut apps = Vec::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let package = entry.file_name().to_string_lossy().into_owned();
        let files = apk_files(&entry.path());
        if files.is_empty() || valid_package(&package).is_err() {
            continue;
        }
        let mut app = manifest.apps.iter().find(|a| a.package == package).cloned().unwrap_or_else(|| {
            let old = old_names.iter().find(|(p, _)| *p == package);
            SavedApp {
                label: old.map(|(_, label)| label.clone()).unwrap_or_else(|| package.clone()),
                installer: if old.is_some() { "com.android.vending".into() } else { String::new() },
                ..SavedApp::default()
            }
        });
        app.package = package;
        app.files = files.len();
        app.size = folder_size(&entry.path());
        apps.push(app);
    }
    apps.sort_by_cached_key(|a| a.label.to_lowercase());
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Backup { name, path: folder.to_path_buf(), created: manifest.created, device: manifest.device, apps })
}

pub fn restore(device: &Device, backup: &Path, packages: &[String], options: Options, report: &dyn Report) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    for (i, package) in packages.iter().enumerate() {
        report.check()?;
        report.progress(Some(i as f64 / packages.len() as f64));
        if device.is_installed(package)? {
            report.log(&format!("{package} is already on the TV."));
            outcome.skipped.push(package.clone());
            continue;
        }
        match device.install_files(&apk_files(&backup.join(package)), options, report) {
            Ok(()) => {
                report.log(&format!("Installed {package}"));
                outcome.done.push(package.clone());
            }
            Err(error @ (Error::Cancelled | Error::Offline)) => return Err(error),
            Err(error) => {
                report.log(&format!("Could not install {package}: {error}"));
                outcome.failed.push(package.clone());
            }
        }
    }
    Ok(outcome)
}

fn apk_files(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("apk")))
        .collect();
    files.sort();
    files
}

fn folder_size(folder: &Path) -> u64 {
    apk_files(folder).iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum()
}

fn parse_old_list(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (label, package) = line.trim().strip_suffix('/')?.rsplit_once('/')?;
            Some((package.trim().to_string(), label.trim().to_string()))
        })
        .collect()
}

/// Addresses and names from Android TV Tools 4's `Device_history.txt`, newest first.
pub fn parse_old_history(text: &str) -> Vec<(String, String)> {
    let mut seen: Vec<(String, String)> = Vec::new();
    for line in text.lines().rev() {
        let mut words = line.split_whitespace().skip_while(|w| w.parse::<std::net::Ipv4Addr>().is_err());
        if let Some(ip) = words.next() {
            let name = words.collect::<Vec<_>>().join(" ");
            if !seen.iter().any(|(known, _)| known == ip) {
                seen.push((ip.to_string(), name));
            }
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_history() {
        let text = "\n DEVICE HISTORY LOG...\n    Date       Time             IP Device                    Device \n 10/12/2025 20:39:39.48       192.168.1.198        acme acme. 4K Stick Plus  \n 12/12/2025  1:25:16.48       192.168.1.2        maker Example TV Box  \n 13/12/2025  1:25:16.48       192.168.1.198        acme acme. 4K Stick Plus  \n";
        assert_eq!(
            parse_old_history(text),
            [("192.168.1.198".to_string(), "acme acme. 4K Stick Plus".to_string()), ("192.168.1.2".to_string(), "maker Example TV Box".to_string())]
        );
    }

    #[test]
    fn old_backups_are_listed() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("Backup_2025-12-10_20-44").join("org.xbmc.kodi");
        fs::create_dir_all(&app).unwrap();
        fs::write(app.join("base.apk"), b"1234").unwrap();
        fs::write(root.path().join("Backup_2025-12-10_20-44").join(OLD_LIST), "Kodi                           /org.xbmc.kodi/\r\n").unwrap();
        fs::create_dir_all(root.path().join("List Apps installed NO Play Store")).unwrap();
        let list = list(root.path()).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0].apps[0].label.as_str(), list[0].apps[0].size), ("Kodi", 4));
    }
}