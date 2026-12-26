use std::collections::HashMap;

use serde::Serialize;

use crate::adb::{quote, stored, Device, LONG};
use crate::device::{sections, wm_value};
use crate::error::{Error, Result};
use crate::report::Report;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// Lets the user type a value that is not in the list. The stored value is `typed * scale`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Custom {
    pub placeholder: &'static str,
    pub scale: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tweak {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub choices: Vec<Choice>,
    pub custom: Option<Custom>,
    /// `None` means the TV uses Android's default.
    pub value: Option<String>,
    pub resettable: bool,
    /// Could make the TV unreadable, so the UI takes it back unless the user confirms.
    pub risky: bool,
    /// What runs on the TV, for people who want to know.
    pub command: &'static str,
}

const NEVER: &str = "2147483647";
const DPI: std::ops::RangeInclusive<u32> = 100..=640;

/// Settings that are one key with the stored value used as it is.
const PLAIN: [(&str, &str, &str); 6] = [
    ("screenOff", "system", "screen_off_timeout"),
    ("sleep", "secure", "sleep_timeout"),
    ("ambient", "secure", "doze_always_on"),
    ("developer", "global", "development_settings_enabled"),
    ("freezer", "global", "cached_apps_freezer"),
    ("playProtect", "global", "package_verifier_user_consent"),
];

fn choices(list: &[(&str, &str)]) -> Vec<Choice> {
    list.iter().map(|(value, label)| Choice { value: value.to_string(), label: label.to_string() }).collect()
}

impl Device {
    pub fn tweaks(&self) -> Result<Vec<Tweak>> {
        let mut script = String::new();
        for (id, table, key) in PLAIN {
            script += &format!("echo @@{id}; settings get {table} {key}; ");
        }
        script += "echo @@dnsMode; settings get global private_dns_mode; echo @@dnsHost; settings get global private_dns_specifier; \
            echo @@location; cmd location is-location-enabled 2>/dev/null || settings get secure location_mode; \
            echo @@wm; wm density; echo @@font; settings get system font_scale; \
            echo @@rotationLock; settings get system accelerometer_rotation; echo @@rotation; settings get system user_rotation; \
            echo @@animation; settings get global window_animation_scale; echo @@ntp; settings get global ntp_server; \
            echo @@saverOn; settings get secure screensaver_enabled; echo @@saver; settings get secure screensaver_components; \
            echo @@savers; cmd package query-services --brief -a android.service.dreams.DreamService; \
            echo @@cached; device_config get activity_manager max_cached_processes";
        let text = self.script(&script)?.text();
        Ok(describe(&sections(&text)))
    }

