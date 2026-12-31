//! Profile read of a mouse: the active profile and the firmware versions. Read-only: the profile switch command
//! is never sent.
//!
//! Offsets per model in devices.json: `profile` (`profile_base` 0 = the device counts from 0; shown 1-based), an
//! optional `profiles` count (a value outside 1..=profiles reads as unknown), `firmware` = where the device's own
//! version (3 bytes: build, minor, major) sits per connection, and `receiver_firmware` = the receiver's version in
//! the same reply (receiver route only). A controller (Raikiri II, Gear Link's device info) has 4-byte versions
//! (`firmware_bytes`: 4, LE32 shown as `aa.bb.cc.dd`) and says how many profiles it holds (`profile_count` = the
//! offset of that count, kept in the settings as `profiles`).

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
    /// Bytes per version: 3 (default) or 4.
    #[serde(default)]
    firmware_bytes: Option<u8>,
    /// Offset of the number of profiles the device reports (a keyboard-like device only).
    #[serde(default)]
    profile_count: Option<usize>,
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

/// A 4-byte version at `offset` (LE32), shown most significant byte first; `None` when all four bytes are zero.
pub fn version4(p: &[u8], offset: usize) -> Option<String> {
    let v = p.get(offset..offset + 4)?;
    v.iter()
        .any(|&b| b != 0)
        .then(|| format!("{:02X}.{:02X}.{:02X}.{:02X}", v[3], v[2], v[1], v[0]))
}

/// Where the versions sit in the profile reply and how long each is.
pub(crate) struct Versions<'a> {
    pub firmware: &'a FirmwareOffsets,
    /// The receiver's version (receiver routes only).
    pub receiver: usize,
    /// 3 or 4.
    pub bytes: u8,
}

/// The profile fields every kind has, filled from the profile reply.
pub(crate) fn parse_profile(s: &mut Settings, p: &[u8], profile: usize, base: u8, count: Option<u8>, v: &Versions) {
    let (firmware, receiver) = (v.firmware, v.receiver);
    let version = |p: &[u8], offset: usize| {
        if v.bytes == 4 {
            version4(p, offset)
        } else {
            version(p, offset)
        }
    };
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
        if read != o.read {
            return;
        }
        // the count the device reports wins over a fixed one; 0 or past the reply = unknown
        let reported = o.profile_count.and_then(|at| p.get(at).copied()).filter(|&n| n > 0);
        if let Settings::Keyboard(k) = s {
            k.profiles = reported;
        }
        parse_profile(
            s,
            p,
            o.profile,
            o.profile_base,
            reported.or(o.profiles),
            &Versions {
                firmware: &o.firmware,
                receiver: o.receiver_firmware,
                bytes: o.firmware_bytes.unwrap_or(3),
            },
        );
    }
}
