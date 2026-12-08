//! Power capability: a mouse's auto power-off delay and low-battery warning level.
//!
//! The write is `<prefix> 00 00 <power-off code> 00 <warning %>`. It carries both values and has no "leave
//! unchanged" marker, so every write sets both: the caller passes the current value of the one it keeps.
//! There is no read of its own: both values are read back from the reply of the read named in devices.json.
//! The prefix, the read, the reply offsets and the accepted codes and levels all come from the model's
//! devices.json entry, so a model with other values needs no code change.

use std::fmt;

use serde::Deserialize;

use super::{hex_byte, Capability, Change, MouseSettings, Refused};

/// How long the mouse waits before it switches itself off.
///
/// `Never` is a setting of its own; a code the model does not define leaves `MouseSettings::power_off` empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerOff {
    /// Switches off after this many idle minutes.
    Minutes(u8),
    /// Stays on.
    Never,
}

/// "5 min" / "never", for error messages and text output.
impl fmt::Display for PowerOff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PowerOff::Minutes(m) => write!(f, "{m} min"),
            PowerOff::Never => f.write_str("never"),
        }
    }
}

/// A power edit: its read-back compares the delay and the warning level.
pub type PowerChange = Change<(Option<PowerOff>, Option<u8>)>;

/// devices.json `capabilities.power`; an unknown key is an error when the file is loaded.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerParams {
    write: String,
    read: String,
    /// Position of the power-off code in the `read` reply.
    offset: usize,
    power_off: Vec<PowerOffParam>,
    warning_levels: Vec<u8>,
}

impl PowerParams {
    /// Name of the write command, for the registry to look up its prefixes before `Power::new`.
    pub fn write(&self) -> &str {
        &self.write
    }
}

/// One `power_off` entry; `"minutes": null` = never.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerOffParam {
    minutes: Option<u8>,
    value: String,
}

/// The power capability of one model, ready to build, check and parse packets.
pub struct Power {
    /// The write command's prefix. A list because the `Capability` trait hands out every prefix a capability
    /// answers for; power has exactly one.
    prefixes: Vec<Vec<u8>>,
    /// Name of the read that shows the values.
    read: String,
    /// Position of the power-off code in that read's reply.
    offset: usize,
    /// Position of the warning level in that reply. Taken from the battery capability, not from the power
    /// parameters: the battery reading shows the warning level too, and one number in devices.json cannot get out
    /// of step with another.
    warning_offset: usize,
    /// Each accepted delay with its byte. Looked up in both directions: delay -> byte when building a write,
    /// byte -> delay when parsing a reply. A handful of entries, so a list is simpler than two maps.
    codes: Vec<(PowerOff, u8)>,
    /// Accepted warning levels in %.
    warning_levels: Vec<u8>,
}

impl Power {
    /// Builds the capability from its devices.json parameters.
    ///
    /// `write_prefixes` are the prefixes of the `write` command as the registry lists them; `warning_offset` is
    /// the battery capability's `warning` position. Fails if devices.json gives more than one prefix (the builder
    /// would not know which one to send) or a code that is not a hex byte.
    pub fn new(params: PowerParams, write_prefixes: Vec<Vec<u8>>, warning_offset: usize) -> Result<Self, Refused> {
        if write_prefixes.len() != 1 {
            return Err(Refused(format!(
                "power: expected one write prefix, got {}",
                write_prefixes.len()
            )));
        }
        let codes: Vec<(PowerOff, u8)> = params
            .power_off
            .iter()
            .map(|p| {
                // `minutes: null` in the file means never
                let delay = p.minutes.map_or(PowerOff::Never, PowerOff::Minutes);
                Ok((delay, hex_byte(&p.value)?))
            })
            .collect::<Result<_, Refused>>()?;
        Ok(Power {
            prefixes: write_prefixes,
            read: params.read,
            offset: params.offset,
            warning_offset,
            codes,
            warning_levels: params.warning_levels,
        })
    }

    /// The byte for a delay, or `None` if this model does not offer it.
    fn code_of(&self, delay: PowerOff) -> Option<u8> {
        self.codes.iter().find(|(d, _)| *d == delay).map(|&(_, code)| code)
    }