    /// `None` puts Android's default back.
    pub fn set_tweak(&self, id: &str, value: Option<&str>) -> Result<()> {
        if let Some((_, table, key)) = PLAIN.iter().find(|(plain, ..)| *plain == id) {
            return self.put_setting(table, key, value);
        }
        match (id, value) {
            ("dns", None | Some("automatic")) => {
                self.put_setting("global", "private_dns_mode", value.map(|_| "opportunistic"))?;
                self.put_setting("global", "private_dns_specifier", None)
            }
            ("dns", Some("off")) => self.put_setting("global", "private_dns_mode", Some("off")),
            ("dns", Some(host)) => {
                // The other way round, the TV is briefly told to use a host it does not have.
                self.put_setting("global", "private_dns_specifier", Some(host_name(host)?))?;
                self.put_setting("global", "private_dns_mode", Some("hostname"))
            }
            ("location", Some(on)) => {
                let on = on == "true";
                let modern = self.shell(&["cmd", "location", "set-location-enabled", if on { "true" } else { "false" }]);
                modern.map(drop).or_else(|_| self.put_setting("secure", "location_mode", Some(if on { "3" } else { "0" })))
            }
            ("density", None) => self.shell(&["wm", "density", "reset"]).map(drop),
            ("density", Some(dpi)) => match dpi.parse::<u32>() {
                Ok(n) if DPI.contains(&n) => self.shell(&["wm", "density", dpi]).map(drop),
                _ => Err(Error::msg(format!("Enter a density between {} and {}.", DPI.start(), DPI.end()))),
            },
            ("font", value) => {
                let scale = value.unwrap_or("1.0");
                match scale.parse::<f32>() {
                    Ok(n) if (0.5..=2.0).contains(&n) => self.put_setting("system", "font_scale", Some(scale)),
                    _ => Err(Error::msg("Enter a text size between 0.5 and 2.")),
                }
            }
            ("rotation", None) => {
                self.put_setting("system", "user_rotation", Some("0"))?;
                self.put_setting("system", "accelerometer_rotation", Some("1"))
            }
            ("rotation", Some(turn @ ("0" | "1" | "2" | "3"))) => {
                // The fixed rotation is ignored while automatic rotation is on.
                self.put_setting("system", "accelerometer_rotation", Some("0"))?;
                self.put_setting("system", "user_rotation", Some(turn))
            }
            ("animation", value) => {
                if value.is_some_and(|v| !v.parse::<f32>().is_ok_and(|n| (0.0..=10.0).contains(&n))) {
                    return Err(Error::msg("Enter an animation speed between 0 and 10."));
                }
                for key in ["window_animation_scale", "transition_animation_scale", "animator_duration_scale"] {
                    self.put_setting("global", key, value)?;
                }
                Ok(())
            }
            ("cached", None) => self.shell(&["device_config", "delete", "activity_manager", "max_cached_processes"]).map(drop),
            ("cached", Some(count)) => match count.parse::<u32>() {
                Ok(n) if (4..=1024).contains(&n) => self.shell(&["device_config", "put", "activity_manager", "max_cached_processes", count]).map(drop),
                _ => Err(Error::msg("Enter a number of apps between 4 and 1024.")),
            },
            ("ntp", value) => {
                let value = value.map(host_name).transpose()?;
                self.put_setting("global", "ntp_server", value)
            }
            ("screensaver", Some("off")) => self.put_setting("secure", "screensaver_enabled", Some("0")),
            ("screensaver", Some(component)) => {
                if !component.contains('/') {
                    return Err(Error::msg("A screensaver is written as package/class."));
                }
                self.put_setting("secure", "screensaver_components", Some(component))?;
                self.put_setting("secure", "screensaver_enabled", Some("1"))
            }
            _ => Err(Error::msg("That setting cannot have this value.")),
        }
    }

    pub fn start_screensaver(&self) -> Result<()> {
        self.shell(&["am", "start", "-n", "com.android.systemui/.Somnambulator"]).map(drop)
    }

    pub fn trim_caches(&self, report: &dyn Report) -> Result<()> {
        self.shell_with(&["pm", "trim-caches", "999999999999"], LONG, report).map(drop)
    }

    pub fn trim_storage(&self, report: &dyn Report) -> Result<()> {
        self.shell_with(&["sm", "fstrim"], LONG, report).map(drop)
    }

    pub fn compile_apps(&self, report: &dyn Report) -> Result<()> {
        report.log("The TV is recompiling its apps. This can take 10 minutes or more.");
        self.shell_with(&["cmd", "package", "compile", "-m", "speed-profile", "-a"], LONG * 2, report).map(drop)
    }

    /// Stops the user's apps, but not the home screen, keyboard or accessibility services.
    pub fn stop_background_apps(&self, report: &dyn Report) -> Result<u32> {
        let text = self
            .script("pm list packages -3 -e; echo @@keep; settings get secure default_input_method; settings get secure enabled_accessibility_services; settings get secure always_on_vpn_app")?
            .text();
        let parts = sections(&text);
        let mut keep: Vec<String> = parts
            .get("keep")
            .map(|t| t.split(['\n', ':']).filter_map(|c| c.split('/').next()).map(|p| p.trim().to_string()).collect())
            .unwrap_or_default();
        keep.extend(self.home()?.map(|h| h.package));
        let apps: Vec<&str> = parts.get("").map(|t| t.lines().filter_map(|l| l.strip_prefix("package:")).map(str::trim).collect()).unwrap_or_default();
        let stop: Vec<&&str> = apps.iter().filter(|a| !keep.iter().any(|k| k == *a)).collect();
        for (i, app) in stop.iter().enumerate() {
            report.check()?;
            report.progress(Some(i as f64 / stop.len() as f64));
            self.script(&format!("am force-stop {}", quote(app)))?;
        }
        Ok(stop.len() as u32)
    }
}

