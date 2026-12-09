//! Battery: level, charging flag and the device's low-battery warning level, all from one read. Read-only.
//!
//! The reply layout comes from devices.json: `percent` lists offsets in order of preference (the first one holding
//! a value up to 100 wins), `charging` is a flag byte, `warning` the configured warning level, and `warning_min`
//! its lowest plausible value (0 where the device uses 0 for "never warn").

use serde::Deserialize;

/// devices.json `capabilities.battery`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // read by the reply parser (phase 2)
pub struct BatteryParams {
    /// Name of the read; also the "is it awake" check before every session.
    read: String,
    /// Offsets of the level in the reply, in order of preference.
    percent: Vec<usize>,
    /// Offset of the charging flag.
    charging: usize,
    /// Offset of the configured warning level.
    warning: usize,
    /// Lowest warning level that is a real value.
    warning_min: u8,
}

impl BatteryParams {
    /// Name of the battery read.
    pub fn read(&self) -> &str {
        &self.read
    }

    /// Offset of the warning level in the battery reply.
    pub fn warning(&self) -> usize {
        self.warning
    }
}
