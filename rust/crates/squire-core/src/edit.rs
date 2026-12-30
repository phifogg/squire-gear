//! The edits a settings window makes, one per kind of write, each turned into a [`Change`] by the capability that
//! owns it. Values arrive as a window holds them (names, 1-based stages, `#rrggbb`); the builders validate them.
//!
//! Shared by both windows: squire-ffi (the Mac app) converts its uniffi `Edit` into this one, squire-gtk (the Linux
//! window) builds it directly; as JSON it reads `{"kind": "led", "zone": "logo", ...}` (planned packets, tests).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::capabilities::kb_lighting::LightingOptions;
use crate::capabilities::{Change, DeviceCapabilities, Refused};

/// A keyboard lighting edit: the fields of the remembered lighting file. A field
/// the effect does not use is `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LightingEdit {
    /// Effect name, or "off".
    pub effect: String,
    /// In %.
    pub brightness: i64,
    /// `#rrggbb`.
    #[serde(default)]
    pub color: Option<String>,
    /// A speed name of the effect.
    #[serde(default)]
    pub speed: Option<String>,
    /// A preset name or `POS:RRGGBB,...`.
    #[serde(default)]
    pub gradient: Option<String>,
    /// A direction name.
    #[serde(default)]
    pub direction: Option<String>,
    /// A thickness name.
    #[serde(default)]
    pub thickness: Option<String>,
    /// single / double / random, or scale / random.
    #[serde(default)]
    pub mode: Option<String>,
    /// Second colour.
    #[serde(default)]
    pub color2: Option<String>,
    /// Background colour; `None` = off.
    #[serde(default)]
    pub background: Option<String>,
}

/// One edit of a mouse or keyboard setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Edit {
    /// One LED zone: mode name, brightness in %, `#rrggbb`.
    Led {
        /// Zone name.
        zone: String,
        /// Mode name.
        mode: String,
        /// In %.
        brightness: i64,
        /// `#rrggbb`.
        color: String,
    },
    /// Power-off after `off_minutes` (`None` = never) and the low-battery warning in %, always both.
    Power {
        /// Minutes; `None` = never.
        off_minutes: Option<i64>,
        /// In %.
        low_warning: i64,
    },
    /// Angle snapping on or off.
    AngleSnapping {
        /// On.
        on: bool,
    },
    /// Angle tuning in degrees.
    AngleTuning {
        /// Degrees.
        degrees: i64,
    },
    /// low | high; keeps the surface.
    Liftoff {
        /// low | high.
        liftoff: String,
    },
    /// A preset surface id, or the model's "no surface" id; keeps the lift-off.
    Surface {
        /// Surface id.
        id: i64,
    },
    /// Polling rate.
    Polling {
        /// In Hz.
        hz: i64,
    },
    /// One stage (1-based), X and Y alike; without `color` the stage keeps the one read just before.
    Dpi {
        /// 1-based.
        stage: i64,
        /// DPI.
        dpi: i64,
        /// `#rrggbb`; `None` = keep.
        #[serde(default)]
        color: Option<String>,
    },
    /// The DPI stage in use.
    ActiveStage {
        /// 1-based.
        stage: i64,
    },
    /// How many stages the DPI button cycles through.
    StageCount {
        /// 1..4.
        count: i64,
    },
    /// Keyboard sleep.
    KbSleep {
        /// Minutes until sleep; `None` = never.
        minutes: Option<i64>,
    },
    /// Keyboard low-battery warning.
    KbWarning {
        /// In %; 0 = never.
        percent: i64,
    },
    /// Keyboard lighting.
    KbLighting {
        /// The lighting.
        light: LightingEdit,
    },
    /// One light zone of a controller (`zone` all: every zone at once).
    PadLight {
        /// Zone name.
        zone: String,
        /// Effect name.
        effect: String,
        /// In %.
        brightness: i64,
        /// `#rrggbb`.
        color: String,
        /// A speed name; `None` = the model's default.
        #[serde(default)]
        speed: Option<String>,
        /// A direction name, only for an effect with one.
        #[serde(default)]
        direction: Option<String>,
    },
    /// A controller's vibration: the motors changed, each its new strength.
    PadVibration {
        /// Motor name -> strength in % (0-100).
        levels: BTreeMap<String, i64>,
    },
    /// Per-key colours, held in RAM only, never saved.
    KbKeys {
        /// Key id -> `#rrggbb`; in JSON the key ids are decimal strings (`{"8": "#ff0000"}`).
        #[serde(with = "key_ids")]
        colours: BTreeMap<u8, String>,
    },
}

