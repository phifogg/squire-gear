//! Power capability: a device's auto power-off (sleep) delay and low-battery warning level.
//!
//! The write is the prefix and then devices.json's `layout`: the mice' `00 00 <power-off code> 00 <warning %>`
//! (the default), the Raikiri II's `00 00 <sleep code> <warning %> <full-charge light>`. It carries both values and
//! has no "leave unchanged" marker, so every write sets both: the caller passes the current value of the one it
//! keeps. A `keep` byte (the controller's full-charge light) is sent as the read just before showed it. Both values
//! are read back from the reply of the read named in devices.json (the battery read); the warning offset is the
//! battery capability's, so one number in devices.json cannot get out of step with another. A mouse's values land
//! in its settings as `power_off_minutes`, a controller's (keyboard-shaped settings) as `sleep_minutes`.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{Capability, Change, Confirmed, Extract, Refused};
use crate::hex;
use crate::registry::Device;
use crate::settings::Settings;
use crate::text;

/// devices.json `capabilities.power`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerParams {
    write: String,
    read: String,
    /// Position of the power-off code in the `read` reply.
    offset: usize,
    power_off: Vec<Delay>,
    warning_levels: Vec<u8>,
    /// The write after its prefix, one entry per byte: a hex byte, `delay`, `warning` or `keep`. Default: the mice'
    /// `00 00 delay 00 warning`.
    #[serde(default)]
    layout: Option<Vec<String>>,
    /// The byte of the `read` reply that `keep` sends unchanged, and the values it may have.
    #[serde(default)]
    keep: Option<Keep>,
    /// The save command's name, for a model whose other capabilities name none (the Raikiri II's `52 01`).
    #[serde(default)]
    save: Option<String>,
}

impl PowerParams {
    /// The save command's name, if this capability names the model's save.
    pub(crate) fn save(&self) -> Option<&str> {
        self.save.as_deref()
    }
}

/// A byte the write carries as read.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keep {
    /// Its key in the change's values (`full_charge_light`).
    name: String,
    offset: usize,
    #[serde(deserialize_with = "hex::de_bytes")]
    values: Vec<u8>,
}

/// One delay with its code; `"minutes": null` = never.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Delay {
    pub(crate) minutes: Option<u8>,
    #[serde(deserialize_with = "hex::de_byte")]
    pub(crate) value: u8,
}

/// The code of a delay (`None` = never) among `delays`.
pub(crate) fn code_of(delays: &[Delay], minutes: Option<i64>) -> Option<u8> {
    delays
        .iter()
        .find(|d| d.minutes.map(i64::from) == minutes)
        .map(|d| d.value)
}

/// The delay a code stands for: `Some(None)` = never, `None` = a code the model does not define.
pub(crate) fn delay_of(delays: &[Delay], code: u8) -> Option<Option<u8>> {
    delays.iter().find(|d| d.value == code).map(|d| d.minutes)
}

/// One byte of the write after its prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Byte(u8),
    Delay,
    Warning,
    Keep,
}

/// The layout as slots: one delay and one warning, a `keep` exactly when the parameters name its byte.
fn slots(params: &PowerParams) -> Result<Vec<Slot>, Refused> {
    let refused = |why: &str| Refused(format!("power: {why}"));
    let slots = match &params.layout {
        None => vec![Slot::Byte(0), Slot::Byte(0), Slot::Delay, Slot::Byte(0), Slot::Warning],
        Some(layout) => layout
            .iter()
            .map(|entry| match entry.as_str() {
                "delay" => Ok(Slot::Delay),
                "warning" => Ok(Slot::Warning),
                "keep" => Ok(Slot::Keep),
                other => hex::byte(other)
                    .map(Slot::Byte)
                    .ok_or_else(|| refused(&format!("layout entry {other:?} is no byte, delay, warning or keep"))),
            })
            .collect::<Result<_, _>>()?,
    };
    let count = |slot: Slot| slots.iter().filter(|s| **s == slot).count();
    if count(Slot::Delay) != 1 || count(Slot::Warning) != 1 {
        return Err(refused("the layout needs one delay and one warning"));
    }
    if count(Slot::Keep) != usize::from(params.keep.is_some()) {
        return Err(refused("a layout keeps one byte exactly when `keep` names it"));
    }
    Ok(slots)
}

