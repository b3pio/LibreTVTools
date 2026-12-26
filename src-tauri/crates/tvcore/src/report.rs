/// Where long-running work sends its progress, and how it learns that the user cancelled.
pub trait Report: Send + Sync {
    fn log(&self, line: &str);
    /// 0.0 to 1.0, or `None` when the length is unknown.
    fn progress(&self, fraction: Option<f64>);
    fn cancelled(&self) -> bool;

    /// The work cannot go on until the user does something on the TV. `None` when that is over.
    fn waiting(&self, what: Option<&str>) {
        if let Some(what) = what {
            self.log(what);
        }
    }

    fn check(&self) -> crate::Result<()> {
        if self.cancelled() {
            Err(crate::Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// For callers that do not care about progress.
pub struct Silent;

impl Report for Silent {
    fn log(&self, _line: &str) {}
    fn progress(&self, _fraction: Option<f64>) {}
    fn cancelled(&self) -> bool {
        false
    }
}