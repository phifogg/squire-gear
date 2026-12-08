//! Capabilities: what a device can do, one module per devices.json capability.
//!
//! Each capability takes its parameters from the device's devices.json entry and answers for the write commands
//! it sends: their prefixes, and a byte check (`allows`) of a whole command with one of those prefixes. A device's
//! write allowlist is exactly that, put together in `DeviceCapabilities`: a write passes only if it starts with a
//! prefix devices.json marks confirmed for this device, and the capability owning its longest matching prefix
//! accepts every byte. Builders, reply parsers and read-back checks are added per capability; so far power has
//! them.

pub mod battery;
pub mod dpi;
pub mod kb_layout;
pub mod kb_lighting;
pub mod kb_profile;
pub mod kb_sleep;
pub mod kb_warning;
pub mod led_zones;
pub mod per_key;
pub mod polling;
pub mod power;
pub mod profile;
pub mod sensor;
pub mod surface;

use std::fmt;

use serde::Deserialize;

use crate::hex;
use crate::registry::Device;

/// A value the model does not offer, or a devices.json entry that cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// The mouse's settings as read. Each capability fills its own fields; here only power's.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MouseSettings {
    /// `None` if not read, or if the reply holds a code the model does not define.
    pub power_off: Option<power::PowerOff>,
    /// Low-battery warning level in %; `None` if not read.
    pub low_warning: Option<u8>,
}

/// One edit: the packets it sends, the reads that show it, and the value those reads must show afterwards.
/// Edits built from a value read just before (surface, DPI colour) need more; that arrives with those capabilities.
pub struct Change<T> {
    /// Packets in sending order.
    pub commands: Vec<Vec<u8>>,
    /// devices.json names of the reads whose replies show the result.
    pub reads: Vec<String>,
    /// Picks the edited value out of the settings read back.
    pub extract: fn(&MouseSettings) -> T,
    /// What `extract` must return once the write has landed.
    pub wanted: T,
}

impl<T: PartialEq> Change<T> {
    /// Whether the settings read back after the write show the wanted value.
    pub fn matches(&self, after: &MouseSettings) -> bool {
        (self.extract)(after) == self.wanted
    }
}

/// What every capability offers to the device's allowlist and to the reply parser.
pub trait Capability: Send + Sync {
    /// The key in devices.json's capabilities.
    fn name(&self) -> &'static str;
    /// Prefixes of the write commands this capability answers for.
    fn prefixes(&self) -> &[Vec<u8>];
    /// Byte check of a write that starts with one of `prefixes()`.
    fn allows(&self, _command: &[u8]) -> bool {
        false
    }
    /// The reply that acknowledges a write the device does not echo; `None`: it is echoed.
    fn reply_expected(&self, _command: &[u8]) -> Option<Vec<u8>> {
        None
    }
    /// Fill this capability's fields from one read reply (payload from the echo on).
    fn parse(&self, _settings: &mut MouseSettings, _read: &str, _payload: &[u8]) {}
}

/// The parameters of one capability, as devices.json gives them; an unknown key is an error when it is loaded.
#[derive(Debug, Clone)]
#[allow(missing_docs)] // one variant per capability, named like it
pub enum CapabilityParams {
    Battery(battery::BatteryParams),
    Profile(profile::ProfileParams),
    LedZones(led_zones::LedZonesParams),
    Dpi(dpi::DpiParams),
    Polling(polling::PollingParams),
    Sensor(sensor::SensorParams),
    Surface(surface::SurfaceParams),
    Power(power::PowerParams),
    KbProfile(kb_profile::KbProfileParams),
    KbLayout(kb_layout::KbLayoutParams),
    KbLighting(kb_lighting::KbLightingParams),
    KbSleep(kb_sleep::KbSleepParams),
    KbWarning(kb_warning::KbWarningParams),
    PerKey(per_key::PerKeyParams),
}

