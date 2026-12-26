mod commands;
mod jobs;
mod settings;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tvcore::input::Remote;
use tvcore::net::Net;
use tvcore::{Adb, Device, Result};

use jobs::{Done, Jobs};
use settings::Settings;

pub struct Core {
    app: AppHandle,
    settings_file: PathBuf,
    tools_dir: PathBuf,
    updates_dir: PathBuf,
    settings: Mutex<Settings>,
    net: Net,
    remote: Mutex<Option<Remote>>,
    jobs: Jobs,
    trial: Mutex<Option<Trial>>,
}

/// A risky tweak that is taken back unless the user confirms that the picture is still fine.
struct Trial {
    token: u64,
    serial: String,
    id: String,
    before: Option<String>,
}

impl Core {
    fn new(app: &AppHandle) -> Result<Self, tauri::Error> {
        let path = app.path();
        // Lets the smoke tests run without touching the user's own settings.
        let (config, data) = match std::env::var_os("TVTOOLS_CONFIG_DIR").map(PathBuf::from).or_else(portable_dir) {
            Some(dir) => (dir.clone(), dir),
            None => (path.app_config_dir()?, path.app_local_data_dir()?),
        };
        let home = path.home_dir()?;
        let documents = path.document_dir().unwrap_or_else(|_| home.clone());
        let pictures = path.picture_dir().unwrap_or(home);
        let settings_file = config.join("settings.json");
        Ok(Self {
            app: app.clone(),
            settings: Mutex::new(Settings::load(&settings_file, &documents, &pictures)),
            settings_file,
            tools_dir: data.join("tools"),
            updates_dir: data.join("updates"),
            net: Net::default(),
            remote: Mutex::default(),
            jobs: Jobs::default(),
            trial: Mutex::default(),
        })
    }

    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    fn change_settings(&self, edit: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let mut settings = self.settings.lock().unwrap();
        edit(&mut settings);
        settings.save(&self.settings_file)?;
        Ok(settings.clone())
    }

    fn adb(&self) -> Result<Adb> {
        Adb::locate(self.settings.lock().unwrap().adb_path.as_deref(), &self.tools_dir)
    }

    fn device(&self, serial: &str) -> Result<Device> {
        Ok(self.adb()?.device(serial))
    }

    fn device_name(&self, serial: &str) -> String {
        let saved = self.settings.lock().unwrap().devices.iter().find(|d| d.serial == serial).map(|d| d.name.clone());
        saved.filter(|n| !n.is_empty()).unwrap_or_else(|| serial.into())
    }

    fn job(
        &self,
        title: impl Into<String>,
        work: impl FnOnce(&dyn tvcore::Report) -> Result<Done> + Send + 'static,
    ) -> u64 {
        self.jobs.start(&self.app, title, "Cancel", work)
    }

    /// With a token, only that trial is undone, not a newer one.
    fn undo_trial(&self, token: Option<u64>) -> Result<bool> {
        let trial = self.trial.lock().unwrap().take_if(|t| token.is_none_or(|wanted| wanted == t.token));
        let Some(trial) = trial else { return Ok(false) };
        self.device(&trial.serial)?.set_tweak(&trial.id, trial.before.as_deref())?;
        let _ = self.app.emit("trial-undone", &trial.id);
        Ok(true)
    }
}

fn portable_dir() -> Option<PathBuf> {
    if !cfg!(feature = "portable") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.join("Libre TV Tools data"))
}

fn open_window(app: &tauri::App) -> tauri::Result<()> {
    let config = app.config().app.windows.iter().find(|w| w.label == "main").expect("main window in tauri.conf.json").clone();
    let mut window = tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?;
    if let Some(dir) = portable_dir() {
        window = window.data_directory(dir.join("WebView"));
    }
    window.build().map(drop)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let core = Core::new(app.handle())?;
            let updates = core.updates_dir.clone();
            std::thread::spawn(move || std::env::current_exe().map(|exe| tvcore::update::tidy(&exe, &updates)));
            app.manage(Arc::new(core));
            open_window(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let core = window.state::<Arc<Core>>();
                if core.jobs.busy() || core.trial.lock().unwrap().is_some() {
                    api.prevent_close();
                    let _ = window.emit("close-asked", ());
                }
            }
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while starting Libre TV Tools");
}
