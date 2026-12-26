use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::{Invoke, Response};
use tauri::State;
use tauri_plugin_opener::OpenerExt;
use tvcore::access::Access;
#[cfg(not(windows))]
use tvcore::adb::{launch, quiet};
use tvcore::adb::{split_args, Link};
use tvcore::backup::{self, Backup, Outcome};
use tvcore::catalog::{self, Download};
use tvcore::debloat::Change;
use tvcore::device::{Info, PowerAction, Status};
use tvcore::discover::Found;
use tvcore::input::Remote;
use tvcore::launcher::Homes;
use tvcore::logs::Level;
use tvcore::media::{Media, Volume};
use tvcore::report::Silent;
use tvcore::tools::{self, Mirror, MirrorEnd, Tool, ToolInfo};
use tvcore::tweaks::Tweak;
use tvcore::update::{self, Origin, Update};
use tvcore::{apps, discover, files, Device, Error, Result};

use crate::jobs::{Done, Job};
use crate::settings::{Encoder, Settings};
use crate::{Core, Trial};

type Shared<'a> = State<'a, Arc<Core>>;
type Reply<T> = std::result::Result<T, String>;

const TRIAL: Duration = Duration::from_secs(15);

/// adb calls block, so they stay off the threads that keep the window responsive.
async fn blocking<T: Send + 'static>(
    core: Shared<'_>,
    work: impl FnOnce(&Arc<Core>) -> Result<T> + Send + 'static,
) -> Reply<T> {
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || work(&core))
        .await
        .map_err(|_| "The app hit an internal error.".to_string())?
        .map_err(|e| e.to_string())
}