/// The power capability of one model.
pub struct Power {
    prefixes: Vec<Vec<u8>>,
    read: String,
    offset: usize,
    warning_offset: usize,
    delays: Vec<Delay>,
    warning_levels: Vec<u8>,
    slots: Vec<Slot>,
    keep: Option<Keep>,
    /// The save command, when this capability names the model's save.
    save: Option<Vec<u8>>,
    confirmed: Confirmed,
}

impl Power {
    /// Builds the capability; `warning_offset` is the battery capability's `warning` position.
    pub(crate) fn new(
        params: &PowerParams,
        device: &Device,
        warning_offset: usize,
        confirmed: Confirmed,
    ) -> Result<Self, Refused> {
        let save = params
            .save
            .as_deref()
            .map(|name| super::one_prefix(device, name))
            .transpose()?;
        let mut prefixes = vec![super::one_prefix(device, &params.write)?];
        prefixes.extend(save.clone());
        Ok(Power {
            prefixes,
            read: params.read.clone(),
            offset: params.offset,
            warning_offset,
            delays: params.power_off.clone(),
            warning_levels: params.warning_levels.clone(),
            slots: slots(params)?,
            keep: params.keep.clone(),
            save,
            confirmed,
        })
    }

    /// The minutes the model offers (`None` = never), in devices.json's order.
    pub fn power_off_minutes(&self) -> Vec<Option<u8>> {
        self.delays.iter().map(|d| d.minutes).collect()
    }

    /// The warning levels the model offers, in %.
    pub fn warning_levels(&self) -> &[u8] {
        &self.warning_levels
    }

    /// Whether `reply` (the `read`'s reply, from the echoed command on) holds a delay code and a warning level the
    /// model offers: only then can a window write both back.
    pub fn writable(&self, reply: &[u8]) -> bool {
        let code = reply.get(self.offset).copied();
        let level = reply.get(self.warning_offset).copied();
        code.is_some_and(|c| delay_of(&self.delays, c).is_some())
            && level.is_some_and(|l| self.warning_levels.contains(&l))
    }

    /// The read the values come from (`battery`).
    pub fn read(&self) -> &str {
        &self.read
    }

    /// The write for a delay (`None` = never) and a warning level; refused for values the model does not offer,
    /// and for a layout that keeps a byte (its write needs the value read: [`Power::change`]).
    pub fn command(&self, minutes: Option<i64>, low_warning: i64) -> Result<Vec<u8>, Refused> {
        if self.keep.is_some() {
            return Err(Refused(
                "power: this write carries a value read first; use the change".into(),
            ));
        }
        self.command_with(minutes, low_warning, None)
    }

    fn command_with(&self, minutes: Option<i64>, low_warning: i64, kept: Option<u8>) -> Result<Vec<u8>, Refused> {
        let code = code_of(&self.delays, minutes).ok_or_else(|| {
            Refused(format!(
                "power-off {} min is not one of 1, 2, 3, 5, 10 or never",
                text::opt(minutes)
            ))
        })?;
        let level = u8::try_from(low_warning)
            .ok()
            .filter(|l| self.warning_levels.contains(l))
            .ok_or_else(|| {
                Refused(format!(
                    "low-battery warning {low_warning} % is not one of {}",
                    text::tuple(&self.warning_levels)
                ))
            })?;
        let mut command = self.prefixes[0].clone();
        for slot in &self.slots {
            command.push(match slot {
                Slot::Byte(b) => *b,
                Slot::Delay => code,
                Slot::Warning => level,
                Slot::Keep => kept.ok_or_else(|| Refused("power: the byte to keep was not read".into()))?,
            });
        }
        self.confirmed.checked(command.clone(), self.allows(&command))
    }

