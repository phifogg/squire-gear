//! What a device's reads show, one struct per device kind. Each capability fills its own fields from the replies
//! of its reads; a field stays `None` (or empty) while its read is missing or holds a value the model does not
//! define. Field names are the ones `--settings --json` prints.

use indexmap::IndexMap;

use serde::{Deserialize, Serialize};

/// One LED zone as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Led {
    /// Mode name from devices.json, or `0x..` for a byte the model does not name.
    pub mode: String,
    /// Brightness in %.
    pub brightness: u8,
    /// `#rrggbb`.
    pub color: String,
}

/// One light zone of a controller as read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadLight {
    /// Effect name from devices.json, or `0x..` for a byte the model does not name.
    pub effect: String,
    /// Brightness in %.
    pub brightness: u8,
    /// `#rrggbb`.
    pub color: String,
    /// Direction name (`clockwise`, `counter-clockwise`), or `0x..`.
    pub direction: String,
    /// Random colours on.
    pub random: bool,
    /// Speed name (`slow`, `normal`, `fast`), or `0x..`.
    pub speed: String,
}

/// The mouse's settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MouseSettings {
    /// Display name of the model.
    pub name: String,
    /// The connection the reads went over (`omni`, `wired`): decides which firmware offsets apply.
    pub connection: String,
    /// ok | asleep | no-response | no-access | error | not-found.
    pub status: String,
    /// Active profile, 1-based as on the device.
    pub profile: Option<i64>,
    /// Active DPI stage, 1-based.
    pub dpi_stage: Option<u8>,
    /// Stages the DPI button cycles through.
    pub dpi_stage_count: Option<u8>,
    /// DPI per stage; `None` where the reply leaves it out (separate X / Y values).
    pub dpi: Vec<Option<u32>>,
    /// `[x, y]` per stage.
    pub dpi_xy: Vec<[u32; 2]>,
    /// `#rrggbb` per stage.
    pub dpi_colors: Vec<String>,
    /// Polling rate in Hz.
    pub polling_hz: Option<u32>,
    /// Debounce as the device stores it.
    pub debounce_index: Option<u8>,
    /// Debounce in ms, for the values whose meaning is known.
    pub debounce_ms: Option<u8>,
    /// The polling byte as read (the rate is in its low 3 bits).
    pub polling_raw: Option<u8>,
    /// Angle snapping on.
    pub angle_snapping: Option<bool>,
    /// Angle tuning in degrees.
    pub angle_tuning: Option<i32>,
    /// Lift-off name (`low`, `high`), or `0x..`.
    pub liftoff: Option<String>,
    /// Surface preset id; the model's "no surface" id when none is set.
    pub surface_id: Option<u8>,
    /// The surface's 3 parameter bytes as hex; `None` without a surface.
    pub surface_params: Option<String>,
    /// LED zone name -> what it shows.
    pub leds: IndexMap<String, Led>,
    /// LED zone name -> the speed byte as read (no effect seen on the models known).
    pub led_speed_raw: IndexMap<String, u8>,
    /// Minutes until power-off; `None` with status ok = never (or a code the model does not define).
    pub power_off_minutes: Option<u8>,
    /// Low-battery warning level in %.
    pub low_warning: Option<u8>,
    /// The mouse's own firmware, `MM.mm.bb`.
    pub firmware: Option<String>,
    /// The receiver's firmware (Omni or the model's own receiver).
    pub receiver_firmware: Option<String>,
    /// Read name -> reply hex (or the status of a read that failed), in the order read.
    pub raw: IndexMap<String, String>,
}

/// The keyboard's settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyboardSettings {
    /// Display name of the model.
    pub name: String,
    /// The connection the reads went over (`omni`, `wired`).
    pub connection: String,
    /// ok | asleep | no-response | no-access | error | not-found.
    pub status: String,
    /// Active profile, 1-based.
    pub profile: Option<i64>,
    /// How many profiles the device says it holds (a controller); `None` = not reported, and then not printed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profiles: Option<u8>,
    /// The effect the keyboard runs now (its colour cannot be read), or `0x..`.
    pub light_mode: Option<String>,
    /// Factory layout id.
    pub layout_id: Option<u8>,
    /// Layout name; `None` for an id devices.json does not name.
    pub layout: Option<String>,
    /// Whether the layout is ISO (one key more than ANSI).
    pub iso: Option<bool>,
    /// Minutes until sleep; `None` = never (or a code the model does not define).
    pub sleep_minutes: Option<u8>,
    /// Low-battery warning level in %; 0 = never warn.
    pub low_warning: Option<u8>,
    /// The keyboard's own firmware, `MM.mm.bb`.
    pub firmware: Option<String>,
    /// The receiver's firmware (Omni or the model's own receiver).
    pub receiver_firmware: Option<String>,
    /// A controller's light zones (zone name -> what it shows); empty for a keyboard, and then not printed.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub lights: IndexMap<String, PadLight>,
    /// A controller's vibration motors (motor name -> strength in %); empty for a keyboard, and then not printed.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub vibration: IndexMap<String, u8>,
    /// Read name -> reply hex (or the status of a read that failed), in the order read.
    pub raw: IndexMap<String, String>,
}

