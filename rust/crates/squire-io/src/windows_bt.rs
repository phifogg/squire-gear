//! Windows Bluetooth: the battery level Windows already holds for a connected BLE device (`DEVPKEY_Bluetooth_Battery`
//! on its `BTHLE\DEV_<address>` node, decision 2 of docs/windows.md). Never talks to the device: Squire neither
//! scans, pairs, connects nor subscribes, and sends no GATT request.
//!
//! The device node's id carries no product id; its GATT service nodes do: `BTHLEDEVICE\{<service uuid>}_DEV_VID&02
//! 0B05_PID&1C0F_REV&0001_E86BB64FDB82\...` (`02` = a USB vendor id). Windows keeps the node and its last level
//! after the device has gone (switched to the receiver or off), so only a node without `DN_DEVICE_DISCONNECTED`
//! counts (spike W-C, 2026-12-22: that bit is the one that flips).

use squire_core::battery::Battery;
use squire_core::registry::{Connection, Registry};

/// One connected Bluetooth LE device of the vendor, as Windows lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connected {
    /// The product id from its GATT service nodes.
    pub product_id: u16,
    /// The Bluetooth address, 12 hex digits as Windows writes it.
    pub address: String,
    /// `DEVPKEY_Bluetooth_Battery`, `None` when Windows has none (yet).
    pub level: Option<u8>,
}

/// `(vendor id, product id, address)` of a GATT service node's instance id, `None` for anything else.
pub fn parse_service_id(instance_id: &str) -> Option<(u16, u16, String)> {
    let upper = instance_id.to_ascii_uppercase();
    let rest = upper.strip_prefix("BTHLEDEVICE\\")?;
    let rest = &rest[rest.find("_DEV_VID&")? + "_DEV_VID&".len()..];
    // two digits for the vendor id's source (01 Bluetooth SIG, 02 USB), then the id itself
    let hex = |s: &str| u16::from_str_radix(s, 16).ok();
    let vendor = hex(rest.get(2..6)?)?;
    let rest = rest.get(6..)?.strip_prefix("_PID&")?;
    let product = hex(rest.get(..4)?)?;
    let rest = rest.get(4..)?.strip_prefix("_REV&")?;
    let address = rest.get(5..17).filter(|_| rest.as_bytes().get(4) == Some(&b'_'))?;
    address
        .bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| (vendor, product, address.to_ascii_lowercase()))
}

/// The batteries of connected devices with a known Bluetooth pid, in devices.json's order: the level rule of
/// squire-core's `gatt_battery` (0 = asleep, above 100 = error); no level from Windows = no-response.
pub fn batteries(connected: &[Connected], registry: &Registry) -> Vec<Battery> {
    let mut found: Vec<Battery> = Vec::new();
    for c in connected {
        let Some(model) = registry
            .devices()
            .iter()
            .find(|d| d.route(Connection::Bluetooth).is_some_and(|r| r.pid == c.product_id))
        else {
            continue;
        };
        let level: Vec<u8> = c.level.into_iter().collect();
        let Some(mut b) = squire_core::bluez::gatt_battery(registry, model.id(), &level) else {
            continue;
        };
        if c.level.is_none() {
            b.status = "no-response".into();
        }
        let shown = c.level.map_or_else(|| "None".to_owned(), |l| l.to_string());
        b.raw = format!("BTHLE\\DEV_{} Battery={shown}", c.address);
        if !found.iter().any(|f| f.device == b.device) {
            found.push(b);
        }
    }
    let order: Vec<&str> = registry.devices().iter().map(|d| d.id()).collect();
    found.sort_by_key(|b| order.iter().position(|id| *id == b.device));
    found
}

/// The connected Bluetooth LE devices of `vendor_id` and the level Windows holds for each. Read-only: Windows'
/// device tree only. Empty off Windows.
#[cfg(not(windows))]
pub fn connected(_vendor_id: u16, _log: &dyn Fn(&str)) -> Vec<Connected> {
    Vec::new()
}

/// The connected Bluetooth LE devices of `vendor_id` and the level Windows holds for each. Read-only: Windows'
/// device tree only (CfgMgr32), nothing is sent to a device.
#[cfg(windows)]
pub fn connected(vendor_id: u16, log: &dyn Fn(&str)) -> Vec<Connected> {
    let mut out: Vec<Connected> = Vec::new();
    // every device has several service nodes: look at each device once
    let mut seen: Vec<String> = Vec::new();
    for id in os::service_ids() {
        let Some((vendor, product_id, address)) = parse_service_id(&id) else {
            continue;
        };
        if vendor != vendor_id || seen.contains(&address) {
            continue;
        }
        seen.push(address.clone());
        match os::device_node(&id) {
            Some((true, level)) => {
                log(&format!(
                    "[bluetooth] {address} pid={product_id:04x} connected, battery {level:?}"
                ));
                out.push(Connected {
                    product_id,
                    address,
                    level,
                });
            }
            Some((false, level)) => log(&format!(
                "[bluetooth] {address} pid={product_id:04x} paired, not connected (stale battery {level:?})"
            )),
            None => log(&format!("[bluetooth] {address}: no device node")),
        }
    }
    out
}

