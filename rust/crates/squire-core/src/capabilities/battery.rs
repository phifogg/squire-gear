//! Battery: level, charging flag and the device's low-battery warning level, all from one read. Read-only.
//!
//! The reply layout comes from devices.json: `percent` lists offsets in order of preference (the first one holding
//! a value up to 100 wins), `charging` is a flag byte, `warning` the configured warning level (absent where the
//! reply has none), and `warning_min` its lowest plausible value (0 where the device uses 0 for "never warn").

use serde::Deserialize;

use super::{Capability, Refused};
use crate::registry::Device;

/// devices.json `capabilities.battery`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatteryParams {
    /// Name of the read; also the "is it awake" check before every session.
    read: String,
    /// Offsets of the level in the reply, in order of preference.
    percent: Vec<usize>,
    /// Offset of the charging flag.
    charging: usize,
    /// Offset of the configured warning level; `None` where the reply has none.
    warning: Option<usize>,
    /// Lowest warning level that is a real value.
    #[serde(default)]
    warning_min: u8,
}

impl BatteryParams {
    /// Name of the battery read.
    pub fn read(&self) -> &str {
        &self.read
    }

    /// Offset of the warning level in the battery reply, if it has one.
    pub fn warning(&self) -> Option<usize> {
        self.warning
    }
}

/// The battery read of one model.
pub struct Battery {
    params: BatteryParams,
    query: Vec<u8>,
}

impl Battery {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &BatteryParams, device: &Device) -> Result<Self, Refused> {
        let query = device
            .read(&params.read)
            .ok_or_else(|| Refused(format!("{}: no read {:?}", device.id(), params.read)))?
            .to_vec();
        Ok(Battery {
            params: params.clone(),
            query,
        })
    }

    /// Name of the battery read.
    pub fn read_name(&self) -> &str {
        &self.params.read
    }

    /// The battery read's command; also the "is it awake" check before every session.
    pub fn query(&self) -> &[u8] {
        &self.query
    }

    /// (percent, charging) from a reply whose echo starts at `base`.
    pub fn reading(&self, reply: &[u8], base: usize) -> (Option<u8>, bool) {
        let p = reply.get(base..).unwrap_or_default();
        let percent = self
            .params
            .percent
            .iter()
            .find_map(|&i| p.get(i).copied().filter(|&v| v <= 100));
        let charging = p.get(self.params.charging).is_some_and(|&v| v != 0);
        (percent, charging)
    }

    /// The low-battery warning level (%) configured on the device; `None` if absent or implausible.
    pub fn warning(&self, reply: &[u8], base: usize) -> Option<u8> {
        let p = reply.get(base..).unwrap_or_default();
        p.get(self.params.warning?)
            .copied()
            .filter(|&v| self.params.warning_min <= v && v <= 100)
    }
}

impl Capability for Battery {
    fn name(&self) -> &'static str {
        "battery"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &[]
    }
}
