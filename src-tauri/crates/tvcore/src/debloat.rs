//! What the preinstalled apps are for, and which of them a TV can do without.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::adb::{stored, Device};
use crate::apps::App;
use crate::backup::Outcome;
use crate::device::sections;
use crate::error::{Error, Result};
use crate::report::Report;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    /// Nothing that people normally notice stops working.
    Safe,
    /// The TV works without it, but it does something that people may use.
    Optional,
    Keep,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Advice {
    pub verdict: Verdict,
    pub about: String,
    /// What to know before turning it off.
    pub without: String,
    /// From Universal Android Debloater, whose list was made for phones.
    pub uad: bool,
}

type List = HashMap<String, Advice>;

/// Written for this program. Names that end in `*` stand for everything that starts like that.
static TV: LazyLock<List> = LazyLock::new(|| parse(include_str!("../assets/tv-packages.json"), false));
/// Made by `scripts/update-uad.mjs`.
static UAD: LazyLock<List> = LazyLock::new(|| parse(include_str!("../assets/uad-packages.json"), true));

fn parse(json: &str, uad: bool) -> List {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry {
        About(String),
        Both(String, String),
    }
    let groups: HashMap<Verdict, HashMap<String, Entry>> = serde_json::from_str(json).expect("a list that is part of the program");
    let entries = groups.into_iter().flat_map(|(verdict, group)| group.into_iter().map(move |entry| (verdict, entry)));
    entries
        .map(|(verdict, (package, entry))| {
            let (about, without) = match entry {
                Entry::About(about) => (about, String::new()),
                Entry::Both(about, without) => (about, without),
            };
            (package, Advice { verdict, about, without, uad })
        })
        .collect()
}

fn on_tv_list(package: &str) -> Option<&'static Advice> {
    TV.get(package).or_else(|| {
        let families = TV.iter().filter(|(name, _)| name.strip_suffix('*').is_some_and(|start| package.starts_with(start)));
        families.max_by_key(|(name, _)| name.len()).map(|(_, advice)| advice)
    })
}

fn is_overlay(app: &App) -> bool {
    app.paths.iter().any(|p| p.contains("/overlay/"))
        || app.package.ends_with(".overlay")
        || app.package.contains(".overlay.")
        || app.package.contains("auto_generated_rro")
}

/// What this TV uses right now, whatever the lists say about it.
#[derive(Debug, Default)]
struct InUse {
    jobs: HashMap<String, &'static str>,
    system_user: Vec<String>,
}

impl InUse {
    fn parse(text: &str) -> Self {
        let parts = sections(text);
        let get = |key: &str| parts.get(key).and_then(|v| stored(v));
        let package = |component: &str| component.split('/').next().unwrap_or_default().trim().to_string();
        let mut jobs = HashMap::new();
        if let Some(services) = get("access") {
            jobs.extend(services.split(':').map(|s| (package(s), "This accessibility service is turned on, so someone may depend on it.")));
        }
        if let Some(keyboard) = get("keyboard") {
            jobs.insert(package(&keyboard), "It is the keyboard in use.");
        }
        let webview = parts.get("webview").and_then(|t| t.lines().find(|l| l.trim_start().starts_with("Current WebView package")));
        if let Some((name, _)) = webview.and_then(|l| l.rsplit_once('(')).and_then(|(_, pair)| pair.split_once(',')) {
            jobs.insert(name.trim().to_string(), "It is the one in use.");
        }
        let ids = parts.get("ids").map(String::as_str).unwrap_or_default().lines();
        let system_user = ids
            .filter_map(|l| l.trim().strip_prefix("package:")?.split_once(" uid:"))
            .filter(|(_, id)| id.split(',').next().and_then(|id| id.parse::<u32>().ok()).is_some_and(|id| id < FIRST_APP_UID))
            .map(|(package, _)| package.to_string())
            .collect();
        Self { jobs, system_user }
    }
}

/// Android's `Process.FIRST_APPLICATION_UID`. Lower ones are the system's own users.
const FIRST_APP_UID: u32 = 10000;

