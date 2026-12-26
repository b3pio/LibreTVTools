//! Runs against a real Android TV emulator and changes it, so it never touches anything else:
//! `TVTOOLS_ADB=<adb> TVTOOLS_SERIAL=emulator-5580 cargo test -p tvcore --test live -- --ignored --test-threads=1`

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tvcore::apps::App;
use tvcore::debloat::{Change, Verdict};
use tvcore::install::Options;
use tvcore::net::Net;
use tvcore::{backup, catalog, tools, Adb, Device, Report, Result};

struct Print(AtomicBool);

impl Report for Print {
    fn log(&self, line: &str) {
        println!("    {line}");
    }
    fn progress(&self, _: Option<f64>) {}
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

fn print() -> Print {
    Print(AtomicBool::new(false))
}

fn tv() -> Device {
    let serial = std::env::var("TVTOOLS_SERIAL").expect("TVTOOLS_SERIAL");
    assert!(serial.starts_with("emulator-"), "live tests only run on an emulator");
    Adb::new(PathBuf::from(std::env::var("TVTOOLS_ADB").expect("TVTOOLS_ADB"))).device(serial)
}

fn install(id: &str) -> Result<()> {
    println!("  {id}");
    let work = tempfile::tempdir()?;
    // Outdated apps would otherwise wait for an answer on the TV.
    let options = Options { grant: true, skip_verifier: true };
    catalog::entry(id)?.install(&tv(), &Net::default(), work.path(), options, &print())
}

#[test]
#[ignore]
fn info_and_status() {
    let tv = tv();
    println!("{:#?}\n{:#?}", tv.info().unwrap(), tv.status().unwrap());
    assert!(tv.info().unwrap().memory_total > 0);
    assert!(tv.screenshot().unwrap().len() > 1000);
}

#[test]
#[ignore]
fn every_tweak_can_be_set_and_put_back() {
    let tv = tv();
    let mut broken = Vec::new();
    for before in tv.tweaks().unwrap() {
        for choice in &before.choices {
            if let Err(e) = tv.set_tweak(before.id, Some(&choice.value)) {
                broken.push(format!("{} = {}: {e}", before.id, choice.value));
                continue;
            }
            let now = tv.tweaks().unwrap().into_iter().find(|t| t.id == before.id).unwrap().value;
            let factory_density = before.id == "density" && now.is_none();
            if now.as_deref() != Some(choice.value.as_str()) && !factory_density {
                broken.push(format!("{} = {}: reads back as {now:?}", before.id, choice.value));
            }
        }
        if before.value.is_some() || before.resettable {
            tv.set_tweak(before.id, before.value.as_deref()).unwrap();
            let now = tv.tweaks().unwrap().into_iter().find(|t| t.id == before.id).unwrap().value;
            if now != before.value {
                broken.push(format!("{} was {:?}, put back as {now:?}", before.id, before.value));
            }
        }
    }
    assert!(tv.set_tweak("density", Some("20")).is_err());
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
#[ignore]
fn files_survive_odd_names() {
    let tv = tv();
    let local = tempfile::tempdir().unwrap();
    let name = "it's a $(test) & [café] 100%.txt";
    std::fs::write(local.path().join(name), "hello").unwrap();
    let root = tv.storage_roots().unwrap()[0].path.clone();
    let folder = format!("{root}/tv tools 'test'");
    let _ = tv.delete(&[folder.clone()]);
    tv.make_folder(&folder).unwrap();
    tv.push(&local.path().join(name), &folder, &print()).unwrap();
    let list = tv.list_folder(&folder).unwrap();
    assert_eq!((list[0].name.as_str(), list[0].size), (name, 5));
    tv.rename(&list[0].path, &format!("{folder}/b.txt")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let pulled = tv.pull(&format!("{folder}/b.txt"), out.path(), &print()).unwrap();
    assert_eq!(std::fs::read_to_string(pulled).unwrap(), "hello");
    tv.delete(&[folder.clone()]).unwrap();
    assert!(tv.list_folder(&folder).is_err());
    assert!(tv.delete(&[root]).is_err());
}

#[test]
#[ignore]
fn debloat_and_undo() {
    let tv = tv();
    let scan = || {
        let mut apps = tv.apps().unwrap();
        tv.advise(&mut apps).unwrap();
        apps
    };
    let before = scan();
    for app in &before {
        let Some(advice) = &app.advice else { continue };
        println!("{:?} {} [{}] {}", advice.verdict, app.package, app.label, advice.about.replace('\n', " / "));
    }
    let home = tv.home().unwrap().unwrap().package;
    assert_eq!(before.iter().find(|a| a.package == home).unwrap().advice.as_ref().unwrap().verdict, Verdict::Keep);

    let safe: Vec<_> = before
        .iter()
        .filter(|a| a.installed && a.enabled && a.advice.as_ref().is_some_and(|x| x.verdict == Verdict::Safe))
        .cloned()
        .collect();
    assert!(safe.len() > 1);
    let state = |apps: &[App]| -> Vec<(String, bool, bool)> {
        safe.iter().map(|s| apps.iter().find(|a| a.package == s.package).unwrap()).map(|a| (a.package.clone(), a.installed, a.enabled)).collect()
    };
    for (change, installed, enabled) in [(Change::TurnOff, true, false), (Change::Remove, false, true)] {
        let outcome = tv.change_apps(&safe, change, &print()).unwrap();
        assert!(outcome.failed.is_empty(), "{change:?}: {:?}", outcome.failed);
        let now = scan();
        for (package, is_installed, is_enabled) in state(&now) {
            assert_eq!(is_installed, installed, "{change:?} {package}");
            assert!(is_enabled == enabled || !installed, "{change:?} {package}");
        }
        let gone: Vec<_> = now.into_iter().filter(|a| safe.iter().any(|s| s.package == a.package)).collect();
        tv.change_apps(&gone, Change::Restore, &print()).unwrap();
        assert_eq!(state(&scan()), state(&before), "after undoing {change:?}");
    }
}

#[test]
#[ignore]
fn install_manage_back_up_and_restore() {
    let tv = tv();
    let package = "me.efesser.flauncher";
    install("flauncher").unwrap();
    let app = tv.apps().unwrap().into_iter().find(|a| a.package == package).unwrap();
    println!("{app:?}");
    assert!(tv.icons().unwrap().contains_key(package));

    tv.set_enabled(package, false).unwrap();
    assert!(!tv.apps().unwrap().iter().find(|a| a.package == package).unwrap().enabled);
    tv.set_enabled(package, true).unwrap();
    tv.launch(package).unwrap();
    tv.force_stop(package).unwrap();
    tv.clear_data(package).unwrap();

    let homes = tv.homes().unwrap();
    println!("{homes:#?}");
    let target = homes.available.iter().find(|h| h.package == package).unwrap();
    assert!(tv.set_home(&target.component, true).unwrap());
    assert_eq!(tv.home().unwrap().unwrap().package, package);
    tv.restore_stock_home().unwrap();
    let restored = tv.home().unwrap().unwrap();
    println!("restored {restored:?}");
    assert!(restored.stock);

    let root = tempfile::tempdir().unwrap();
    let outcome = backup::create(&tv, "Test TV", root.path(), &[app], &print()).unwrap();
    assert_eq!(outcome.done.len(), 1, "{outcome:?}");
    let saved = backup::list(root.path()).unwrap().remove(0);
    tv.uninstall(package, false).unwrap();
    assert!(!tv.is_installed(package).unwrap());
    let options = Options { grant: false, skip_verifier: true };
    let verifier = tv.setting("global", "package_verifier_user_consent").unwrap();
    let outcome = backup::restore(&tv, &saved.path, &[package.into()], options, &print()).unwrap();
    assert_eq!(outcome.done.len(), 1, "{outcome:?}");
    assert_eq!(tv.setting("global", "package_verifier_user_consent").unwrap(), verifier);
    tv.uninstall(package, false).unwrap();
}

#[test]
#[ignore]
fn system_apps_can_be_removed_and_put_back() {
    let tv = tv();
    let app = tv
        .apps()
        .unwrap()
        .into_iter()
        .find(|a| a.system && a.installed && a.package == "com.google.android.tts")
        .expect("the speech app on the emulator");
    tv.uninstall(&app.package, true).unwrap();
    let gone = tv.apps().unwrap().into_iter().find(|a| a.package == app.package).expect("still listed as removed");
    assert!(!gone.installed);
    tv.put_back(&app.package).unwrap();
    assert!(tv.is_installed(&app.package).unwrap());
}

#[test]
#[ignore]
fn catalogue_packages_are_what_they_claim() {
    let tv = tv();
    let abis = tv.abis().unwrap();
    println!("{abis:?}");
    let mut broken = Vec::new();
    for entry in catalog::entries() {
        if matches!(entry.source, catalog::Source::Play) || entry.replaces.is_some() {
            continue;
        }
        match install(&entry.id) {
            Ok(()) => tv.uninstall(&entry.package, false).unwrap(),
            Err(e) => broken.push(format!("{}: {e}", entry.id)),
        }
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
#[ignore]
fn a_refused_bridge_puts_youtube_back() {
    let tv = tv();
    let package = "com.google.android.youtube.tv";
    let before = tv.is_installed(package).unwrap();
    let result = install("smarttube-bridge");
    println!("YouTube before: {before}; result: {result:?}");
    assert_eq!(tv.is_installed(package).unwrap(), before || result.is_ok());
}

#[test]
#[ignore]
fn recording_stops_early_and_is_kept() {
    let tv = tv();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("sub").join("r.mp4");
    let report = std::sync::Arc::new(print());
    let stop = report.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        stop.0.store(true, Ordering::Relaxed);
    });
    tools::record(&tv, &file, false, &*report).unwrap();
    let data = std::fs::read(&file).unwrap();
    println!("{} bytes", data.len());
    assert!(data.windows(4).any(|w| w == b"moov"), "the file has no index, so players cannot open it");
}

#[test]
#[ignore]
fn remote_text_and_maintenance() {
    let tv = tv();
    let mut remote = tvcore::input::Remote::new(tv.clone());
    for key in ["HOME", "DPAD_DOWN", "DPAD_UP", "VOLUME_UP", "BACK"] {
        remote.key(key, false).unwrap();
    }
    assert!(remote.key("HOME; reboot", false).is_err());
    tv.type_text("it's 100% \"fine\" & $HOME").unwrap();
    tv.open_settings("DEVICE_INFO_SETTINGS").unwrap();
    assert!(tv.open_settings("CAST_SETTINGS").is_err());
    remote.key("HOME", false).unwrap();
    tv.trim_caches(&print()).unwrap();
    println!("stopped {}", tv.stop_background_apps(&print()).unwrap());
}

/// `TVTOOLS_FORWARD` is the emulator's adb port on this computer, for example 127.0.0.1:5581.
#[test]
#[ignore]
fn a_device_comes_back_over_the_network() {
    let tv = tv();
    let target = std::env::var("TVTOOLS_FORWARD").expect("TVTOOLS_FORWARD");
    let number = tv.getprop("ro.serialno").unwrap();
    tv.adb.disconnect(&target).unwrap();
    tv.listen_on_network().unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let serial = loop {
        if let Some(serial) = tv.adb.reach(&[target.clone()], &number).unwrap() {
            break serial;
        }
        assert!(std::time::Instant::now() < end, "it did not come back");
        std::thread::sleep(Duration::from_millis(500));
    };
    assert_eq!(serial, target);
    assert_eq!(tv.adb.device(&serial).getprop("service.adb.tcp.port").unwrap(), "5555");
    assert!(tv.adb.reach(&[target], "someone else").unwrap().is_none());
}

/// Opens a scrcpy window. `TVTOOLS_SCRCPY` is the program.
#[test]
#[ignore]
fn mirroring_stops_cleanly() {
    let tv = tv();
    let scrcpy = PathBuf::from(std::env::var("TVTOOLS_SCRCPY").expect("TVTOOLS_SCRCPY"));
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("two words.mp4");
    let options = tools::Mirror { size: 1024, bit_rate: 2, record: Some(file.clone()), software: false };
    let report = std::sync::Arc::new(print());
    let stop = report.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(12));
        stop.0.store(true, Ordering::Relaxed);
    });
    let started = std::time::Instant::now();
    tools::mirror(&tv, &scrcpy, "Test TV", &options, &*report).unwrap();
    let data = std::fs::read(&file).unwrap();
    println!("{} bytes after {:?}", data.len(), started.elapsed());
    assert!(data.windows(4).any(|w| w == b"moov"), "the file has no index, so players cannot open it");
}

#[test]
#[ignore]
fn tools_download_and_start() {
    let folder = tempfile::tempdir().unwrap();
    let net = Net::default();
    for tool in tools::Tool::ALL {
        tool.install(folder.path(), &net, &print()).unwrap();
        println!("{:?}", tool.info(folder.path()));
        assert!(tool.info(folder.path()).version.is_some_and(|v| !v.is_empty()));
    }
    println!("{}", Adb::new(tools::Tool::Adb.exe(folder.path())).version().unwrap());
}
