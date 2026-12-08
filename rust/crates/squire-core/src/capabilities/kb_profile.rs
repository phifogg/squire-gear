//! Profile read of a keyboard: the active profile, the lighting effect stored in it and the firmware versions.
//! Read-only. Same layout as the mouse's profile read plus the effect offset; the profile count is required.

use serde::Deserialize;

use super::profile::FirmwareOffsets;

/// devices.json `capabilities.kb_profile`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct KbProfileParams {
    read: String,
    profiles: u8,
    profile: usize,
    profile_base: u8,
    /// Offset of the active lighting effect's id.
    effect: usize,
    firmware: FirmwareOffsets,
    receiver_firmware: usize,
}
