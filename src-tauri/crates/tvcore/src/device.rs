use std::collections::HashMap;

use serde::Serialize;

use crate::adb::{stored, Device};
use crate::error::{Error, Result};

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub manufacturer: String,
    pub model: String,
    pub codename: String,
    pub serial_number: String,
    pub android: String,
    pub sdk: u32,
    pub build: String,
    pub security_patch: String,
    pub platform: String,
    pub abis: Vec<String>,
    pub bootloader: String,
    pub resolution: String,
    pub density: u32,
    pub ip: String,
    pub mac: String,
    pub cpu_cores: u32,
    pub memory_total: u64,
    pub memory_available: u64,
    pub storage_total: u64,
    pub storage_available: u64,
    pub uptime_seconds: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Power {
    Awake,
    Dreaming,
    Asleep,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub power: Power,
    pub private_dns: Option<String>,
    pub play_protect: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerAction {
    Wake,
    Sleep,
    Reboot,
    Recovery,
    Bootloader,
    Off,
}

const MARK: &str = "@@";

impl Device {
    pub fn info(&self) -> Result<Info> {
        let text = self
            .read(
                "getprop; echo @@wm; wm size; wm density; echo @@mem; cat /proc/meminfo; echo @@df; df -k /data; \
                 echo @@up; cat /proc/uptime; echo @@cpu; grep -c ^processor /proc/cpuinfo; \
                 echo @@ip; ip -o -4 addr show 2>/dev/null; echo @@mac; cat /sys/class/net/wlan0/address /sys/class/net/eth0/address 2>/dev/null",
            )?
            .text();
        Ok(parse_info(&text))
    }

    pub fn status(&self) -> Result<Status> {
        let text = self
            .read(
                "dumpsys power | grep -m1 mWakefulness= ; echo @@mode; settings get global private_dns_mode; echo @@host; \
                 settings get global private_dns_specifier; echo @@gpp; settings get global package_verifier_user_consent",
            )?
            .text();
        let parts = sections(&text);
        let get = |k: &str| parts.get(k).and_then(|v| stored(v));
        let power = match parts.get("").map(|v| v.trim().trim_start_matches("mWakefulness=")) {
            Some("Awake") => Power::Awake,
            Some("Dreaming") => Power::Dreaming,
            Some("Asleep" | "Dozing") => Power::Asleep,
            _ => Power::Unknown,
        };
        Ok(Status {
            power,
            private_dns: (get("mode").as_deref() == Some("hostname")).then(|| get("host")).flatten(),
            play_protect: get("gpp").as_deref() != Some("-1"),
        })
    }

    pub fn power(&self, action: PowerAction) -> Result<()> {
        use crate::adb::LONG;
        use crate::report::Silent;
        match action {
            PowerAction::Wake => self.shell(&["input", "keyevent", "KEYCODE_WAKEUP"]).map(drop),
            PowerAction::Sleep => self.shell(&["input", "keyevent", "KEYCODE_SLEEP"]).map(drop),
            PowerAction::Reboot => self.run(["reboot"], LONG, &Silent).map(drop),
            PowerAction::Recovery => self.run(["reboot", "recovery"], LONG, &Silent).map(drop),
            PowerAction::Bootloader => self.run(["reboot", "bootloader"], LONG, &Silent).map(drop),
            PowerAction::Off => self.script("reboot -p").map(drop),
        }
    }

    pub fn abis(&self) -> Result<Vec<String>> {
        Ok(split_list(&self.getprop("ro.product.cpu.abilist")?))
    }

    pub fn screenshot(&self) -> Result<Vec<u8>> {
        let out = self.run(["exec-out", "screencap", "-p"], std::time::Duration::from_secs(20), &crate::report::Silent)?;
        // Some firmwares print a warning before the image.
        let start = out.stdout.windows(8).position(|w| w == b"\x89PNG\r\n\x1a\n");
        match start {
            Some(i) => Ok(out.stdout[i..].to_vec()),
            None => Err(Error::msg("The TV did not return a screenshot.")),
        }
    }
}

/// Splits script output on `@@name` lines. Text before the first marker has the key "".
pub(crate) fn sections(text: &str) -> HashMap<String, String> {
    let mut parts: HashMap<String, String> = HashMap::new();
    let mut key = String::new();
    for line in text.lines() {
        if let Some(name) = line.strip_prefix(MARK) {
            key = name.trim().to_string();
            parts.entry(key.clone()).or_default();
        } else {
            let part = parts.entry(key.clone()).or_default();
            part.push_str(line);
            part.push('\n');
        }
    }
    parts
}

fn split_list(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// `wm` prints the factory value first and the override, when there is one, second.
pub(crate) fn wm_value(text: &str, what: &str) -> (String, Option<String>) {
    let find = |prefix: &str| {
        text.lines().find_map(|l| l.trim().strip_prefix(&format!("{prefix} {what}:")).map(|v| v.trim().to_string()))
    };
    (find("Physical").unwrap_or_default(), find("Override"))
}

fn parse_info(text: &str) -> Info {
    let parts = sections(text);
    let empty = String::new();
    let part = |k: &str| parts.get(k).unwrap_or(&empty);

    let props: HashMap<&str, &str> = part("")
        .lines()
        .filter_map(|l| l.strip_prefix('[')?.strip_suffix(']')?.split_once("]: ["))
        .collect();
    let prop = |k: &str| props.get(k).map(|v| v.trim().to_string()).unwrap_or_default();

    let memory = |key: &str| -> u64 {
        part("mem")
            .lines()
            .find_map(|l| l.strip_prefix(key)?.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            * 1024
    };
    // A long device name pushes the numbers to the next line, so count from the end.
    let df: Vec<&str> = part("df").lines().skip(1).flat_map(str::split_whitespace).collect();
    let percent = df.iter().position(|f| f.ends_with('%')).unwrap_or(0);
    let kilobytes = |back: usize| percent.checked_sub(back).and_then(|i| df.get(i)?.parse::<u64>().ok()).unwrap_or(0) * 1024;

    let (size, size_override) = wm_value(part("wm"), "size");
    let (density, density_override) = wm_value(part("wm"), "density");
    let ip = crate::network::addresses(part("ip")).into_iter().next().unwrap_or_default();

    Info {
        manufacturer: prop("ro.product.manufacturer"),
        model: prop("ro.product.model"),
        codename: prop("ro.product.device"),
        serial_number: prop("ro.serialno"),
        android: prop("ro.build.version.release"),
        sdk: prop("ro.build.version.sdk").parse().unwrap_or(0),
        build: prop("ro.build.display.id"),
        security_patch: prop("ro.build.version.security_patch"),
        platform: prop("ro.board.platform"),
        abis: split_list(&prop("ro.product.cpu.abilist")),
        bootloader: prop("ro.boot.vbmeta.device_state"),
        resolution: size_override.unwrap_or(size),
        density: density_override.unwrap_or(density).parse().unwrap_or(0),
        ip,
        mac: part("mac").lines().next().unwrap_or("").trim().to_string(),
        cpu_cores: part("cpu").trim().parse().unwrap_or(0),
        memory_total: memory("MemTotal:"),
        memory_available: memory("MemAvailable:"),
        storage_total: kilobytes(3),
        storage_available: kilobytes(1),
        uptime_seconds: part("up").split(['.', ' ']).next().and_then(|s| s.trim().parse().ok()).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_from_a_real_dump() {
        let text = "[ro.product.manufacturer]: [onn]\n[ro.product.model]: [onn. 4K Plus Streaming]\n[ro.build.version.sdk]: [34]\n[ro.product.cpu.abilist]: [armeabi-v7a,armeabi]\n\
            @@wm\nPhysical size: 1920x1080\nPhysical density: 320\nOverride density: 280\n@@mem\nMemTotal:        2018820 kB\nMemAvailable:     839184 kB\n\
            @@df\nFilesystem       1K-blocks   Used Available Use% Mounted on\n/dev/block/dm-52  10167132 823432   9196244   9% /data/user/0\n@@up\n65.27 110.07\n@@cpu\n4\n\
            @@ip\n1: lo    inet 127.0.0.1/8 scope host lo\n15: eth0    inet 10.0.2.15/24 brd 10.0.2.255 scope global eth0\n@@mac\naa:bb:cc:dd:ee:ff\n";
        let info = parse_info(text);
        assert_eq!(info.model, "onn. 4K Plus Streaming");
        assert_eq!(info.density, 280);
        assert_eq!(info.resolution, "1920x1080");
        assert_eq!(info.memory_total, 2018820 * 1024);
        assert_eq!(info.storage_total, 10167132 * 1024);
        assert_eq!(info.storage_available, 9196244 * 1024);
        assert_eq!(info.ip, "10.0.2.15");
        assert_eq!(info.uptime_seconds, 65);
        assert_eq!(info.abis, ["armeabi-v7a", "armeabi"]);
    }
}