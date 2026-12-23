//! The models whose untested writes the user accepted, as Squire keeps them between runs (squire-io: the state
//! folder's `untested.json`, on every platform): `{"accepted": ["model id", ...]}`. Pure text in, text out.

use serde_json::{json, Value};

/// The model ids a file accepts; a missing or broken file accepts none.
pub fn accepted(text: Option<&str>) -> Vec<String> {
    let Some(value) = text.and_then(|t| serde_json::from_str::<Value>(t).ok()) else {
        return Vec::new();
    };
    value["accepted"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}

/// The file with `device` accepted too (once, in the order accepted).
pub fn accept(text: Option<&str>, device: &str) -> String {
    let mut ids = accepted(text);
    if !ids.iter().any(|id| id == device) {
        ids.push(device.to_owned());
    }
    serde_json::to_string_pretty(&json!({ "accepted": ids })).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_once_and_survive_a_broken_file() {
        assert!(accepted(None).is_empty());
        assert!(accepted(Some("not json")).is_empty());
        let one = accept(None, "keris-ii-ace");
        let two = accept(Some(&one), "harpe-ace-mini");
        assert_eq!(accept(Some(&two), "keris-ii-ace"), two);
        assert_eq!(accepted(Some(&two)), ["keris-ii-ace", "harpe-ace-mini"]);
        assert_eq!(accepted(Some(&accept(Some("[1, 2]"), "x"))), ["x"]);
    }
}
