//! The edits the Swift settings window can make, each turned into the core's `Change` by the capability that owns
//! it. Values arrive as the window holds them (names, 1-based stages, `#rrggbb`); the builders validate them.

use std::collections::HashMap;

use squire_core::api;
use squire_core::capabilities::{Change, DeviceCapabilities, Refused};
use squire_core::edit as core;
use squire_core::session::WriteResult;

use crate::{failed, CoreError};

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
    /// The settings as read back, as JSON like a read (only the fields of the edit's reads are filled); `None` when
    /// nothing was read back.
    pub after: Option<String>,
}

impl WriteOutcome {
    pub(crate) fn new(r: WriteResult) -> Result<Self, CoreError> {
        let after = r.after_settings.as_ref().map(api::settings_json).transpose()?;
        Ok(WriteOutcome {
            status: r.status,
            sent: r.sent,
            saved: r.saved,
            message: r.message,
            after: after.map(|v| v.to_string()),
        })
    }
}

/// An edit as the JSON the core's calls take.
pub(crate) fn edit_json(edit: &Edit) -> Result<String, CoreError> {
    serde_json::to_string(&core::Edit::from(edit.clone())).map_err(failed)
}

/// A lighting value as the JSON the core's calls take.
pub(crate) fn lighting_json(value: &LightingEdit) -> Result<String, CoreError> {
    serde_json::to_string(&core::LightingEdit::from(value.clone())).map_err(failed)
}

/// A lighting value from the core's JSON.
pub(crate) fn lighting_from_json(json: &str) -> Result<LightingEdit, CoreError> {
    let l: core::LightingEdit = serde_json::from_str(json).map_err(failed)?;
    Ok(LightingEdit {
        effect: l.effect,
        brightness: l.brightness,
        color: l.color,
        speed: l.speed,
        gradient: l.gradient,
        direction: l.direction,
        thickness: l.thickness,
        mode: l.mode,
        color2: l.color2,
        background: l.background,
    })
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
    /// One light zone of a controller (`zone` all: every zone); `speed` `None` = the model's default, `direction`
    /// only for an effect with one.
    PadLight {
        zone: String,
        effect: String,
        brightness: i64,
        color: String,
        speed: Option<String>,
        direction: Option<String>,
    },
    /// A controller's vibration: motor name -> strength in %, the motors changed.
    PadVibration {
        levels: HashMap<String, i64>,
    },
}

impl Edit {
    /// The core's description of this edit for a model with `caps`: packets, reads, read-back check.
    pub(crate) fn change(&self, caps: &DeviceCapabilities) -> Result<Change, Refused> {
        core::Edit::from(self.clone()).change(caps)
    }
}

impl From<LightingEdit> for core::LightingEdit {
    fn from(l: LightingEdit) -> Self {
        core::LightingEdit {
            effect: l.effect,
            brightness: l.brightness,
            color: l.color,
            speed: l.speed,
            gradient: l.gradient,
            direction: l.direction,
            thickness: l.thickness,
            mode: l.mode,
            color2: l.color2,
            background: l.background,
        }
    }
}

/// The Swift side's edit is the core's, field for field (squire_core::edit holds the mapping to capabilities).
impl From<Edit> for core::Edit {
    fn from(edit: Edit) -> Self {
        match edit {
            Edit::Led {
                zone,
                mode,
                brightness,
                color,
            } => core::Edit::Led {
                zone,
                mode,
                brightness,
                color,
            },
            Edit::Power {
                off_minutes,
                low_warning,
            } => core::Edit::Power {
                off_minutes,
                low_warning,
            },
            Edit::AngleSnapping { on } => core::Edit::AngleSnapping { on },
            Edit::AngleTuning { degrees } => core::Edit::AngleTuning { degrees },
            Edit::Liftoff { liftoff } => core::Edit::Liftoff { liftoff },
            Edit::Surface { id } => core::Edit::Surface { id },
            Edit::Polling { hz } => core::Edit::Polling { hz },
            Edit::Dpi { stage, dpi, color } => core::Edit::Dpi { stage, dpi, color },
            Edit::ActiveStage { stage } => core::Edit::ActiveStage { stage },
            Edit::StageCount { count } => core::Edit::StageCount { count },
            Edit::KbSleep { minutes } => core::Edit::KbSleep { minutes },
            Edit::KbWarning { percent } => core::Edit::KbWarning { percent },
            Edit::KbLighting { light } => core::Edit::KbLighting { light: light.into() },
            Edit::KbKeys { colours } => core::Edit::KbKeys {
                colours: colours.into_iter().collect(),
            },
            Edit::PadLight {
                zone,
                effect,
                brightness,
                color,
                speed,
                direction,
            } => core::Edit::PadLight {
                zone,
                effect,
                brightness,
                color,
                speed,
                direction,
            },
            Edit::PadVibration { levels } => core::Edit::PadVibration {
                levels: levels.into_iter().collect(),
            },
        }
    }
}
