//! Everything the app does to a TV, without any UI. Talks to devices through the `adb` executable.

pub mod access;
pub mod adb;
pub mod apps;
pub mod backup;
pub mod catalog;
pub mod debloat;
pub mod device;
pub mod discover;
pub mod error;
pub mod files;
pub mod input;
pub mod install;
pub mod launcher;
pub mod logs;
pub mod media;
pub mod net;
pub mod network;
pub mod report;
pub mod tools;
pub mod tweaks;
pub mod update;

pub use adb::{Adb, Device};
pub use error::{Error, Result};
pub use report::Report;