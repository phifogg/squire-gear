//! Profile read of a keyboard: the active profile, the lighting effect it runs now and the firmware versions.
//! Read-only. Same layout as the mouse's profile read plus the effect offset; the profile count is required. The
//! effect names are the kb_lighting capability's (every effect the keyboard reports, writable or not).

use std::collections::BTreeMap;

use serde::Deserialize;

use super::profile::{parse_profile, FirmwareOffsets, Versions};
use super::{unnamed, Capability, CapabilityParams};
use crate::registry::Device;
use crate::settings::Settings;

/// devices.json `capabilities.kb_profile`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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

/// The profile read of one keyboard model.
pub struct KbProfile {
    params: KbProfileParams,
    /// Effect id -> name.
    modes: BTreeMap<u8, String>,
}

impl KbProfile {
    /// Builds the capability from its parameters and the model's lighting effects.
    pub fn new(params: &KbProfileParams, device: &Device) -> Self {
        let modes = match device.capability("kb_lighting") {
            Some(CapabilityParams::KbLighting(l)) => l.modes(),
            _ => BTreeMap::new(),
        };
        KbProfile {
            params: params.clone(),
            modes,
        }
    }

    /// How many profiles the keyboard holds.
    pub fn profiles(&self) -> u8 {
        self.params.profiles
    }
}

impl Capability for KbProfile {
    fn name(&self) -> &'static str {
        "kb_profile"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &[]
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        let o = &self.params;
        if read != o.read {
            return;
        }
        let effect = p[o.effect];
        if let Settings::Keyboard(k) = s {
            k.light_mode = Some(self.modes.get(&effect).cloned().unwrap_or_else(|| unnamed(effect)));
        }
        parse_profile(
            s,
            p,
            o.profile,
            o.profile_base,
            Some(o.profiles),
            &Versions {
                firmware: &o.firmware,
                receiver: o.receiver_firmware,
                bytes: 3,
            },
        );
    }
}
