//! The edits the Swift settings window can make, each turned into the core's `Change` by the capability that owns
//! it. Values arrive as the window holds them (names, 1-based stages, `#rrggbb`); the builders validate them.

use std::collections::HashMap;

use squire_core::capabilities::kb_lighting::LightingOptions;
use squire_core::capabilities::{Change, DeviceCapabilities, Refused};
use squire_core::session::WriteResult;
use squire_core::settings::Settings;

use crate::settings::{KeyboardSettingsReading, MouseSettingsReading};

/// What a write did.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct WriteOutcome {
    /// ok | mismatch | asleep | no-response | no-access | not-found | error.
    pub status: String,
    /// Every packet sent, as hex with the report ID.
    pub sent: Vec<String>,
    /// The save was sent and echoed.
    pub saved: bool,
    /// What went wrong, or a remark.
    pub message: String,
    /// A mouse's settings as read back (only the fields of the edit's reads are filled).
    pub mouse_after: Option<MouseSettingsReading>,
    /// A keyboard's settings as read back (only the fields of the edit's reads are filled).
    pub keyboard_after: Option<KeyboardSettingsReading>,
}

impl From<WriteResult> for WriteOutcome {
    fn from(r: WriteResult) -> Self {
        let (mouse_after, keyboard_after) = match r.after_settings {
            Some(Settings::Mouse(m)) => (Some(m.into()), None),
            Some(Settings::Keyboard(k)) => (None, Some(k.into())),
            None => (None, None),
        };
        WriteOutcome {
            status: r.status,
            sent: r.sent,
            saved: r.saved,
            message: r.message,
            mouse_after,
            keyboard_after,
        }
    }
}

/// A keyboard lighting edit, the fields of the remembered lighting file. A field the effect does not use is `None`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LightingEdit {
    /// Effect name, or "off".
    pub effect: String,
    /// In %.
    pub brightness: i64,
    /// `#rrggbb`.
    pub color: Option<String>,
    pub speed: Option<String>,
    /// A preset name or `POS:RRGGBB,...`.
    pub gradient: Option<String>,
    pub direction: Option<String>,
    pub thickness: Option<String>,
    /// single / double / random, or scale / random.
    pub mode: Option<String>,
    pub color2: Option<String>,
    /// `None` = off.
    pub background: Option<String>,
}

/// One edit of a mouse or keyboard setting.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Edit {
    /// One LED zone: mode name, brightness in %, `#rrggbb`.
    Led {
        zone: String,
        mode: String,
        brightness: i64,
        color: String,
    },
    /// Power-off after `off_minutes` (`None` = never) and the low-battery warning in %, always both.
    Power {
        off_minutes: Option<i64>,
        low_warning: i64,
    },
    AngleSnapping {
        on: bool,
    },
    /// In degrees.
    AngleTuning {
        degrees: i64,
    },
    /// low | high; keeps the surface.
    Liftoff {
        liftoff: String,
    },
    /// A preset surface id, or the model's "no surface" id; keeps the lift-off.
    Surface {
        id: i64,
    },
    Polling {
        hz: i64,
    },
    /// One stage (1-based), X and Y alike; without `color` the stage keeps the one read just before.
    Dpi {
        stage: i64,
        dpi: i64,
        color: Option<String>,
    },
    /// 1-based.
    ActiveStage {
        stage: i64,
    },
    StageCount {
        count: i64,
    },
    /// Minutes until sleep; `None` = never.
    KbSleep {
        minutes: Option<i64>,
    },
    /// In %; 0 = never.
    KbWarning {
        percent: i64,
    },
    KbLighting {
        light: LightingEdit,
    },
    /// Key id -> `#rrggbb`; held in RAM only, never saved.
    KbKeys {
        colours: HashMap<u8, String>,
    },
}

fn missing(what: &str) -> Refused {
    Refused(format!("this model has no {what}"))
}

impl Edit {
    /// The core's description of this edit for a model with `caps`: packets, reads, read-back check.
    pub(crate) fn change(&self, caps: &DeviceCapabilities) -> Result<Change, Refused> {
        match self {
            Edit::Led {
                zone,
                mode,
                brightness,
                color,
            } => caps
                .led_zones()
                .ok_or_else(|| missing("LED zones"))?
                .change(zone, mode, *brightness, color),
            Edit::Power {
                off_minutes,
                low_warning,
            } => caps
                .power()
                .ok_or_else(|| missing("power settings"))?
                .change(*off_minutes, *low_warning),
            Edit::AngleSnapping { on } => caps
                .sensor()
                .ok_or_else(|| missing("sensor settings"))?
                .snapping_change(*on),
            Edit::AngleTuning { degrees } => caps
                .sensor()
                .ok_or_else(|| missing("sensor settings"))?
                .tuning_change(*degrees),
            Edit::Liftoff { liftoff } => caps
                .surface()
                .ok_or_else(|| missing("surface settings"))?
                .liftoff_change(liftoff),
            Edit::Surface { id } => caps
                .surface()
                .ok_or_else(|| missing("surface settings"))?
                .surface_change(*id),
            Edit::Polling { hz } => caps.polling().ok_or_else(|| missing("polling rate"))?.change(*hz),
            Edit::Dpi { stage, dpi, color } => {
                caps.dpi()
                    .ok_or_else(|| missing("DPI settings"))?
                    .change(*stage, *dpi, color.as_deref())
            }
            Edit::ActiveStage { stage } => caps
                .dpi()
                .ok_or_else(|| missing("DPI settings"))?
                .active_stage_change(*stage),
            Edit::StageCount { count } => caps
                .dpi()
                .ok_or_else(|| missing("DPI settings"))?
                .stage_count_change(*count),
            Edit::KbSleep { minutes } => caps
                .kb_sleep()
                .ok_or_else(|| missing("sleep setting"))?
                .change(*minutes),
            Edit::KbWarning { percent } => caps
                .kb_warning()
                .ok_or_else(|| missing("warning setting"))?
                .change(*percent),
            Edit::KbLighting { light } => {
                let lighting = caps.kb_lighting().ok_or_else(|| missing("lighting"))?;
                let options = LightingOptions {
                    color: light.color.clone(),
                    speed: light.speed.clone(),
                    gradient: light.gradient.clone(),
                    direction: light.direction.clone(),
                    thickness: light.thickness.clone(),
                    mode: light.mode.clone(),
                    color2: light.color2.clone(),
                    background: light.background.clone(),
                };
                lighting.change(&lighting.value(&light.effect, light.brightness, &options)?)
            }
            Edit::KbKeys { colours } => {
                let per_key = caps.per_key().ok_or_else(|| missing("per-key colours"))?;
                let mut ids: Vec<&u8> = colours.keys().collect();
                ids.sort();
                let spec: Vec<String> = ids
                    .into_iter()
                    .map(|id| format!("{id:02x}={}", colours[id].trim_start_matches('#')))
                    .collect();
                Ok(per_key.change(&per_key.keys_value(&spec.join(","))?))
            }
        }
    }
}
