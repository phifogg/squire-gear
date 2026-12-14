//! What a device's settings reads show, as records the Swift side receives. Field names and value spellings are
//! the ones `--settings --json` prints; maps whose order matters become lists.

use std::collections::HashMap;

use squire_core::settings::{KeyboardSettings, MouseSettings};

/// One LED zone as read.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LedReading {
    /// Zone name from devices.json.
    pub zone: String,
    /// Mode name from devices.json, or `0x..` for a byte the model does not name.
    pub mode: String,
    /// In %.
    pub brightness: u8,
    /// `#rrggbb`.
    pub color: String,
}

/// A mouse's settings as read.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct MouseSettingsReading {
    pub name: String,
    /// omni | wired; empty when no route answered.
    pub connection: String,
    /// ok | asleep | no-response | no-access | error | not-found.
    pub status: String,
    /// 1-based.
    pub profile: Option<i64>,
    /// Active DPI stage, 1-based.
    pub dpi_stage: Option<u8>,
    pub dpi_stage_count: Option<u8>,
    /// DPI per stage; `None` where X and Y differ.
    pub dpi: Vec<Option<u32>>,
    /// `[x, y]` per stage.
    pub dpi_xy: Vec<Vec<u32>>,
    /// `#rrggbb` per stage.
    pub dpi_colors: Vec<String>,
    pub polling_hz: Option<u32>,
    /// The polling byte as read.
    pub polling_raw: Option<u8>,
    pub debounce_index: Option<u8>,
    pub debounce_ms: Option<u8>,
    pub angle_snapping: Option<bool>,
    /// In degrees.
    pub angle_tuning: Option<i32>,
    /// low | high, or `0x..`.
    pub liftoff: Option<String>,
    /// The model's "no surface" id when none is set.
    pub surface_id: Option<u8>,
    /// The surface's parameter bytes as spaced hex; `None` without a surface.
    pub surface_params: Option<String>,
    /// In the order read.
    pub leds: Vec<LedReading>,
    /// `None` with status ok = never.
    pub power_off_minutes: Option<u8>,
    /// In %.
    pub low_warning: Option<u8>,
    /// `MM.mm.bb`.
    pub firmware: Option<String>,
    /// Receiver route only.
    pub receiver_firmware: Option<String>,
    /// Read name -> reply hex from the echoed command on, or the status of a read that failed.
    pub raw: HashMap<String, String>,
}

/// A keyboard's settings as read.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeyboardSettingsReading {
    pub name: String,
    /// omni | wired; empty when no route answered.
    pub connection: String,
    /// ok | asleep | no-response | no-access | error | not-found.
    pub status: String,
    /// 1-based.
    pub profile: Option<i64>,
    /// The effect running now, or `0x..`.
    pub light_mode: Option<String>,
    pub layout_id: Option<u8>,
    /// `None` for an id devices.json does not name.
    pub layout: Option<String>,
    pub iso: Option<bool>,
    /// `None` = never.
    pub sleep_minutes: Option<u8>,
    /// In %; 0 = never warn.
    pub low_warning: Option<u8>,
    /// `MM.mm.bb`.
    pub firmware: Option<String>,
    /// Receiver route only.
    pub receiver_firmware: Option<String>,
    /// Read name -> reply hex from the echoed command on, or the status of a read that failed.
    pub raw: HashMap<String, String>,
}

impl From<MouseSettings> for MouseSettingsReading {
    fn from(s: MouseSettings) -> Self {
        MouseSettingsReading {
            name: s.name,
            connection: s.connection,
            status: s.status,
            profile: s.profile,
            dpi_stage: s.dpi_stage,
            dpi_stage_count: s.dpi_stage_count,
            dpi: s.dpi,
            dpi_xy: s.dpi_xy.into_iter().map(Vec::from).collect(),
            dpi_colors: s.dpi_colors,
            polling_hz: s.polling_hz,
            polling_raw: s.polling_raw,
            debounce_index: s.debounce_index,
            debounce_ms: s.debounce_ms,
            angle_snapping: s.angle_snapping,
            angle_tuning: s.angle_tuning,
            liftoff: s.liftoff,
            surface_id: s.surface_id,
            surface_params: s.surface_params,
            leds: s
                .leds
                .into_iter()
                .map(|(zone, led)| LedReading {
                    zone,
                    mode: led.mode,
                    brightness: led.brightness,
                    color: led.color,
                })
                .collect(),
            power_off_minutes: s.power_off_minutes,
            low_warning: s.low_warning,
            firmware: s.firmware,
            receiver_firmware: s.receiver_firmware,
            raw: s.raw.into_iter().collect(),
        }
    }
}

impl From<KeyboardSettings> for KeyboardSettingsReading {
    fn from(s: KeyboardSettings) -> Self {
        KeyboardSettingsReading {
            name: s.name,
            connection: s.connection,
            status: s.status,
            profile: s.profile,
            light_mode: s.light_mode,
            layout_id: s.layout_id,
            layout: s.layout,
            iso: s.iso,
            sleep_minutes: s.sleep_minutes,
            low_warning: s.low_warning,
            firmware: s.firmware,
            receiver_firmware: s.receiver_firmware,
            raw: s.raw.into_iter().collect(),
        }
    }
}
