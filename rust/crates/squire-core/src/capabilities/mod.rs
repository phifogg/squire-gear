//! Capabilities: what a device can do, one module per devices.json capability.
//!
//! Each capability takes its parameters from the device's devices.json entry and owns everything about its part of
//! the protocol: the prefixes of the writes it sends and the byte check of a whole command with one of them
//! (`allows`), its builders, the parser of its part of the read replies, and the read-back check of an edit
//! (`Change`). A device's write allowlist is put together in `DeviceCapabilities`: a write passes only if it starts
//! with a prefix devices.json marks confirmed for this device, and the capability owning its longest matching
//! prefix accepts every byte. Builders check what they build against the same rule, so a builder bug cannot
//! produce a packet the allowlist would refuse.

pub mod battery;
pub mod dpi;
pub mod kb_layout;
pub mod kb_lighting;
pub mod kb_profile;
pub mod kb_sleep;
pub mod kb_warning;
pub mod led_zones;
pub mod pad_lighting;
pub mod pad_vibration;
pub mod per_key;
pub mod polling;
pub mod power;
pub mod profile;
pub mod sensor;
pub mod surface;

use std::fmt;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

use crate::hex;
use crate::registry::{Device, Kind};
use crate::settings::Settings;

/// A value the model does not offer, or a devices.json entry that cannot be used. The text is shown to people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

impl From<String> for Refused {
    fn from(message: String) -> Self {
        Refused(message)
    }
}

/// Builds the packets of an edit from the value read just before it (`Change::extract` of those settings).
type Build = Arc<dyn Fn(&Value) -> Result<Vec<Vec<u8>>, Refused> + Send + Sync>;
/// Picks the edited value out of a device's settings.
type Extract = Arc<dyn Fn(&Settings) -> Value + Send + Sync>;
/// Judges the read-back: (after, before) -> whether the edit landed.
type Matches = Arc<dyn Fn(&Value, &Value) -> bool + Send + Sync>;

/// One edit as its capability describes it: the packets it sends, the reads that show it, and how to tell from
/// those reads that it landed.
///
/// The edited value is handled as JSON (`extract` of the settings): the same shape `--settings --json` prints, so
/// a session can show before and after without knowing the capability. Packets may depend on that value (lift-off
/// keeps the surface it reads, a DPI write keeps the stage colour), so they are built from it, and refused when
/// it does not allow the edit.
#[derive(Clone)]
pub struct Change {
    commands: Commands,
    reads: Vec<String>,
    extract: Extract,
    matches: Matches,
}

/// The packets of an edit: known up front, or built on the value read just before.
#[derive(Clone)]
enum Commands {
    Fixed(Vec<Vec<u8>>),
    Built(Build),
}

impl Change {
    fn new(build: Build, reads: &[&str], extract: Extract, matches: Matches) -> Self {
        Change {
            commands: Commands::Built(build),
            reads: reads.iter().map(|r| r.to_string()).collect(),
            extract,
            matches,
        }
    }

    /// An edit whose packets do not depend on what was read before.
    fn fixed(commands: Vec<Vec<u8>>, reads: &[&str], extract: Extract, matches: Matches) -> Self {
        Change {
            commands: Commands::Fixed(commands),
            reads: reads.iter().map(|r| r.to_string()).collect(),
            extract,
            matches,
        }
    }

    /// Every packet in sending order, built on `before` (`extract` of the settings read just before).
    pub fn commands(&self, before: &Value) -> Result<Vec<Vec<u8>>, Refused> {
        match &self.commands {
            Commands::Fixed(commands) => Ok(commands.clone()),
            Commands::Built(build) => build(before),
        }
    }

    /// The packets when they do not depend on a read: a dry run needs no device for them. `None`: built on the
    /// value read just before.
    pub fn fixed_commands(&self) -> Option<&[Vec<u8>]> {
        match &self.commands {
            Commands::Fixed(commands) => Some(commands),
            Commands::Built(_) => None,
        }
    }

    /// devices.json names of the reads whose replies show the edit.
    pub fn reads(&self) -> &[String] {
        &self.reads
    }

    /// The edited value as `settings` show it (null when not read).
    pub fn extract(&self, settings: &Settings) -> Value {
        (self.extract)(settings)
    }

