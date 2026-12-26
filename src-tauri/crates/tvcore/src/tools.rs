use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::adb::{exe_name, quiet, quote, Device};
use crate::error::{Error, Result};
use crate::net::Net;
use crate::report::{Report, Silent};

const SCRCPY_REPO: &str = "Genymobile/scrcpy";

/// Programs for this computer that the app downloads when they are first needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    Adb,
    Scrcpy,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    pub tool: Tool,
    pub name: &'static str,
    pub summary: &'static str,
    pub source: String,
    pub checked: bool,
    pub version: Option<String>,
    pub path: Option<PathBuf>,
}

impl Tool {
    pub const ALL: [Tool; 2] = [Tool::Adb, Tool::Scrcpy];

    fn names(self) -> (&'static str, &'static str) {
        match self {
            Tool::Adb => ("platform-tools", "adb"),
            Tool::Scrcpy => ("scrcpy", "scrcpy"),
        }
    }

    pub fn exe(self, tools_dir: &Path) -> PathBuf {
        let (folder, exe) = self.names();
        tools_dir.join(folder).join(exe_name(exe))
    }

    pub fn info(self, tools_dir: &Path) -> ToolInfo {
        let path = Some(self.exe(tools_dir)).filter(|p| p.is_file());
        let version = path
            .as_ref()
            .and_then(|_| fs::read_to_string(tools_dir.join(self.names().0).join(".version")).ok())
            .map(|v| v.trim().to_string());
        let (name, summary, source) = match self {
            Tool::Adb => ("ADB", "Google's tool for talking to Android devices. Everything here needs it.", adb_url()),
            Tool::Scrcpy => (
                "scrcpy",
                "Shows the TV in a window on this computer and records it with sound.",
                format!("https://github.com/{SCRCPY_REPO}"),
            ),
        };
        ToolInfo { tool: self, name, summary, source, checked: self != Tool::Adb, version, path }
    }

    pub fn install(self, tools_dir: &Path, net: &Net, report: &dyn Report) -> Result<PathBuf> {
        fs::create_dir_all(tools_dir)?;
        let work = tempfile::tempdir_in(tools_dir)?;
        let unpacked = work.path().join("unpacked");
        fs::create_dir_all(&unpacked)?;
        let version = self.fetch(work.path(), &unpacked, net, report)?;
        report.progress(None);
        let fresh = single_folder(&unpacked);
        fs::write(fresh.join(".version"), version)?;

        let place = tools_dir.join(self.names().0);
        if place.exists() {
            if self == Tool::Adb {
                // Windows cannot replace the program while its own server runs.
                let mut stop = quiet(&self.exe(tools_dir));
                stop.arg("kill-server");
                let _ = crate::adb::run(stop, Duration::from_secs(10), &Silent);
            }
            fs::rename(&place, work.path().join("old"))
                .map_err(|_| Error::msg("The old version is still running. Close it and try again."))?;
        }
        fs::rename(&fresh, &place)?;
        let exe = self.exe(tools_dir);
        if !exe.is_file() {
            return Err(Error::msg("The download did not contain the program."));
        }
        Ok(exe)
    }

    fn fetch(self, work: &Path, unpacked: &Path, net: &Net, report: &dyn Report) -> Result<String> {
        match self {
            Tool::Adb => {
                let file = net.download(&adb_url(), &work.join("download.zip"), None, report)?;
                unpack(&file, unpacked)?;
                let about = fs::read_to_string(single_folder(unpacked).join("source.properties"))?;
                let version = about.lines().find_map(|l| l.strip_prefix("Pkg.Revision="));
                Ok(version.unwrap_or_default().trim().into())
            }
            Tool::Scrcpy => {
                let pattern =
                    if cfg!(windows) { r"^scrcpy-win64-.*\.zip$" } else { r"^scrcpy-linux-x86_64-.*\.tar\.gz$" };
                let (release, asset) = net.find_asset(SCRCPY_REPO, &[Regex::new(pattern).unwrap()], false)?;
                let file =
                    net.download(&asset.browser_download_url, &work.join(&asset.name), asset.sha256(), report)?;
                unpack(&file, unpacked)?;
                Ok(release.tag_name)
            }
        }
    }
}

fn adb_url() -> String {
    let system = if cfg!(windows) { "windows" } else { "linux" };
    format!("https://dl.google.com/android/repository/platform-tools-latest-{system}.zip")
}

