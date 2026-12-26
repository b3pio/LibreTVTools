use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::adb::{checked, quote, Device, LONG};
use crate::error::{Error, Result};
use crate::report::Report;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub folder: bool,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Root {
    pub name: String,
    pub path: String,
}

impl Device {
    pub fn storage_roots(&self) -> Result<Vec<Root>> {
        let mut roots = vec![Root { name: "Internal storage".into(), path: "/sdcard".into() }];
        for name in self.script("ls /storage 2>/dev/null")?.text().lines().map(str::trim) {
            if !name.is_empty() && name != "emulated" && name != "self" {
                roots.push(Root { name: format!("USB or SD card {name}"), path: format!("/storage/{name}") });
            }
        }
        Ok(roots)
    }

    pub fn list_folder(&self, path: &str) -> Result<Vec<Entry>> {
        let dir = folder(path);
        let out = self.read(&format!("cd {} && find . -mindepth 1 -maxdepth 1 -exec stat -c '%F|%s|%Y|%n' {{}} +", quote(&dir)))?;
        let text = out.text();
        if text.is_empty() && out.code != 0 {
            return Err(Error::msg(format!("{path} cannot be opened: {}", out.stderr.trim())));
        }
        Ok(parse_listing(&text, path))
    }

    pub fn make_folder(&self, path: &str) -> Result<()> {
        user_path(path)?;
        self.shell(&["mkdir", path]).map(drop)
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<()> {
        user_path(from)?;
        user_path(to)?;
        let script = format!("[ -e {0} ] && echo 'Error: that name is already used' || mv {1} {0}", quote(to), quote(from));
        checked(self.script(&script)?).map(drop)
    }

    pub fn delete(&self, paths: &[String]) -> Result<()> {
        for path in paths {
            user_path(path)?;
            if is_volume(path) {
                return Err(Error::msg("A whole storage volume cannot be deleted."));
            }
        }
        let list = paths.iter().map(|p| quote(p)).collect::<Vec<_>>().join(" ");
        checked(self.script_with(&format!("rm -rf {list}"), LONG, &crate::report::Silent)?).map(drop)
    }

    /// Copies or moves inside the TV. Nothing that exists is overwritten.
    pub fn transfer(&self, paths: &[String], to: &str, keep: bool, report: &dyn Report) -> Result<()> {
        user_path(to)?;
        for path in paths {
            user_path(path)?;
            if is_volume(path) {
                return Err(Error::msg("A whole storage volume cannot be copied or moved."));
            }
            if folder(to).starts_with(&folder(path)) {
                return Err(Error::msg("A folder cannot go into itself."));
            }
        }
        let verb = if keep { "cp -r" } else { "mv" };
        for (i, path) in paths.iter().enumerate() {
            report.progress((paths.len() > 1).then(|| i as f64 / paths.len() as f64));
            let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            report.log(name);
            let target = format!("{}{name}", folder(to));
            let script = format!("if [ -e {0} ]; then echo 'Error: {1} is already there'; else {verb} {2} {0}; fi", quote(&target), name.replace('\'', ""), quote(path));
            checked(self.script_with(&script, LONG, report)?)?;
        }
        Ok(())
    }

    /// Opens a file with whichever app on the TV handles it.
    pub fn open_file(&self, path: &str) -> Result<()> {
        user_path(path)?;
        let kind = media_type(path).ok_or_else(|| Error::msg("The TV does not know what to open this kind of file with."))?;
        let real = match path.strip_prefix("/sdcard/") {
            Some(rest) => format!("/storage/emulated/0/{rest}"),
            None => path.to_string(),
        };
        // Apps may not open plain paths, so the file goes through Android's media list.
        let find = format!("content query --uri content://media/external/file --projection _id --where {}", quote(&format!("_data='{}'", real.replace('\'', "''"))));
        let id = |text: String| text.lines().find_map(|l| l.split_once("_id=")).map(|(_, id)| id.trim().to_string());
        let mut found = id(self.script(&find)?.text());
        if found.is_none() {
            self.script(&format!("content call --uri content://media --method scan_file --arg {}", quote(&real)))?;
            found = id(self.script(&find)?.text());
        }
        let uri = match found {
            Some(id) => format!("content://media/external/file/{id}"),
            None => format!("file://{real}"),
        };
        self.shell(&["am", "start", "-a", "android.intent.action.VIEW", "-d", &uri, "-t", kind, "--grant-read-uri-permission"])
            .map_err(|_| Error::msg("No app on the TV opens this kind of file."))
            .map(drop)
    }

    pub fn push(&self, local: &Path, remote_folder: &str, report: &dyn Report) -> Result<()> {
        user_path(remote_folder)?;
        let name = local.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let target = format!("{}{name}", folder(remote_folder));
        let args: [&OsStr; 3] = ["push".as_ref(), local.as_os_str(), target.as_ref()];
        let out = self.run(args, LONG, report)?;
        transfer_result(out)
    }

    pub fn pull(&self, remote: &str, local_folder: &Path, report: &dyn Report) -> Result<PathBuf> {
        std::fs::create_dir_all(local_folder)?;
        let name = remote.trim_end_matches('/').rsplit('/').next().unwrap_or("file");
        let target = free_name(local_folder, &local_name(name));
        let args: [&OsStr; 3] = ["pull".as_ref(), remote.as_ref(), target.as_os_str()];
        let out = self.run(args, LONG, report)?;
        transfer_result(out)?;
        Ok(target)
    }
}


fn media_type(path: &str) -> Option<&'static str> {
    Some(match path.rsplit_once('.')?.1.to_lowercase().as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" | "mov" | "ts" | "m2ts" | "mpg" | "mpeg" | "wmv" | "3gp" => "video/*",
        "mp3" | "m4a" | "aac" | "flac" | "ogg" | "opus" | "wav" => "audio/*",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" | "webp" | "bmp" | "heic" => "image/*",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "htm" | "html" => "text/html",
        "m3u" | "m3u8" => "application/x-mpegurl",
        _ => return None,
    })
}

fn transfer_result(out: crate::adb::Output) -> Result<()> {
    if out.code == 0 {
        return Ok(());
    }
    let text = format!("{}\n{}", out.stderr, out.text());
    let line = text.lines().map(str::trim).find(|l| l.contains("error") || l.contains("failed")).unwrap_or("unknown reason");
    Err(Error::msg(format!("The copy failed: {line}")))
}

fn folder(path: &str) -> String {
    format!("{}/", path.trim_end_matches('/'))
}

fn is_volume(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    matches!(parts[..], [] | ["sdcard"] | ["storage"] | ["storage", _] | ["storage", "emulated", _])
}

/// Changes are limited to user storage.
fn user_path(path: &str) -> Result<()> {
    let inside = ["/sdcard", "/storage"].iter().any(|root| path == *root || path.starts_with(&format!("{root}/")));
    let trimmed = path.trim_end_matches('/');
    let depth = trimmed.split('/').filter(|p| !p.is_empty()).count();
    let climbs = path.split('/').any(|p| p == ".." || p == ".");
    let is_root = trimmed == "/storage" || trimmed == "/storage/emulated" || depth == 0;
    if inside && !climbs && !is_root {
        Ok(())
    } else {
        Err(Error::msg(format!("{path} is outside the TV's user storage.")))
    }
}

/// Android allows characters in file names that Windows does not.
pub fn local_name(name: &str) -> String {
    let cleaned: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']);
    if cleaned.is_empty() { "file".into() } else { cleaned.into() }
}

/// "movie.mp4" becomes "movie (2).mp4" when the first is taken.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){extension}"))).find(|p| !p.exists()).expect("endless range")
}

fn parse_listing(text: &str, parent: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.splitn(4, '|');
            let kind = fields.next()?;
            let size = fields.next()?.parse().ok()?;
            let modified = fields.next()?.parse().ok()?;
            let name = fields.next()?.trim_start_matches("./").to_string();
            Some(Entry {
                path: format!("{}{name}", folder(parent)),
                folder: kind == "directory",
                size: if kind == "directory" { 0 } else { size },
                name,
                modified,
            })
        })
        .collect();
    entries.sort_by(|a, b| b.folder.cmp(&a.folder).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing() {
        let text = "regular file|12|1700000000|./a|b.txt\ndirectory|4096|1700000001|./Zed\ndirectory|4096|1700000001|./alpha\n";
        let list = parse_listing(text, "/sdcard");
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["alpha", "Zed", "a|b.txt"]);
        assert_eq!(list[2].path, "/sdcard/a|b.txt");
    }

    #[test]
    fn changes_stay_inside_user_storage() {
        for ok in ["/sdcard/Download", "/storage/1234-ABCD/x", "/sdcard"] {
            assert!(user_path(ok).is_ok(), "{ok}");
        }
        for bad in ["/", "/system/app", "/sdcard/../system", "/storage", "/storage/emulated/", "/sdcardx/a", ""] {
            assert!(user_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn volumes_are_recognised() {
        for volume in ["/sdcard", "/sdcard/", "/storage/1234-ABCD", "/storage/emulated/0", "//sdcard//"] {
            assert!(is_volume(volume), "{volume}");
        }
        assert!(!is_volume("/sdcard/Download"));
    }

    #[test]
    fn names_fit_windows() {
        assert_eq!(local_name("what: is|this?.mp4"), "what_ is_this_.mp4");
        assert_eq!(local_name("..."), "file");
    }
}