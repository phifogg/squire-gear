//! The ASUS motherboard, read from Linux DMI / SMBIOS (`/sys/class/dmi/id`): identity and BIOS version only.
//! Read-only, no root, no driver, no HID; Squire cannot configure a board. Not on macOS.

use std::path::Path;

/// Where Linux shows DMI (readable without root).
pub const DMI_DIR: &str = "/sys/class/dmi/id";

/// An ASUS motherboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Board {
    /// DMI board_vendor, e.g. "ASUSTeK COMPUTER INC.".
    pub vendor: String,
    /// DMI board_name, e.g. "ROG STRIX B550-I GAMING".
    pub model: String,
    /// DMI bios_version, e.g. "3607".
    pub bios_version: String,
    /// DMI bios_date, e.g. "03/18/2024".
    pub bios_date: String,
}

impl Board {
    /// The BIOS version with its date, as `--list` shows it.
    pub fn bios(&self) -> String {
        let text = if self.bios_version.is_empty() {
            "unknown"
        } else {
            &self.bios_version
        };
        if self.bios_date.is_empty() {
            text.to_owned()
        } else {
            format!("{text} ({})", self.bios_date)
        }
    }
}

/// The ASUS motherboard, or `None` without DMI or for a board from another vendor. Call it on Linux only.
pub fn read_board(dmi_dir: &Path) -> Option<Board> {
    let read = |name: &str| {
        std::fs::read(dmi_dir.join(name))
            .map(|b| String::from_utf8_lossy(&b).trim().to_owned())
            .unwrap_or_default()
    };
    let (vendor, model) = (read("board_vendor"), read("board_name"));
    if model.is_empty() || !vendor.to_uppercase().starts_with("ASUSTEK") {
        return None;
    }
    Some(Board {
        vendor,
        model,
        bios_version: read("bios_version"),
        bios_date: read("bios_date"),
    })
}