/// Release archives usually wrap everything in one folder.
fn single_folder(dir: &Path) -> PathBuf {
    let entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    match &entries[..] {
        [only] if only.is_dir() => only.clone(),
        _ => dir.to_path_buf(),
    }
}

fn unpack(archive: &Path, target: &Path) -> Result<()> {
    let file = fs::File::open(archive)?;
    if archive.extension().is_some_and(|e| e == "zip") {
        zip::ZipArchive::new(file)?.extract(target)?;
    } else {
        tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(target)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Default)]
pub struct Mirror {
    /// Longest side in pixels; 0 keeps the TV's own size.
    pub size: u32,
    /// Megabits per second; 0 leaves it to scrcpy.
    pub bit_rate: u32,
    /// Where to save picture and sound.
    pub record: Option<PathBuf>,
    /// Uses Android's own encoder instead of the TV's video chip.
    pub software: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorEnd {
    Closed,
    /// The connection broke; a recording holds everything up to then.
    Lost,
}

/// Android's own encoder is slow, so it gets a smaller picture and fewer frames.
const SOFTWARE_SIZE: u32 = 1280;

fn software_encoder(device: &Device) -> Result<&'static str> {
    let android10 = device.getprop("ro.build.version.sdk")?.parse::<u32>().is_ok_and(|sdk| sdk >= 29);
    Ok(if android10 { "c2.android.avc.encoder" } else { "OMX.google.h264.encoder" })
}

/// Whether the TV's video chip makes a picture. On some Android builds it never does, without any error, and a
/// mirror window would stay blank for good. `None` when the TV cannot tell.
pub fn encoder_works(device: &Device, report: &dyn Report) -> Result<Option<bool>> {
    // A sleeping TV gives no picture with any encoder.
    device.script("input keyevent KEYCODE_WAKEUP; sleep 1")?;
    if clip_size(device, "", report)? != Some(0) {
        return Ok(Some(true));
    }
    let own = format!("--codec-name {} --size 1280x720", software_encoder(device)?);
    Ok(clip_size(device, &own, report)?.is_some_and(|size| size > 0).then_some(false))
}

/// The size of a two second recording, or `None` when the TV has no recorder.
fn clip_size(device: &Device, options: &str, report: &dyn Report) -> Result<Option<u64>> {
    const CLIP: &str = "/data/local/tmp/tvtools-encoder.mp4";
    let script = format!(
        "rm -f {CLIP}; timeout -s KILL 10 screenrecord {options} --time-limit 2 {CLIP} >/dev/null 2>&1; stat -c %s {CLIP} 2>/dev/null; rm -f {CLIP}"
    );
    Ok(device.script_with(&script, Duration::from_secs(30), report)?.text().trim().parse().ok())
}

/// scrcpy's exit code for a device that disappeared.
const SCRCPY_DISCONNECTED: i32 = 2;

/// Shows the TV in a scrcpy window until it is closed, by the user or by cancelling.
pub fn mirror(device: &Device, scrcpy: &Path, title: &str, options: &Mirror, report: &dyn Report) -> Result<MirrorEnd> {
    let mut command = quiet(scrcpy);
    // scrcpy brings its own adb; two versions would keep restarting each other's server.
    command.env("ADB", device.adb.exe());
    command.args(["-s", &device.serial, "--stay-awake", "--window-title", title]);
    let size = match options.size {
        0 if options.software => SOFTWARE_SIZE,
        size if options.software => size.min(SOFTWARE_SIZE),
        size => size,
    };
    if options.software {
        command.arg(format!("--video-encoder={}", software_encoder(device)?)).arg("--max-fps=30");
    }
    if size > 0 {
        command.arg(format!("--max-size={size}"));
    }
    if options.bit_rate > 0 {
        command.arg(format!("--video-bit-rate={}M", options.bit_rate));
    }
    if let Some(file) = &options.record {
        command.arg("--record").arg(file);
    }
    // An MP4 cannot be played unless scrcpy gets to finish it.
    let out = crate::adb::run_with(command, Duration::from_secs(24 * 3600), Duration::from_secs(10), report)?;
    let saved = options.record.as_ref().is_none_or(|f| fs::metadata(f).is_ok_and(|m| m.len() > 0));
    if report.cancelled() && !saved {
        return Err(Error::Cancelled);
    }
    if saved && (out.code == 0 || report.cancelled()) {
        return Ok(MirrorEnd::Closed);
    }
    let text = format!("{}\n{}", out.text(), out.stderr);
    report.log(&text);
    if out.code == SCRCPY_DISCONNECTED {
        if options.record.is_some() && saved {
            return Ok(MirrorEnd::Lost);
        }
        return Err(Error::msg("The connection to the TV was lost. If it happens again, choose a smaller picture or a lower quality in Settings."));
    }
    Err(Error::msg(format!("scrcpy could not show this TV: {}", scrcpy_reason(&text))))
}