    /// Whether the value read back (`after`, null if the read failed) shows the edit, given the value before.
    pub fn matches(&self, after: &Value, before: &Value) -> bool {
        (self.matches)(after, before)
    }
}

/// Whether a JSON value counts as set: not null, false, zero or empty. Read-back checks need both values set.
pub(crate) fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `value` with some fields replaced (`{**before, key: ...}`).
pub(crate) fn with(value: &Value, fields: &[(&str, Value)]) -> Value {
    let mut out = value.clone();
    if let Value::Object(map) = &mut out {
        for (key, v) in fields {
            map.insert((*key).to_owned(), v.clone());
        }
    }
    out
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
    /// Fill this capability's fields from one read reply. `payload` starts at the echoed command and is at least
    /// 64 bytes long (shorter replies are padded with zeros).
    fn parse(&self, _settings: &mut Settings, _read: &str, _payload: &[u8]) {}
}

/// The write prefixes a model may be sent (confirmed or untested), kept by each builder: what it builds must pass
/// the allowlist. An untested one is sent only once the user accepted it (`Sessions::exchange`).
#[derive(Debug, Clone)]
pub(crate) struct Confirmed(Vec<Vec<u8>>);

impl Confirmed {
    fn of(device: &Device) -> Self {
        Confirmed(device.sendable_write_prefixes())
    }

    /// `command` if the model may be sent its prefix and `allowed` (the capability's byte check) holds.
    pub(crate) fn checked(&self, command: Vec<u8>, allowed: bool) -> Result<Vec<u8>, Refused> {
        if allowed && self.0.iter().any(|p| command.starts_with(p)) {
            Ok(command)
        } else {
            Err(Refused(format!(
                "write {} is not on this model's allowlist",
                hex::format(&command)
            )))
        }
    }
}

/// Capabilities only the command line writes (no settings window edits them yet): untested, they leave a model's
/// page in the windows without the untested banner (`Sessions::window_untested`).
pub const CLI_ONLY: &[&str] = &["pad_vibration"];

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
    PadLighting(pad_lighting::PadLightingParams),
    PadVibration(pad_vibration::PadVibrationParams),
}

impl CapabilityParams {
    /// Typed parameters from a devices.json capability entry.
    pub fn from_json(name: &str, value: Value) -> Result<Self, String> {
        fn typed<T: serde::de::DeserializeOwned>(name: &str, value: Value) -> Result<T, String> {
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
            "pad_lighting" => Self::PadLighting(typed(name, value)?),
            "pad_vibration" => Self::PadVibration(typed(name, value)?),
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
            Self::PadLighting(_) => "pad_lighting",
            Self::PadVibration(_) => "pad_vibration",
        }
    }

    /// The name of the save command, for the capabilities that store their settings with one.
    pub fn save(&self) -> Option<&str> {
        match self {
            Self::LedZones(p) => Some(p.save()),
            Self::KbLighting(p) => Some(p.save()),
            Self::Power(p) => p.save(),
            _ => None,
        }
    }

    /// The capability of a device, ready to check, build and parse its packets.
    pub fn build(&self, device: &Device) -> Result<Cap, Refused> {
        let confirmed = Confirmed::of(device);
        Ok(match self {
            Self::Battery(p) => Cap::Battery(battery::Battery::new(p, device)?),
            Self::Profile(p) => Cap::Profile(profile::Profile::new(p)),
            Self::KbProfile(p) => Cap::KbProfile(kb_profile::KbProfile::new(p, device)),
            Self::KbLayout(p) => Cap::KbLayout(kb_layout::KbLayout::new(p)),
            Self::LedZones(p) => Cap::LedZones(led_zones::LedZones::new(p, device, confirmed)?),
            Self::Dpi(p) => Cap::Dpi(dpi::Dpi::new(p, device, confirmed)?),
            Self::Polling(p) => Cap::Polling(polling::Polling::new(p, device, confirmed)?),
            Self::Sensor(p) => Cap::Sensor(sensor::Sensor::new(p, device, confirmed)?),
            Self::Surface(p) => Cap::Surface(surface::Surface::new(p, device, confirmed)?),
            Self::Power(p) => {
                let warning = match device.capability("battery") {
                    Some(Self::Battery(b)) => b
                        .warning()
                        .ok_or_else(|| Refused("power: the battery read has no warning level to keep".into()))?,
                    _ => return Err(Refused("power: the device has no battery capability".into())),
                };
                Cap::Power(power::Power::new(p, device, warning, confirmed)?)
            }
            Self::KbLighting(p) => Cap::KbLighting(kb_lighting::KbLighting::new(p, device, confirmed)?),
            Self::KbSleep(p) => Cap::KbSleep(kb_sleep::KbSleep::new(p, device, confirmed)?),
            Self::KbWarning(p) => Cap::KbWarning(kb_warning::KbWarning::new(p, device, confirmed)?),
            Self::PerKey(p) => Cap::PerKey(per_key::PerKey::new(p, device)?),
            Self::PadLighting(p) => Cap::PadLighting(pad_lighting::PadLighting::new(p, device, confirmed)?),
            Self::PadVibration(p) => Cap::PadVibration(pad_vibration::PadVibration::new(p, device, confirmed)?),
        })
    }
}

