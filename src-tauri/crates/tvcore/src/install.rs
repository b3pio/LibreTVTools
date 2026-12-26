use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::adb::{Device, LONG};
use crate::error::{Error, Result};
use crate::report::Report;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    /// Give the app every permission it asks for, so the TV shows no prompts.
    pub grant: bool,
    /// Do not let Play Protect check this install. Some TVs show a prompt nobody can see from the PC.
    pub skip_verifier: bool,
}

const VERIFIER_KEY: &str = "verifier_verify_adb_installs";

/// Turns the check off and puts back exactly what was there, also when an install fails.
struct VerifierPause<'a> {
    device: &'a Device,
    before: Option<String>,
}

impl<'a> VerifierPause<'a> {
    fn new(device: &'a Device) -> Result<Self> {
        let before = device.setting("global", VERIFIER_KEY)?;
        device.put_setting("global", VERIFIER_KEY, Some("0"))?;
        Ok(Self { device, before })
    }
}

impl Drop for VerifierPause<'_> {
    fn drop(&mut self) {
        let _ = self.device.put_setting("global", VERIFIER_KEY, self.before.as_deref());
    }
}

impl Device {
    /// Installs an `.apk`, or a bundle of split APKs (`.apks`, `.xapk`, `.apkm`).
    pub fn install(&self, file: &Path, options: Options, report: &dyn Report) -> Result<()> {
        let extension = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match extension.as_str() {
            "apk" => self.install_files(&[file.to_path_buf()], options, report),
            "apks" | "xapk" | "apkm" => {
                let dir = tempfile::tempdir()?;
                let files = unpack_bundle(file, dir.path(), &self.abis()?)?;
                report.log(&format!("{} APK files in this bundle fit the TV.", files.len()));
                self.install_files(&files, options, report)
            }
            _ => Err(Error::msg(format!("{} is not an Android app file.", file.display()))),
        }
    }

    /// Several files are the parts of one app.
    pub fn install_files(&self, files: &[PathBuf], options: Options, report: &dyn Report) -> Result<()> {
        let _pause = if options.skip_verifier { Some(VerifierPause::new(self)?) } else { None };
        let mut args: Vec<OsString> = vec![if files.len() > 1 { "install-multiple" } else { "install" }.into(), "-r".into()];
        if options.grant {
            args.push("-g".into());
        }
        args.extend(files.iter().map(|f| f.into()));
        let (finished, running) = mpsc::channel::<()>();
        let out = std::thread::scope(|scope| {
            scope.spawn(|| self.watch_for_prompts(running, report));
            let out = self.run(args, LONG, report);
            drop(finished);
            out
        })?;
        let text = format!("{}\n{}", out.text(), out.stderr);
        if out.code == 0 && !text.contains("Failure") {
            Ok(())
        } else {
            Err(Error::msg(explain(&text)))
        }
    }

    /// Play Protect can stop an install with a question on the TV, and adb then waits in silence.
    fn watch_for_prompts(&self, running: mpsc::Receiver<()>, report: &dyn Report) {
        let mut asked = false;
        while let Err(mpsc::RecvTimeoutError::Timeout) = running.recv_timeout(Duration::from_secs(3)) {
            let Ok(out) = self.script("dumpsys activity activities | grep ResumedActivity") else { continue };
            let asking = out.text().to_lowercase().contains("protect");
            if asking != asked {
                report.waiting(asking.then_some("Play Protect is asking about this app on the TV. Answer it there to go on."));
                asked = asking;
            }
        }
        if asked {
            report.waiting(None);
        }
    }
}

fn explain(text: &str) -> String {
    let reason = text
        .lines()
        .find_map(|l| l.find("INSTALL_").map(|i| l[i..].trim_end_matches(']').to_string()))
        .or_else(|| text.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("Performing")).map(String::from))
        .unwrap_or_else(|| "unknown reason".into());
    let hint = [
        ("INSTALL_FAILED_UPDATE_INCOMPATIBLE", "The TV already has this app from a different source. Uninstall that one first; its data will be lost."),
        ("INSTALL_FAILED_VERSION_DOWNGRADE", "The TV already has a newer version. Uninstall it first to go back."),
        ("INSTALL_FAILED_NO_MATCHING_ABIS", "This file is for a different processor. Download the version for this TV's architecture."),
        ("INSTALL_FAILED_OLDER_SDK", "This app needs a newer Android version than the TV has."),
        ("INSTALL_FAILED_INSUFFICIENT_STORAGE", "The TV is out of storage."),
        ("INSTALL_FAILED_VERIFICATION_FAILURE", "Play Protect blocked this app. If you trust it, turn on \"Install without the Play Protect check\" in Settings."),
        ("INSTALL_FAILED_MISSING_SPLIT", "This is one part of a split app. Install the whole bundle instead."),
        ("INSTALL_FAILED_USER_RESTRICTED", "The TV blocks installs over ADB. Look for \"Install via USB\" in its Developer options."),
        ("INSTALL_FAILED_DEPRECATED_SDK_VERSION", "This app is too old for the TV's Android version."),
        ("INSTALL_PARSE_FAILED", "The file is damaged or is not signed."),
        ("INSTALL_FAILED_ABORTED", "The install was stopped on the TV."),
    ]
    .iter()
    .find(|(code, _)| reason.starts_with(code))
    .map(|(_, hint)| *hint);
    match hint {
        Some(hint) => format!("{hint} ({})", reason.split(':').next().unwrap_or(&reason)),
        None => format!("The install failed: {reason}"),
    }
}