impl CapabilityParams {
    /// Typed parameters from a devices.json capability entry.
    pub fn from_json(name: &str, value: serde_json::Value) -> Result<Self, String> {
        fn typed<T: serde::de::DeserializeOwned>(name: &str, value: serde_json::Value) -> Result<T, String> {
            serde_json::from_value(value).map_err(|e| format!("capability {name}: {e}"))
        }
        Ok(match name {
            "battery" => Self::Battery(typed(name, value)?),
            "profile" => Self::Profile(typed(name, value)?),
            "led_zones" => Self::LedZones(typed(name, value)?),
            "dpi" => Self::Dpi(typed(name, value)?),
            "polling" => Self::Polling(typed(name, value)?),
            "sensor" => Self::Sensor(typed(name, value)?),
            "surface" => Self::Surface(typed(name, value)?),
            "power" => Self::Power(typed(name, value)?),
            "kb_profile" => Self::KbProfile(typed(name, value)?),
            "kb_layout" => Self::KbLayout(typed(name, value)?),
            "kb_lighting" => Self::KbLighting(typed(name, value)?),
            "kb_sleep" => Self::KbSleep(typed(name, value)?),
            "kb_warning" => Self::KbWarning(typed(name, value)?),
            "per_key" => Self::PerKey(typed(name, value)?),
            _ => return Err(format!("unknown capability {name:?}")),
        })
    }

    /// The key in devices.json's capabilities.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Battery(_) => "battery",
            Self::Profile(_) => "profile",
            Self::LedZones(_) => "led_zones",
            Self::Dpi(_) => "dpi",
            Self::Polling(_) => "polling",
            Self::Sensor(_) => "sensor",
            Self::Surface(_) => "surface",
            Self::Power(_) => "power",
            Self::KbProfile(_) => "kb_profile",
            Self::KbLayout(_) => "kb_layout",
            Self::KbLighting(_) => "kb_lighting",
            Self::KbSleep(_) => "kb_sleep",
            Self::KbWarning(_) => "kb_warning",
            Self::PerKey(_) => "per_key",
        }
    }

    /// The name of the save command, for the capabilities that store their settings with one.
    pub fn save(&self) -> Option<&str> {
        match self {
            Self::LedZones(p) => Some(p.save()),
            Self::KbLighting(p) => Some(p.save()),
            _ => None,
        }
    }

    /// The capability of a device, ready to check (and, where ported, build and parse) its packets.
    pub fn build(&self, device: &Device) -> Result<Box<dyn Capability>, Refused> {
        Ok(match self {
            Self::Battery(_) => Box::new(ReadOnly("battery")),
            Self::Profile(_) => Box::new(ReadOnly("profile")),
            Self::KbProfile(_) => Box::new(ReadOnly("kb_profile")),
            Self::KbLayout(_) => Box::new(ReadOnly("kb_layout")),
            Self::LedZones(p) => Box::new(led_zones::LedZones::new(p, device)?),
            Self::Dpi(p) => Box::new(dpi::Dpi::new(p, device)?),
            Self::Polling(p) => Box::new(polling::Polling::new(p, device)?),
            Self::Sensor(p) => Box::new(sensor::Sensor::new(p, device)?),
            Self::Surface(p) => Box::new(surface::Surface::new(p, device)?),
            Self::Power(p) => {
                let warning = match device.capability("battery") {
                    Some(Self::Battery(b)) => b.warning(),
                    _ => return Err(Refused("power: the device has no battery capability".into())),
                };
                Box::new(power::Power::new(
                    p.clone(),
                    prefixes_of(device, &[p.write()])?,
                    warning,
                )?)
            }
            Self::KbLighting(p) => Box::new(kb_lighting::KbLighting::new(p, device)?),
            Self::KbSleep(p) => Box::new(kb_sleep::KbSleep::new(p, device)?),
            Self::KbWarning(p) => Box::new(kb_warning::KbWarning::new(p, device)?),
            Self::PerKey(p) => Box::new(per_key::PerKey::new(p, device)?),
        })
    }
}

/// A capability that only reads (battery, profile, layout): no writes to answer for.
struct ReadOnly(&'static str);

impl Capability for ReadOnly {
    fn name(&self) -> &'static str {
        self.0
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &[]
    }
}

/// The capabilities of one device model in devices.json's order, and the write allowlist they make up.
pub struct DeviceCapabilities {
    id: String,
    confirmed_prefixes: Vec<Vec<u8>>,
    items: Vec<Box<dyn Capability>>,
    save_command: Option<Vec<u8>>,
}