#[cfg(windows)]
mod os {
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        CM_Get_DevNode_PropertyW, CM_Get_DevNode_Status, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
        CM_Get_Parent, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
        CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS, DN_DEVICE_DISCONNECTED,
    };
    use windows_sys::Win32::Devices::Properties::DEVPROP_TYPE_BYTE;
    use windows_sys::Win32::Foundation::DEVPROPKEY;

    /// `DEVPKEY_Bluetooth_Battery` (not in windows-sys): `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`, one byte.
    const BLUETOOTH_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// The instance ids of every present GATT service node (enumerator `BTHLEDEVICE`).
    pub fn service_ids() -> Vec<String> {
        let filter = wide("BTHLEDEVICE");
        let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
        // the list can grow between the two calls: retry a few times with the new size
        for _ in 0..3 {
            let mut len = 0u32;
            // SAFETY: `filter` is NUL-terminated and outlives the call; `len` is a valid out pointer.
            if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), flags) } != CR_SUCCESS {
                return Vec::new();
            }
            let mut buf = vec![0u16; len as usize];
            // SAFETY: `buf` holds `len` UTF-16 units, the size Windows asked for.
            let result = unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), buf.as_mut_ptr(), len, flags) };
            if result == CR_SUCCESS {
                return buf
                    .split(|&c| c == 0)
                    .filter(|s| !s.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect();
            }
        }
        Vec::new()
    }

    /// For a service node: whether its parent device node (`BTHLE\DEV_...`) is connected, and its battery level.
    pub fn device_node(service_id: &str) -> Option<(bool, Option<u8>)> {
        let id = wide(service_id);
        let (mut service, mut device) = (0u32, 0u32);
        // SAFETY: `id` is NUL-terminated; the out pointers are valid.
        unsafe {
            if CM_Locate_DevNodeW(&mut service, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
                || CM_Get_Parent(&mut device, service, 0) != CR_SUCCESS
            {
                return None;
            }
        }
        let (mut status, mut problem) = (0u32, 0u32);
        // SAFETY: valid out pointers and a device instance handle from CM_Get_Parent.
        if unsafe { CM_Get_DevNode_Status(&mut status, &mut problem, device, 0) } != CR_SUCCESS {
            return None;
        }
        let connected = status & DN_DEVICE_DISCONNECTED == 0;
        let (mut kind, mut value, mut size) = (0u32, 0u8, 1u32);
        // SAFETY: a one-byte buffer with its size; the key is a static.
        let read = unsafe { CM_Get_DevNode_PropertyW(device, &BLUETOOTH_BATTERY, &mut kind, &mut value, &mut size, 0) };
        let level = (read == CR_SUCCESS && kind == DEVPROP_TYPE_BYTE && size == 1).then_some(value);
        Some((connected, level))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KERIS: &str = "BTHLEDEVICE\\{0000180F-0000-1000-8000-00805F9B34FB}_DEV_VID&020B05_PID&1C0F_REV&0001_\
                         E86BB64FDB82\\9&3805C754&0&0023";

    #[test]
    fn a_service_node_names_vendor_product_and_address() {
        assert_eq!(parse_service_id(KERIS), Some((0x0b05, 0x1c0f, "e86bb64fdb82".into())));
        let falchion = "BTHLEDEVICE\\{00001812-0000-1000-8000-00805F9B34FB}_DEV_VID&020B05_PID&1B08_REV&0001_\
                        E6F9857BC7A0\\9&300B8B54&0&0027";
        assert_eq!(
            parse_service_id(falchion),
            Some((0x0b05, 0x1b08, "e6f9857bc7a0".into()))
        );
    }

    #[test]
    fn other_nodes_are_not_parsed() {
        assert_eq!(
            parse_service_id("BTHLE\\DEV_E86BB64FDB82\\8&2D67FA36&0&E86BB64FDB82"),
            None
        );
        assert_eq!(
            parse_service_id("HID\\VID_0B05&PID_1ACE&MI_02&COL01\\A&186CF834&0&0000"),
            None
        );
        assert_eq!(
            parse_service_id("BTHLEDEVICE\\{0000180F-0000-1000-8000-00805F9B34FB}_LOCALMFG&0002"),
            None
        );
        assert_eq!(parse_service_id(&KERIS.replace("E86BB64FDB82", "E86BB64FDBZZ")), None);
    }

    fn registry() -> Registry {
        Registry::bundled().expect("devices.json")
    }

    #[test]
    fn levels_follow_the_gatt_rule_in_device_order() {
        let connected = [
            Connected {
                product_id: 0x1c0f,
                address: "e86bb64fdb82".into(),
                level: Some(87),
            },
            Connected {
                product_id: 0x1b08,
                address: "e6f9857bc7a0".into(),
                level: Some(0),
            },
            Connected {
                product_id: 0x1234,
                address: "000000000000".into(),
                level: Some(50),
            },
        ];
        let b = batteries(&connected, &registry());
        let summary: Vec<_> = b
            .iter()
            .map(|b| (b.device.as_str(), b.connection.as_str(), b.percent, b.status.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                ("falchion-rx-lp", "bluetooth", None, "asleep"),
                ("keris-ii-origin", "bluetooth", Some(87), "ok"),
            ]
        );
        assert_eq!(b[1].raw, "BTHLE\\DEV_e86bb64fdb82 Battery=87");
        assert!(!b[1].charging && b[1].low_warning.is_none());
    }

    #[test]
    fn no_level_is_no_response() {
        let b = batteries(
            &[Connected {
                product_id: 0x1c0f,
                address: "e86bb64fdb82".into(),
                level: None,
            }],
            &registry(),
        );
        assert_eq!((b[0].percent, b[0].status.as_str()), (None, "no-response"));
        assert_eq!(b[0].raw, "BTHLE\\DEV_e86bb64fdb82 Battery=None");
    }
}
