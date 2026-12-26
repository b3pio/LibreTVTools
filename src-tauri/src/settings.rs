use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tvcore::install::Options;
use tvcore::Result;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub adb_path: Option<PathBuf>,
    pub backup_dir: PathBuf,
    pub capture_dir: PathBuf,
    /// "system", "dark" or "light".
    pub theme: String,
    pub grant_permissions: bool,
    pub skip_verifier: bool,
    pub live_screen: bool,
    /// Longest side of the mirrored picture in pixels, 0 for the TV's own.
    pub mirror_size: u32,
    /// Megabits per second, 0 for scrcpy's default.
    pub mirror_bit_rate: u32,
    /// Never uses the TV's own video encoder.
    pub mirror_software: bool,
    /// "mkv" or "mp4".
    pub record_format: String,
    /// Looks for a new version of the app when it starts.
    #[serde(default = "yes")]
    pub check_updates: bool,
    /// The version the user answered "Later" to.
    pub later_update: Option<String>,
    pub devices: Vec<SavedDevice>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedDevice {
    pub serial: String,
    pub name: String,
    /// Milliseconds since 1970.
    pub last_used: i64,
    pub encoder: Option<Encoder>,
}

/// Whether the TV's video encoder works, for as long as the TV keeps this system version.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Encoder {
    pub build: String,
    pub works: bool,
}

fn yes() -> bool {
    true
}

impl Settings {
    pub fn load(file: &Path, documents: &Path, pictures: &Path) -> Self {
        let fresh = Settings {
            backup_dir: documents.join("Libre TV Tools").join("Backups"),
            capture_dir: pictures.join("Libre TV Tools"),
            theme: "dark".into(),
            live_screen: true,
            record_format: "mkv".into(),
            check_updates: true,
            ..Settings::default()
        };
        let Ok(text) = fs::read(file) else { return fresh };
        match serde_json::from_slice::<Settings>(&text) {
            Ok(mut saved) => {
                if saved.backup_dir.as_os_str().is_empty() {
                    saved.backup_dir = fresh.backup_dir;
                }
                if saved.capture_dir.as_os_str().is_empty() {
                    saved.capture_dir = fresh.capture_dir;
                }
                if saved.record_format.is_empty() {
                    saved.record_format = fresh.record_format;
                }
                saved
            }
            Err(_) => {
                // Keep the damaged file: it holds the device list.
                let _ = fs::rename(file, file.with_extension("damaged.json"));
                fresh
            }
        }
    }

    pub fn save(&self, file: &Path) -> Result<()> {
        let folder = file.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)?;
        let draft = file.with_extension("json.new");
        fs::write(&draft, serde_json::to_vec_pretty(self)?)?;
        fs::rename(draft, file)?;
        Ok(())
    }

    pub fn install_options(&self) -> Options {
        Options { grant: self.grant_permissions, skip_verifier: self.skip_verifier }
    }

    pub fn remember(&mut self, serial: &str, name: &str, now: i64) {
        match self.devices.iter_mut().find(|d| d.serial == serial) {
            Some(known) => {
                known.last_used = now;
                if known.name.is_empty() {
                    known.name = name.into();
                }
            }
            None => self.devices.push(SavedDevice { serial: serial.into(), name: name.into(), last_used: now, encoder: None }),
        }
    }
}
