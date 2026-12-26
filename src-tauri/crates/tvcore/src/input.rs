use std::io::Write;
use std::process::{Child, Stdio};

use crate::adb::{quiet, quote, Device};
use crate::error::{Error, Result};

/// One open shell that key presses are written to. Starting adb for every press adds a delay
/// that makes fast navigation feel stuck.
pub struct Remote {
    device: Device,
    shell: Option<Child>,
}

impl Remote {
    pub fn new(device: Device) -> Self {
        Self { device, shell: None }
    }

    pub fn serial(&self) -> &str {
        &self.device.serial
    }

    pub fn key(&mut self, name: &str, long: bool) -> Result<()> {
        let valid = !name.is_empty() && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !valid {
            return Err(Error::msg(format!("{name} is not a key.")));
        }
        let long = if long { "--longpress " } else { "" };
        self.send(&format!("input keyevent {long}KEYCODE_{name}\n"))
    }

    fn send(&mut self, line: &str) -> Result<()> {
        for _ in 0..2 {
            if let Some(stdin) = self.shell()?.stdin.as_mut() {
                if stdin.write_all(line.as_bytes()).and_then(|()| stdin.flush()).is_ok() {
                    return Ok(());
                }
            }
            self.close();
        }
        Err(Error::Offline)
    }

    fn shell(&mut self) -> Result<&mut Child> {
        let exited = match &mut self.shell {
            Some(child) => child.try_wait()?.is_some(),
            None => true,
        };
        if exited {
            // Without this check a dead connection would swallow the first presses.
            self.device.script("true")?;
            let child = quiet(self.device.adb.exe())
                .args(["-s", &self.device.serial, "shell"])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?;
            self.shell = Some(child);
        }
        Ok(self.shell.as_mut().expect("set above"))
    }

    fn close(&mut self) {
        if let Some(mut child) = self.shell.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.close();
    }
}

impl Device {
    /// Types into the focused field on the TV.
    pub fn type_text(&self, text: &str) -> Result<()> {
        if let Some(c) = text.chars().find(|c| !c.is_ascii() || c.is_ascii_control()) {
            return Err(Error::msg(format!("Android's input command can only type plain English characters, and this text contains \"{}\".", c.escape_default())));
        }
        for piece in text_pieces(text) {
            self.shell(&["input", "text", &piece])?;
        }
        Ok(())
    }

    /// Shows search results on the TV, the same way a spoken request does.
    pub fn search(&self, query: &str) -> Result<()> {
        self.shell(&["am", "start", "-a", "android.search.action.GLOBAL_SEARCH", "--es", "query", query]).map(drop)
    }

    /// Opens a web or app link with whichever app on the TV handles it.
    pub fn open_link(&self, url: &str) -> Result<()> {
        if !url.contains(':') || url.starts_with('-') {
            return Err(Error::msg("Enter a full link, starting with https:// or an app's own scheme."));
        }
        self.shell(&["am", "start", "-a", "android.intent.action.VIEW", "-d", url]).map(drop)
    }

    pub fn open_settings(&self, screen: &str) -> Result<()> {
        if !screen.bytes().all(|b| b.is_ascii_uppercase() || b == b'_') {
            return Err(Error::msg("Unknown settings screen."));
        }
        self.script(&format!("am start -a {}", quote(&format!("android.settings.{screen}"))))
            .and_then(crate::adb::checked)
            .map_err(|_| Error::msg("This TV does not have that settings screen."))
            .map(drop)
    }
}

/// `input text` turns `%s` into a space and cannot take real spaces on older versions, so a
/// literal "%s" has to be typed in two goes.
fn text_pieces(text: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("%s") {
        pieces.push(&rest[..=at]);
        rest = &rest[at + 1..];
    }
    pieces.push(rest);
    pieces.into_iter().filter(|p| !p.is_empty()).map(|p| p.replace(' ', "%s")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_split_around_literal_percent_s() {
        assert_eq!(text_pieces("hello big world"), ["hello%sbig%sworld"]);
        assert_eq!(text_pieces("100%sure thing"), ["100%", "sure%sthing"]);
        assert!(text_pieces("").is_empty());
    }
}