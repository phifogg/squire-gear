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
