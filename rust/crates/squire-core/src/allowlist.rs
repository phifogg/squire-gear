//! The allowlist gate: the only place packets are built.
//!
//! A read is framed only if it is one of the device's confirmed reads; a write only if the caller says it is a
//! write *and* the device's capabilities accept it (confirmed prefix + byte check), so a read path can never send
//! a write. The report ID must be one of the device's own routes, so a command for one device never goes out
//! with another device's report ID on a shared receiver. Devices are named by model id.
//!
//! A receiver may be sent one read of its own, the confirmed pair list, and only with the report ID devices.json
//! gives it.

use crate::capabilities::{DeviceCapabilities, Refused};
use crate::hex;
use crate::protocol;
use crate::registry::Registry;
use crate::routes::Target;

/// What one device may be sent.
struct Entry {
    caps: DeviceCapabilities,
    /// The bytes of every confirmed read.
    reads: Vec<Vec<u8>>,
    /// One per HID route; `None` = an unnumbered route (cable).
    report_ids: Vec<Option<u8>>,
}

/// A receiver's confirmed pair list read: its bytes and report ID.
struct ReceiverEntry {
    id: String,
    command: Vec<u8>,
    report_id: u8,
}

/// The allowlist of every device model, built from devices.json and the HID routes.
pub struct Allowlist {
    entries: Vec<Entry>,
    receivers: Vec<ReceiverEntry>,
}

impl Allowlist {
    /// The allowlist of every model in the registry; `targets` gives each model's report IDs.
    pub fn new(registry: &Registry, targets: &[Target]) -> Result<Self, Refused> {
        let entries = registry
            .devices()
            .iter()
            .map(|device| {
                Ok(Entry {
                    caps: DeviceCapabilities::new(device)?,
                    reads: device
                        .reads(true)
                        .into_iter()
                        .map(|(_, bytes)| bytes.to_vec())
                        .collect(),
                    report_ids: targets
                        .iter()
                        .filter(|t| t.device == device.id())
                        .map(|t| t.report_id)
                        .collect(),
                })
            })
            .collect::<Result<_, Refused>>()?;
        let receivers = registry
            .receivers()
            .iter()
            .filter_map(|r| {
                let list = r.pair_list().filter(|l| l.is_confirmed())?;
                Some(ReceiverEntry {
                    id: r.id().to_owned(),
                    command: list.bytes().to_vec(),
                    report_id: list.report_id(),
                })
            })
            .collect();
        Ok(Allowlist { entries, receivers })
    }

    /// The receiver's confirmed pair list read and its report ID, if it has one.
    pub fn pair_list(&self, receiver: &str) -> Option<(&[u8], u8)> {
        self.receivers
            .iter()
            .find(|r| r.id == receiver)
            .map(|r| (r.command.as_slice(), r.report_id))
    }

    /// The framed pair list read of a receiver, or why it is refused: only its confirmed read, only with its own
    /// report ID.
    pub fn receiver_packet(
        &self,
        receiver: &str,
        report_id: Option<u8>,
        command: &[u8],
        length: usize,
    ) -> Result<Vec<u8>, Refused> {
        let entry = self
            .receivers
            .iter()
            .find(|r| r.id == receiver)
            .ok_or_else(|| Refused(format!("receiver '{receiver}' has no confirmed pair list")))?;
        if report_id != Some(entry.report_id) {
            let shown = report_id.map_or_else(|| "none".to_owned(), |id| format!("{id:02x}"));
            return Err(Refused(format!("report ID {shown} is not the {receiver}'s")));
        }
        if command != entry.command.as_slice() {
            return Err(Refused(format!(
                "command {} is not on the {receiver} allowlist",
                hex::format(command)
            )));
        }
        Ok(protocol::frame(report_id, command, length))
    }

    fn entry(&self, device: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.caps.id() == device)
    }

    /// The capabilities of one model.
    pub fn capabilities(&self, device: &str) -> Option<&DeviceCapabilities> {
        self.entry(device).map(|e| &e.caps)
    }

    /// Whether `command` is one of the model's confirmed reads.
    pub fn is_allowed_read(&self, command: &[u8], device: &str) -> bool {
        self.entry(device).is_some_and(|e| e.reads.iter().any(|r| r == command))
    }

    /// Whether `command` may be written to the model (see `DeviceCapabilities::is_allowed_write`).
    pub fn is_allowed_write(&self, command: &[u8], device: &str) -> bool {
        self.entry(device).is_some_and(|e| e.caps.is_allowed_write(command))
    }

    /// The framed packet, or why it is refused.
    pub fn packet(
        &self,
        device: &str,
        report_id: Option<u8>,
        command: &[u8],
        length: usize,
        write: bool,
    ) -> Result<Vec<u8>, Refused> {
        let entry = self
            .entry(device)
            .ok_or_else(|| Refused(format!("unknown device '{device}'")))?;
        if !entry.report_ids.contains(&report_id) {
            let shown = report_id.map_or_else(|| "none".to_owned(), |id| format!("{id:02x}"));
            return Err(Refused(format!("report ID {shown} is not one of the {device}'s")));
        }
        if write {
            if !entry.caps.is_allowed_write(command) {
                return Err(Refused(format!(
                    "write {} is not on the {device} allowlist",
                    hex::format(command)
                )));
            }
        } else if !entry.reads.iter().any(|r| r == command) {
            return Err(Refused(format!(
                "command {} is not on the {device} allowlist",
                hex::format(command)
            )));
        }
        Ok(protocol::frame(report_id, command, length))
    }
}