    /// The delay a byte stands for, or `None` for a byte this model does not define.
    fn delay_of(&self, code: u8) -> Option<PowerOff> {
        self.codes.iter().find(|(_, c)| *c == code).map(|&(delay, _)| delay)
    }

    /// The write for a delay and a warning level.
    ///
    /// Refuses a delay or level the model does not offer, so no value outside devices.json is ever sent. The
    /// device-wide check (the prefix is marked confirmed, and the bytes pass `allows()` below) wraps every builder
    /// in `DeviceCapabilities`, one level up: a capability keeps no pointer back to its owner.
    pub fn command(&self, power_off: PowerOff, low_warning: u8) -> Result<Vec<u8>, Refused> {
        let code = self.code_of(power_off).ok_or_else(|| {
            let offered: Vec<String> = self.codes.iter().map(|(delay, _)| delay.to_string()).collect();
            Refused(format!("power-off {power_off} is not one of {}", offered.join(", ")))
        })?;
        if !self.warning_levels.contains(&low_warning) {
            return Err(Refused(format!(
                "low-battery warning {low_warning} % is not one of {:?}",
                self.warning_levels
            )));
        }
        let mut command = self.prefixes[0].clone();
        // [2..3] and [5] stay zero; [4] the delay, [6] the warning level
        command.extend([0x00, 0x00, code, 0x00, low_warning]);
        Ok(command)
    }

    /// One edit for the settings window and the CLI: the packet to send, the read that shows the result, and
    /// what that read must show afterwards. Apply counts the edit only if the reply then has both new values.
    pub fn change(&self, power_off: PowerOff, low_warning: u8) -> Result<PowerChange, Refused> {
        Ok(Change {
            commands: vec![self.command(power_off, low_warning)?],
            reads: vec![self.read.clone()],
            extract: |s| (s.power_off, s.low_warning),
            wanted: (Some(power_off), Some(low_warning)),
        })
    }
}

impl Capability for Power {
    fn name(&self) -> &'static str {
        "power"
    }

    fn prefixes(&self) -> &[Vec<u8>] {
        &self.prefixes
    }

    /// The byte check of the allowlist: a write with this prefix is sent only if it has exactly this layout and
    /// both values are ones devices.json lists. It is checked again on the finished packet, so a bug in a builder
    /// cannot slip a different byte through.
    fn allows(&self, command: &[u8]) -> bool {
        match command {
            // prefix (2 bytes, checked by the owner), 00 00, code, 00, warning: 7 bytes, nothing more
            [_, _, 0x00, 0x00, code, 0x00, warning] => {
                self.delay_of(*code).is_some() && self.warning_levels.contains(warning)
            }
            _ => false,
        }
    }

    /// Fills `power_off` and `low_warning` from the reply of the power read; other replies are ignored.
    ///
    /// A reply too short for an offset leaves that field empty. A warning outside 1..=100 is not a level, so it
    /// stays empty too.
    fn parse(&self, s: &mut MouseSettings, read: &str, payload: &[u8]) {
        if read == self.read {
            s.power_off = payload.get(self.offset).and_then(|&code| self.delay_of(code));
            s.low_warning = payload
                .get(self.warning_offset)
                .copied()
                .filter(|w| (1..=100).contains(w));
        }
    }
}

