use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::adb::{checked, quote, Device, LONG};
use crate::debloat::Advice;
use crate::error::{Error, Result};
use crate::report::{Report, Silent};

const HELPER: &[u8] = include_bytes!("../assets/helper.dex.jar");
const HELPER_PATH: &str = "/data/local/tmp/libre-tv-tools.jar";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct App {
    pub package: String,
    pub label: String,
    pub version_name: String,
    pub version_code: i64,
    pub system: bool,
    pub updated_system: bool,
    /// False for system apps removed for this user; they can be put back.
    pub installed: bool,
    pub enabled: bool,
    pub stopped: bool,
    pub target_sdk: u32,
    pub first_install: i64,
    pub last_update: i64,
    pub installer: String,
    pub tv: bool,
    pub launchable: bool,
    pub paths: Vec<String>,
    pub size: u64,
    pub permissions: Vec<String>,
    /// Filled in by [`Device::advise`].
    pub advice: Option<Advice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Permission {
    pub name: String,
    pub granted: bool,
    pub label: String,
    pub description: String,
    pub changeable: bool,
}

pub fn valid_package(name: &str) -> Result<&str> {
    let ok = !name.is_empty()
        && name.split('.').all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
    if ok { Ok(name) } else { Err(Error::msg(format!("\"{name}\" is not a package name."))) }
}

impl Device {
    /// The helper only reads, so it is simply run again when the connection drops half-way.
    fn helper(&self, args: &str) -> Result<Vec<String>> {
        for wait in [1, 3] {
            match self.helper_once(args) {
                Err(Error::Offline) => std::thread::sleep(Duration::from_secs(wait)),
                result => return result,
            }
        }
        self.helper_once(args)
    }

    /// Copies the helper over when it is missing or from another version, then runs it.
    fn helper_once(&self, args: &str) -> Result<Vec<String>> {
        let run = format!(
            "[ \"$(stat -c %s {HELPER_PATH} 2>/dev/null)\" = {} ] && CLASSPATH={HELPER_PATH} app_process / tvtools.Main {args}",
            HELPER.len()
        );
        let mut out = self.script_with(&run, Duration::from_secs(90), &Silent)?;
        if out.stdout.is_empty() {
            let mut file = tempfile::NamedTempFile::new()?;
            std::io::Write::write_all(&mut file, HELPER)?;
            let path = file.into_temp_path();
            let args: [&std::ffi::OsStr; 3] = ["push".as_ref(), path.as_os_str(), HELPER_PATH.as_ref()];
            self.run(args, LONG, &Silent)?;
            out = self.script_with(&run, Duration::from_secs(90), &Silent)?;
        }
        let mut lines: Vec<String> = out.text().lines().filter(|l| l.starts_with('{')).map(String::from).collect();
        if lines.pop().as_deref() != Some("{\"end\":true}") {
            // adb ends with 255 and no message when the connection is lost during a command.
            if out.code == 255 && out.stderr.is_empty() {
                return Err(Error::Offline);
            }
            return Err(Error::msg(format!("The app list could not be read: {}", out.stderr.lines().next().unwrap_or("the helper stopped early"))));
        }
        Ok(lines)
    }

    pub fn apps(&self) -> Result<Vec<App>> {
        let mut apps = match self.helper("apps") {
            Ok(lines) => lines.iter().map(|l| serde_json::from_str(l)).collect::<Result<Vec<App>, _>>()?,
            Err(Error::Offline) => return Err(Error::Offline),
            Err(_) => self.apps_from_pm()?,
        };
        apps.sort_by_cached_key(|a| a.label.to_lowercase());
        Ok(apps)
    }

    /// Names only, for firmwares that block `app_process`.
    fn apps_from_pm(&self) -> Result<Vec<App>> {
        let text = self
            .script("pm list packages -f -i -u; echo @@system; pm list packages -s; echo @@disabled; pm list packages -d; echo @@installed; pm list packages")?
            .text();
        let parts = crate::device::sections(&text);
        let set = |key: &str| -> Vec<&str> {
            parts.get(key).map(|t| t.lines().filter_map(|l| l.strip_prefix("package:")).map(str::trim).collect()).unwrap_or_default()
        };
        let (system, disabled, installed) = (set("system"), set("disabled"), set("installed"));
        let apps = parts.get("").map(String::as_str).unwrap_or("").lines().filter_map(parse_pm_line).map(|mut app| {
            app.system = system.contains(&app.package.as_str());
            app.enabled = !disabled.contains(&app.package.as_str());
            app.installed = installed.contains(&app.package.as_str());
            app.launchable = true;
            app
        });
        Ok(apps.collect())
    }

    /// PNG data in base64, by package.
    pub fn icons(&self) -> Result<HashMap<String, String>> {
        #[derive(Deserialize)]
        struct Icon {
            package: String,
            icon: String,
        }
        let lines = self.helper("icons")?;
        Ok(lines.iter().filter_map(|l| serde_json::from_str::<Icon>(l).ok()).map(|i| (i.package, i.icon)).collect())
    }

    pub fn permissions(&self, package: &str) -> Result<Vec<Permission>> {
        let lines = self.helper(&format!("permissions {}", valid_package(package)?))?;
        Ok(lines.iter().map(|l| serde_json::from_str(l)).collect::<Result<_, _>>()?)
    }

    pub fn set_permission(&self, package: &str, permission: &str, granted: bool) -> Result<()> {
        let verb = if granted { "grant" } else { "revoke" };
        self.shell(&["pm", verb, valid_package(package)?, permission]).map(drop)
    }

    /// Exact match: `pm list packages x` also matches `x.something`.
    pub fn is_installed(&self, package: &str) -> Result<bool> {
        Ok(self.script(&format!("pm path {}", quote(valid_package(package)?)))?.text().contains("package:"))
    }

    pub fn app_paths(&self, package: &str) -> Result<Vec<String>> {
        let text = self.script(&format!("pm path {}", quote(valid_package(package)?)))?.text();
        Ok(text.lines().filter_map(|l| l.strip_prefix("package:")).map(|p| p.trim().to_string()).collect())
    }

    pub fn launch(&self, package: &str) -> Result<()> {
        let package = valid_package(package)?;
        for category in ["LEANBACK_LAUNCHER", "LAUNCHER"] {
            let found = self
                .script(&format!("cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.{category} {package}"))?
                .text();
            if let Some(component) = found.lines().map(str::trim).find(|l| l.starts_with(&format!("{package}/"))) {
                return self.shell(&["am", "start", "-n", component]).map(drop);
            }
        }
        // Android 6 and older have no `resolve-activity`.
        let out = self.script(&format!("monkey -p {package} 1"))?;
        if out.code != 0 || out.text().contains("No activities found") {
            return Err(Error::msg(format!("{package} has no screen to open.")));
        }
        Ok(())
    }

    pub fn force_stop(&self, package: &str) -> Result<()> {
        self.shell(&["am", "force-stop", valid_package(package)?]).map(drop)
    }

    pub fn clear_data(&self, package: &str) -> Result<()> {
        let text = self.shell(&["pm", "clear", valid_package(package)?])?;
        if text.contains("Failed") {
            return Err(Error::msg(format!("The TV would not clear {package}.")));
        }
        Ok(())
    }

    pub fn set_enabled(&self, package: &str, enabled: bool) -> Result<()> {
        let package = valid_package(package)?;
        if enabled {
            return self.shell(&["pm", "enable", package]).map(drop);
        }
        if self.home()?.is_some_and(|home| home.package == package) {
            return Err(Error::msg("This app is the TV's home screen. Choose another one on the Home screen page first."));
        }
        self.shell(&["pm", "disable-user", "--user", "0", package]).map(drop)
    }

    /// System apps are removed for the current user only, so [`Device::put_back`] can undo it.
    pub fn uninstall(&self, package: &str, system: bool) -> Result<()> {
        let package = valid_package(package)?;
        if self.home()?.is_some_and(|home| home.package == package) {
            return Err(Error::msg("This app is the TV's home screen. Choose another one on the Home screen page first."));
        }
        if system {
            self.shell_with(&["pm", "uninstall", "--user", "0", package], Duration::from_secs(120), &Silent).map(drop)
        } else {
            checked(self.run(["uninstall", package], Duration::from_secs(120), &Silent)?).map(drop)
        }
    }

    pub fn put_back(&self, package: &str) -> Result<()> {
        self.shell(&["cmd", "package", "install-existing", "--user", "0", valid_package(package)?]).map(drop)
    }

    /// Copies every APK of an app into `folder` and checks the sizes.
    pub fn extract(&self, package: &str, folder: &Path, report: &dyn Report) -> Result<Vec<String>> {
        let paths = self.app_paths(package)?;
        if paths.is_empty() {
            return Err(Error::msg(format!("{package} is not installed.")));
        }
        std::fs::create_dir_all(folder)?;
        let mut names = Vec::new();
        for path in &paths {
            report.check()?;
            let name = crate::files::local_name(path.rsplit('/').next().unwrap_or("base.apk"));
            let target = folder.join(&name);
            let args: [&std::ffi::OsStr; 3] = ["pull".as_ref(), path.as_ref(), target.as_os_str()];
            let out = self.run(args, LONG, report)?;
            let expected = self.script(&format!("stat -c %s {}", quote(path)))?.text().trim().parse::<u64>().ok();
            let actual = std::fs::metadata(&target).map(|m| m.len()).ok();
            if out.code != 0 || actual.is_none() || (expected.is_some() && expected != actual) {
                return Err(Error::msg(format!("{name} was not copied completely. {}", out.stderr.trim())));
            }
            names.push(name);
        }
        Ok(names)
    }
}

/// `package:/data/app/x/base.apk=com.example installer=com.android.vending`
fn parse_pm_line(line: &str) -> Option<App> {
    let rest = line.strip_prefix("package:")?;
    let (file, installer) = rest.split_once("installer=").unwrap_or((rest, ""));
    let (path, package) = file.trim().rsplit_once('=')?;
    let installer = installer.trim();
    Some(App {
        package: package.into(),
        label: package.into(),
        paths: vec![path.into()],
        installer: if installer == "null" { String::new() } else { installer.into() },
        ..App::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names() {
        assert!(valid_package("com.leanbitlab.ltvL").is_ok());
        assert!(valid_package("android").is_ok());
        for bad in ["", "a..b", "com.x; reboot", "../x", "-r"] {
            assert!(valid_package(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn pm_lines() {
        let app = parse_pm_line("package:/data/app/~~Q==/com.x-1==/base.apk=com.x  installer=com.android.vending").unwrap();
        assert_eq!((app.package.as_str(), app.installer.as_str()), ("com.x", "com.android.vending"));
        assert_eq!(app.paths[0], "/data/app/~~Q==/com.x-1==/base.apk");
    }
}