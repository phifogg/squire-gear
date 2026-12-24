//! Profile read of a mouse: the active profile and the firmware versions. Read-only: the profile switch command
//! is never sent.
//!
//! Offsets per model in devices.json: `profile` (`profile_base` 0 = the device counts from 0; shown 1-based), an
//! optional `profiles` count (a value outside 1..=profiles reads as unknown), `firmware` = where the device's own
//! version (3 bytes: build, minor, major) sits per connection, and `receiver_firmware` = the receiver's version in
//! the same reply (receiver route only).

use serde::Deserialize;

use super::Capability;
use crate::settings::Settings;

/// devices.json `capabilities.profile`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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
pub struct FirmwareOffsets {
    omni: Option<usize>,
    dongle: Option<usize>,
    wired: Option<usize>,
}

impl FirmwareOffsets {
    fn of(&self, connection: &str) -> Option<usize> {
        match connection {
            "omni" => self.omni,
            "dongle" => self.dongle,
            "wired" => self.wired,
            _ => None,
        }
    }
}

/// A version at `offset` (build, minor, major), shown major first; `None` when all three bytes are zero.
pub fn version(p: &[u8], offset: usize) -> Option<String> {
    let v = p.get(offset..offset + 3)?;
    v.iter()
        .any(|&b| b != 0)
        .then(|| format!("{:02X}.{:02X}.{:02X}", v[2], v[1], v[0]))
}

/// The profile fields every kind has, filled from the profile reply.
pub(crate) fn parse_profile(
    s: &mut Settings,
    p: &[u8],
    profile: usize,
    base: u8,
    count: Option<u8>,
    firmware: &FirmwareOffsets,
    receiver: usize,
) {
    let connection = s.connection().to_owned();
    let (s_profile, s_firmware, s_receiver) = s.profile_fields();
    let value = i64::from(p[profile]) + 1 - i64::from(base);
    *s_profile = match count {
        Some(n) if !(1..=i64::from(n)).contains(&value) => None,
        _ => Some(value),
    };
    if let Some(offset) = firmware.of(&connection) {
        *s_firmware = version(p, offset);
    }
    // through a receiver (the Omni, or the model's own: the SpeedNova 8K answers with its version at [4..6] too)
    if connection == "omni" || connection == "dongle" {
        *s_receiver = version(p, receiver);
    }
}

/// The profile read of one mouse model.
pub struct Profile {
    params: ProfileParams,
}

impl Profile {
    /// Builds the capability from its parameters.
    pub fn new(params: &ProfileParams) -> Self {
        Profile { params: params.clone() }
    }
}

impl Capability for Profile {
    fn name(&self) -> &'static str {
        "profile"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &[]
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let o = &self.params;
        if read == o.read {
            parse_profile(
                s,
                p,
                o.profile,
                o.profile_base,
                o.profiles,
                &o.firmware,
                o.receiver_firmware,
            );
        }
    }
}
