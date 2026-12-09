//! Text helpers shared by the checker and the builders: values quoted the way Squire's messages show them
//! (`'logo'`, `None`, `(10, 20)`), and colours as people type them (`#FF8800`, `ff8800`, `ff 88 00`).

use std::fmt::Display;

use serde_json::Value;

/// A string in quotes: single ones unless it holds a single quote and no double one.
pub fn quote(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::from(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// An optional string quoted, `None` when missing.
pub fn quote_opt(s: Option<&str>) -> String {
    s.map_or_else(|| "None".into(), quote)
}

/// An optional number, `None` when missing.
pub fn opt<T: Display>(value: Option<T>) -> String {
    value.map_or_else(|| "None".into(), |v| v.to_string())
}

/// `(10, 20, 30)`; one value gets the trailing comma, `(10,)`.
pub fn tuple<T: Display>(values: &[T]) -> String {
    let inner: Vec<String> = values.iter().map(ToString::to_string).collect();
    if inner.len() == 1 {
        format!("({},)", inner[0])
    } else {
        format!("({})", inner.join(", "))
    }
}

/// `[125, 250, 500]`.
pub fn list<T: Display>(values: &[T]) -> String {
    let inner: Vec<String> = values.iter().map(ToString::to_string).collect();
    format!("[{}]", inner.join(", "))
}

/// A JSON value as the messages show it: strings quoted, `None`, `True`, lists and objects spelled out.
pub fn repr(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => quote(s),
        Value::Array(items) => format!("[{}]", items.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter()
                .map(|(k, v)| format!("{}: {}", quote(k), repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Hex digits to bytes, either case, with whitespace allowed between (not inside) the pairs; `None` otherwise.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c.is_ascii_whitespace() {
            continue;
        }
        let hi = c.to_digit(16)?;
        let lo = chars.next()?.to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

/// A colour as Squire stores it: `#rrggbb` in lower case. Takes `#FF8800`, `ff8800` or `ff 88 00`; anything else
/// is refused as "`what` '...' is not #rrggbb".
pub fn rgb(color: Option<&str>, what: &str) -> Result<String, String> {
    let raw = color
        .and_then(|c| from_hex(c.trim_start_matches('#')))
        .unwrap_or_default();
    if raw.len() != 3 {
        return Err(format!("{what} {} is not #rrggbb", quote_opt(color)));
    }
    Ok(format!("#{:02x}{:02x}{:02x}", raw[0], raw[1], raw[2]))
}

/// The three bytes of a colour `rgb` accepted.
pub fn rgb_bytes(color: &str) -> [u8; 3] {
    let raw = from_hex(color.trim_start_matches('#')).unwrap_or_default();
    [
        raw.first().copied().unwrap_or(0),
        raw.get(1).copied().unwrap_or(0),
        raw.get(2).copied().unwrap_or(0),
    ]
}

/// A whole number as people type it: surrounding spaces and a sign allowed.
pub fn int(text: &str) -> Option<i64> {
    let t = text.trim();
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok()
}

/// A hex number as people type it: surrounding spaces and a `0x` allowed.
pub fn hex_int(text: &str) -> Option<u32> {
    let t = text.trim();
    let digits = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour spellings people use are accepted and stored one way; others are refused with the value quoted.
    #[test]
    fn colours() {
        assert_eq!(rgb(Some("#FF8800"), "colour").unwrap(), "#ff8800");
        assert_eq!(rgb(Some("ff 88 00"), "colour").unwrap(), "#ff8800");
        assert_eq!(
            rgb(Some("##ff8800"), "colour").unwrap(),
            "#ff8800",
            "every leading # goes"
        );
        assert_eq!(
            rgb(Some("#1234"), "colour").unwrap_err(),
            "colour '#1234' is not #rrggbb"
        );
        assert_eq!(rgb(None, "background").unwrap_err(), "background None is not #rrggbb");
        assert_eq!(
            rgb(Some("f f8800"), "colour").unwrap_err(),
            "colour 'f f8800' is not #rrggbb"
        );
    }

    /// Quoting and the tuple spelling of one value.
    #[test]
    fn spelling() {
        assert_eq!(quote("it's"), "\"it's\"");
        assert_eq!(tuple(&[10]), "(10,)");
        assert_eq!(tuple(&[10, 20]), "(10, 20)");
        assert_eq!(int(" +7 "), Some(7));
        assert_eq!(int("1_0"), None);
        assert_eq!(hex_int(" 0x1f"), Some(0x1f));
    }
}