/// `None` for apps the user installed, unless TVs are also sold with them.
fn advice(app: &App, in_use: &InUse) -> Option<Advice> {
    let listed = on_tv_list(&app.package);
    if !app.system && listed.is_none() {
        return None;
    }
    let keep = |about: String| Advice { verdict: Verdict::Keep, about, ..Advice::default() };
    if let Some(job) = in_use.jobs.get(&app.package) {
        let about = listed.map(|l| format!("{} ", l.about)).unwrap_or_default();
        return Some(keep(about + job));
    }
    if let Some(listed) = listed {
        return Some(listed.clone());
    }
    if is_overlay(app) {
        return Some(keep("Holds the maker's settings or looks for another app.".into()));
    }
    if let Some(listed) = UAD.get(&app.package) {
        let mut advice = listed.clone();
        // An app with its own icon does something for people, even when it is safe to lose.
        if advice.verdict == Verdict::Safe && (app.tv || app.launchable) {
            advice.verdict = Verdict::Optional;
        }
        return Some(advice);
    }
    if in_use.system_user.contains(&app.package) {
        return Some(keep("Runs with the rights of the system itself.".into()));
    }
    Some(Advice::default())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Change {
    TurnOff,
    Remove,
    /// Turns it on again, or puts it back when it was removed.
    Restore,
}

impl Device {
    /// Fills in [`App::advice`] for the apps that came with the TV.
    pub fn advise(&self, apps: &mut [App]) -> Result<()> {
        let text = self
            .read(
                "echo @@keyboard; settings get secure default_input_method; echo @@access; settings get secure enabled_accessibility_services; \
                 echo @@webview; dumpsys webviewupdate; echo @@ids; pm list packages -U",
            )?
            .text();
        let mut in_use = InUse::parse(&text);
        if let Some(home) = self.home()? {
            in_use.jobs.insert(home.package, "It is the home screen in use.");
        }
        for app in apps {
            app.advice = advice(app, &in_use);
        }
        Ok(())
    }

    /// One app that refuses does not stop the others.
    pub fn change_apps(&self, apps: &[App], change: Change, report: &dyn Report) -> Result<Outcome> {
        let mut outcome = Outcome::default();
        for (i, app) in apps.iter().enumerate() {
            report.check()?;
            report.progress(Some(i as f64 / apps.len() as f64));
            report.log(&app.label);
            let result = match change {
                Change::TurnOff => self.set_enabled(&app.package, false),
                Change::Remove => self.uninstall(&app.package, app.system),
                Change::Restore if app.installed => self.set_enabled(&app.package, true),
                Change::Restore => self.put_back(&app.package),
            };
            match result {
                Ok(()) => outcome.done.push(app.label.clone()),
                Err(error @ (Error::Cancelled | Error::Offline)) => return Err(error),
                Err(error) => {
                    report.log(&format!("{}: {error}", app.label));
                    outcome.failed.push(app.label.clone());
                }
            }
        }
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(package: &str) -> App {
        App { package: package.into(), system: true, ..App::default() }
    }

    fn verdict(package: &str) -> Verdict {
        advice(&app(package), &InUse::default()).unwrap().verdict
    }

    /// `HashMap` silently keeps the last of two equal names.
    #[test]
    fn no_name_is_listed_twice() {
        for (json, list) in [
            (include_str!("../assets/tv-packages.json"), &TV),
            (include_str!("../assets/uad-packages.json"), &UAD),
        ] {
            let names = json.lines().filter(|l| l.trim_start().starts_with('"') && !l.trim_end().ends_with('{')).count();
            assert_eq!(names, list.len());
        }
    }

    #[test]
    fn every_entry_says_what_it_is() {
        for (package, advice) in TV.iter().chain(UAD.iter()) {
            assert!(!advice.about.trim().is_empty(), "{package}");
            assert!(advice.verdict != Verdict::Unknown, "{package}");
            let name = package.strip_suffix('*').unwrap_or(package).trim_end_matches('.');
            assert!(advice.uad || crate::apps::valid_package(name).is_ok(), "{package}");
        }
        for (package, advice) in TV.iter() {
            for text in [&advice.about, &advice.without] {
                assert!(text.is_empty() || text.ends_with('.'), "{package}: {text}");
            }
            assert!(advice.verdict != Verdict::Keep || advice.without.is_empty(), "{package}");
        }
    }

    #[test]
    fn what_a_tv_needs_is_never_offered() {
        for package in [
            "android",
            "com.android.systemui",
            "com.android.shell",
            "com.android.tv.settings",
            "com.android.providers.settings",
            "com.android.providers.media.module",
            "com.android.location.fused",
            "com.android.bluetooth",
            "com.android.vending",
            "com.google.android.gms",
            "com.google.android.gsf",
            "com.google.android.webview",
            "com.google.android.apps.tv.launcherx",
            "com.google.android.tungsten.setupwraith",
            "com.google.android.tvlauncher",
            "com.google.android.inputmethod.latin",
            "com.google.android.permissioncontroller",
            "com.google.android.networkstack",
            "com.google.android.networkstack.tethering",
            "com.droidlogic.tv.settings",
            "com.droidlogic.anything",
            "com.gretzky.anything",
            "com.onn.anything",
            "com.mediatek.tvinput",
            "com.realtek.tv.passthroughinput",
            "com.nvidia.ota",
            "com.amazon.tv.launcher",
            "com.amazon.device.messaging",
        ] {
            assert_eq!(verdict(package), Verdict::Keep, "{package}");
        }
    }

    #[test]
    fn exact_names_go_before_families_and_the_phone_list() {
        assert_eq!(verdict("com.onn.updatenotification"), Verdict::Safe);
        assert_eq!(verdict("com.sony.dtv.b2b.hotelmode"), Verdict::Safe);
        assert_eq!(verdict("com.sony.dtv.b2b.vendorprotocol"), Verdict::Optional);
        assert_eq!(verdict("android.autoinstalls.config.google.anything"), Verdict::Safe);
        assert!(!advice(&app("com.google.android.katniss"), &InUse::default()).unwrap().uad);
        assert_eq!(verdict("com.nobody.knows"), Verdict::Unknown);
    }

    #[test]
    fn phone_apps_with_an_icon_are_a_choice() {
        let (package, _) = UAD.iter().find(|(p, a)| a.verdict == Verdict::Safe && on_tv_list(p).is_none()).unwrap();
        let mut phone = app(package);
        assert_eq!(advice(&phone, &InUse::default()).unwrap().verdict, Verdict::Safe);
        phone.launchable = true;
        assert_eq!(advice(&phone, &InUse::default()).unwrap().verdict, Verdict::Optional);
    }

    #[test]
    fn apps_the_user_installed() {
        let mut own = app("com.klevico.monet");
        own.system = false;
        assert_eq!(advice(&own, &InUse::default()), None);
        own.package = "com.netflix.ninja".into();
        assert_eq!(advice(&own, &InUse::default()).unwrap().verdict, Verdict::Optional);
    }

    #[test]
    fn overlays_stay() {
        let mut overlay = app("com.maker.colours");
        overlay.paths = vec!["/product/overlay/Colours.apk".into()];
        assert_eq!(advice(&overlay, &InUse::default()).unwrap().verdict, Verdict::Keep);
        assert_eq!(verdict("com.maker.settings.auto_generated_rro_vendor__"), Verdict::Keep);
    }

    #[test]
    fn whatever_is_in_use_stays() {
        let in_use = InUse::parse(
            "@@keyboard\ncom.sohu.inputmethod.sogou.tv/.SogouIME\n\
             @@access\ncom.google.android.marvin.talkback/.TalkBackService:com.other/com.other.Service\n\
             @@webview\nCurrent WebView Update Service state\n  Current WebView package (name, version): (com.tcl.android.webview, 120.0.6099.230)\n\
             @@ids\npackage:com.maker.core uid:1000\npackage:com.android.tv.feedbackconsent uid:1000\npackage:com.maker.app uid:10042\npackage:com.shared uid:1001,1101000\n",
        );
        let of = |package: &str| advice(&app(package), &in_use).unwrap();
        for package in ["com.sohu.inputmethod.sogou.tv", "com.google.android.marvin.talkback", "com.tcl.android.webview", "com.maker.core", "com.shared"] {
            assert_eq!(of(package).verdict, Verdict::Keep, "{package}");
        }
        assert_eq!(of("com.sohu.inputmethod.sogou.tv").about, "Sogou, a Chinese keyboard. It is the keyboard in use.");
        assert_eq!(of("com.maker.app").verdict, Verdict::Unknown);
        assert_eq!(of("com.android.tv.feedbackconsent").verdict, Verdict::Safe);
    }

    #[test]
    fn tvs_that_do_not_say_what_is_in_use() {
        let in_use = InUse::parse("@@keyboard\nnull\n@@access\n\n@@webview\n  Current WebView package is null\n@@ids\nError: Unknown option: -U\n");
        assert!(in_use.jobs.is_empty() && in_use.system_user.is_empty(), "{in_use:?}");
    }
}