/// JSON object keys are strings; an internally tagged enum cannot read them as numbers itself.
mod key_ids {
    use std::collections::BTreeMap;

    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(map: &BTreeMap<u8, String>, s: S) -> Result<S::Ok, S::Error> {
        let named: BTreeMap<String, &String> = map.iter().map(|(k, v)| (k.to_string(), v)).collect();
        named.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<u8, String>, D::Error> {
        BTreeMap::<String, String>::deserialize(d)?
            .into_iter()
            .map(|(k, v)| {
                k.parse::<u8>()
                    .map(|id| (id, v))
                    .map_err(|_| D::Error::custom(format!("key id {k:?} is not a number 0-255")))
            })
            .collect()
    }
}

fn missing(what: &str) -> Refused {
    Refused(format!("this model has no {what}"))
}

impl Edit {
    /// The devices.json name of the capability that writes it.
    pub fn capability(&self) -> &'static str {
        match self {
            Edit::Led { .. } => "led_zones",
            Edit::Power { .. } => "power",
            Edit::AngleSnapping { .. } | Edit::AngleTuning { .. } => "sensor",
            Edit::Liftoff { .. } | Edit::Surface { .. } => "surface",
            Edit::Polling { .. } => "polling",
            Edit::Dpi { .. } | Edit::ActiveStage { .. } | Edit::StageCount { .. } => "dpi",
            Edit::KbSleep { .. } => "kb_sleep",
            Edit::KbWarning { .. } => "kb_warning",
            Edit::KbLighting { .. } => "kb_lighting",
            Edit::KbKeys { .. } => "per_key",
            Edit::PadLight { .. } => "pad_lighting",
            Edit::PadVibration { .. } => "pad_vibration",
        }
    }

    /// The core's description of this edit for a model with `caps`: packets, reads, read-back check.
    pub fn change(&self, caps: &DeviceCapabilities) -> Result<Change, Refused> {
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
            Edit::PadLight {
                zone,
                effect,
                brightness,
                color,
                speed,
                direction,
            } => caps.pad_lighting().ok_or_else(|| missing("light zones"))?.change(
                zone,
                effect,
                *brightness,
                color,
                speed.as_deref(),
                direction.as_deref(),
            ),
            Edit::PadVibration { levels } => {
                let levels: Vec<(String, i64)> = levels.iter().map(|(m, l)| (m.clone(), *l)).collect();
                caps.pad_vibration()
                    .ok_or_else(|| missing("vibration motors"))?
                    .change(&levels)
            }
            Edit::KbKeys { colours } => {
                let per_key = caps.per_key().ok_or_else(|| missing("per-key colours"))?;
                let spec: Vec<String> = colours
                    .iter()
                    .map(|(id, colour)| format!("{id:02x}={}", colour.trim_start_matches('#')))
                    .collect();
                Ok(per_key.change(&per_key.keys_value(&spec.join(","))?))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JSON form: a `kind` tag in snake case, optional fields may be left out.
    #[test]
    fn edits_read_from_json() {
        let edit: Edit = serde_json::from_str(r#"{"kind": "dpi", "stage": 2, "dpi": 1600}"#).unwrap();
        assert_eq!(
            edit,
            Edit::Dpi {
                stage: 2,
                dpi: 1600,
                color: None
            }
        );
        let edit: Edit = serde_json::from_str(r##"{"kind": "kb_keys", "colours": {"8": "#ff0000"}}"##).unwrap();
        assert_eq!(
            edit,
            Edit::KbKeys {
                colours: BTreeMap::from([(8, "#ff0000".to_owned())])
            }
        );
        let edit: Edit = serde_json::from_str(r#"{"kind": "power", "off_minutes": null, "low_warning": 20}"#).unwrap();
        assert_eq!(
            edit,
            Edit::Power {
                off_minutes: None,
                low_warning: 20
            }
        );
        assert!(serde_json::from_str::<Edit>(r#"{"kind": "switch_profile", "profile": 2}"#).is_err());
        assert!(serde_json::from_str::<Edit>(r##"{"kind": "kb_keys", "colours": {"x": "#ff0000"}}"##).is_err());
        let keys = Edit::KbKeys {
            colours: BTreeMap::from([(8, "#ff0000".to_owned())]),
        };
        assert_eq!(
            serde_json::from_str::<Edit>(&serde_json::to_string(&keys).unwrap()).unwrap(),
            keys
        );
    }
}
