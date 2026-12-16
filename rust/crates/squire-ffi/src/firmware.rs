//! The firmware update check, as records the Swift side receives.

use squire_core::firmware::{self as core, Check, Installed};
use squire_core::session::Sessions;
use squire_core::transport::Transport;

use crate::{failed, CoreError};

/// One device or receiver: installed against published version.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FirmwareCheck {
    /// Model id, or the receiver's id.
    pub device: String,
    pub name: String,
    /// As read from the device; `None` if it was not read (asleep, not connected).
    pub installed: Option<String>,
    /// The newest version published; `None` if nothing is.
    pub published: Option<String>,
    /// Published is newer than installed.
    pub update: bool,
    pub note: String,
    /// For a receiver: the model whose update tool carries its firmware.
    pub receiver_of: Option<String>,
}

impl From<Check> for FirmwareCheck {
    fn from(c: Check) -> Self {
        FirmwareCheck {
            device: c.device,
            name: c.name,
            installed: c.installed,
            published: c.published,
            update: c.update,
            note: c.note,
            receiver_of: c.receiver_of,
        }
    }
}

impl From<FirmwareCheck> for Check {
    fn from(c: FirmwareCheck) -> Self {
        Check {
            device: c.device,
            name: c.name,
            installed: c.installed,
            published: c.published,
            update: c.update,
            note: c.note,
            receiver_of: c.receiver_of,
        }
    }
}

/// What a check's row shows.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FirmwareStatus {
    /// ok | newer | update | unknown.
    pub status: String,
    /// A short text for the row.
    pub text: String,
}

/// A notice for one available update.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FirmwareNotice {
    pub title: String,
    pub body: String,
}

/// The installed versions read through `transport`, then the published ones from `fetch` (cable pids -> the
/// manifest answer), compared.
pub(crate) fn check(
    sessions: &Sessions,
    transport: &dyn Transport,
    fetch: &dyn Fn(&[u16]) -> Result<serde_json::Value, String>,
) -> Result<Vec<FirmwareCheck>, CoreError> {
    let mut read = |device: &str| {
        sessions
            .read_settings(transport, device)
            .map(|s| Installed::from(&s))
            .unwrap_or_default()
    };
    let checks = core::check(sessions.registry(), &mut read, fetch).map_err(failed)?;
    Ok(checks.into_iter().map(FirmwareCheck::from).collect())
}

/// What a check's row shows: update available, newer than published (updated elsewhere), up to date, or unknown.
#[uniffi::export]
pub fn firmware_status(check: FirmwareCheck) -> FirmwareStatus {
    let (status, text) = core::status(&check.into());
    let status = match status {
        core::Status::Ok => "ok",
        core::Status::Newer => "newer",
        core::Status::Update => "update",
        core::Status::Unknown => "unknown",
    };
    FirmwareStatus {
        status: status.into(),
        text: text.into(),
    }
}

/// The notice for one available update.
#[uniffi::export]
pub fn firmware_notice(check: FirmwareCheck) -> FirmwareNotice {
    let (title, body) = core::notice(&check.into());
    FirmwareNotice { title, body }
}

/// How to update, for the window's footer.
#[uniffi::export]
pub fn firmware_how_to_update() -> String {
    core::HOW_TO_UPDATE.into()
}

/// A version as shown: two digits per part; `missing` for none.
#[uniffi::export]
pub fn firmware_shown(version: Option<String>, missing: String) -> String {
    core::shown(version.as_deref(), &missing)
}

/// The daily check is due: a day after the last success and an hour after the last attempt (seconds since 1970).
#[uniffi::export]
pub fn firmware_is_due(checked: Option<f64>, attempted: Option<f64>, now: f64) -> bool {
    core::is_due(checked, attempted, now)
}

/// A check counts (and waits a day) only if it read an installed version of a device.
#[uniffi::export]
pub fn firmware_succeeded(checks: Vec<FirmwareCheck>) -> bool {
    let checks: Vec<Check> = checks.into_iter().map(Check::from).collect();
    core::succeeded(&checks)
}
