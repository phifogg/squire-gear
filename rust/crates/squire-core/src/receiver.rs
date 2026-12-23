//! A receiver's own read: which devices are paired to it (devices.json `receivers[].pair_list`).
//!
//! Several models reach a receiver on the same report ID (every Omni mouse on 03), so the route alone does not say
//! which model is behind it. The receiver lists its paired devices: the reply (relative to the echo, after
//! `a0 00`) has \[2\] the number of devices and from \[4\] one 4-byte slot each: LE16 pid (the pid the device shows
//! there, not its USB pid), the report ID it is reached on, a byte of unknown meaning. 00 00 ends the list
//! (protocol.json `receiver.pair_list`). Paired is not connected: a device that is off or on its cable stays listed.

/// How many leading bytes of the pair list read its reply echoes (`a0 00`; byte 2 is already the count).
pub const PAIR_LIST_ECHO: usize = 2;
/// Where the first slot starts, relative to the echo.
const FIRST_SLOT: usize = 4;
/// Bytes per slot.
const SLOT: usize = 4;

/// One device in a receiver's pair list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paired {
    /// The pid the device shows in the list (devices.json `paired_pids`).
    pub pid: u16,
    /// The report ID it is reached on through the receiver.
    pub report_id: u8,
}

/// The paired devices of a pair list reply, from its echo on (`payload[0..2]` = `a0 00`).
pub fn parse_pair_list(payload: &[u8]) -> Vec<Paired> {
    let mut paired = Vec::new();
    let mut at = FIRST_SLOT;
    while let Some(slot) = payload.get(at..at + SLOT) {
        let pid = u16::from_le_bytes([slot[0], slot[1]]);
        if pid == 0 {
            break;
        }
        paired.push(Paired {
            pid,
            report_id: slot[2],
        });
        at += SLOT;
    }
    paired
}

/// The physical receiver a path belongs to. Windows lists each collection of the receiver's interface as its own
/// path (`\\?\HID#VID_0B05&PID_1ACE&MI_02&COL03#8&2b3c4d5e&0&0002#{…}`): the collection (`&COLnn`) and the last part
/// of the instance (`&0002`) differ between the collections of one receiver, so they are left out. Elsewhere one
/// path is the whole interface (a Linux hidraw node; hidapi on macOS lists every collection with the same path)
/// and is its own key.
pub fn receiver_instance(path: &str) -> String {
    let parts: Vec<&str> = path.split('#').collect();
    if parts.len() < 3 {
        return path.to_owned();
    }
    let upper = parts[1].to_ascii_uppercase();
    let interface = match upper.find("&COL") {
        Some(i) => {
            let rest = &upper[i + 1..];
            let end = rest.find('&').map_or(upper.len(), |j| i + 1 + j);
            format!("{}{}", &upper[..i], &upper[end..])
        }
        None => upper,
    };
    let instance = parts[2].rfind('&').map_or(parts[2], |i| &parts[2][..i]);
    format!("{}#{}#{}", parts[0], interface, instance).to_ascii_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_until_the_end_marker() {
        let payload = crate::hex::parse("a0 00 02 00 06 1b 02 04 0e 1c 03 05 00 00 00 00 00 00").unwrap();
        assert_eq!(
            parse_pair_list(&payload),
            [
                Paired {
                    pid: 0x1b06,
                    report_id: 0x02
                },
                Paired {
                    pid: 0x1c0e,
                    report_id: 0x03
                }
            ]
        );
        assert!(parse_pair_list(&[0xa0, 0x00, 0x00, 0x00, 0x00, 0x00]).is_empty());
        // a slot cut off by the end of the reply is not one
        assert_eq!(parse_pair_list(&payload[..10]).len(), 1);
    }

    #[test]
    fn windows_collections_of_one_receiver_share_an_instance() {
        let col1 = r"\\?\HID#VID_0B05&PID_1ACE&MI_02&COL01#8&2b3c4d5e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let col3 = r"\\?\hid#vid_0b05&pid_1ace&mi_02&col03#8&2b3c4d5e&0&0002#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let other = r"\\?\HID#VID_0B05&PID_1ACE&MI_02&COL01#8&99999999&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(receiver_instance(col1), receiver_instance(col3));
        assert_ne!(receiver_instance(col1), receiver_instance(other));
        assert_eq!(receiver_instance("/dev/hidraw8"), "/dev/hidraw8");
        assert_eq!(receiver_instance("DevSrvsID:4294969319"), "DevSrvsID:4294969319");
    }
}