const ABIS: [&str; 7] = ["arm64_v8a", "armeabi_v7a", "armeabi", "x86_64", "x86", "mips64", "mips"];

fn split_abi(name: &str) -> Option<&'static str> {
    let stem = name.strip_suffix(".apk")?.to_lowercase().replace('-', "_");
    ABIS.into_iter().find(|abi| stem == *abi || stem.ends_with(&format!(".{abi}")) || stem.ends_with(&format!("_{abi}")))
}

/// Drops the parts made for other processors; Android refuses the whole app otherwise.
fn pick_splits(names: &[String], device_abis: &[String]) -> Result<Vec<String>> {
    let available: Vec<&str> = names.iter().filter_map(|n| split_abi(n)).collect();
    let wanted = device_abis.iter().map(|a| a.replace('-', "_")).find(|a| available.contains(&a.as_str()));
    if !available.is_empty() && wanted.is_none() {
        return Err(Error::msg(format!("This bundle is for {}, and the TV runs {}.", available.join(", "), device_abis.join(", "))));
    }
    Ok(names.iter().filter(|n| split_abi(n).is_none_or(|abi| Some(abi) == wanted.as_deref())).cloned().collect())
}

fn unpack_bundle(bundle: &Path, dir: &Path, abis: &[String]) -> Result<Vec<PathBuf>> {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(bundle)?)
        .map_err(|_| Error::msg("This bundle is encrypted or damaged. Get it as .apks or a single .apk."))?;
    let names: Vec<String> = archive.file_names().filter(|n| n.to_lowercase().ends_with(".apk")).map(String::from).collect();
    // bundletool archives hold alternative full APK sets that need its own selection logic.
    if names.iter().any(|n| n.starts_with("standalones/")) {
        return Err(Error::msg("This .apks file was made by bundletool for several device types. Use a universal .apk instead."));
    }
    let mut files = Vec::new();
    for (i, name) in pick_splits(&names, abis)?.iter().enumerate() {
        let target = dir.join(format!("{i}.apk"));
        std::io::copy(&mut archive.by_name(name)?, &mut std::fs::File::create(&target)?)?;
        files.push(target);
    }
    if files.is_empty() {
        return Err(Error::msg("There are no APK files in this bundle."));
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_matching_processor_parts_are_kept() {
        let names = strings(&["base.apk", "split_config.arm64_v8a.apk", "split_config.armeabi_v7a.apk", "split_config.x86_64.apk", "split_config.xhdpi.apk", "split_config.en.apk"]);
        let picked = pick_splits(&names, &strings(&["armeabi-v7a", "armeabi"])).unwrap();
        assert_eq!(picked, ["base.apk", "split_config.armeabi_v7a.apk", "split_config.xhdpi.apk", "split_config.en.apk"]);
        let picked = pick_splits(&names, &strings(&["x86_64", "x86"])).unwrap();
        assert!(picked.contains(&"split_config.x86_64.apk".to_string()) && picked.len() == 4);
        assert!(pick_splits(&strings(&["base.apk", "config.x86.apk"]), &strings(&["arm64-v8a"])).is_err());
        assert_eq!(pick_splits(&strings(&["com.example.app.apk"]), &strings(&["arm64-v8a"])).unwrap().len(), 1);
    }

    #[test]
    fn install_errors_say_what_to_do() {
        let text = "Performing Streamed Install\nadb: failed to install x.apk: Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Existing package com.x signatures do not match]";
        assert!(explain(text).starts_with("The TV already has this app from a different source."));
        assert!(explain("Failure [INSTALL_FAILED_STRANGE]").contains("INSTALL_FAILED_STRANGE"));
    }
}