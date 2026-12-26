use serde::Serialize;

use crate::adb::Device;
use crate::apps::valid_package;
use crate::device::sections;
use crate::error::{Error, Result};

/// Rights that Android keeps outside the normal permissions. Many TVs have no screen for them.
#[derive(Debug, Clone, Serialize)]
pub struct Access {
    pub id: &'static str,
    pub label: &'static str,
    /// The app has to ask for this permission, or the right has no effect.
    pub permission: Option<&'static str>,
    pub allowed: bool,
}

const BACKGROUND: &str = "RUN_ANY_IN_BACKGROUND";
const ALL_FILES: &str = "MANAGE_EXTERNAL_STORAGE";
const KINDS: [(&str, &str, Option<&str>); 6] = [
    ("REQUEST_INSTALL_PACKAGES", "Install other apps", Some("android.permission.REQUEST_INSTALL_PACKAGES")),
    (ALL_FILES, "Use all files", Some("android.permission.MANAGE_EXTERNAL_STORAGE")),
    ("SYSTEM_ALERT_WINDOW", "Show over other apps", Some("android.permission.SYSTEM_ALERT_WINDOW")),
    ("WRITE_SETTINGS", "Change the TV's settings", Some("android.permission.WRITE_SETTINGS")),
    ("GET_USAGE_STATS", "See which apps are used", Some("android.permission.PACKAGE_USAGE_STATS")),
    (BACKGROUND, "Run in the background", None),
];

pub fn is_known(id: &str) -> bool {
    KINDS.iter().any(|(known, ..)| *known == id)
}

impl Device {
    pub fn access(&self, package: &str) -> Result<Vec<Access>> {
        let package = valid_package(package)?;
        let script: Vec<String> = KINDS.iter().map(|(id, ..)| format!("echo @@{id}; appops get {package} {id}")).collect();
        Ok(parse(&self.read(&script.join("; "))?.text()))
    }

    pub fn set_access(&self, package: &str, id: &str, allowed: bool) -> Result<()> {
        let package = valid_package(package)?;
        let (id, ..) = KINDS.iter().find(|(known, ..)| *known == id).ok_or_else(|| Error::msg("Unknown right."))?;
        let mode = match (allowed, *id) {
            (true, _) => "allow",
            (false, BACKGROUND) => "ignore",
            (false, _) => "default",
        };
        if *id == ALL_FILES {
            self.shell(&["appops", "set", "--uid", package, id, mode])?;
        } else {
            self.shell(&["appops", "set", package, id, mode])?;
        }
        match self.access(package)?.iter().find(|a| a.id == *id) {
            Some(now) if now.allowed == allowed => Ok(()),
            _ => Err(Error::msg("The TV did not accept this change.")),
        }
    }
}

fn parse(text: &str) -> Vec<Access> {
    let parts = sections(text);
    KINDS
        .iter()
        .filter_map(|&(id, label, permission)| {
            let part = parts.get(id)?;
            if part.contains("Unknown operation") {
                return None;
            }
            let mode = part.lines().find_map(|l| l.split_once(&format!("{id}: "))).map(|(_, m)| m.split([';', ' ']).next().unwrap_or(""));
            let allowed = match mode {
                Some(mode) if id == BACKGROUND => !matches!(mode, "ignore" | "deny"),
                None => id == BACKGROUND,
                Some(mode) => mode == "allow",
            };
            Some(Access { id, label, permission, allowed })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn modes() {
        let list = super::parse(
            "@@REQUEST_INSTALL_PACKAGES\nREQUEST_INSTALL_PACKAGES: allow; time=+1h ago\n@@MANAGE_EXTERNAL_STORAGE\nUid mode: MANAGE_EXTERNAL_STORAGE: allow\n\
             @@SYSTEM_ALERT_WINDOW\nNo operations.\nDefault mode: default\n@@WRITE_SETTINGS\nError: Unknown operation string: WRITE_SETTINGS\n\
             @@GET_USAGE_STATS\nGET_USAGE_STATS: default\n@@RUN_ANY_IN_BACKGROUND\nNo operations.\n",
        );
        let on: Vec<(&str, bool)> = list.iter().map(|a| (a.id, a.allowed)).collect();
        assert_eq!(
            on,
            [
                ("REQUEST_INSTALL_PACKAGES", true),
                ("MANAGE_EXTERNAL_STORAGE", true),
                ("SYSTEM_ALERT_WINDOW", false),
                ("GET_USAGE_STATS", false),
                ("RUN_ANY_IN_BACKGROUND", true)
            ]
        );
    }
}