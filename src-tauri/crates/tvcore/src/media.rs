use std::time::Duration;

use regex::Regex;
use serde::Serialize;

use crate::adb::Device;
use crate::device::sections;
use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Playing {
    pub package: String,
    pub title: String,
    pub paused: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub level: u32,
    pub max: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct Media {
    pub playing: Option<Playing>,
    pub volume: Option<Volume>,
}

/// Newer versions of Android moved the command.
fn volume_command(action: &str) -> String {
    format!("cmd media_session volume --stream 3 {action} 2>/dev/null || media volume --stream 3 {action} 2>/dev/null")
}

impl Device {
    pub fn media(&self) -> Result<Media> {
        let text = self.read(&format!("dumpsys media_session; echo @@volume; {}", volume_command("--get")))?.text();
        let parts = sections(&text);
        Ok(Media {
            playing: parts.get("").and_then(|t| parse_playing(t)),
            volume: parts.get("volume").and_then(|t| parse_volume(t)),
        })
    }

    /// Which command works depends on the Android version, and the others fail without an error.
    pub fn set_volume(&self, level: u32) -> Result<Volume> {
        let fixed = || Error::msg("This device leaves the volume to the TV or amplifier it is connected to.");
        let mut now = self.volume()?.ok_or_else(fixed)?;
        let level = level.min(now.max);
        for attempt in 0..3 {
            if now.level == level {
                return Ok(now);
            }
            self.script(&match attempt {
                0 => format!("cmd audio set-volume 3 {level}"),
                1 => volume_command(&format!("--set {level}")),
                _ => {
                    let key = if level > now.level { " KEYCODE_VOLUME_UP" } else { " KEYCODE_VOLUME_DOWN" };
                    format!("input keyevent{}", key.repeat(level.abs_diff(now.level) as usize))
                }
            })?;
            std::thread::sleep(Duration::from_millis(250));
            now = self.volume()?.ok_or_else(fixed)?;
        }
        if now.level == level { Ok(now) } else { Err(fixed()) }
    }

    fn volume(&self) -> Result<Option<Volume>> {
        Ok(parse_volume(&self.read(&volume_command("--get"))?.text()))
    }
}

fn parse_volume(text: &str) -> Option<Volume> {
    let found = Regex::new(r"volume is (\d+) in range \[\d+\.\.(\d+)\]").unwrap().captures(text)?;
    Some(Volume { level: found[1].parse().ok()?, max: found[2].parse().ok()? })
}

/// The sessions are listed with the most important one first.
fn parse_playing(text: &str) -> Option<Playing> {
    let stack = text.split_once("Sessions Stack")?.1;
    let state = Regex::new(r"state=PlaybackState \{state=(?:[A-Z_]+\()?(\d+)").unwrap();
    stack.split("ownerPid=").skip(1).find_map(|session| {
        let field = |name: &str| session.lines().find_map(|l| l.trim().split(", ").find_map(|f| f.strip_prefix(name)));
        let state = state.captures(session)?[1].to_string();
        let paused = match state.as_str() {
            "3" | "4" | "5" | "6" | "8" => false,
            "2" => true,
            _ => return None,
        };
        let package = field("package=")?.trim().to_string();
        let about = session.lines().find_map(|l| l.split_once("description=")).map_or("", |(_, d)| d.trim());
        let title = about.split(", ").filter(|p| !p.is_empty() && *p != "null").collect::<Vec<_>>().join(", ");
        Some(Playing { package, title, paused })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions() {
        let text = "  Sessions Stack - have 2 sessions:\n    Idle com.a/Idle (userId=0)\n      ownerPid=1, ownerUid=2, userId=0\n      package=com.a\n      active=true\n      state=PlaybackState {state=NONE(0), position=0}\n      metadata: null\n\
            \x20   Player com.b/Player (userId=0)\n      ownerPid=3, ownerUid=4, userId=0\n      package=com.b\n      active=true\n      state=PlaybackState {state=PLAYING(3), position=12}\n      metadata: size=3, description=Big Buck Bunny, Blender, null\n";
        assert_eq!(parse_playing(text), Some(Playing { package: "com.b".into(), title: "Big Buck Bunny, Blender".into(), paused: false }));
        let older = text.replace("PLAYING(3)", "2");
        assert!(parse_playing(&older).unwrap().paused);
        assert_eq!(parse_playing("  Sessions Stack - have 0 sessions:\n"), None);
    }

    #[test]
    fn volumes() {
        assert_eq!(parse_volume("[V] will get volume\n[V] volume is 9 in range [0..15]\n"), Some(Volume { level: 9, max: 15 }));
        assert_eq!(parse_volume(""), None);
    }
}