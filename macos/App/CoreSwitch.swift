import Foundation
import SquireCore
import SquireHID

/// Which core reads the devices while the app moves to the Rust core (phase 6, docs/rust-core.md). Hidden setting,
/// read at every poll, so no restart is needed:
///
///     defaults write io.github.phifogg.squire core rust     # Rust core
///     defaults delete io.github.phifogg.squire core         # back to the Swift core (the default)
///
/// Step 1 covers the battery reads (menu bar poll and the settings window's sidebar) and the Bluetooth merge;
/// settings reads, Apply, notifications and the firmware check still run on the Swift core.
enum CoreSwitch {
    static let key = "core"

    static var usesRust: Bool { UserDefaults.standard.string(forKey: key) == "rust" }

    /// Shown in the popover's hidden debug section.
    static var label: String { usesRust ? "Rust \(coreVersion())" : "Swift" }

    /// One Rust core for the app's lifetime (it holds no open device between calls); nil if it could not start.
    private static let rust: Core? = {
        do {
            return try Core()
        } catch {
            NSLog("Squire: Rust core unavailable: \(error)")
            return nil
        }
    }()

    /// The batteries of every device found over HID, in devices.json order. Blocks (device lock, replies):
    /// call it off the main thread.
    static func readBatteries() -> [Battery] {
        guard usesRust else { return HIDReader().read().batteries }
        guard let rust else { return [] }
        do {
            return try rust.readBatteries().compactMap(Battery.init)
        } catch {
            NSLog("Squire: Rust battery read failed: \(error)")
            return []
        }
    }

    /// One menu bar poll: HID first; Bluetooth only for a device without a value from the Omni or the cable.
    /// Blocks: call it from one background queue at a time (BluetoothReader's rule).
    static func poll(bluetooth: BluetoothReader) -> [Battery] {
        let hid = readBatteries()
        let missing = DeviceModels.bundled.ids.filter { device in hid.first { $0.device == device }?.percent == nil }
        let ble = missing.isEmpty ? [] : bluetooth.read().batteries
        return merge(hid: hid, bluetooth: ble)
    }

    /// Per model in `order`: HID when it has a value, else the Bluetooth reading, else HID's status.
    static func merge(hid: [Battery], bluetooth: [Battery], order: [String] = DeviceModels.bundled.ids) -> [Battery] {
        guard usesRust, let rust else { return Bluetooth.merge(hid: hid, bluetooth: bluetooth, order: order) }
        let merged = rust.mergeBluetooth(hid: hid.map(BatteryReading.init), bluetooth: bluetooth.map(BatteryReading.init))
            .compactMap(Battery.init)
        return order.compactMap { id in merged.first { $0.device == id } }
    }
}

extension Battery {
    /// A Rust reading; nil for a kind or connection this app does not know. A status it does not know (the Linux
    /// "no-access") counts as an error.
    init?(_ r: BatteryReading) {
        guard let kind = Kind(rawValue: r.kind), let connection = Connection(rawValue: r.connection) else { return nil }
        self.init(device: r.device, kind: kind, name: r.name, connection: connection, percent: r.percent.map(Int.init),
                  charging: r.charging, status: Status(rawValue: r.status) ?? .error,
                  lowWarning: r.lowWarning.map(Int.init), raw: r.raw)
    }
}

extension BatteryReading {
    init(_ b: Battery) {
        self.init(device: b.device, name: b.name, kind: b.kind.rawValue, connection: b.connection.rawValue,
                  percent: b.percent.flatMap(UInt8.init(exactly:)), charging: b.charging, status: b.status.rawValue,
                  lowWarning: b.lowWarning.flatMap(UInt8.init(exactly:)), raw: b.raw)
    }
}
