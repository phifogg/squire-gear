import Foundation
import SquireCore
import SquireHID

/// Development aids for phase 6 (docs/rust-core.md): compare the Swift and the Rust core on the devices attached.
/// Each runs on a background queue like the app's reads, prints, then quits. They send only the reads the app
/// sends anyway (battery poll, settings reads); nothing is written.
enum CoreChecks {
    /// `--read-batteries [N]`: the menu bar poll (HID, then Bluetooth for a device without a value) N times with
    /// the core CoreSwitch picks (`-core rust` for this run only).
    /// `--compare-settings [N]`: every device's settings read N times with both cores in turn, field by field.
    static func runIfAsked() {
        let args = CommandLine.arguments
        for flag in ["--read-batteries", "--compare-settings"] {
            guard let i = args.firstIndex(of: flag) else { continue }
            let count = max(i + 1 < args.count ? Int(args[i + 1]) ?? 1 : 1, 1)
            let done = DispatchSemaphore(value: 0)
            DispatchQueue.global(qos: .utility).async {
                flag == "--read-batteries" ? readBatteries(count) : compareSettings(count)
                done.signal()
            }
            done.wait()
            exit(0)
        }
    }

    private static func readBatteries(_ count: Int) {
        print("Core: \(CoreSwitch.label)")
        let bluetooth = BluetoothReader()
        for n in 1...count {
            let line = CoreSwitch.poll(bluetooth: bluetooth).map { b in
                "\(b.device) \(b.connection.rawValue) \(b.percent.map { "\($0) %" } ?? "-") "
                    + "charging=\(b.charging) status=\(b.status.rawValue) warn=\(b.lowWarning.map(String.init) ?? "-")"
            }
            print("\(n)/\(count): " + line.joined(separator: ", "))
        }
    }

    /// Exit code stays 0; the output says "identical" or lists each field that differs.
    private static func compareSettings(_ count: Int) {
        print("Swift core vs Rust \(coreVersion())")
        for n in 1...count {
            for model in DeviceModels.bundled.devices {
                switch model.batteryKind {
                case .mouse:
                    let swift = HIDReader().readMouseSettings(device: model.id).settings
                    let rust = CoreSwitch.rustMouseSettings(model.id)
                    report(n, count, model.id, swift.status.rawValue, swift.connection, swift, rust)
                case .keyboard:
                    let swift = HIDReader().readKeyboardSettings(device: model.id).settings
                    let rust = CoreSwitch.rustKeyboardSettings(model.id)
                    report(n, count, model.id, swift.status.rawValue, swift.connection, swift, rust)
                case nil:
                    break
                }
            }
        }
    }

    private static func report<T: Equatable>(_ n: Int, _ count: Int, _ id: String, _ status: String,
                                             _ connection: Battery.Connection?, _ swift: T, _ rust: T) {
        let route = "\(status), \(connection?.rawValue ?? "-")"
        if swift == rust {
            print("\(n)/\(count) \(id) (\(route)): identical")
            return
        }
        print("\(n)/\(count) \(id) (\(route)): DIFFERENT")
        let rustFields = Dictionary(Mirror(reflecting: rust).children.compactMap { c in c.label.map { ($0, c.value) } },
                                    uniquingKeysWith: { a, _ in a })
        for child in Mirror(reflecting: swift).children {
            guard let label = child.label, let other = rustFields[label] else { continue }
            if (child.value as? AnyHashable) != (other as? AnyHashable) {
                print("    \(label): swift=\(child.value)  rust=\(other)")
            }
        }
    }
}
