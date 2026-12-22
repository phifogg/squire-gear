//! The tray's switches, kept in `%APPDATA%\squire-gear\settings.json` (the Linux tray's keys). Launch at login is
//! not a setting: it is the Run entry itself.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// The switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraySettings {
    /// Low-battery notices.
    pub notify_when_low: bool,
}

impl Default for TraySettings {
    fn default() -> Self {
        Self { notify_when_low: true }
    }
}

/// `%APPDATA%\squire-gear\settings.json`.
pub fn settings_file() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default())
        .join("squire-gear")
        .join("settings.json")
}

impl TraySettings {
    /// The switches from `path`; a missing, unreadable or wrongly typed value keeps its default.
    pub fn load(path: &Path) -> Self {
        let data: Map<String, Value> = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut s = Self::default();
        if let Some(v) = data.get("notify_when_low").and_then(Value::as_bool) {
            s.notify_when_low = v;
        }
        s
    }

    /// Write them to `path`, keeping keys this tray does not know (errors ignored: the switch holds for this run).
    pub fn save(&self, path: &Path) {
        let mut data: Map<String, Value> = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        data.insert("notify_when_low".into(), json!(self.notify_when_low));
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, Value::Object(data).to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_other_keys() {
        let dir = std::env::temp_dir().join(format!("squire-win-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(TraySettings::load(&path), TraySettings::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"notify_when_low": "yes", "show_percentages": false}"#).unwrap();
        assert!(
            TraySettings::load(&path).notify_when_low,
            "wrong type keeps the default"
        );
        TraySettings { notify_when_low: false }.save(&path);
        assert!(!TraySettings::load(&path).notify_when_low);
        assert!(std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"show_percentages\":false"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
