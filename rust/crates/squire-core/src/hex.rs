//! Byte strings the way devices.json and protocol.json write them: lower-case hex pairs separated by one space
//! ("51 37 00"), single bytes ("ff") and pids ("1ace"). The serde helpers turn those strings into numbers while
//! devices.json is loaded; the checker in `registry::check` has already refused any other spelling.

use serde::{Deserialize, Deserializer};

/// "51 37 00" -> `[0x51, 0x37, 0x00]`; `None` for anything else (upper case, no spaces, odd digits).
pub fn parse(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    text.split(' ').map(byte).collect()
}

/// `[0x51, 0x37]` -> "51 37".
pub fn format(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")
}

/// "ff" -> 255; exactly two lower-case hex digits.
pub fn byte(text: &str) -> Option<u8> {
    let ok = text.len() == 2 && text.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    ok.then(|| u8::from_str_radix(text, 16).ok()).flatten()
}

/// "1ace" -> 0x1ace; exactly four lower-case hex digits.
pub fn pid(text: &str) -> Option<u16> {
    let ok = text.len() == 4 && text.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    ok.then(|| u16::from_str_radix(text, 16).ok()).flatten()
}

fn invalid<E: serde::de::Error>(text: &str, what: &str) -> E {
    E::custom(format!("{text:?} is not {what}"))
}

/// serde: a "hh" string as one byte.
pub(crate) fn de_byte<'de, D: Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let text = String::deserialize(d)?;
    byte(&text).ok_or_else(|| invalid(&text, "a hex byte"))
}

/// serde: an optional "hh" string.
pub(crate) fn de_opt_byte<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|text| byte(&text).ok_or_else(|| invalid(&text, "a hex byte")))
        .transpose()
}

/// serde: a "hhhh" pid.
pub(crate) fn de_pid<'de, D: Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let text = String::deserialize(d)?;
    pid(&text).ok_or_else(|| invalid(&text, "a pid"))
}

/// serde: an optional "hhhh" pid.
pub(crate) fn de_opt_pid<'de, D: Deserializer<'de>>(d: D) -> Result<Option<u16>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|text| pid(&text).ok_or_else(|| invalid(&text, "a pid")))
        .transpose()
}

/// serde: a list of "hhhh" pids.
pub(crate) fn de_pids<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u16>, D::Error> {
    Vec::<String>::deserialize(d)?
        .iter()
        .map(|text| pid(text).ok_or_else(|| invalid(text, "a pid")))
        .collect()
}

/// serde: a "hh hh ..." string as bytes.
pub(crate) fn de_bytes<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
    let text = String::deserialize(d)?;
    parse(&text).ok_or_else(|| invalid(&text, "hex bytes"))
}

/// serde: an optional "hh hh ..." string.
pub(crate) fn de_opt_bytes<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
    Option::<String>::deserialize(d)?
        .map(|text| parse(&text).ok_or_else(|| invalid(&text, "hex bytes")))
        .transpose()
}

/// serde: a list of "hh hh ..." strings (write prefixes).
pub(crate) fn de_byte_lists<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Vec<u8>>, D::Error> {
    Vec::<String>::deserialize(d)?
        .iter()
        .map(|text| parse(text).ok_or_else(|| invalid(text, "hex bytes")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the spelling of the shared files is accepted, so a typo there is not read as some other byte.
    #[test]
    fn spellings() {
        assert_eq!(parse("51 37 00"), Some(vec![0x51, 0x37, 0x00]));
        assert_eq!(parse(""), Some(vec![]));
        assert_eq!(parse("5137"), None, "no space");
        assert_eq!(parse("51  37"), None, "two spaces");
        assert_eq!(parse("51 3A"), None, "upper case");
        assert_eq!(byte("+f"), None, "a sign is not a digit");
        assert_eq!(pid("1ace"), Some(0x1ace));
        assert_eq!(pid("0x1ace"), None);
        assert_eq!(format(&[0x51, 0x0a]), "51 0a");
    }
}