fn host_name(host: &str) -> Result<&str> {
    let host = host.trim();
    let valid = host.contains('.') && !host.starts_with(['.', '-']) && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if valid { Ok(host) } else { Err(Error::msg("Enter only the server's name, for example dns.adguard-dns.com.")) }
}

/// `pkg/pkg.Class` and `pkg/.Class` are the same component.
fn short_component(component: &str) -> String {
    match component.split_once('/') {
        Some((package, class)) => format!("{package}/{}", class.strip_prefix(package).filter(|c| c.starts_with('.')).unwrap_or(class)),
        None => component.to_string(),
    }
}

fn describe(parts: &HashMap<String, String>) -> Vec<Tweak> {
    let get = |key: &str| parts.get(key).and_then(|v| stored(v));

    let dns = match get("dnsMode").as_deref() {
        Some("hostname") => get("dnsHost"),
        Some("off") => Some("off".into()),
        Some("opportunistic") => Some("automatic".into()),
        _ => None,
    };
    let location = get("location").map(|v| (v == "true" || v == "3" || v == "1" || v == "2").to_string());
    let (physical, density) = wm_value(parts.get("wm").map(String::as_str).unwrap_or(""), "density");
    let mut densities = vec![160, 200, 213, 240, 280, 320, 360, 400, 480];
    if let Ok(factory) = physical.parse::<u32>() {
        densities.push(factory);
        densities.sort();
        densities.dedup();
    }
    let rotation = (get("rotationLock").as_deref() == Some("0")).then(|| get("rotation").unwrap_or_else(|| "0".into()));
    let animation = get("animation").and_then(|v| v.parse::<f32>().ok()).map(|v| v.to_string());
    let font = get("font").and_then(|v| v.parse::<f32>().ok()).map(|v| v.to_string());

    let mut savers: Vec<Choice> = parts
        .get("savers")
        .map(String::as_str)
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|l| l.contains('/') && !l.contains(' '))
        .map(|c| Choice { value: short_component(c), label: short_component(c) })
        .collect();
    savers.insert(0, Choice { value: "off".into(), label: "Off".into() });
    let saver = if get("saverOn").as_deref() == Some("0") { Some("off".into()) } else { get("saver").map(|s| short_component(&s)) };

    let minutes = Some(Custom { placeholder: "Minutes", scale: Some(60_000) });
    let timeouts = |never: &str| {
        let mut list = choices(&[("300000", "5 minutes"), ("600000", "10 minutes"), ("900000", "15 minutes"), ("1800000", "30 minutes"), ("3600000", "1 hour"), ("7200000", "2 hours"), ("14400000", "4 hours"), ("86400000", "24 hours")]);
        list.push(Choice { value: never.into(), label: "Never".into() });
        list
    };
    let on_off = || choices(&[("1", "On"), ("0", "Off")]);

    vec![
        Tweak {
            id: "animation",
            group: "Speed up",
            title: "Animation speed",
            help: "Shorter animations make a slow TV feel quicker.",
            choices: choices(&[("0", "No animations"), ("0.5", "Twice as fast"), ("1", "Normal")]),
            custom: None,
            value: animation,
            resettable: true,
            risky: false,
            command: "settings put global window_animation_scale <number>\nsettings put global transition_animation_scale <number>\nsettings put global animator_duration_scale <number>",
        },
        Tweak {
            id: "freezer",
            group: "Speed up",
            title: "Freeze apps in the background",
            help: "Stops apps you are not using from taking processor time. Needs Android 11 and a restart.",
            choices: choices(&[("enabled", "On"), ("disabled", "Off")]),
            custom: None,
            value: get("freezer"),
            resettable: true,
            risky: false,
            command: "settings put global cached_apps_freezer <enabled|disabled>",
        },
        Tweak {
            id: "cached",
            group: "Speed up",
            title: "Apps kept in memory",
            help: "How many closed apps Android keeps ready. Fewer leaves more memory for the app you are using on a box with 1 or 2 GB, but other apps start from scratch more often. A system update can put the default back.",
            choices: choices(&[("8", "8 apps"), ("16", "16 apps"), ("24", "24 apps"), ("32", "32 apps")]),
            custom: Some(Custom { placeholder: "Number of apps", scale: None }),
            value: get("cached"),
            resettable: true,
            risky: false,
            command: "device_config put activity_manager max_cached_processes <number>",
        },
        Tweak {
            id: "dns",
            group: "Ads and privacy",
            title: "Private DNS",
            help: "Sends the TV's name lookups to a server you choose. The ad-blocking ones stop most ads in apps and on the home screen. YouTube ads are not affected.",
            choices: choices(&[
                ("off", "Off"),
                ("automatic", "Automatic"),
                ("dns.adguard-dns.com", "AdGuard (blocks ads)"),
                ("p2.freedns.controld.com", "Control D (blocks ads)"),
                ("adblock.dns.mullvad.net", "Mullvad (blocks ads)"),
                ("dns.quad9.net", "Quad9 (blocks malware)"),
                ("one.one.one.one", "Cloudflare (no blocking)"),
            ]),
            custom: Some(Custom { placeholder: "Server name", scale: None }),
            value: dns,
            resettable: true,
            risky: false,
            command: "settings put global private_dns_mode hostname\nsettings put global private_dns_specifier <server>",
        },
        Tweak {
            id: "location",
            group: "Ads and privacy",
            title: "Location",
            help: "Whether apps can ask where the TV is. Weather on the home screen may need it.",
            choices: choices(&[("true", "On"), ("false", "Off")]),
            custom: None,
            value: location,
            resettable: false,
            risky: false,
            command: "cmd location set-location-enabled <true|false>",
        },
        Tweak {
            id: "playProtect",
            group: "Ads and privacy",
            title: "Play Protect",
            help: "Google's malware check. Leave it on unless it keeps removing an app you trust.",
            choices: choices(&[("1", "On"), ("-1", "Off")]),
            custom: None,
            value: get("playProtect"),
            resettable: false,
            risky: false,
            command: "settings put global package_verifier_user_consent <1|-1>",
        },
        Tweak {
            id: "density",
            group: "Picture",
            title: "Screen density",
            help: "Lower fits more on screen, higher makes everything bigger.",
            choices: densities
                .iter()
                .map(|d| Choice { value: d.to_string(), label: if d.to_string() == physical { format!("{d} (factory)") } else { d.to_string() } })
                .collect(),
            custom: Some(Custom { placeholder: "Density", scale: None }),
            value: density,
            resettable: true,
            risky: true,
            command: "wm density <number>",
        },
        Tweak {
            id: "font",
            group: "Picture",
            title: "Text size",
            help: "Changes text only. Not every TV app follows it.",
            choices: choices(&[("0.85", "Small"), ("1", "Normal"), ("1.15", "Large"), ("1.3", "Largest")]),
            custom: Some(Custom { placeholder: "0.5 to 2", scale: None }),
            value: font,
            resettable: true,
            risky: true,
            command: "settings put system font_scale <number>",
        },
        Tweak {
            id: "rotation",
            group: "Picture",
            title: "Rotation",
            help: "For screens mounted on their side or upside down.",
            choices: choices(&[("0", "Normal"), ("1", "Turned 90°"), ("2", "Upside down"), ("3", "Turned 270°")]),
            custom: None,
            value: rotation,
            resettable: true,
            risky: true,
            command: "settings put system accelerometer_rotation 0\nsettings put system user_rotation <0-3>",
        },
        Tweak {
            id: "screensaver",
            group: "Screensaver and sleep",
            title: "Screensaver",
            help: "Every screensaver on the TV is listed, including ones its own menu hides.",
            choices: savers,
            custom: None,
            value: saver,
            resettable: false,
            risky: false,
            command: "settings put secure screensaver_components <package/class>\nsettings put secure screensaver_enabled 1",
        },
        Tweak {
            id: "screenOff",
            group: "Screensaver and sleep",
            title: "Start the screensaver after",
            help: "Time without a button press. Playing video does not count as idle.",
            choices: timeouts(NEVER),
            custom: minutes.clone(),
            value: get("screenOff"),
            resettable: false,
            risky: false,
            command: "settings put system screen_off_timeout <milliseconds>",
        },
        Tweak {
            id: "sleep",
            group: "Screensaver and sleep",
            title: "Turn off when idle for",
            help: "The TV or box goes to standby after this long.",
            choices: timeouts("-1"),
            custom: minutes,
            value: get("sleep"),
            resettable: true,
            risky: false,
            command: "settings put secure sleep_timeout <milliseconds>",
        },
        Tweak {
            id: "ambient",
            group: "Screensaver and sleep",
            title: "Ambient display",
            help: "Shows the clock in standby. Only a few devices support it.",
            choices: on_off(),
            custom: None,
            value: get("ambient"),
            resettable: true,
            risky: false,
            command: "settings put secure doze_always_on <0|1>",
        },
        Tweak {
            id: "ntp",
            group: "System",
            title: "Time server",
            help: "Change this when the clock is wrong, which also breaks secure connections. Restart the TV afterwards.",
            choices: choices(&[
                ("time.android.com", "Google"),
                ("time.cloudflare.com", "Cloudflare"),
                ("pool.ntp.org", "NTP Pool, worldwide"),
                ("europe.pool.ntp.org", "NTP Pool, Europe"),
                ("north-america.pool.ntp.org", "NTP Pool, North America"),
                ("south-america.pool.ntp.org", "NTP Pool, South America"),
                ("asia.pool.ntp.org", "NTP Pool, Asia"),
                ("oceania.pool.ntp.org", "NTP Pool, Oceania"),
                ("africa.pool.ntp.org", "NTP Pool, Africa"),
            ]),
            custom: Some(Custom { placeholder: "Server name", scale: None }),
            value: get("ntp"),
            resettable: true,
            risky: false,
            command: "settings put global ntp_server <server>",
        },
        Tweak {
            id: "developer",
            group: "System",
            title: "Developer options menu",
            help: "Hides or shows the menu in the TV's settings.",
            choices: choices(&[("1", "Shown"), ("0", "Hidden")]),
            custom: None,
            value: get("developer"),
            resettable: false,
            risky: false,
            command: "settings put global development_settings_enabled <0|1>",
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_from_one_dump() {
        let text = "@@dnsMode\nhostname\n@@dnsHost\ndns.adguard-dns.com\n@@location\ntrue\n@@wm\nPhysical density: 320\nOverride density: 280\n\
            @@rotationLock\n1\n@@rotation\n0\n@@animation\n0.5\n@@font\n1.0\n@@saverOn\n1\n@@saver\na.b/a.b.Dream\n@@savers\n1 services found:\n a.b/.Dream\n@@sleep\nnull\n@@cached\nnull\n";
        let list = describe(&sections(text));
        let value = |id: &str| list.iter().find(|t| t.id == id).unwrap().value.clone();
        assert_eq!(value("dns").as_deref(), Some("dns.adguard-dns.com"));
        assert_eq!(value("density").as_deref(), Some("280"));
        assert_eq!(value("rotation"), None);
        assert_eq!(value("font").as_deref(), Some("1"));
        assert_eq!(value("screensaver").as_deref(), Some("a.b/.Dream"));
        assert_eq!(value("sleep"), None);
        assert_eq!(value("cached"), None);
    }

    #[test]
    fn hosts() {
        assert!(host_name("dns.adguard-dns.com").is_ok());
        for bad in ["https://dns.x.com/q", "localhost", "a b.c", "-x.y"] {
            assert!(host_name(bad).is_err(), "{bad}");
        }
    }
}