impl DeviceCapabilities {
    /// Every capability of the model, built from its parameters.
    pub fn new(device: &Device) -> Result<Self, Refused> {
        let items = device
            .capabilities()
            .iter()
            .map(|params| params.build(device))
            .collect::<Result<Vec<_>, _>>()?;
        // the first capability with a save command names the device's save (mouse 50 03, keyboard 50 55)
        let save_command = match device.capabilities().iter().find_map(CapabilityParams::save) {
            Some(name) => Some(one_prefix(device, name)?),
            None => None,
        };
        Ok(DeviceCapabilities {
            id: device.id().to_owned(),
            confirmed_prefixes: device.confirmed_write_prefixes(),
            items,
            save_command,
        })
    }

    /// The model id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The capabilities in devices.json's order.
    pub fn iter(&self) -> impl Iterator<Item = &dyn Capability> {
        self.items.iter().map(|c| c.as_ref())
    }

    /// One capability by its devices.json name.
    pub fn get(&self, name: &str) -> Option<&dyn Capability> {
        self.iter().find(|c| c.name() == name)
    }

    /// The prefixes of the writes devices.json marks confirmed for this model, in file order.
    pub fn confirmed_prefixes(&self) -> &[Vec<u8>] {
        &self.confirmed_prefixes
    }

    /// The command that stores the settings in the device's flash, if the model has one.
    pub fn save_command(&self) -> Option<&[u8]> {
        self.save_command.as_deref()
    }

    /// The capability whose write prefix the command starts with: the longest one (`51 31 04` before `51 31`);
    /// on a tie the first in devices.json's order.
    pub fn owner_of(&self, command: &[u8]) -> Option<&dyn Capability> {
        let mut best = None;
        let mut length = 0;
        for cap in self.iter() {
            for prefix in cap.prefixes() {
                if command.starts_with(prefix) && prefix.len() > length {
                    best = Some(cap);
                    length = prefix.len();
                }
            }
        }
        best
    }

    /// Whether a write may be sent to this model: it starts with a prefix devices.json marks confirmed, and the
    /// capability owning it accepts every byte. Nothing else is ever written to a device.
    pub fn is_allowed_write(&self, command: &[u8]) -> bool {
        if !self.confirmed_prefixes.iter().any(|p| command.starts_with(p)) {
            return false;
        }
        self.owner_of(command).is_some_and(|cap| cap.allows(command))
    }

    /// The reply that acknowledges a write the device does not echo (per-key colours); `None`: it is echoed.
    pub fn reply_expected(&self, command: &[u8]) -> Option<Vec<u8>> {
        self.iter()
            .filter(|cap| cap.prefixes().iter().any(|p| command.starts_with(p)))
            .find_map(|cap| cap.reply_expected(command))
    }
}

/// `{"name": .., "value": "hh"}`: a named byte (modes, speeds, directions).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedValue {
    name: String,
    #[serde(deserialize_with = "hex::de_byte")]
    value: u8,
}

impl NamedValue {
    /// The name Squire shows and takes.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The byte sent and read.
    pub fn value(&self) -> u8 {
        self.value
    }
}

/// `{"min": .., "max": ..}`, both included.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MinMax<T> {
    /// Lowest value.
    pub min: T,
    /// Highest value.
    pub max: T,
}

/// Every prefix of the named write commands, in that order.
fn prefixes_of(device: &Device, names: &[&str]) -> Result<Vec<Vec<u8>>, Refused> {
    let mut out = Vec::new();
    for name in names {
        let prefixes = device
            .write_prefixes(name)
            .ok_or_else(|| Refused(format!("{}: no write command {name:?}", device.id())))?;
        out.extend(prefixes.iter().cloned());
    }
    Ok(out)
}

/// The one prefix of a write command; a builder would not know which of several to send.
fn one_prefix(device: &Device, name: &str) -> Result<Vec<u8>, Refused> {
    match prefixes_of(device, &[name])?.as_slice() {
        [one] => Ok(one.clone()),
        other => Err(Refused(format!(
            "{}: expected one prefix for {name:?}, got {}",
            device.id(),
            other.len()
        ))),
    }
}

/// "ff" -> 0xff (devices.json values).
pub(crate) fn hex_byte(s: &str) -> Result<u8, Refused> {
    hex::byte(s).ok_or_else(|| Refused(format!("not a hex byte: {s:?}")))
}
