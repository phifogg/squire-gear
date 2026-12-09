//! Per-key colours of a keyboard ("direct mode"): `<prefix> <n> 00` + n x `<key id> <r g b>`.
//!
//! The device does not echo it: it answers with the command's `reply` bytes followed by `<n> 00`, and each packet
//! must be acknowledged before the next. At most `per_packet` keys per packet (one more would not fit the
//! receiver's 64-byte report). A key id is column * 8 + row; only ids inside the columns and rows devices.json gives
//! are accepted. Nothing can be read back and it is never saved.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::{one_prefix, Capability, MinMax, Refused};
use crate::hex;
use crate::registry::Device;

/// devices.json `capabilities.per_key`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)] // layouts are used by the builders (phase 2)
pub struct PerKeyParams {
    write: String,
    per_packet: u8,
    columns: u8,
    rows: MinMax<u8>,
    /// Key ids row by row as the settings windows draw them, per layout name (iso, ansi).
    layouts: BTreeMap<String, Vec<Vec<KeyId>>>,
}

/// A key id written as "hh".
#[derive(Debug, Clone, Copy, Deserialize)]
#[allow(dead_code)] // used by the builders (phase 2)
struct KeyId(#[serde(deserialize_with = "hex::de_byte")] u8);

/// The per-key capability of one keyboard model.
pub struct PerKey {
    prefixes: Vec<Vec<u8>>,
    per_packet: u8,
    /// The acknowledgement's first bytes.
    ack: Vec<u8>,
    keys: Vec<u8>,
}

impl PerKey {
    /// Builds the capability from its parameters and the device's commands.
    pub fn new(params: &PerKeyParams, device: &Device) -> Result<Self, Refused> {
        let ack = device
            .command(&params.write)
            .and_then(|c| c.reply())
            .ok_or_else(|| Refused(format!("per_key: command {:?} has no reply", params.write)))?
            .to_vec();
        let rows = params.rows;
        let keys = (0..params.columns)
            .flat_map(|column| (rows.min..=rows.max).map(move |row| column * 8 + row))
            .collect();
        Ok(PerKey {
            prefixes: vec![one_prefix(device, &params.write)?],
            per_packet: params.per_packet,
            ack,
            keys,
        })
    }
}

impl Capability for PerKey {
    fn name(&self) -> &'static str {
        "per_key"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        let [_, _, n, 0x00, keys @ ..] = command else {
            return false;
        };
        (1..=self.per_packet).contains(n)
            && keys.len() == 4 * usize::from(*n)
            && keys.chunks(4).all(|key| self.keys.contains(&key[0]))
    }

    fn reply_expected(&self, command: &[u8]) -> Option<Vec<u8>> {
        // the acknowledgement repeats the count and the byte after it
        if command.len() >= 4 && command[..2] == self.prefixes[0][..] {
            Some([&self.ack[..], &command[2..4]].concat())
        } else {
            None
        }
    }
}
