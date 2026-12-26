use serde::Deserialize;

use crate::adb::Device;
use crate::apps::valid_package;
use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    All,
    Info,
    Warning,
    Error,
}

impl Device {
    /// The newest `lines` of the TV's log, or all of them with 0, optionally of one app only.
    pub fn log(&self, level: Level, package: Option<&str>, lines: u32) -> Result<String> {
        let level = match level {
            Level::All => "V",
            Level::Info => "I",
            Level::Warning => "W",
            Level::Error => "E",
        };
        let mut script = format!("logcat -d -v threadtime '*:{level}'");
        if let Some(package) = package {
            let pids = self.read(&format!("pidof {}", valid_package(package)?))?.text();
            let pids: Vec<&str> = pids.split_whitespace().filter(|p| p.bytes().all(|b| b.is_ascii_digit())).collect();
            if pids.is_empty() {
                return Err(Error::msg("This app is not running, so it writes nothing to the log."));
            }
            script += &format!(" | grep -E '^[^ ]+ +[^ ]+ +({}) '", pids.join("|"));
        }
        if lines > 0 {
            script += &format!(" | tail -n {lines}");
        }
        Ok(self.read(&script)?.text())
    }
}