/// Linux computers without VA-API get an error about it every time, but scrcpy then decodes without it.
fn scrcpy_reason(text: &str) -> &str {
    let mut errors = text.lines().filter_map(|l| l.split_once("ERROR: ")).map(|(_, reason)| reason.trim());
    errors.find(|reason| !reason.contains("VA-API")).unwrap_or("It closed unexpectedly")
}

/// Android's own recorder stops after three minutes.
const RECORD_LIMIT: u64 = 180;

/// Records without sound. Cancelling ends the recording and keeps the file.
pub fn record(device: &Device, target: &Path, software: bool, report: &dyn Report) -> Result<()> {
    let remote = format!("/sdcard/tvtools-{}.mp4", std::process::id());
    let encoder = if software {
        let (width, height) = smaller(&device.shell(&["wm", "size"])?).unwrap_or((1280, 720));
        format!("--codec-name {} --size {width}x{height}", software_encoder(device)?)
    } else {
        String::new()
    };
    let mut child = quiet(device.adb.exe())
        .args(["-s", &device.serial, "shell"])
        .arg(format!("screenrecord {encoder} --time-limit {RECORD_LIMIT} {}", quote(&remote)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    let mut stopping: Option<Instant> = None;
    while child.try_wait()?.is_none() {
        report.progress(Some(started.elapsed().as_secs_f64() / RECORD_LIMIT as f64));
        match stopping {
            None if report.cancelled() => {
                // An interrupt lets screenrecord finish the file; killing it leaves it unplayable.
                device.script("pkill -2 screenrecord")?;
                stopping = Some(Instant::now());
            }
            Some(since) if since.elapsed() > Duration::from_secs(15) => child.kill()?,
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let folder = target.parent().ok_or_else(|| Error::msg("No folder to save the recording in."))?;
    fs::create_dir_all(folder)?;
    let args: [&std::ffi::OsStr; 3] = ["pull".as_ref(), remote.as_ref(), target.as_os_str()];
    let pulled = device.run(args, Duration::from_secs(600), &Silent)?;
    let _ = device.script(&format!("rm {}", quote(&remote)));
    if pulled.code != 0 || fs::metadata(target).map_or(0, |m| m.len()) == 0 {
        return Err(Error::msg("The TV could not record its screen. Try recording with scrcpy."));
    }
    Ok(())
}

/// The size in the answer of `wm size`, brought down to [`SOFTWARE_SIZE`]. An override comes last and counts.
fn smaller(answer: &str) -> Option<(u32, u32)> {
    let sizes = Regex::new(r"(\d+)x(\d+)").unwrap();
    let (_, [width, height]) = sizes.captures_iter(answer).last()?.extract();
    let (width, height) = (width.parse::<u32>().ok()?, height.parse::<u32>().ok()?);
    let longest = width.max(height).max(SOFTWARE_SIZE);
    let fit = |side: u32| side * SOFTWARE_SIZE / longest / 2 * 2;
    Some((fit(width), fit(height)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_software_encoder_gets_a_smaller_picture() {
        assert_eq!(smaller("Physical size: 1920x1080\n"), Some((1280, 720)));
        assert_eq!(smaller("Physical size: 3840x2160\nOverride size: 1280x720\n"), Some((1280, 720)));
        assert_eq!(smaller("Physical size: 1366x768\n"), Some((1280, 718)));
        assert_eq!(smaller("Physical size: 854x480\n"), Some((854, 480)));
        assert_eq!(smaller("no window manager"), None);
    }

    #[test]
    fn the_reason_is_the_error_that_stopped_scrcpy() {
        let text = "INFO: Renderer: opengl\nERROR: Could not create VA-API device: Generic error in an external library\nERROR: Could not open audio device: ALSA: No such file or directory\nERROR: Demuxer error\n";
        assert_eq!(scrcpy_reason(text), "Could not open audio device: ALSA: No such file or directory");
        assert_eq!(scrcpy_reason("INFO: Renderer: opengl\n"), "It closed unexpectedly");
    }
}