fn now() -> i64 {
    chrono::Local::now().timestamp_millis()
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H-%M-%S").to_string()
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn summary(verb: &str, outcome: &Outcome) -> Result<String> {
    let mut text = format!("{verb} {}.", count(outcome.done.len(), "app", "apps"));
    if !outcome.skipped.is_empty() {
        text += &format!(" {} already on the TV.", count(outcome.skipped.len(), "was", "were"));
    }
    if !outcome.failed.is_empty() {
        text += &format!(" Failed: {}.", outcome.failed.join(", "));
    }
    if outcome.done.is_empty() && !outcome.failed.is_empty() { Err(Error::msg(text)) } else { Ok(text) }
}

// Settings and tools

#[tauri::command]
async fn get_settings(core: Shared<'_>) -> Reply<Settings> {
    blocking(core, |core| Ok(core.settings())).await
}

/// The device list has its own commands, so an older copy from the window cannot overwrite it.
#[tauri::command]
async fn save_settings(core: Shared<'_>, settings: Settings) -> Reply<Settings> {
    blocking(core, move |core| {
        core.change_settings(|current| {
            let devices = std::mem::take(&mut current.devices);
            *current = Settings { devices, ..settings };
        })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AdbStatus {
    path: PathBuf,
    version: String,
}

#[tauri::command]
async fn adb_status(core: Shared<'_>) -> Reply<Option<AdbStatus>> {
    blocking(core, |core| match core.adb() {
        Ok(adb) => Ok(Some(AdbStatus { path: adb.exe().to_path_buf(), version: adb.version()? })),
        Err(Error::AdbMissing) => Ok(None),
        Err(error) => Err(error),
    })
    .await
}

#[tauri::command]
async fn list_tools(core: Shared<'_>) -> Reply<Vec<ToolInfo>> {
    blocking(core, |core| Ok(Tool::ALL.map(|t| t.info(&core.tools_dir)).to_vec())).await
}

#[tauri::command]
fn install_tool(core: Shared<'_>, tool: Tool) -> u64 {
    let shared = core.inner().clone();
    let name = tool.info(&core.tools_dir).name;
    core.job(format!("Download {name}"), move |report| {
        tool.install(&shared.tools_dir, &shared.net, report)?;
        Ok(Done::new(format!("{name} is ready.")))
    })
}

fn ensure(core: &Core, tool: Tool, report: &dyn tvcore::Report) -> Result<PathBuf> {
    match tool.info(&core.tools_dir).path {
        Some(path) => Ok(path),
        None => tool.install(&core.tools_dir, &core.net, report),
    }
}

// Updates

fn newer(core: &Core) -> Result<(Option<Update>, Option<Origin>)> {
    let origin = Origin::detect(&std::env::current_exe()?, cfg!(feature = "portable"));
    let current = core.app.package_info().version.to_string();
    Ok((update::find(&core.net, &current, origin.as_ref())?, origin))
}

#[tauri::command]
async fn find_update(core: Shared<'_>) -> Reply<Option<Update>> {
    blocking(core, |core| newer(core).map(|(update, _)| update)).await
}

#[tauri::command]
fn install_update(core: Shared<'_>) -> Reply<u64> {
    if core.jobs.busy() {
        return Err("Other work is still running. Wait for it, or stop it first.".into());
    }
    let shared = core.inner().clone();
    Ok(core.job("Update Libre TV Tools", move |report| {
        let (Some(update), Some(origin)) = newer(&shared)? else {
            return Err(Error::msg("There is no update for this copy."));
        };
        let file = update.download(&origin, &shared.net, &shared.updates_dir, report)?;
        report.progress(None);
        if shared.jobs.running() > 1 {
            report.log("Waiting for other work to end.");
        }
        while shared.jobs.running() > 1 {
            report.check()?;
            std::thread::sleep(Duration::from_millis(300));
        }
        report.log("Installing the update. The app restarts by itself.");
        let _ = shared.undo_trial(None);
        update::apply(&origin, &file, report)?;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            if origin == Origin::Setup {
                shared.app.exit(0);
            } else {
                shared.app.request_restart();
            }
        });
        Ok(Done::new("Restarting."))
    }))
}

// Devices

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct KnownDevice {
    serial: String,
    name: String,
    link: Link,
    /// adb's word for it (`device`, `unauthorized`, `offline`), or `away` when it is not connected.
    state: String,
    saved: bool,
    last_used: i64,
}

#[tauri::command]
async fn list_devices(core: Shared<'_>) -> Reply<Vec<KnownDevice>> {
    blocking(core, |core| {
        let attached = core.adb()?.devices()?;
        let saved = core.settings().devices;
        let mut list: Vec<KnownDevice> = saved
            .iter()
            .map(|d| KnownDevice {
                serial: d.serial.clone(),
                link: Link::of(&d.serial),
                name: d.name.clone(),
                state: attached.iter().find(|a| a.serial == d.serial).map_or("away".into(), |a| a.state.clone()),
                saved: true,
                last_used: d.last_used,
            })
            .collect();
        list.extend(attached.into_iter().filter(|a| saved.iter().all(|d| d.serial != a.serial)).map(|a| KnownDevice {
            link: Link::of(&a.serial),
            serial: a.serial,
            name: a.model,
            state: a.state,
            saved: false,
            last_used: 0,
        }));
        list.sort_by_key(|d| (d.state != "device", -d.last_used));
        Ok(list)
    })
    .await
}

/// Connects network devices; USB ones are already there. Returns the serial to use.
#[tauri::command]
async fn connect_device(core: Shared<'_>, address: String) -> Reply<String> {
    blocking(core, move |core| {
        let adb = core.adb()?;
        let address = address.trim();
        let mut state = adb.devices()?.into_iter().find(|a| a.serial == address).map(|a| a.state);
        if state.as_deref() == Some("no permissions") && !core.jobs.busy() {
            state = adb.recheck(address)?;
        }
        let saved = core.settings().devices.iter().any(|d| d.serial == address);
        let serial = match state.as_deref() {
            Some("device") => address.to_string(),
            Some(_) if address.contains(':') => {
                // adb keeps a dead connection and answers "already connected".
                adb.disconnect(address)?;
                adb.connect(address)?
            }
            Some("unauthorized") => return Err(Error::Unauthorized),
            Some("no permissions") => {
                return Err(Error::msg("Linux does not let this account use the device yet. Connect with a USB cable, under First time, shows how to allow it."))
            }
            Some(_) => return Err(Error::Offline),
            None if saved && !address.contains(':') => {
                return Err(Error::msg(match Link::of(address) {
                    Link::Usb => "Plug this device in with its USB cable first.",
                    _ => "This device is not there right now.",
                }))
            }
            None => adb.connect(address)?,
        };
        remember(core, &adb.device(&serial))?;
        Ok(serial)
    })
    .await
}

fn remember(core: &Core, device: &Device) -> Result<()> {
    let info = device.info()?;
    let name = if info.model.to_lowercase().starts_with(&info.manufacturer.to_lowercase()) {
        info.model
    } else {
        format!("{} {}", info.manufacturer, info.model)
    };
    core.change_settings(|s| s.remember(&device.serial, name.trim(), now())).map(drop)
}

/// Makes a device on a USB cable reachable over the network. Returns its new serial.
#[tauri::command]
async fn move_to_network(core: Shared<'_>, serial: String) -> Reply<String> {
    blocking(core, move |core| {
        let moved = core.device(&serial)?.move_to_network()?;
        remember(core, &core.device(&moved)?)?;
        Ok(moved)
    })
    .await
}

#[tauri::command]
async fn disconnect_device(core: Shared<'_>, serial: String) -> Reply<()> {
    blocking(core, move |core| {
        core.remote.lock().unwrap().take_if(|r| r.serial() == serial);
        core.adb()?.disconnect(&serial)
    })
    .await
}

#[tauri::command]
async fn rename_device(core: Shared<'_>, serial: String, name: String) -> Reply<()> {
    blocking(core, move |core| {
        core.change_settings(|s| {
            if let Some(device) = s.devices.iter_mut().find(|d| d.serial == serial) {
                device.name = name.trim().into();
            }
        })
        .map(drop)
    })
    .await
}

#[tauri::command]
async fn forget_device(core: Shared<'_>, serial: String) -> Reply<()> {
    blocking(core, move |core| core.change_settings(|s| s.devices.retain(|d| d.serial != serial)).map(drop)).await
}

#[tauri::command]
async fn pair_device(core: Shared<'_>, address: String, code: String) -> Reply<()> {
    blocking(core, move |core| core.adb()?.pair(&address, &code)).await
}

#[tauri::command]
async fn scan_network(core: Shared<'_>) -> Reply<Vec<Found>> {
    blocking(core, |core| discover::scan(&core.adb()?)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Imported {
    devices: usize,
    backups: usize,
}

/// Takes over the device history and backups of Android TV Tools 4.
#[tauri::command]
async fn import_old_tool(core: Shared<'_>, folder: PathBuf) -> Reply<Imported> {
    blocking(core, move |core| {
        let history = std::fs::read(folder.join("Device_history.txt")).unwrap_or_default();
        let devices = backup::parse_old_history(&String::from_utf8_lossy(&history));
        let backup_dir = folder.join("Apps_Backup_TV");
        let backups = backup::list(&backup_dir)?.len();
        if devices.is_empty() && backups == 0 {
            return Err(Error::msg("This folder has no Device_history.txt and no Apps_Backup_TV."));
        }
        core.change_settings(|s| {
            for (ip, name) in &devices {
                let serial = format!("{ip}:{}", tvcore::adb::DEFAULT_PORT);
                if s.devices.iter().all(|d| d.serial != serial) {
                    s.remember(&serial, name, 0);
                }
            }
            if backups > 0 {
                s.backup_dir = backup_dir;
            }
        })?;
        Ok(Imported { devices: devices.len(), backups })
    })
    .await
}

#[tauri::command]
async fn device_info(core: Shared<'_>, serial: String) -> Reply<Info> {
    blocking(core, move |core| core.device(&serial)?.info()).await
}

#[tauri::command]
async fn device_status(core: Shared<'_>, serial: String) -> Reply<Status> {
    blocking(core, move |core| core.device(&serial)?.status()).await
}

#[tauri::command]
async fn device_power(core: Shared<'_>, serial: String, action: PowerAction) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.power(action)).await
}

// Remote

#[tauri::command]
async fn press_key(core: Shared<'_>, serial: String, key: String, long: bool) -> Reply<()> {
    blocking(core, move |core| {
        let device = core.device(&serial)?;
        let mut slot = core.remote.lock().unwrap();
        slot.take_if(|r| r.serial() != serial);
        slot.get_or_insert_with(|| Remote::new(device)).key(&key, long)
    })
    .await
}

#[tauri::command]
async fn type_text(core: Shared<'_>, serial: String, text: String, enter: bool) -> Reply<()> {
    blocking(core, move |core| {
        let device = core.device(&serial)?;
        device.type_text(&text)?;
        if enter {
            device.shell(&["input", "keyevent", "KEYCODE_ENTER"])?;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
async fn search_tv(core: Shared<'_>, serial: String, query: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.search(&query)).await
}

#[tauri::command]
async fn open_link(core: Shared<'_>, serial: String, url: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.open_link(url.trim())).await
}

#[tauri::command]
async fn open_tv_settings(core: Shared<'_>, serial: String, screen: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.open_settings(&screen)).await
}

#[tauri::command]
async fn media(core: Shared<'_>, serial: String) -> Reply<Media> {
    blocking(core, move |core| core.device(&serial)?.media()).await
}

#[tauri::command]
async fn set_volume(core: Shared<'_>, serial: String, level: u32) -> Reply<Volume> {
    blocking(core, move |core| core.device(&serial)?.set_volume(level)).await
}

#[tauri::command]
async fn screenshot(core: Shared<'_>, serial: String) -> Reply<Response> {
    blocking(core, move |core| core.device(&serial)?.screenshot().map(Response::new)).await
}

#[tauri::command]
async fn save_screenshot(core: Shared<'_>, serial: String) -> Reply<PathBuf> {
    blocking(core, move |core| {
        let image = core.device(&serial)?.screenshot()?;
        let folder = core.settings().capture_dir;
        std::fs::create_dir_all(&folder)?;
        let file = files::free_name(&folder, &format!("TV {}.png", stamp()));
        std::fs::write(&file, image)?;
        Ok(file)
    })
    .await
}

/// Asks a TV once per system version, because an update can break its video encoder or repair it.
fn software_video(core: &Core, device: &Device, report: &dyn tvcore::Report) -> Result<bool> {
    let settings = core.settings();
    if settings.mirror_software {
        return Ok(true);
    }
    let build = device.getprop("ro.build.date.utc")?;
    let known = settings.devices.iter().find(|d| d.serial == device.serial).and_then(|d| d.encoder.as_ref());
    let works = match known.filter(|e| e.build == build) {
        Some(encoder) => encoder.works,
        None => {
            report.log("Checking the TV's video encoder. This happens once.");
            let Some(works) = tools::encoder_works(device, report)? else { return Ok(false) };
            core.change_settings(|s| {
                if let Some(saved) = s.devices.iter_mut().find(|d| d.serial == device.serial) {
                    saved.encoder = Some(Encoder { build, works });
                }
            })?;
            works
        }
    };
    if !works {
        report.log("This TV's own video encoder gives no picture.");
    }
    Ok(!works)
}

#[tauri::command]
fn record_screen(core: Shared<'_>, serial: String) -> u64 {
    let shared = core.inner().clone();
    core.jobs.start(&core.app, "Record the screen", "Stop and save", move |report| {
        let file = files::free_name(&shared.settings().capture_dir, &format!("TV {}.mp4", stamp()));
        let device = shared.device(&serial)?;
        let software = software_video(&shared, &device, report)?;
        report.log("Recording.");
        tools::record(&device, &file, software, report)?;
        Ok(Done::at("The recording is saved.", file))
    })
}

#[tauri::command]
fn mirror_screen(core: Shared<'_>, serial: String, record: bool) -> u64 {
    let shared = core.inner().clone();
    let title = if record { "Mirror and record the TV" } else { "Mirror the TV" };
    core.jobs.start(&core.app, title, "Close window", move |report| {
        let exe = ensure(&shared, Tool::Scrcpy, report)?;
        let settings = shared.settings();
        std::fs::create_dir_all(&settings.capture_dir)?;
        let extension = if settings.record_format == "mp4" { "mp4" } else { "mkv" };
        let file = record.then(|| files::free_name(&settings.capture_dir, &format!("TV {}.{extension}", stamp())));
        let device = shared.device(&serial)?;
        report.progress(None);
        let options = Mirror {
            size: settings.mirror_size,
            bit_rate: settings.mirror_bit_rate,
            record: file.clone(),
            software: software_video(&shared, &device, report)?,
        };
        let doing = if record { "Recording" } else { "Open" };
        let quality = if options.software {
            " Android's own video encoder makes the picture, so it is smaller and less smooth."
        } else {
            ""
        };
        report.log(&format!("{doing} until you close the scrcpy window.{quality}"));
        let end = tools::mirror(&device, &exe, &shared.device_name(&serial), &options, report)?;
        Ok(match file {
            Some(file) if end == MirrorEnd::Lost => {
                Done::at("The connection to the TV was lost. The recording up to then is saved.", file)
            }
            Some(file) => Done::at("The recording is saved.", file),
            None => Done::new("The window was closed."),
        })
    })
}

// Apps

#[tauri::command]
async fn list_apps(core: Shared<'_>, serial: String) -> Reply<Vec<apps::App>> {
    blocking(core, move |core| {
        let device = core.device(&serial)?;
        let mut apps = device.apps()?;
        device.advise(&mut apps)?;
        Ok(apps)
    })
    .await
}

#[tauri::command]
async fn app_icons(core: Shared<'_>, serial: String) -> Reply<HashMap<String, String>> {
    blocking(core, move |core| core.device(&serial)?.icons()).await
}

#[tauri::command]
async fn app_permissions(core: Shared<'_>, serial: String, package: String) -> Reply<Vec<apps::Permission>> {
    blocking(core, move |core| core.device(&serial)?.permissions(&package)).await
}

#[tauri::command]
async fn set_permission(
    core: Shared<'_>,
    serial: String,
    package: String,
    permission: String,
    granted: bool,
) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.set_permission(&package, &permission, granted)).await
}

#[tauri::command]
async fn app_access(core: Shared<'_>, serial: String, package: String) -> Reply<Vec<Access>> {
    blocking(core, move |core| core.device(&serial)?.access(&package)).await
}

#[tauri::command]
async fn set_access(core: Shared<'_>, serial: String, package: String, id: String, allowed: bool) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.set_access(&package, &id, allowed)).await
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum AppAction {
    Open,
    Stop,
    ClearData,
    Enable,
    Disable,
    Uninstall,
    UninstallSystem,
    PutBack,
}

#[tauri::command]
async fn app_action(core: Shared<'_>, serial: String, package: String, action: AppAction) -> Reply<()> {
    blocking(core, move |core| {
        let device = core.device(&serial)?;
        let leaves_home = matches!(action, AppAction::Disable | AppAction::Uninstall | AppAction::UninstallSystem);
        if leaves_home && device.home()?.is_some_and(|home| home.package == package) {
            return Err(Error::msg("This is the TV's home screen. Switch to another one on the Home screen page first."));
        }
        match action {
            AppAction::Open => device.launch(&package),
            AppAction::Stop => device.force_stop(&package),
            AppAction::ClearData => device.clear_data(&package),
            AppAction::Enable => device.set_enabled(&package, true),
            AppAction::Disable => device.set_enabled(&package, false),
            AppAction::Uninstall => device.uninstall(&package, false),
            AppAction::UninstallSystem => device.uninstall(&package, true),
            AppAction::PutBack => device.put_back(&package),
        }
    })
    .await
}

#[tauri::command]
fn install_apps(core: Shared<'_>, serial: String, paths: Vec<PathBuf>) -> u64 {
    let shared = core.inner().clone();
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let title = match &paths[..] {
        [one] => format!("Install {}", name(one)),
        _ => format!("Install {} files", paths.len()),
    };
    core.job(title, move |report| {
        let device = shared.device(&serial)?;
        let mut outcome = Outcome::default();
        let mut reason = None;
        for (i, path) in paths.iter().enumerate() {
            report.progress((paths.len() > 1).then(|| i as f64 / paths.len() as f64));
            report.log(&format!("Installing {}", name(path)));
            match device.install(path, shared.settings().install_options(), report) {
                Ok(()) => outcome.done.push(name(path)),
                Err(error @ (Error::Cancelled | Error::Offline)) => return Err(error),
                Err(error) => {
                    report.log(&format!("{}: {error}", name(path)));
                    outcome.failed.push(name(path));
                    reason = Some(error);
                }
            }
        }
        match reason {
            Some(error) if paths.len() == 1 => Err(error),
            _ => summary("Installed", &outcome).map(Done::new),
        }
    })
}

fn pick(all: Vec<apps::App>, packages: &[String]) -> Vec<apps::App> {
    all.into_iter().filter(|a| packages.contains(&a.package)).collect()
}

#[tauri::command]
fn change_apps(core: Shared<'_>, serial: String, packages: Vec<String>, change: Change) -> u64 {
    let shared = core.inner().clone();
    let items = count(packages.len(), "app", "apps");
    let (title, done) = match change {
        Change::TurnOff => (format!("Turn off {items}"), "Turned off"),
        Change::Remove => (format!("Remove {items}"), "Removed"),
        Change::Restore => (format!("Turn on {items}"), "Turned on"),
    };
    core.job(title, move |report| {
        let device = shared.device(&serial)?;
        let outcome = device.change_apps(&pick(device.apps()?, &packages), change, report)?;
        summary(done, &outcome).map(Done::new)
    })
}

#[tauri::command]
fn back_up_apps(core: Shared<'_>, serial: String, packages: Vec<String>) -> u64 {
    let shared = core.inner().clone();
    core.job(format!("Back up {}", count(packages.len(), "app", "apps")), move |report| {
        let device = shared.device(&serial)?;
        let folder = shared.settings().backup_dir;
        let chosen = pick(device.apps()?, &packages);
        let outcome = backup::create(&device, &shared.device_name(&serial), &folder, &chosen, report)?;
        Ok(Done::at(summary("Saved", &outcome)?, folder))
    })
}

#[tauri::command]
async fn list_backups(core: Shared<'_>) -> Reply<Vec<Backup>> {
    blocking(core, |core| backup::list(&core.settings().backup_dir)).await
}

#[tauri::command]
fn restore_apps(core: Shared<'_>, serial: String, backup: PathBuf, packages: Vec<String>) -> u64 {
    let shared = core.inner().clone();
    core.job(format!("Restore {}", count(packages.len(), "app", "apps")), move |report| {
        let options = shared.settings().install_options();
        let outcome = backup::restore(&shared.device(&serial)?, &backup, &packages, options, report)?;
        summary("Installed", &outcome).map(Done::new)
    })
}

// Files

#[tauri::command]
async fn storage_roots(core: Shared<'_>, serial: String) -> Reply<Vec<files::Root>> {
    blocking(core, move |core| core.device(&serial)?.storage_roots()).await
}

#[tauri::command]
async fn list_folder(core: Shared<'_>, serial: String, path: String) -> Reply<Vec<files::Entry>> {
    blocking(core, move |core| core.device(&serial)?.list_folder(&path)).await
}

#[tauri::command]
async fn make_folder(core: Shared<'_>, serial: String, path: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.make_folder(&path)).await
}

#[tauri::command]
async fn rename_file(core: Shared<'_>, serial: String, from: String, to: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.rename(&from, &to)).await
}

#[tauri::command]
async fn delete_files(core: Shared<'_>, serial: String, paths: Vec<String>) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.delete(&paths)).await
}

#[tauri::command]
fn transfer_files(core: Shared<'_>, serial: String, paths: Vec<String>, folder: String, keep: bool) -> u64 {
    let shared = core.inner().clone();
    let (verb, done) = if keep { ("Copy", "Copied") } else { ("Move", "Moved") };
    let items = count(paths.len(), "item", "items");
    core.job(format!("{verb} {items} on the TV"), move |report| {
        shared.device(&serial)?.transfer(&paths, &folder, keep, report)?;
        Ok(Done::new(format!("{done} {items} to {folder}.")))
    })
}

#[tauri::command]
async fn open_file(core: Shared<'_>, serial: String, path: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.open_file(&path)).await
}

#[tauri::command]
fn push_files(core: Shared<'_>, serial: String, paths: Vec<PathBuf>, folder: String) -> u64 {
    let shared = core.inner().clone();
    core.job(format!("Copy {} to the TV", count(paths.len(), "item", "items")), move |report| {
        let device = shared.device(&serial)?;
        for (i, path) in paths.iter().enumerate() {
            report.progress((paths.len() > 1).then(|| i as f64 / paths.len() as f64));
            report.log(&format!("Copying {}", path.display()));
            device.push(path, &folder, report)?;
        }
        Ok(Done::new(format!("Copied {} to {folder}.", count(paths.len(), "item", "items"))))
    })
}

#[tauri::command]
fn pull_files(core: Shared<'_>, serial: String, paths: Vec<String>, folder: PathBuf) -> u64 {
    let shared = core.inner().clone();
    core.job(format!("Copy {} to this computer", count(paths.len(), "item", "items")), move |report| {
        let device = shared.device(&serial)?;
        let mut last = folder.clone();
        for (i, path) in paths.iter().enumerate() {
            report.progress((paths.len() > 1).then(|| i as f64 / paths.len() as f64));
            report.log(&format!("Copying {path}"));
            last = device.pull(path, &folder, report)?;
        }
        let shown = if paths.len() == 1 { last } else { folder };
        Ok(Done::at(format!("Copied {}.", count(paths.len(), "item", "items")), shown))
    })
}

// Tweaks and home screen

#[tauri::command]
async fn list_tweaks(core: Shared<'_>, serial: String) -> Reply<Vec<Tweak>> {
    blocking(core, move |core| core.device(&serial)?.tweaks()).await
}

/// Returns how many seconds the user has to confirm, or 0 when nothing needs confirming.
#[tauri::command]
async fn set_tweak(core: Shared<'_>, serial: String, id: String, value: Option<String>) -> Reply<u64> {
    blocking(core, move |core| {
        core.undo_trial(None)?;
        let device = core.device(&serial)?;
        let current = device.tweaks()?.into_iter().find(|t| t.id == id).ok_or_else(|| Error::msg("Unknown setting."))?;
        if !current.risky {
            return device.set_tweak(&id, value.as_deref()).map(|()| 0);
        }
        let token = now() as u64;
        *core.trial.lock().unwrap() = Some(Trial { token, serial, id: id.clone(), before: current.value });
        if let Err(error) = device.set_tweak(&id, value.as_deref()) {
            let _ = core.undo_trial(Some(token));
            return Err(error);
        }
        let shared = core.clone();
        std::thread::spawn(move || {
            std::thread::sleep(TRIAL);
            let _ = shared.undo_trial(Some(token));
        });
        Ok(TRIAL.as_secs())
    })
    .await
}

#[tauri::command]
async fn keep_tweak(core: Shared<'_>) -> Reply<bool> {
    blocking(core, |core| Ok(core.trial.lock().unwrap().take().is_some())).await
}

#[tauri::command]
async fn undo_tweak(core: Shared<'_>) -> Reply<bool> {
    blocking(core, |core| core.undo_trial(None)).await
}

#[tauri::command]
async fn start_screensaver(core: Shared<'_>, serial: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.start_screensaver()).await
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Upkeep {
    Caches,
    Compile,
    StopApps,
    Storage,
}

#[tauri::command]
fn run_upkeep(core: Shared<'_>, serial: String, task: Upkeep) -> u64 {
    let shared = core.inner().clone();
    let title = match task {
        Upkeep::Caches => "Clear app caches",
        Upkeep::Compile => "Recompile apps",
        Upkeep::StopApps => "Stop background apps",
        Upkeep::Storage => "Trim storage",
    };
    core.job(title, move |report| {
        let device = shared.device(&serial)?;
        Ok(Done::new(match task {
            Upkeep::Caches => {
                let before = device.info()?.storage_available;
                device.trim_caches(report)?;
                let freed = device.info()?.storage_available.saturating_sub(before);
                format!("Freed {} MB.", freed / 1_000_000)
            }
            Upkeep::Compile => {
                device.compile_apps(report)?;
                "The TV's apps are recompiled.".into()
            }
            Upkeep::Storage => {
                device.trim_storage(report)?;
                "The storage is trimmed.".into()
            }
            Upkeep::StopApps => format!("Stopped {}.", count(device.stop_background_apps(report)? as usize, "app", "apps")),
        }))
    })
}

#[tauri::command]
async fn list_homes(core: Shared<'_>, serial: String) -> Reply<Homes> {
    blocking(core, move |core| core.device(&serial)?.homes()).await
}

#[tauri::command]
async fn set_home(core: Shared<'_>, serial: String, component: String, disable_stock: bool) -> Reply<bool> {
    blocking(core, move |core| core.device(&serial)?.set_home(&component, disable_stock)).await
}

#[tauri::command]
async fn restore_home(core: Shared<'_>, serial: String) -> Reply<()> {
    blocking(core, move |core| core.device(&serial)?.restore_stock_home()).await
}

// App catalogue

#[tauri::command]
fn list_catalog() -> Vec<catalog::Entry> {
    catalog::entries()
}

#[tauri::command]
async fn find_download(core: Shared<'_>, serial: String, id: String) -> Reply<Option<Download>> {
    blocking(core, move |core| catalog::entry(&id)?.resolve(&core.net, &core.device(&serial)?.abis()?)).await
}

#[tauri::command]
fn install_from_catalog(core: Shared<'_>, serial: String, id: String) -> Reply<u64> {
    let entry = catalog::entry(&id).map_err(|e| e.to_string())?;
    let shared = core.inner().clone();
    Ok(core.job(format!("Install {}", entry.name), move |report| {
        let work = std::env::temp_dir();
        entry.install(&shared.device(&serial)?, &shared.net, &work, shared.settings().install_options(), report)?;
        Ok(Done::new(match &entry.next {
            Some(next) => format!("{} is installed. {next}", entry.name),
            None => format!("{} is installed.", entry.name),
        }))
    }))
}

#[tauri::command]
fn start_catalog_service(core: Shared<'_>, serial: String, id: String) -> Reply<u64> {
    let entry = catalog::entry(&id).map_err(|e| e.to_string())?;
    let shared = core.inner().clone();
    Ok(core.job(format!("Start {}", entry.name), move |report| {
        entry.start_service(&shared.device(&serial)?, report)?;
        Ok(Done::new(format!("{} is running.", entry.name)))
    }))
}

// Shell

#[derive(Serialize)]
struct ShellResult {
    code: i32,
    output: String,
}

/// Runs the text on the TV, or with this computer's adb when it starts with `adb`.
#[tauri::command]
async fn run_command(core: Shared<'_>, serial: String, command: String) -> Reply<ShellResult> {
    const LIMIT: Duration = Duration::from_secs(60);
    blocking(core, move |core| {
        let device = core.device(&serial)?;
        let command = command.trim();
        let out = match command.strip_prefix("adb ").map(str::trim_start) {
            None => device.script_with(command, LIMIT, &Silent)?,
            Some(rest) => match rest.strip_prefix("shell ") {
                Some(script) => device.script_with(script.trim_start(), LIMIT, &Silent)?,
                None if rest == "shell" => return Err(Error::msg("Use Open a terminal for that.")),
                None => device.run(split_args(rest)?, LIMIT, &Silent)?,
            },
        };
        let output = [out.text().as_str(), out.stderr.as_str()].iter().filter(|t| !t.is_empty()).copied().collect();
        Ok(ShellResult { code: out.code, output })
    })
    .await
}

#[tauri::command]
async fn read_log(core: Shared<'_>, serial: String, level: Level, package: Option<String>) -> Reply<String> {
    const SHOWN: u32 = 600;
    blocking(core, move |core| core.device(&serial)?.log(level, package.as_deref(), SHOWN)).await
}

#[tauri::command]
async fn save_log(core: Shared<'_>, serial: String, level: Level, package: Option<String>) -> Reply<PathBuf> {
    blocking(core, move |core| {
        let text = core.device(&serial)?.log(level, package.as_deref(), 0)?;
        let folder = core.settings().capture_dir;
        std::fs::create_dir_all(&folder)?;
        let file = files::free_name(&folder, &format!("TV log {}.txt", stamp()));
        std::fs::write(&file, text)?;
        Ok(file)
    })
    .await
}

#[tauri::command]
async fn open_terminal(core: Shared<'_>, serial: String) -> Reply<()> {
    blocking(core, move |core| terminal(core.adb()?.exe(), &serial)).await
}

#[cfg(windows)]
fn terminal(adb: &Path, serial: &str) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    std::process::Command::new(adb).args(["-s", serial, "shell"]).creation_flags(CREATE_NEW_CONSOLE).spawn()?;
    Ok(())
}

/// The first two are the user's own choice where the distribution supports one.
#[cfg(not(windows))]
const TERMINALS: [(&str, &[&str]); 15] = [
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("ptyxis", &["--"]),
    ("kgx", &["--"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("xfce4-terminal", &["-x"]),
    ("mate-terminal", &["-x"]),
    ("qterminal", &["-e"]),
    ("ghostty", &["-e"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("foot", &[]),
    ("wezterm", &["start", "--"]),
    ("xterm", &["-e"]),
];

#[cfg(not(windows))]
fn terminal(adb: &Path, serial: &str) -> Result<()> {
    for (program, before) in TERMINALS {
        let mut command = quiet(Path::new(program));
        command.args(before).arg(adb).args(["-s", serial, "shell"]);
        if launch(command).is_ok() {
            return Ok(());
        }
    }
    Err(Error::msg("No terminal program was found."))
}

// Jobs and window

#[tauri::command]
fn list_jobs(core: Shared<'_>) -> Vec<Job> {
    core.jobs.all()
}

#[tauri::command]
fn cancel_job(core: Shared<'_>, id: u64) {
    core.jobs.cancel(id);
}

#[tauri::command]
fn clear_jobs(core: Shared<'_>) {
    core.jobs.clear_finished();
}

#[tauri::command]
async fn show_in_folder(core: Shared<'_>, path: PathBuf) -> Reply<()> {
    blocking(core, move |core| {
        if path.is_dir() {
            return open_here(core, &path.to_string_lossy());
        }
        let shown = core.app.opener().reveal_item_in_dir(&path).map_err(|e| Error::msg(e.to_string()));
        match path.parent() {
            // Small Linux desktops have no file manager that can point at one file.
            Some(folder) if shown.is_err() && cfg!(target_os = "linux") => open_here(core, &folder.to_string_lossy()),
            _ => shown,
        }
    })
    .await
}

#[tauri::command]
async fn open_web(core: Shared<'_>, url: String) -> Reply<()> {
    blocking(core, move |core| {
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err(Error::msg("Only web addresses can be opened."));
        }
        open_here(core, &url)
    })
    .await
}

/// Opens a folder or web address with this computer's own program for it.
#[cfg(not(target_os = "linux"))]
fn open_here(core: &Core, target: &str) -> Result<()> {
    core.app.opener().open_url(target, None::<&str>).map_err(|e| Error::msg(e.to_string()))
}

/// The opener plugin would pass our AppImage's libraries on to the browser.
#[cfg(target_os = "linux")]
fn open_here(_: &Core, target: &str) -> Result<()> {
    let mut command = quiet(Path::new("xdg-open"));
    command.arg(target);
    launch(command).map_err(|_| Error::msg(format!("xdg-open is missing on this computer, so {target} cannot be opened.")))
}

#[tauri::command]
async fn stop_and_quit(core: Shared<'_>) -> Reply<()> {
    blocking(core, |core| {
        core.jobs.stop_all(Duration::from_secs(20));
        let _ = core.undo_trial(None);
        core.app.exit(0);
        Ok(())
    })
    .await
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_settings,
        save_settings,
        adb_status,
        list_tools,
        install_tool,
        find_update,
        install_update,
        list_devices,
        connect_device,
        move_to_network,
        disconnect_device,
        rename_device,
        forget_device,
        pair_device,
        scan_network,
        import_old_tool,
        device_info,
        device_status,
        device_power,
        press_key,
        type_text,
        search_tv,
        open_link,
        open_tv_settings,
        media,
        set_volume,
        screenshot,
        save_screenshot,
        record_screen,
        mirror_screen,
        list_apps,
        app_icons,
        app_permissions,
        set_permission,
        app_access,
        set_access,
        app_action,
        install_apps,
        change_apps,
        back_up_apps,
        list_backups,
        restore_apps,
        storage_roots,
        list_folder,
        make_folder,
        rename_file,
        delete_files,
        transfer_files,
        open_file,
        push_files,
        pull_files,
        list_tweaks,
        set_tweak,
        keep_tweak,
        undo_tweak,
        start_screensaver,
        run_upkeep,
        list_homes,
        set_home,
        restore_home,
        list_catalog,
        find_download,
        install_from_catalog,
        start_catalog_service,
        run_command,
        read_log,
        save_log,
        open_terminal,
        list_jobs,
        cancel_job,
        clear_jobs,
        show_in_folder,
        open_web,
        stop_and_quit,
    ]
}
