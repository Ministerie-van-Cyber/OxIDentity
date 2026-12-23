//! Printing through the operating system's printer drivers.
//!
//! Every card printer maker ships a driver for Windows and most also for CUPS
//! (Linux, macOS). Going through that driver is what makes any brand work.

use oxidentity_core::{pdf::Page, render::Pixmap};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub mod evolis;
pub mod profile;

#[cfg(not(windows))]
#[path = "cups.rs"]
mod backend;
#[cfg(windows)]
#[path = "windows.rs"]
mod backend;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Msg(String),
}
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Choices made in the driver, remembered per printer.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DriverSettings {
    /// Windows: the driver's private DEVMODE block.
    pub devmode: Vec<u8>,
    /// CUPS: option name to value.
    pub options: BTreeMap<String, String>,
}

pub struct DriverOption {
    pub key: String,
    pub label: String,
    pub choices: Vec<String>,
    pub default: String,
}

pub struct Job<'a> {
    pub title: &'a str,
    /// Front, and optionally back.
    pub pages: &'a [Page],
    /// Varnish per page at 300 dpi, black where it goes; `None` leaves it to the
    /// driver.
    pub overlay: &'a [Option<Pixmap>],
    pub settings: &'a DriverSettings,
    /// Complete driver commands for the magnetic stripe, one per track.
    pub mag: &'a [String],
    /// Print to this file instead of the device (used by tests).
    pub output: Option<&'a std::path::Path>,
}

pub fn printers() -> Result<Vec<String>> {
    backend::printers()
}

/// Native resolution, or 300 dpi when the driver does not tell.
pub fn dpi(printer: &str, s: &DriverSettings) -> f32 {
    backend::dpi(printer, s).filter(|d| (72.0..=1200.0).contains(d)).unwrap_or(300.0)
}

pub fn print(printer: &str, job: &Job) -> Result<()> {
    backend::print(printer, job)
}

/// How a varnish pattern gets to this printer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Overlay {
    /// We hand it to the driver.
    Direct,
    /// The same, once `prepare_overlay` has made the folder it goes through.
    NeedsFolder,
    /// Only by loading a picture in the driver's own window.
    ByHand,
}

pub fn overlay(printer: &str) -> Overlay {
    backend::overlay(printer)
}

/// Make the folder the driver reads patterns from. Asks for the administrator
/// password.
pub fn prepare_overlay(printer: &str) -> Result<()> {
    backend::prepare_overlay(printer)
}

/// Options to show in our own interface (CUPS only).
pub fn options(printer: &str) -> Vec<DriverOption> {
    backend::options(printer)
}

/// Show the driver's own settings window (Windows only).
pub const HAS_NATIVE_DIALOG: bool = cfg!(windows);

pub fn native_dialog(printer: &str, s: &mut DriverSettings) -> Result<()> {
    backend::native_dialog(printer, s)
}
