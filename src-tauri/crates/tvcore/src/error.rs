#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("ADB was not found. Open Settings and choose Download ADB.")]
    AdbMissing,
    #[error("The TV is not connected. Connect to it again from Devices.")]
    Offline,
    #[error("The TV has not allowed this computer yet. Accept the \"Allow USB debugging?\" message on the TV screen, then connect again.")]
    Unauthorized,
    #[error("The TV did not answer in time.")]
    Timeout,
    #[error("Cancelled.")]
    Cancelled,
    #[error("{0}")]
    Message(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("Download failed: {0}")]
    Http(#[from] ureq::Error),
    #[error("Unexpected data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("The archive could not be read: {0}")]
    Zip(#[from] zip::result::ZipError),
}

impl Error {
    pub fn msg(text: impl Into<String>) -> Self {
        Error::Message(text.into())
    }
}

pub type Result<T, E = Error> = std::result::Result<T, E>;