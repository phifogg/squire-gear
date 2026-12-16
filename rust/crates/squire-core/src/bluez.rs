//! Battery levels of devices paired directly over Bluetooth, from BlueZ's `ObjectManager.GetManagedObjects` as
//! `busctl --json=short` prints it (`{"type": .., "data": ..}` per value). Only what the OS already holds: Squire
//! never scans, pairs or subscribes.

use serde_json::Value;

use crate::battery::Battery;
use crate::registry::{Connection, Registry};
use crate::text;

/// `usb:v0B05p1B08d0001` -> 0x1b08 for a device of `vendor_id`, else `None`. BlueZ writes `bluetooth:v...` for
/// Bluetooth SIG vendor ids; ASUS devices report their USB vendor id here.
pub fn modalias_pid(modalias: &str, vendor_id: u16) -> Option<u16> {
    let (kind, rest) = modalias.split_once(':')?;
    let rest = rest.strip_prefix('v').filter(|_| kind == "usb")?;
    let (vendor, product) = rest.split_once('p')?;
    let four = |s: &str| text::hex_int(s.get(..4).unwrap_or(s)).and_then(|v| u16::try_from(v).ok());
    (four(vendor)? == vendor_id).then(|| four(product)).flatten()
}

/// The battery a GATT Battery Level value shows for model `device` (one byte, 0..100): 0 = asleep, empty or above
/// 100 = error. `None` for a model without a Bluetooth route. There is no charging flag or warning level over GATT.
pub fn gatt_battery(registry: &Registry, device: &str, level: &[u8]) -> Option<Battery> {
    let model = registry
        .devices()
        .iter()
        .find(|d| d.id() == device && d.route(Connection::Bluetooth).is_some())?;
    let mut b = Battery {
        device: model.id().to_owned(),
        name: model.name().to_owned(),
        connection: "bluetooth".into(),
        percent: None,
        charging: false,
        status: "ok".into(),
        low_warning: None,
        raw: crate::hex::format(level),
        kind: model.kind().as_str().into(),
    };
    match level.first() {
        Some(0) => b.status = "asleep".into(),
        Some(&p) if p <= 100 => b.percent = Some(p),
        _ => b.status = "error".into(),
    }
    Some(b)
}

/// A property's value: `data` of a typed value, or the value itself.
fn value<'a>(props: &'a Value, key: &str) -> Option<&'a Value> {
    let v = props.get(key)?;
    Some(v.get("data").unwrap_or(v)).filter(|v| !v.is_null())
}

/// Batteries of connected devices with a known Bluetooth pid, in devices.json's order. Percentage 0 = asleep
/// (the rule of the HID replies), above 100 = error; no Battery1 interface yet (BlueZ reads it shortly after
/// connecting) = no-response. One entry per model: a level wins over none.
pub fn parse_bluez_objects(objects: &Value, registry: &Registry) -> Vec<Battery> {
    let mut found: Vec<Battery> = Vec::new();
    let Some(objects) = objects.as_object() else {
        return found;
    };
    let mut paths: Vec<&String> = objects.keys().collect();
    paths.sort();
    for path in paths {
        let interfaces = &objects[path];
        let Some(device_props) = interfaces.get("org.bluez.Device1") else {
            continue;
        };
        let connected = value(device_props, "Connected").is_some_and(crate::capabilities::truthy);
        if !connected {
            continue;
        }
        let modalias = value(device_props, "Modalias").and_then(Value::as_str).unwrap_or("");
        let Some(pid) = modalias_pid(modalias, registry.vendor_id()) else {
            continue;
        };
        let Some(model) = registry
            .devices()
            .iter()
            .find(|d| d.route(Connection::Bluetooth).is_some_and(|r| r.pid == pid))
        else {
            continue;
        };
        let level = interfaces
            .get("org.bluez.Battery1")
            .and_then(|b| value(b, "Percentage"));
        let shown = level.map_or_else(|| "None".to_owned(), text::repr);
        let mut b = Battery {
            device: model.id().to_owned(),
            name: model.name().to_owned(),
            connection: "bluetooth".into(),
            percent: None,
            charging: false,
            status: "ok".into(),
            low_warning: None,
            raw: format!("{path} Percentage={shown}"),
            kind: model.kind().as_str().into(),
        };
        match level {
            None => b.status = "no-response".into(),
            Some(l) => match l.as_u64().filter(|_| l.is_u64() || l.is_i64()) {
                Some(0) => b.status = "asleep".into(),
                Some(p) if p <= 100 => b.percent = Some(p as u8),
                _ => b.status = "error".into(),
            },
        }
        match found.iter_mut().find(|f| f.device == b.device) {
            Some(f) if f.percent.is_none() && b.percent.is_some() => *f = b,
            Some(_) => {}
            None => found.push(b),
        }
    }
    let order: Vec<&str> = registry.devices().iter().map(|d| d.id()).collect();
    found.sort_by_key(|b| order.iter().position(|id| *id == b.device));
    found
}
