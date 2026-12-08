//! Profile read of a mouse: the active profile and the firmware versions. Read-only: the profile switch command
//! is never sent.
//!
//! Offsets per model in devices.json: `profile` (`profile_base` 0 = the device counts from 0; shown 1-based), an
//! optional `profiles` count (a value outside 1..=profiles reads as unknown), `firmware` = where the device's own
//! version (3 bytes: build, minor, major) sits per connection, and `receiver_firmware` = the receiver's version in
//! the same reply.

use serde::Deserialize;

/// devices.json `capabilities.profile`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct ProfileParams {
    read: String,
    profiles: Option<u8>,
    profile: usize,
    profile_base: u8,
    firmware: FirmwareOffsets,
    receiver_firmware: usize,
}

/// Where the device's firmware version sits in the profile reply, per connection.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct FirmwareOffsets {
    omni: Option<usize>,
    wired: Option<usize>,
}
