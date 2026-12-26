use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tvcore::{Error, Report, Result};

const LOG_LINES: usize = 500;
const PROGRESS_GAP: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Running,
    /// Needs the user to do something on the TV.
    Waiting,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: u64,
    pub title: String,
    pub stop_label: &'static str,
    pub state: State,
    pub progress: Option<f64>,
    pub message: String,
    pub log: Vec<String>,
    /// A file or folder the job produced.
    pub path: Option<PathBuf>,
}

pub struct Done {
    pub message: String,
    pub path: Option<PathBuf>,
}

impl Done {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), path: None }
    }

    pub fn at(message: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        Self { message: message.into(), path: Some(path.into()) }
    }
}

#[derive(Default)]
pub struct Jobs {
    next: AtomicU64,
    list: Mutex<Vec<Arc<Handle>>>,
}

struct Handle {
    app: AppHandle,
    job: Mutex<Job>,
    cancel: AtomicBool,
    last_progress: Mutex<Option<Instant>>,
}

impl Handle {
    fn change(&self, edit: impl FnOnce(&mut Job)) {
        let mut job = self.job.lock().unwrap();
        edit(&mut job);
        let _ = self.app.emit("job", &*job);
    }

    fn active(&self) -> bool {
        matches!(self.job.lock().unwrap().state, State::Running | State::Waiting)
    }
}

impl Report for Handle {
    fn log(&self, line: &str) {
        self.change(|job| {
            job.message = line.lines().last().unwrap_or("").to_string();
            job.log.extend(line.lines().map(String::from));
            let extra = job.log.len().saturating_sub(LOG_LINES);
            job.log.drain(..extra);
        });
    }

    fn progress(&self, fraction: Option<f64>) {
        let mut last = self.last_progress.lock().unwrap();
        if fraction.is_some() && last.is_some_and(|at| at.elapsed() < PROGRESS_GAP) {
            return;
        }
        *last = Some(Instant::now());
        self.change(|job| job.progress = fraction);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn waiting(&self, what: Option<&str>) {
        self.change(|job| {
            job.state = if what.is_some() { State::Waiting } else { State::Running };
            if let Some(what) = what {
                job.message = what.into();
                job.log.push(what.into());
            }
        });
    }
}

impl Jobs {
    pub fn start(
        &self,
        app: &AppHandle,
        title: impl Into<String>,
        stop_label: &'static str,
        work: impl FnOnce(&dyn Report) -> Result<Done> + Send + 'static,
    ) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        let handle = Arc::new(Handle {
            app: app.clone(),
            job: Mutex::new(Job {
                id,
                title: title.into(),
                stop_label,
                state: State::Running,
                progress: None,
                message: String::new(),
                log: Vec::new(),
                path: None,
            }),
            cancel: AtomicBool::new(false),
            last_progress: Mutex::new(None),
        });
        self.list.lock().unwrap().push(handle.clone());
        handle.change(|_| {});
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&*handle)))
                .unwrap_or_else(|_| Err(Error::msg("The app hit an internal error.")));
            handle.change(|job| {
                job.progress = None;
                (job.state, job.message) = match result {
                    Ok(done) => {
                        job.path = done.path;
                        (State::Done, done.message)
                    }
                    Err(Error::Cancelled) => (State::Cancelled, "Cancelled.".into()),
                    Err(error) => (State::Failed, error.to_string()),
                };
                job.log.push(job.message.clone());
            });
        });
        id
    }

    pub fn all(&self) -> Vec<Job> {
        self.list.lock().unwrap().iter().map(|h| h.job.lock().unwrap().clone()).collect()
    }

    pub fn cancel(&self, id: u64) {
        if let Some(handle) = self.list.lock().unwrap().iter().find(|h| h.job.lock().unwrap().id == id) {
            handle.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn clear_finished(&self) {
        self.list.lock().unwrap().retain(|h| h.active());
    }

    pub fn busy(&self) -> bool {
        self.running() > 0
    }

    pub fn running(&self) -> usize {
        self.list.lock().unwrap().iter().filter(|h| h.active()).count()
    }

    /// Stops everything and waits, so that settings changed for an install are put back.
    pub fn stop_all(&self, limit: Duration) {
        for handle in self.list.lock().unwrap().iter() {
            handle.cancel.store(true, Ordering::Relaxed);
        }
        let end = Instant::now() + limit;
        while self.busy() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