/// One capability of a model, built.
#[allow(missing_docs)] // one variant per capability, named like it
pub enum Cap {
    Battery(battery::Battery),
    Profile(profile::Profile),
    KbProfile(kb_profile::KbProfile),
    KbLayout(kb_layout::KbLayout),
    LedZones(led_zones::LedZones),
    Dpi(dpi::Dpi),
    Polling(polling::Polling),
    Sensor(sensor::Sensor),
    Surface(surface::Surface),
    Power(power::Power),
    KbLighting(kb_lighting::KbLighting),
    KbSleep(kb_sleep::KbSleep),
    KbWarning(kb_warning::KbWarning),
    PerKey(per_key::PerKey),
    PadLighting(pad_lighting::PadLighting),
    PadVibration(pad_vibration::PadVibration),
}

impl Cap {
    /// The capability behind the common interface.
    pub fn as_capability(&self) -> &dyn Capability {
        match self {
            Cap::Battery(c) => c,
            Cap::Profile(c) => c,
            Cap::KbProfile(c) => c,
            Cap::KbLayout(c) => c,
            Cap::LedZones(c) => c,
            Cap::Dpi(c) => c,
            Cap::Polling(c) => c,
            Cap::Sensor(c) => c,
            Cap::Surface(c) => c,
            Cap::Power(c) => c,
            Cap::KbLighting(c) => c,
            Cap::KbSleep(c) => c,
            Cap::KbWarning(c) => c,
            Cap::PerKey(c) => c,
            Cap::PadLighting(c) => c,
            Cap::PadVibration(c) => c,
        }
    }
}

/// Typed access to one capability of a model: `caps.dpi()` is `Some` if the model has it.
macro_rules! accessors {
    ($($method:ident: $variant:ident => $ty:ty),* $(,)?) => {
        impl DeviceCapabilities {
            $(
                #[doc = concat!("The model's `", stringify!($method), "` capability, if it has one.")]
                pub fn $method(&self) -> Option<&$ty> {
                    self.items.iter().find_map(|c| match c {
                        Cap::$variant(x) => Some(x),
                        _ => None,
                    })
                }
            )*
        }
    };
}

accessors! {
    battery: Battery => battery::Battery,
    profile: Profile => profile::Profile,
    kb_profile: KbProfile => kb_profile::KbProfile,
    kb_layout: KbLayout => kb_layout::KbLayout,
    led_zones: LedZones => led_zones::LedZones,
    dpi: Dpi => dpi::Dpi,
    polling: Polling => polling::Polling,
    sensor: Sensor => sensor::Sensor,
    surface: Surface => surface::Surface,
    power: Power => power::Power,
    kb_lighting: KbLighting => kb_lighting::KbLighting,
    kb_sleep: KbSleep => kb_sleep::KbSleep,
    kb_warning: KbWarning => kb_warning::KbWarning,
    per_key: PerKey => per_key::PerKey,
    pad_lighting: PadLighting => pad_lighting::PadLighting,
    pad_vibration: PadVibration => pad_vibration::PadVibration,
}

