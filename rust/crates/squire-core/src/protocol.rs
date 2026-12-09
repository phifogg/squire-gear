//! The ASUS v2 framing, once for every device.
//!
//! A packet is the report ID (00 for an unnumbered report) followed by the command, zero-padded to the route's
//! length. The reply echoes the command at `[0]` or `[1]`, depending on whether it carries a report ID first. The
//! two-byte error reply `ff aa` means asleep or unsupported, but only provisionally: a receiver sometimes sends it
//! right before the real reply, so a session keeps reading and calls a device asleep only when no valid reply
//! follows.
//!
//! Which commands may be framed is not decided here: `allowlist::Allowlist::packet` checks a command and then
//! calls `frame`.

/// The error reply: asleep, or a command the device does not know.
pub const ERROR_REPLY: [u8; 2] = [0xff, 0xaa];

/// Report ID (00 = unnumbered) + command, zero-padded to `length`. A command longer than that is not cut.
pub fn frame(report_id: Option<u8>, command: &[u8], length: usize) -> Vec<u8> {
    let mut packet = Vec::with_capacity(length.max(command.len() + 1));
    packet.push(report_id.unwrap_or(0x00));
    packet.extend_from_slice(command);
    if packet.len() < length {
        packet.resize(length, 0x00);
    }
    packet
}

/// Where the echoed `query` starts in a reply: 0 (no report ID) or 1 (after it); `None` if it is not echoed.
pub fn find_echo(reply: &[u8], query: &[u8]) -> Option<usize> {
    (0..=1).find(|&base| reply.get(base..base + query.len()) == Some(query))
}

/// Whether a reply is the error reply. At `[1]` it counts only after this route's report ID (or any first byte on
/// an unnumbered route): an `ff aa` for another device on the same receiver is not ours.
pub fn is_error(reply: &[u8], report_id: Option<u8>) -> bool {
    (0..=1).any(|base| {
        reply.get(base..base + 2) == Some(&ERROR_REPLY[..])
            && !(base == 1 && report_id.is_some_and(|id| reply[0] != id))
    })
}

/// How many reads one exchange makes at most (stale input, other traffic, the reply).
pub const MAX_READS: usize = 8;

/// How an exchange ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The reply echoed the command (or acknowledged it).
    Ok,
    /// Only the error reply came: asleep, or the command is not known.
    Asleep,
    /// Nothing that answers the command.
    NoResponse,
    /// The write failed.
    Error,
}

impl Status {
    /// The name used in output and results.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Ok => "ok",
            Status::Asleep => "asleep",
            Status::NoResponse => "no-response",
            Status::Error => "error",
        }
    }
}

/// One command sent and its reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    /// How it ended.
    pub status: Status,
    /// The whole reply (empty unless ok).
    pub reply: Vec<u8>,
    /// Where the echoed command starts in it.
    pub base: usize,
    /// The reply as hex, the last error reply, or why the write failed.
    pub raw: String,
}

impl Exchange {
    fn failed(status: Status, raw: String) -> Self {
        Exchange {
            status,
            reply: Vec::new(),
            base: 0,
            raw,
        }
    }

    /// The reply from the echoed command on (indices as in protocol.json's notes, without report ID).
    pub fn payload(&self) -> &[u8] {
        self.reply.get(self.base..).unwrap_or_default()
    }
}

/// Send one command and wait for the reply that echoes `echo` (its first bytes), or for the acknowledgement of a
/// write the device does not echo. `build(length)` gives the packet for one of `report_lengths` (tried in order
/// until a write succeeds); it is the allowlist gate, so its refusal ends the exchange before anything is sent.
/// Stale input is drained first; other traffic and a provisional `ff aa` are read past.
pub fn exchange(
    dev: &mut dyn crate::transport::HidDevice,
    report_id: Option<u8>,
    report_lengths: &[usize],
    echo: &[u8],
    build: &dyn Fn(usize) -> Result<Vec<u8>, crate::capabilities::Refused>,
    log: &dyn Fn(&str),
) -> Result<Exchange, crate::capabilities::Refused> {
    use crate::transport::{DRAIN_TIMEOUT_MS, READ_TIMEOUT_MS};
    for _ in 0..MAX_READS {
        if dev.read(DRAIN_TIMEOUT_MS).map_or(true, |r| r.is_empty()) {
            break;
        }
    }
    let mut written = Err("write failed".to_owned());
    for &length in report_lengths {
        let data = build(length)?;
        written = dev.write(&data).map_err(|e| format!("write failed: {e}"));
        let shown = written.as_ref().map_or_else(|_| "-1".to_owned(), |n| n.to_string());
        log(&format!(
            "> {} … ({length} bytes) -> {shown}",
            crate::hex::format(&data[..data.len().min(5)])
        ));
        if written.is_ok() {
            break;
        }
    }
    if let Err(e) = written {
        return Ok(Exchange::failed(Status::Error, e));
    }
    let mut error_reply = None;
    for _ in 0..MAX_READS {
        let reply = match dev.read(READ_TIMEOUT_MS) {
            Ok(reply) if !reply.is_empty() => reply,
            Ok(_) => {
                log("< (timeout)");
                break;
            }
            Err(e) => return Ok(Exchange::failed(Status::Error, format!("read failed: {e}"))),
        };
        let shown = crate::hex::format(&reply);
        log(&format!("< {shown}"));
        if is_error(&reply, report_id) {
            // the receiver sometimes sends ff aa right before the real reply: keep reading
            error_reply = Some(shown);
            continue;
        }
        if let Some(base) = find_echo(&reply, echo) {
            return Ok(Exchange {
                status: Status::Ok,
                reply,
                base,
                raw: shown,
            });
        }
        // other traffic (button or profile events): keep reading
    }
    Ok(match error_reply {
        Some(raw) => Exchange::failed(Status::Asleep, raw),
        None => Exchange::failed(Status::NoResponse, String::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Padding, the unnumbered report ID and a command longer than the length.
    #[test]
    fn framing() {
        assert_eq!(frame(Some(3), &[0x12, 0x07], 5), [3, 0x12, 0x07, 0, 0]);
        assert_eq!(frame(None, &[0x12, 0x07], 4), [0, 0x12, 0x07, 0]);
        assert_eq!(frame(Some(2), &[1, 2, 3, 4], 3), [2, 1, 2, 3, 4]);
    }

    /// `ff aa` after another device's report ID is not this route's error.
    #[test]
    fn error_reply() {
        assert!(is_error(&[0x03, 0xff, 0xaa, 0], Some(3)));
        assert!(!is_error(&[0x02, 0xff, 0xaa, 0], Some(3)));
        assert!(is_error(&[0xff, 0xaa, 0, 0], None));
        assert!(is_error(&[0x00, 0xff, 0xaa], None));
        assert!(!is_error(&[0xff], None), "too short");
    }
}
