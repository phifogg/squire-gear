//! HID routes: how each device is reached for vendor commands (connection, pid, interface, report ID, packet
//! lengths), from devices.json.
//!
//! A receiver is a route several devices share, each with its own report ID on one interface. Routes are tried
//! receiver first, then cable: a device on the cable answers `ff aa` on the receiver. Bluetooth has no vendor
//! collection, so it has no `Target`; it only fills in a battery level the HID routes did not find.

use crate::registry::{Connection, Kind, Registry};

/// The connections with a vendor collection, in the order they are tried.
pub const HID_CONNECTIONS: [Connection; 3] = [Connection::Omni, Connection::Dongle, Connection::Wired];

/// One device on one HID route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Model id: the identity, keys all state.
    pub device: String,
    /// Display name.
    pub name: String,
    /// USB product id (the receiver's on a receiver route).
    pub pid: u16,
    /// `None` = unnumbered reports (leading 00).
    pub report_id: Option<u8>,
    /// The battery read, also the "is it awake" check before every session.
    pub query: Vec<u8>,
    /// Candidate total write sizes, report ID included, tried in order.
    pub report_lengths: Vec<usize>,
    /// Receiver or cable.
    pub connection: Connection,
    /// USB interface of the vendor collection.
    pub interface: Option<u8>,
    /// Icons and wording only.
    pub kind: Kind,
    /// The receiver's id on a receiver route.
    pub receiver: Option<String>,
    /// The pids the model shows in its receiver's pair list: a receiver path is used for it only when that list
    /// holds one of them (see `receiver`).
    pub paired_pids: Vec<u16>,
}

/// One target per HID route: every device via the receiver first, then every device on the cable.
pub fn build_targets(registry: &Registry) -> Vec<Target> {
    let mut targets = Vec::new();
    for connection in HID_CONNECTIONS {
        for device in registry.devices() {
            let Some(route) = device.route(connection) else {
                continue;
            };
            // the checker guarantees a battery capability whose read exists
            let Some(query) = battery_query(device) else {
                continue;
            };
            targets.push(Target {
                device: device.id().to_owned(),
                name: device.name().to_owned(),
                pid: route.pid,
                report_id: route.report_id,
                query: query.to_vec(),
                report_lengths: route.report_lengths.clone(),
                connection,
                interface: route.interface,
                kind: device.kind(),
                receiver: route.receiver.clone(),
                paired_pids: route.paired_pids.clone(),
            });
        }
    }
    targets
}

/// The bytes of a device's battery read.
pub fn battery_query(device: &crate::registry::Device) -> Option<&[u8]> {
    match device.capability("battery")? {
        crate::capabilities::CapabilityParams::Battery(b) => device.read(b.read()),
        _ => None,
    }
}