/// The capabilities of one device model in devices.json's order, and the write allowlist they make up.
pub struct DeviceCapabilities {
    id: String,
    kind: Kind,
    sendable_prefixes: Vec<Vec<u8>>,
    items: Vec<Cap>,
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
        // the first capability with a save command names the device's save (mouse 50 03, keyboard 50 55, the
        // Raikiri II's power 52 01)
        let save_command = match device.capabilities().iter().find_map(CapabilityParams::save) {
            Some(name) => Some(one_prefix(device, name)?),
            None => None,
        };
        Ok(DeviceCapabilities {
            id: device.id().to_owned(),
            kind: device.kind(),
            sendable_prefixes: device.sendable_write_prefixes(),
            items,
            save_command,
        })
    }

    /// The model id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The model's kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The write prefixes and the read names of the capabilities in [`CLI_ONLY`].
    pub fn cli_only_commands(&self) -> (Vec<Vec<u8>>, Vec<&str>) {
        let prefixes = self
            .iter()
            .filter(|c| CLI_ONLY.contains(&c.name()))
            .flat_map(|c| c.prefixes().iter().cloned())
            .collect();
        let reads = self.pad_vibration().map(|v| vec![v.read()]).unwrap_or_default();
        (prefixes, reads)
    }

    /// The capabilities in devices.json's order.
    pub fn iter(&self) -> impl Iterator<Item = &dyn Capability> {
        self.items.iter().map(Cap::as_capability)
    }

    /// One capability by its devices.json name.
    pub fn get(&self, name: &str) -> Option<&dyn Capability> {
        self.iter().find(|c| c.name() == name)
    }

    /// The prefixes of the writes devices.json marks confirmed or untested for this model, in file order.
    pub fn sendable_prefixes(&self) -> &[Vec<u8>] {
        &self.sendable_prefixes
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

    /// Whether a write may be sent to this model: it starts with a prefix devices.json marks confirmed or untested,
    /// and the capability owning it accepts every byte. Nothing else is ever written to a device (an untested one
    /// only after the user accepted it).
    pub fn is_allowed_write(&self, command: &[u8]) -> bool {
        if !self.sendable_prefixes.iter().any(|p| command.starts_with(p)) {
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

    /// Fill `settings` from one read reply (`payload` from the echoed command on). Every capability parses its
    /// own part. A reply too short to be a settings reply (mouse 20 bytes, keyboard 14) is ignored.
    pub fn parse(&self, settings: &mut Settings, read: &str, payload: &[u8]) {
        let minimum = match self.kind {
            Kind::Mouse | Kind::Gamepad => 20,
            Kind::Keyboard => 14,
        };
        if payload.len() < minimum {
            return;
        }
        // every offset devices.json allows lies inside a 64-byte reply
        let mut padded = payload.to_vec();
        if padded.len() < 64 {
            padded.resize(64, 0);
        }
        for cap in self.iter() {
            cap.parse(settings, read, &padded);
        }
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

/// The byte after a two-byte prefix: the field a shared prefix (`51 31 <field>`) selects.
fn field_byte(device: &Device, name: &str) -> Result<u8, Refused> {
    one_prefix(device, name)?
        .get(2)
        .copied()
        .ok_or_else(|| Refused(format!("{}: the {name} prefix has no field byte", device.id())))
}

/// A little-endian 16-bit value at `i`.
pub(crate) fn u16_at(p: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([p[i], p[i + 1]])
}

/// `0x1f` for a byte the model does not name.
pub(crate) fn unnamed(byte: u8) -> String {
    format!("0x{byte:02x}")
}

/// An extract of mouse settings (null for another kind's).
pub(crate) fn of_mouse(f: impl Fn(&crate::settings::MouseSettings) -> Value + Send + Sync + 'static) -> Extract {
    Arc::new(move |s| s.mouse().map_or(Value::Null, &f))
}

/// An extract of keyboard settings (null for another kind's).
pub(crate) fn of_keyboard(f: impl Fn(&crate::settings::KeyboardSettings) -> Value + Send + Sync + 'static) -> Extract {
    Arc::new(move |s| s.keyboard().map_or(Value::Null, &f))
}

/// The read-back must show exactly `wanted`.
pub(crate) fn equals(wanted: Value) -> Matches {
    Arc::new(move |after, _| *after == wanted)
}

/// The read-back must show `before` with `key` set to `value`, both read.
pub(crate) fn before_with(key: &'static str, value: Value) -> Matches {
    Arc::new(move |after, before| truthy(after) && truthy(before) && *after == with(before, &[(key, value.clone())]))
}
