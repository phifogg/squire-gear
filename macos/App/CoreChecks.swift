import Foundation
import SquireCore
import SquireHID

/// Development aids for phase 6 (docs/rust-core.md): compare the Swift and the Rust core on the devices attached.
/// Each runs on a background queue like the app's reads, prints, then quits. They send only the reads the app
/// sends anyway (battery poll, settings reads); nothing is written. `--compare-firmware` is the one that goes online.
enum CoreChecks {
    /// `--read-batteries [N]`: the menu bar poll (HID, then Bluetooth for a device without a value) N times with
    /// the core CoreSwitch picks (`-core swift` for the Swift core, this run only).
    /// `--compare-settings [N]`: every device's settings read N times with both cores in turn, field by field.
    /// `--compare-writes`: the packets both cores would send for a set of sample edits of every kind, built on what
    /// each reads from the device now. Only reads are sent.
    /// `--write-check [--run]`: see CoreWriteCheck; without `--run` reads only.
    /// `--compare-low-battery`: both cores' low-battery rule over every level, warning level, charging flag and
    /// notified state. No device needed.
    /// `--compare-firmware`: the firmware check's request to Gear Link, once through each core (two requests, the
    /// cable pids only), answers compared. No device needed.
    static func runIfAsked() {
        let args = CommandLine.arguments
        for flag in ["--read-batteries", "--compare-settings", "--compare-writes", "--write-check",
                     "--compare-low-battery", "--compare-firmware"] {
            guard let i = args.firstIndex(of: flag) else { continue }
            let count = max(i + 1 < args.count ? Int(args[i + 1]) ?? 1 : 1, 1)
            let done = DispatchSemaphore(value: 0)
            DispatchQueue.global(qos: .utility).async {
                switch flag {
                case "--read-batteries": readBatteries(count)
                case "--compare-settings": compareSettings(count)
                case "--write-check": CoreWriteCheck.run(send: args.contains("--run"))
                case "--compare-low-battery": compareLowBattery()
                case "--compare-firmware": compareFirmware()
                default: compareWrites()
                }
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

    // MARK: planned packets

    private static func compareWrites() {
        print("Planned packets, Swift core vs Rust \(coreVersion()); nothing is written")
        var same = 0, different = 0
        func compare(_ id: String, _ title: String, _ swift: Result<[String], Error>, _ rust: Result<[String], Error>) {
            switch (swift, rust) {
            case let (.success(a), .success(b)) where a == b:
                same += 1
                print("  same     \(title)")
                a.forEach { print("             \($0)") }
            case (.failure(let a), .failure(let b)):
                same += 1
                print("  refused  \(title)\n             swift: \(a)\n             rust:  \(b)")
            default:
                different += 1
                print("  DIFFERENT \(title)\n             swift: \(describe(swift))\n             rust:  \(describe(rust))")
            }
        }
        for model in DeviceModels.bundled.devices {
            switch model.batteryKind {
            case .mouse:
                guard let caps = MouseCapabilities.of(model.id) else { continue }
                let s = HIDReader().readMouseSettings(device: model.id).settings
                print("\(model.id) (\(s.status.rawValue), \(s.connection?.rawValue ?? "-"))")
                guard s.status == .ok else { continue }
                for change in mouseSamples(s, caps: caps) {
                    let swift = Result { try caps.commands(change.change(in: caps), current: s).map { ReplyParser.hex($0.bytes) } }
                    compare(model.id, "\(change)", swift, CoreSwitch.rustPlan(model.id, Edit(change)))
                }
            case .keyboard:
                guard let caps = KeyboardCapabilities.of(model.id) else { continue }
                let k = HIDReader().readKeyboardSettings(device: model.id).settings
                print("\(model.id) (\(k.status.rawValue), \(k.connection?.rawValue ?? "-"))")
                guard k.status == .ok else { continue }
                for change in keyboardSamples(caps) {
                    let swift = Result { try caps.commands(change.change(in: caps), current: k).map { ReplyParser.hex($0.bytes) } }
                    compare(model.id, "\(change)", swift, CoreSwitch.rustPlan(model.id, Edit(change)))
                }
            case nil:
                break
            }
        }
        print("\(same) alike, \(different) different")
    }

    private static func describe(_ r: Result<[String], Error>) -> String {
        switch r {
        case .success(let packets): return packets.joined(separator: " | ")
        case .failure(let error): return "refused: \(error)"
        }
    }

    /// One edit of every kind, a few values each; DPI keeps the colour read for stage 1.
    private static func mouseSamples(_ s: MouseSettings, caps: MouseCapabilities) -> [SettingChange] {
        let colour = s.dpiColors.first ?? RGB(0xff, 0, 0)
        return [
            .led(.logo, LEDState(mode: .static, brightness: 50, color: RGB(0xff, 0x88, 0))),
            .led(.wheel, LEDState(mode: .breathing, brightness: 72, color: RGB(0, 0, 0xff))),
            .led(.side, LEDState(mode: .react, brightness: 100, color: RGB(0, 0xff, 0))),
            .led(.logo, LEDState(mode: .colorCycle, brightness: 40, color: RGB(0, 0, 0))),
            .led(.side, LEDState(mode: .battery, brightness: 60, color: RGB(0, 0, 0))),
            .led(.wheel, LEDState(mode: .off, brightness: 0, color: RGB(0, 0, 0))),
            .power(PowerSetting(offMinutes: 5, lowWarning: 20)),
            .power(PowerSetting(offMinutes: nil, lowWarning: 30)),
            .angleSnapping(true), .angleSnapping(false), .angleTuning(-10), .angleTuning(15),
            .polling(125), .polling(1000),
            .liftoff("low"), .liftoff("high"),
            .surface(0x01), .surface(Command.noSurface),
            .dpi(stage: 1, DPIStage(dpi: 900, color: colour)),
            .dpi(stage: 4, DPIStage(dpi: 42000, color: RGB(0x12, 0x34, 0x56))),
            .activeStage(2), .activeStage(4), .stageCount(3), .stageCount(4),
        ]
    }

    /// Every kind of keyboard edit: sleep, warning, each effect family, off, and per-key colours over two packets.
    private static func keyboardSamples(_ caps: KeyboardCapabilities) -> [KeyboardChange] {
        let keys = caps.perKey.keys.sorted().prefix(20)
        return [
            .sleep(1), .sleep(10), .sleep(nil), .warning(0), .warning(50),
            .light(KeyboardLight(effect: "static", brightness: 80, color: "#ff0000")),
            .light(KeyboardLight(effect: "breathing", brightness: 100, color: "#00ff00", speed: "slow")),
            .light(KeyboardLight(effect: "color-cycle", brightness: 60, color: nil, speed: "fast")),
            .light(KeyboardLight(effect: "reactive", brightness: 100, color: "#ffffff", speed: "normal")),
            .light(KeyboardLight(effect: "starry-night", brightness: 100, color: "#ff0000", speed: "normal",
                                 mode: "double", color2: "#0000ff", background: "#101010")),
            .light(KeyboardLight(effect: "raindrop", brightness: 70, color: "#ffffff", speed: "fast", mode: "random")),
            .light(KeyboardLight(effect: "current", brightness: 100, color: "#00ffff", speed: "slow", mode: "single")),
            .light(KeyboardLight(effect: "rainbow", brightness: 100, color: nil, speed: "normal", gradient: "sunset",
                                 direction: "up", thickness: "strong")),
            .light(KeyboardLight(effect: "ripple", brightness: 100, color: nil, speed: "slow",
                                 gradient: "14:ff0000,57:00ff00,100:0000ff", direction: "none", thickness: "low")),
            .light(KeyboardLight(effect: "quicksand", brightness: 100, color: nil, speed: "normal", gradient: "sunset",
                                 direction: "down", mode: "scale")),
            .light(KeyboardLight(effect: "off", brightness: 0, color: nil)),
            .keys(Dictionary(uniqueKeysWithValues: keys.map { ($0, "#ff8800") })),
        ]
    }

    // MARK: low battery

    private static func compareLowBattery() {
        var cases = 0, different = 0
        for warning in [nil, 0, 10, 20, 50] as [Int?] {
            for percent in [nil] + Array(0...100) as [Int?] {
                for charging in [false, true] {
                    for told in [false, true] {
                        var b = Battery(device: "keris-ii-origin", kind: .mouse, name: "ROG Keris II Origin",
                                        connection: .omni, percent: percent, charging: charging,
                                        status: percent == nil ? .asleep : .ok, lowWarning: warning)
                        b.raw = ""
                        let state = NotificationState(notified: told ? ["keris-ii-origin"] : [])
                        let swift = CoreSwitch.swiftLowBattery([b], state: state)
                        let rust = CoreSwitch.rustLowBattery([b], state: state)
                        cases += 1
                        if swift.notices != rust.notices || swift.state != rust.state {
                            different += 1
                            print("DIFFERENT warning=\(warning.map(String.init) ?? "-") percent=\(percent.map(String.init) ?? "-") "
                                  + "charging=\(charging) notified=\(told)\n  swift: \(swift)\n  rust:  \(rust)")
                        }
                    }
                }
            }
        }
        print("Low-battery rule, Swift core vs Rust \(coreVersion()): \(cases) cases, \(different) different")
    }

    private static func compareFirmware() {
        func fetch(_ request: @escaping () async throws -> [UInt16: Firmware.Published])
            -> Result<[UInt16: Firmware.Published], Error> {
            let done = DispatchSemaphore(value: 0)
            nonisolated(unsafe) var result: Result<[UInt16: Firmware.Published], Error> = .success([:])
            Task.detached {
                do { result = .success(try await request()) } catch { result = .failure(error) }
                done.signal()
            }
            done.wait()
            return result
        }
        let swift = fetch(CoreSwitch.swiftFetchFirmware)
        let rust = fetch(CoreSwitch.rustFetchFirmware)
        func show(_ r: Result<[UInt16: Firmware.Published], Error>) -> String {
            switch r {
            case .success(let found):
                return found.keys.sorted().map { pid in
                    let p = found[pid]!
                    return String(format: "%04x", pid) + ": device \(p.device ?? "-") receiver \(p.receiver ?? "-") "
                        + "tool \(p.tool ?? "-") \(p.toolName ?? "-") (\(p.published ?? "-"))"
                }.joined(separator: "\n  ")
            case .failure(let error): return "failed: \(error.localizedDescription)"
            }
        }
        print("Swift:\n  \(show(swift))\nRust \(coreVersion()):\n  \(show(rust))")
        if case .success(let a) = swift, case .success(let b) = rust {
            print(a == b ? "identical" : "DIFFERENT")
        } else {
            print("not compared (a request failed)")
        }
    }
}