    /// The edited values as a model's settings show them; with a kept byte also that byte (under its name, from
    /// the read's raw reply).
    fn extract(&self) -> Extract {
        let (read, keep) = (
            self.read.clone(),
            self.keep.as_ref().map(|k| (k.name.clone(), k.offset)),
        );
        Arc::new(move |s| match s {
            Settings::Mouse(m) => json!({"power_off_minutes": m.power_off_minutes, "low_warning": m.low_warning}),
            Settings::Keyboard(k) => {
                let mut value = json!({"sleep_minutes": k.sleep_minutes, "low_warning": k.low_warning});
                if let Some((name, offset)) = &keep {
                    let byte = s
                        .raw()
                        .get(&read)
                        .and_then(|r| hex::parse(r))
                        .and_then(|r| r.get(*offset).copied());
                    value[name.as_str()] = byte.map_or(Value::Null, |b| json!(b));
                }
                value
            }
        })
    }

    /// Set both values; the read-back must show both (and a kept byte as it was).
    pub fn change(&self, minutes: Option<i64>, low_warning: i64) -> Result<Change, Refused> {
        // the values are checked now, not only once a read gave the byte to keep
        self.command_with(minutes, low_warning, self.keep.as_ref().map(|k| k.values[0]))?;
        let delay = |key: &str| json!({key: minutes, "low_warning": low_warning});
        if self.keep.is_none() {
            let wanted = delay("power_off_minutes");
            return Ok(Change::fixed(
                vec![self.command_with(minutes, low_warning, None)?],
                &[&self.read],
                self.extract(),
                Arc::new(move |after, _| *after == wanted),
            ));
        }
        let me = self.clone_for_build();
        let wanted = delay("sleep_minutes");
        let name = self.keep.as_ref().map(|k| k.name.clone()).unwrap_or_default();
        let key = name.clone();
        Ok(Change::new(
            Arc::new(move |before: &Value| {
                let kept = before[key.as_str()]
                    .as_u64()
                    .and_then(|b| u8::try_from(b).ok())
                    .ok_or_else(|| Refused("power: the byte to keep was not read".into()))?;
                Ok(vec![me.command_with(minutes, low_warning, Some(kept))?])
            }),
            &[&self.read],
            self.extract(),
            Arc::new(move |after, before| {
                let mut w = wanted.clone();
                w[name.as_str()] = before[name.as_str()].clone();
                !before[name.as_str()].is_null() && *after == w
            }),
        ))
    }

    /// What a built write needs of the capability, owned by its closure.
    fn clone_for_build(&self) -> Power {
        Power {
            prefixes: self.prefixes.clone(),
            read: self.read.clone(),
            offset: self.offset,
            warning_offset: self.warning_offset,
            delays: self.delays.clone(),
            warning_levels: self.warning_levels.clone(),
            slots: self.slots.clone(),
            keep: self.keep.clone(),
            save: self.save.clone(),
            confirmed: self.confirmed.clone(),
        }
    }
}

impl Capability for Power {
    fn name(&self) -> &'static str {
        "power"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    fn allows(&self, command: &[u8]) -> bool {
        if self.save.as_deref() == Some(command) {
            return true;
        }
        if !command.starts_with(&self.prefixes[0]) {
            return false;
        }
        let rest = &command[self.prefixes[0].len()..];
        rest.len() == self.slots.len()
            && self.slots.iter().zip(rest).all(|(slot, byte)| match slot {
                Slot::Byte(b) => byte == b,
                Slot::Delay => delay_of(&self.delays, *byte).is_some(),
                Slot::Warning => self.warning_levels.contains(byte),
                Slot::Keep => self.keep.as_ref().is_some_and(|k| k.values.contains(byte)),
            })
    }

    fn parse(&self, s: &mut Settings, read: &str, p: &[u8]) {
        if read != self.read {
            return;
        }
        let delay = delay_of(&self.delays, p[self.offset]).flatten();
        let warning = p[self.warning_offset];
        match s {
            Settings::Mouse(m) => {
                m.power_off_minutes = delay;
                m.low_warning = (1..=100).contains(&warning).then_some(warning);
            }
            // a controller: 0 = never warn, where the model offers it
            Settings::Keyboard(k) => {
                k.sleep_minutes = delay;
                k.low_warning =
                    (warning <= 100 && (warning > 0 || self.warning_levels.contains(&0))).then_some(warning);
            }
        }
    }
}