/// Each test builds the capability from the real devices.json and checks it against the captures in
/// protocol.json, so the files and the code are tested together.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    // The shared files at the repo root, read at compile time: a change to them rebuilds the tests.
    const DEVICES: &str = include_str!("../../../../../devices.json");
    const PROTOCOL: &str = include_str!("../../../../../protocol.json");

    /// "51 37 00" -> [0x51, 0x37, 0x00]: the way bytes are written in protocol.json.
    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace()
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect()
    }

    /// The Keris' power capability, built the way the registry will build it.
    fn keris() -> Power {
        let file: Value = serde_json::from_str(DEVICES).unwrap();
        let device = file["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["id"] == "keris-ii-origin")
            .unwrap();
        let caps = &device["capabilities"];
        let params: PowerParams = serde_json::from_value(caps["power"].clone()).unwrap();
        let write = device["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == params.write())
            .unwrap();
        let prefixes = write["prefixes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| hex(p.as_str().unwrap()))
            .collect();
        let warning = caps["battery"]["warning"].as_u64().unwrap() as usize;
        Power::new(params, prefixes, warning).unwrap()
    }

    /// Parses a reply that is all zeros except the given (position, byte) pairs.
    fn parse(payload: &[(usize, u8)]) -> MouseSettings {
        let mut bytes = vec![0u8; 16];
        for &(i, v) in payload {
            bytes[i] = v;
        }
        let mut s = MouseSettings::default();
        keris().parse(&mut s, "battery", &bytes);
        s
    }

    /// The exact bytes for a normal delay, "never" and the lowest values.
    #[test]
    fn exact_bytes() {
        let p = keris();
        assert_eq!(
            p.command(PowerOff::Minutes(5), 20).unwrap(),
            hex("51 37 00 00 03 00 14")
        );
        assert_eq!(p.command(PowerOff::Never, 50).unwrap(), hex("51 37 00 00 ff 00 32"));
        assert_eq!(
            p.command(PowerOff::Minutes(1), 10).unwrap(),
            hex("51 37 00 00 00 00 0a")
        );
    }

    /// Values the model does not offer never become a packet.
    #[test]
    fn invalid_values_are_refused() {
        let p = keris();
        for (delay, warning) in [
            (PowerOff::Minutes(4), 20), // no code for 4 min
            (PowerOff::Minutes(0), 20), // 0 min is not "never"
            (PowerOff::Minutes(5), 25), // not a listed level
            (PowerOff::Minutes(5), 0),  // 0 % is not a level
            (PowerOff::Minutes(5), 60), // above the highest level
        ] {
            assert!(p.command(delay, warning).is_err(), "{delay} / {warning} %");
        }
    }

    /// The allowlist's byte check takes a valid packet and refuses near misses.
    #[test]
    fn byte_check() {
        let p = keris();
        assert!(p.allows(&hex("51 37 00 00 02 00 14")));
        assert!(
            !p.allows(&hex("51 37 00 00 05 00 14")),
            "power-off code 5 does not exist"
        );
        assert!(!p.allows(&hex("51 37 00 01 03 00 14")), "reserved byte set");
        assert!(!p.allows(&hex("51 37 00 00 03 00")), "cut short");
    }

    /// A known code gives its delay, the never code gives `Never`, an unknown code stays empty.
    #[test]
    fn parse_reply() {
        let s = parse(&[(4, 80), (5, 2), (6, 20)]);
        assert_eq!((s.power_off, s.low_warning), (Some(PowerOff::Minutes(3)), Some(20)));
        assert_eq!(parse(&[(4, 80), (5, 0xff), (6, 20)]).power_off, Some(PowerOff::Never));
        assert_eq!(parse(&[(4, 80), (5, 0x07), (6, 20)]).power_off, None, "unknown code");
    }

    /// A real reply and a real write from protocol.json.
    #[test]
    fn real_captures() {
        let data: Value = serde_json::from_str(PROTOCOL).unwrap();
        // a reply via the Omni; [1..] drops the report ID, so the payload starts at the echo
        let vector = data["vectors"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["device"] == "mouse" && v["report_id"] == 3)
            .unwrap();
        let mut s = MouseSettings::default();
        keris().parse(&mut s, "battery", &hex(vector["reply"].as_str().unwrap())[1..]);
        assert_eq!((s.power_off, s.low_warning), (Some(PowerOff::Minutes(3)), Some(20)));
        // a confirmed write; the packet there starts with the report ID
        let write = data["mouse_writes"]["settings_writes"]["writes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["function"] == "power_command")
            .unwrap();
        assert_eq!(
            keris().command(PowerOff::Minutes(5), 30).unwrap(),
            hex(write["packet"].as_str().unwrap())[1..]
        );
    }

    /// A change counts only if the read-back shows both new values.
    #[test]
    fn change_reads_back() {
        let change = keris().change(PowerOff::Minutes(10), 30).unwrap();
        assert_eq!(change.reads, ["battery"]);
        let mut after = MouseSettings {
            power_off: Some(PowerOff::Minutes(10)),
            low_warning: Some(30),
        };
        assert!(change.matches(&after));
        after.low_warning = Some(20); // the warning did not change: the write did not land
        assert!(!change.matches(&after));
    }
}
