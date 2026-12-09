//! Per-key colours of a keyboard ("direct mode"): `<prefix> <n> 00` + n x `<key id> <r g b>`.
//!
//! The device does not echo it: it answers with the command's `reply` bytes followed by `<n> 00`, and each packet
//! must be acknowledged before the next. At most `per_packet` keys per packet (one more would not fit the
//! receiver's 64-byte report). A key id is column * 8 + row; only ids inside the columns and rows devices.json gives
//! are accepted. Nothing can be read back and it is never saved.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{of_keyboard, one_prefix, truthy, Capability, Change, MinMax, Refused};
use crate::hex;
use crate::registry::Device;
use crate::text;

/// devices.json `capabilities.per_key`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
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
struct KeyId(#[serde(deserialize_with = "hex::de_byte")] u8);

/// Key id -> colour.
pub type KeyColours = BTreeMap<u8, [u8; 3]>;

/// The per-key capability of one keyboard model.
pub struct PerKey {
    prefixes: Vec<Vec<u8>>,
    per_packet: u8,
    /// The acknowledgement's first bytes.
    ack: Vec<u8>,
    keys: Vec<u8>,
    layouts: BTreeMap<String, Vec<Vec<KeyId>>>,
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
            layouts: params.layouts.clone(),
        })
    }

    /// Every key id of the matrix, column by column.
    pub fn keys(&self) -> &[u8] {
        &self.keys
    }

    /// Every key id of the layout once, in drawing order (ISO unless the keyboard reported ANSI).
    pub fn key_ids(&self, iso: Option<bool>) -> Vec<u8> {
        let name = if iso == Some(false) { "ansi" } else { "iso" };
        let mut ids = Vec::new();
        for row in self.layouts.get(name).into_iter().flatten() {
            for key in row {
                if !ids.contains(&key.0) {
                    ids.push(key.0);
                }
            }
        }
        ids
    }

    /// Key ids drawn per row, for the settings windows.
    pub fn layout(&self, iso: Option<bool>) -> Vec<Vec<u8>> {
        let name = if iso == Some(false) { "ansi" } else { "iso" };
        self.layouts
            .get(name)
            .map(|rows| rows.iter().map(|r| r.iter().map(|k| k.0).collect()).collect())
            .unwrap_or_default()
    }

    /// "all=ff0000" or "01=ff0000,09=00ff00" (hex key ids) as key id -> colour.
    pub fn keys_value(&self, spec: &str) -> Result<KeyColours, Refused> {
        let mut keys = KeyColours::new();
        for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let Some((name, colour)) = part.split_once('=') else {
                return Err(Refused(format!("expected KEY=RRGGBB, got {}", text::quote(part))));
            };
            let rgb = text::rgb_bytes(&text::rgb(Some(colour), "colour")?);
            let ids = if name.trim().eq_ignore_ascii_case("all") {
                self.keys.iter().map(|&k| i64::from(k)).collect()
            } else {
                vec![text::hex_int(name)
                    .map(i64::from)
                    .ok_or_else(|| Refused(format!("invalid literal for int() with base 16: {}", text::quote(name))))?]
            };
            for key in ids {
                let id = u8::try_from(key).ok().filter(|k| self.keys.contains(k));
                let Some(id) = id else {
                    return Err(Refused(format!(
                        "key id {key:02x} is outside the 15 x 5 matrix (01..75)"
                    )));
                };
                keys.insert(id, rgb);
            }
        }
        if keys.is_empty() {
            return Err(Refused("no keys given".into()));
        }
        Ok(keys)
    }

    /// `<prefix> <n> 00` + n x `<id> <r g b>`, at most `per_packet` keys per packet, in key id order.
    pub fn packets(&self, keys: &KeyColours) -> Vec<Vec<u8>> {
        let items: Vec<(&u8, &[u8; 3])> = keys.iter().collect();
        items
            .chunks(usize::from(self.per_packet.max(1)))
            .map(|chunk| {
                let mut command = self.prefixes[0].clone();
                command.extend([chunk.len() as u8, 0x00]);
                for (key, colour) in chunk {
                    command.push(**key);
                    command.extend(*colour);
                }
                command
            })
            .collect()
    }

    /// Nothing to read back except the effect; the profile must stay the same.
    pub fn change(&self, keys: &KeyColours) -> Change {
        Change::fixed(
            self.packets(keys),
            &["profile"],
            of_keyboard(|s| json!({"light_mode": s.light_mode, "profile": s.profile})),
            Arc::new(|after: &Value, before: &Value| {
                truthy(after) && truthy(before) && after["profile"] == before["profile"]
            }),
        )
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
