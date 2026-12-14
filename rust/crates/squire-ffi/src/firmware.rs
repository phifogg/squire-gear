//! What ASUS publishes for each device, as records the Swift side receives.

use squire_core::firmware::{parse_gearlink, Published};

/// The versions published for one cable pid.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PublishedFirmware {
    /// The cable pid the entry is for.
    pub pid: u16,
    /// The device's firmware.
    pub device: Option<String>,
    /// The firmware of the receiver the device ships with.
    pub receiver: Option<String>,
    /// The update tool's version.
    pub tool: Option<String>,
    /// The update tool's file name.
    pub tool_name: Option<String>,
    /// When it was published (HTTP date).
    pub published: Option<String>,
}

impl PublishedFirmware {
    fn new(pid: u16, p: Published) -> Self {
        PublishedFirmware {
            pid,
            device: p.device,
            receiver: p.receiver,
            tool: p.tool,
            tool_name: p.tool_name,
            published: p.published,
        }
    }
}

/// A manifest answer as records, sorted by pid.
pub(crate) fn published(body: &serde_json::Value) -> Result<Vec<PublishedFirmware>, String> {
    let found = parse_gearlink(body)?;
    Ok(found
        .into_iter()
        .filter_map(|(pid, p)| {
            u16::from_str_radix(&pid, 16)
                .ok()
                .map(|pid| PublishedFirmware::new(pid, p))
        })
        .collect())
}