impl MouseSettings {
    /// Empty settings for a model reached over `connection`.
    pub fn new(name: &str, connection: &str) -> Self {
        MouseSettings {
            name: name.into(),
            connection: connection.into(),
            status: "ok".into(),
            profile: None,
            dpi_stage: None,
            dpi_stage_count: None,
            dpi: Vec::new(),
            dpi_xy: Vec::new(),
            dpi_colors: Vec::new(),
            polling_hz: None,
            debounce_index: None,
            debounce_ms: None,
            polling_raw: None,
            angle_snapping: None,
            angle_tuning: None,
            liftoff: None,
            surface_id: None,
            surface_params: None,
            leds: IndexMap::new(),
            led_speed_raw: IndexMap::new(),
            power_off_minutes: None,
            low_warning: None,
            firmware: None,
            receiver_firmware: None,
            raw: IndexMap::new(),
        }
    }
}

impl KeyboardSettings {
    /// Empty settings for a model reached over `connection`.
    pub fn new(name: &str, connection: &str) -> Self {
        KeyboardSettings {
            name: name.into(),
            connection: connection.into(),
            status: "ok".into(),
            profile: None,
            profiles: None,
            light_mode: None,
            layout_id: None,
            layout: None,
            iso: None,
            sleep_minutes: None,
            low_warning: None,
            firmware: None,
            receiver_firmware: None,
            lights: IndexMap::new(),
            vibration: IndexMap::new(),
            raw: IndexMap::new(),
        }
    }
}

/// The settings of one device, of whichever kind.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // one value per read: its size does not matter, boxing would only add noise
pub enum Settings {
    /// A mouse's.
    Mouse(MouseSettings),
    /// A keyboard's.
    Keyboard(KeyboardSettings),
}

impl Settings {
    /// The mouse's settings, if these are a mouse's.
    pub fn mouse(&self) -> Option<&MouseSettings> {
        match self {
            Settings::Mouse(s) => Some(s),
            Settings::Keyboard(_) => None,
        }
    }

    /// The keyboard's settings, if these are a keyboard's.
    pub fn keyboard(&self) -> Option<&KeyboardSettings> {
        match self {
            Settings::Keyboard(s) => Some(s),
            Settings::Mouse(_) => None,
        }
    }

    /// The connection the reads went over.
    pub fn connection(&self) -> &str {
        match self {
            Settings::Mouse(s) => &s.connection,
            Settings::Keyboard(s) => &s.connection,
        }
    }

    /// The fields every kind has: profile and firmware versions.
    pub(crate) fn profile_fields(&mut self) -> (&mut Option<i64>, &mut Option<String>, &mut Option<String>) {
        match self {
            Settings::Mouse(s) => (&mut s.profile, &mut s.firmware, &mut s.receiver_firmware),
            Settings::Keyboard(s) => (&mut s.profile, &mut s.firmware, &mut s.receiver_firmware),
        }
    }

    /// The settings as `--settings --json` prints them.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Settings::Mouse(s) => serde_json::to_value(s),
            Settings::Keyboard(s) => serde_json::to_value(s),
        }
        .unwrap_or_default()
    }

    /// The settings values alone, without the fields that only label them (name, connection) or hold raw replies:
    /// the shape of the golden snapshots (tests/golden/parses.json).
    pub fn values_json(&self) -> serde_json::Value {
        let mut value = self.to_json();
        if let Some(map) = value.as_object_mut() {
            for key in ["name", "connection", "raw"] {
                map.shift_remove(key);
            }
        }
        value
    }
}

/// "Low battery" for people: "20 %", "never" (0) or "–" (unknown).
pub fn warning_text(level: Option<u8>) -> String {
    match level {
        None => "–".into(),
        Some(0) => "never".into(),
        Some(l) => format!("{l} %"),
    }
}

impl Settings {
    /// Empty settings of a model's kind, read over `connection` ("" before a route answered). A gamepad has no
    /// settings of its own yet (battery level only): it shares the keyboard's, whose fields are all optional, as a
    /// battery-only keyboard does; the windows show it a status page.
    pub fn new(kind: crate::registry::Kind, name: &str, connection: &str) -> Self {
        match kind {
            crate::registry::Kind::Mouse => Settings::Mouse(MouseSettings::new(name, connection)),
            crate::registry::Kind::Keyboard | crate::registry::Kind::Gamepad => {
                Settings::Keyboard(KeyboardSettings::new(name, connection))
            }
        }
    }

    /// ok | asleep | no-response | no-access | error | not-found.
    pub fn status(&self) -> &str {
        match self {
            Settings::Mouse(s) => &s.status,
            Settings::Keyboard(s) => &s.status,
        }
    }

    /// Set the status.
    pub fn set_status(&mut self, status: &str) {
        match self {
            Settings::Mouse(s) => s.status = status.to_owned(),
            Settings::Keyboard(s) => s.status = status.to_owned(),
        }
    }

    /// Read name -> reply hex (or the status of a read that failed), for captures.
    pub fn raw(&self) -> &IndexMap<String, String> {
        match self {
            Settings::Mouse(s) => &s.raw,
            Settings::Keyboard(s) => &s.raw,
        }
    }

    /// The raw replies, to fill.
    pub fn raw_mut(&mut self) -> &mut IndexMap<String, String> {
        match self {
            Settings::Mouse(s) => &mut s.raw,
            Settings::Keyboard(s) => &mut s.raw,
        }
    }
}
