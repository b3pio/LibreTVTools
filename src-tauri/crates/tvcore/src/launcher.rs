use serde::Serialize;

use crate::adb::Device;
use crate::device::sections;
use crate::error::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Home {
    pub package: String,
    pub component: String,
    pub stock: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Homes {
    pub current: Option<Home>,
    pub available: Vec<Home>,
    /// Built-in home apps that are on, with the helpers that bring them back.
    pub stock: Vec<String>,
    /// Built-in home apps that are on the TV but switched off.
    pub disabled_stock: Vec<String>,
}

/// Other makers' home apps are recognised by being built in. `launcherx` is Google TV,
/// `tvlauncher` Android TV, and `org.lineageos.tv.launcher` is Catapult on LineageOS.
const STOCK: [&str; 7] = [
    "com.google.android.apps.tv.launcherx",
    "com.google.android.tungsten.setupwraith",
    "com.google.android.tvlauncher",
    "com.google.android.leanbacklauncher",
    "org.lineageos.tv.launcher",
    "com.amazon.tv.launcher",
    "com.amazon.firehomestarter",
];
/// These bring the maker's home screen back when they stay on, but are none themselves.
const HELPERS: [&str; 2] = ["com.google.android.tungsten.setupwraith", "com.amazon.firehomestarter"];

/// Built-in apps that the user switched off (state 3) and that have a home screen. Setup wizards
/// also have one, but switch themselves off with another state.
const SWITCHED_OFF_HOMES: &str = "for p in $(pm list packages -s -d | cut -d: -f2); do d=$(dumpsys package $p); \
    case \"$d\" in *'android.intent.category.HOME'*) case \"$d\" in *' enabled=3 '*) echo $p;; esac;; esac; done";
const HOME: &str = "-a android.intent.action.MAIN -c android.intent.category.HOME";

impl Device {
    pub fn homes(&self) -> Result<Homes> {
        let text = self
            .read(&format!(
                "cmd package query-activities --brief {HOME}; echo @@current; cmd package resolve-activity --brief {HOME}; \
                 echo @@system; pm list packages -s; echo @@on; pm list packages -e; echo @@off; pm list packages -d; echo @@homes; {SWITCHED_OFF_HOMES}"
            ))?
            .text();
        Ok(parse_homes(&text))
    }

    pub fn home(&self) -> Result<Option<Home>> {
        let text = self.read(&format!("cmd package resolve-activity --brief {HOME}; echo @@system; pm list packages -s"))?.text();
        let parts = sections(&text);
        Ok(parse_components(&parts[""], &packages(parts.get("system"))).into_iter().next())
    }

    /// Makes `component` the home screen. `false` means the maker's home screen has priority and
    /// has to be switched off as well. That is undone when the new one still does not take over.
    pub fn set_home(&self, component: &str, disable_stock: bool) -> Result<bool> {
        let homes = self.homes()?;
        let target = homes
            .available
            .iter()
            .find(|h| h.component == component)
            .ok_or_else(|| Error::msg("That app is not a home screen, or is switched off."))?;
        let full = full_component(&target.component);
        self.shell(&["cmd", "package", "set-home-activity", "--user", "0", &full])?;

        let mut switched_off: Vec<&str> = Vec::new();
        if disable_stock && !target.stock {
            for package in &homes.stock {
                if self.shell(&["pm", "disable-user", "--user", "0", package]).is_ok() {
                    switched_off.push(package);
                }
            }
        }
        let took = matches!(self.home(), Ok(Some(home)) if home.package == target.package);
        if took {
            self.shell(&["am", "start", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.HOME"])?;
            return Ok(true);
        }
        for package in switched_off {
            let _ = self.shell(&["pm", "enable", package]);
        }
        if disable_stock {
            return Err(Error::msg("The TV does not let another app be its home screen. Nothing was changed."));
        }
        Ok(false)
    }

    pub fn restore_stock_home(&self) -> Result<()> {
        for package in self.homes()?.disabled_stock {
            self.shell(&["pm", "enable", &package])?;
        }
        let stock = self
            .homes()?
            .available
            .into_iter()
            .find(|h| h.stock)
            .ok_or_else(|| Error::msg("The maker's home screen is not on this TV. If it was uninstalled, put it back from Apps, under Removed."))?;
        self.shell(&["cmd", "package", "set-home-activity", "--user", "0", &full_component(&stock.component)])?;
        self.shell(&["am", "start", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.HOME"]).map(drop)
    }
}

/// Some versions of `set-home-activity` do not expand `pkg/.Class`.
fn full_component(short: &str) -> String {
    match short.split_once("/.") {
        Some((package, class)) => format!("{package}/{package}.{class}"),
        None => short.to_string(),
    }
}

fn packages(list: Option<&String>) -> Vec<&str> {
    list.map(|t| t.lines().filter_map(|l| l.trim().strip_prefix("package:")).collect()).unwrap_or_default()
}

fn parse_homes(text: &str) -> Homes {
    let parts = sections(text);
    let system = packages(parts.get("system"));
    let mut available = parse_components(&parts[""], &system);
    let current = parts.get("current").and_then(|t| parse_components(t, &system).into_iter().next());

    let on = packages(parts.get("on"));
    let mut stock: Vec<String> = available.iter().filter(|h| h.stock).map(|h| h.package.clone()).collect();
    stock.extend(STOCK.iter().filter(|s| on.contains(s)).map(|s| s.to_string()));
    let off = packages(parts.get("off"));
    let mut disabled_stock: Vec<String> = STOCK.iter().filter(|s| off.contains(s)).map(|s| s.to_string()).collect();
    disabled_stock.extend(parts.get("homes").into_iter().flat_map(|t| t.lines()).map(|l| l.trim().to_string()).filter(|l| !l.is_empty()));
    for list in [&mut stock, &mut disabled_stock] {
        list.sort();
        list.dedup();
    }
    available.retain(|h| !HELPERS.contains(&h.package.as_str()));
    Homes { current, available, stock, disabled_stock }
}

/// Settings apps register a blank fallback home for the first boot. It is not a launcher.
fn parse_components(text: &str, system: &[&str]) -> Vec<Home> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.contains(' ') && !l.contains("FallbackHome") && !l.contains("ResolverActivity"))
        .filter_map(|l| {
            let package = l.split_once('/')?.0.to_string();
            let stock = STOCK.contains(&package.as_str()) || system.contains(&package.as_str());
            Some(Home { stock, component: l.to_string(), package })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components() {
        let text = "2 activities found:\n  Activity #0:\n    priority=2 preferredOrder=0 match=0x108000\n    com.google.android.tvlauncher/.MainActivity\n  Activity #1:\n    com.android.tv.settings/.system.FallbackHome\n  Activity #2:\n    me.efesser.flauncher/.MainActivity\n";
        let homes = parse_components(text, &[]);
        assert_eq!(homes.len(), 2);
        assert!(homes[0].stock && !homes[1].stock);
        assert_eq!(full_component(&homes[1].component), "me.efesser.flauncher/me.efesser.flauncher.MainActivity");
        assert_eq!(full_component("a.b/c.d.E"), "a.b/c.d.E");
    }

    #[test]
    fn homes_on_lineageos_and_google_tv() {
        let lineage = parse_homes(
            "org.lineageos.tv.launcher/.MainActivity\ncom.klevico.monet/.HomeActivity\n@@current\norg.lineageos.tv.launcher/.MainActivity\n\
             @@system\npackage:org.lineageos.tv.launcher\n@@on\npackage:org.lineageos.tv.launcher\npackage:com.klevico.monet\n@@off\n@@homes\n",
        );
        assert_eq!(lineage.stock, ["org.lineageos.tv.launcher"]);
        assert!(lineage.current.unwrap().stock && !lineage.available[1].stock);

        let google = parse_homes(
            "com.klevico.monet/.HomeActivity\n@@current\ncom.klevico.monet/.HomeActivity\n@@system\npackage:com.maker.home\n@@on\npackage:com.klevico.monet\n\
             @@off\npackage:com.google.android.apps.tv.launcherx\npackage:com.google.android.tungsten.setupwraith\npackage:com.maker.home\n@@homes\ncom.google.android.apps.tv.launcherx\ncom.maker.home\n",
        );
        assert!(google.stock.is_empty());
        assert_eq!(google.disabled_stock, ["com.google.android.apps.tv.launcherx", "com.google.android.tungsten.setupwraith", "com.maker.home"]);
    }
}