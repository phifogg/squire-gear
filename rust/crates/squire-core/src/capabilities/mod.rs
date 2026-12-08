//! What every capability shares: the trait, the edit (`Change`) and the error of a refused value.
//! (Sketch: cut down to what power.rs needs.)
pub mod power;

use std::fmt;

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
pub trait Capability {
    /// The key in devices.json's capabilities.
    fn name(&self) -> &'static str;
    /// Prefixes of the write commands this capability answers for.
    fn prefixes(&self) -> &[Vec<u8>];
    /// Byte check of a write that starts with one of `prefixes()`.
    fn allows(&self, _command: &[u8]) -> bool {
        false
    }
    /// Fill this capability's fields from one read reply (payload from the echo on).
    fn parse(&self, _settings: &mut MouseSettings, _read: &str, _payload: &[u8]) {}
}

/// "ff" -> 0xff (devices.json values).
pub(crate) fn hex_byte(s: &str) -> Result<u8, Refused> {
    u8::from_str_radix(s, 16).map_err(|_| Refused(format!("not a hex byte: {s:?}")))
}
