import Foundation
import SquireCore
import SquireHID

/// Which core reads the devices while the app moves to the Rust core (phase 6, docs/rust-core.md). The Rust core
/// is the default since 2026-12-14; the Swift core stays as a fallback until it is removed. Hidden setting, read
/// at every poll, so no restart is needed (`-core swift` on the command line: for one run):
///
///     defaults write io.github.phifogg.squire core swift    # back to the Swift core
///     defaults delete io.github.phifogg.squire core         # Rust core (the default)
///
/// If the Rust core cannot start, the Swift core reads. Moved: the battery reads (menu bar poll, the settings window's sidebar) with the Bluetooth merge, the
/// settings reads (the settings window's pages, the firmware check's installed versions), Apply's writes (one
/// verified write per edit; the order, the single save and the lighting memory stay in the pages) and the
/// low-battery rule (which devices to notify; the notified set stays in UserDefaults) and the firmware check's
/// request to Gear Link (comparing and notifying stay in Swift).
enum CoreSwitch {
    static let key = "core"

    static var usesRust: Bool { UserDefaults.standard.string(forKey: key) != "swift" && rust != nil }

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

    /// The settings of mouse model `id`, as the settings window shows them. Blocks: call it off the main thread.
    static func readMouseSettings(_ id: String) -> MouseSettings {
        usesRust ? rustMouseSettings(id) : HIDReader().readMouseSettings(device: id).settings
    }

    /// The settings of keyboard model `id`. Blocks: call it off the main thread.
    static func readKeyboardSettings(_ id: String) -> KeyboardSettings {
        usesRust ? rustKeyboardSettings(id) : HIDReader().readKeyboardSettings(device: id).settings
    }

    /// The Rust core's read whatever the switch says (`--compare-settings`).
    static func rustMouseSettings(_ id: String) -> MouseSettings {
        guard let rust else { return MouseSettings(status: .error) }
        do {
            return MouseSettings(try rust.readMouseSettings(device: id))
        } catch {
            NSLog("Squire: Rust mouse settings read failed: \(error)")
            return MouseSettings(status: .error)
        }
    }

    static func rustKeyboardSettings(_ id: String) -> KeyboardSettings {
        guard let rust else { return KeyboardSettings(status: .error) }
        do {
            return KeyboardSettings(try rust.readKeyboardSettings(device: id))
        } catch {
            NSLog("Squire: Rust keyboard settings read failed: \(error)")
            return KeyboardSettings(status: .error)
        }
    }

    /// The packets the Rust core would send for `edit` to model `id` now, as hex (`--compare-writes`). Reads the
    /// device for an edit built on the current value; writes nothing.
    static func rustPlan(_ id: String, _ edit: Edit) -> Result<[String], Error> {
        guard let rust else { return .failure(CoreError.Failed(message: "Rust core unavailable")) }
        return Result { try rust.planWrite(device: id, edit: edit) }
    }

    /// One verified write of a mouse edit (Apply). Blocks: call it off the main thread.
    static func writeMouse(_ change: SettingChange, save: Bool, device: String) -> WriteResult {
        usesRust ? rustWriteMouse(change, save: save, device: device)
            : HIDReader().write(change, save: save, device: device).result
    }

    /// The Rust core's write whatever the switch says (`--write-check`).
    static func rustWriteMouse(_ change: SettingChange, save: Bool, device: String) -> WriteResult {
        guard let rust else { return WriteResult(status: .error, message: "Rust core unavailable") }
        do {
            let out = try rust.write(device: device, edit: Edit(change), save: save)
            var result = WriteResult(status: WriteResult.Status(rawValue: out.status) ?? .error, sent: out.sent,
                                     saved: out.saved, message: out.message)
            if let back = out.mouseAfter.map(MouseSettings.init) {
                result.readBack = back
                if case .led(let zone, _) = change { result.after = back.leds[zone] }
            }
            return result
        } catch {
            return WriteResult(status: .error, message: message(error))
        }
    }

    /// One verified write of a keyboard edit (Apply). Blocks: call it off the main thread.
    static func writeKeyboard(_ change: KeyboardChange, save: Bool, device: String) -> KeyboardWriteResult {
        usesRust ? rustWriteKeyboard(change, save: save, device: device)
            : HIDReader().writeKeyboard(change, save: save, device: device).result
    }

    /// The Rust core's write whatever the switch says (`--write-check`).
    static func rustWriteKeyboard(_ change: KeyboardChange, save: Bool, device: String) -> KeyboardWriteResult {
        guard let rust else { return KeyboardWriteResult(status: .error, message: "Rust core unavailable") }
        do {
            let out = try rust.write(device: device, edit: Edit(change), save: save)
            var result = KeyboardWriteResult(status: WriteResult.Status(rawValue: out.status) ?? .error, sent: out.sent,
                                             saved: out.saved, message: out.message)
            result.after = out.keyboardAfter.map(KeyboardSettings.init)
            return result
        } catch {
            return KeyboardWriteResult(status: .error, message: message(error))
        }
    }

    /// The reason a Rust call failed, without the error type around it.
    private static func message(_ error: Error) -> String {
        if case CoreError.Failed(let message) = error { return message }
        return "\(error)"
    }

    /// The low-battery notices of one poll and the notified set from now on.
    static func lowBattery(_ batteries: [Battery], state: NotificationState)
        -> (notices: [LowBatteryNotice], state: NotificationState) {
        usesRust ? rustLowBattery(batteries, state: state) : swiftLowBattery(batteries, state: state)
    }

    /// The Swift core's rule (`--compare-low-battery`).
    static func swiftLowBattery(_ batteries: [Battery], state: NotificationState)
        -> (notices: [LowBatteryNotice], state: NotificationState) {
        let outcome = LowBattery.evaluate(batteries, state: state)
        let notices = outcome.toNotify.map { b in
            LowBatteryNotice(device: b.device, title: "\(b.name): battery low",
                             body: "\(b.percent ?? 0)% left (device warning level "
                                 + "\(b.lowWarning ?? SquireProtocol.defaultLowWarning)%)")
        }
        return (notices, outcome.state)
    }

    /// The Rust core's rule whatever the switch says (`--compare-low-battery`).
    static func rustLowBattery(_ batteries: [Battery], state: NotificationState)
        -> (notices: [LowBatteryNotice], state: NotificationState) {
        let check = ffiLowBattery(batteries.map(BatteryReading.init), state.notified.sorted())
        return (check.notices, NotificationState(notified: Set(check.notified)))
    }

    /// One menu bar poll: HID first; Bluetooth only for a device without a value from the Omni or the cable.
    /// Blocks: call it from one background queue at a time (BluetoothReader's rule).
    /// What Gear Link publishes for the bundled models, keyed by cable pid: one HTTPS request carrying those pids
    /// (User-Agent "Squire"), none if no model names Gear Link.
    static func fetchFirmware() async throws -> [UInt16: Firmware.Published] {
        usesRust ? try await rustFetchFirmware() : try await swiftFetchFirmware()
    }

    static func swiftFetchFirmware() async throws -> [UInt16: Firmware.Published] {
        let pids = Firmware.gearlinkPIDs(DeviceModels.bundled)
        guard !pids.isEmpty else { return [:] }
        var request = URLRequest(url: Firmware.gearlinkURL(pids: pids), timeoutInterval: 10)
        request.setValue("Squire", forHTTPHeaderField: "User-Agent")   // the pid is all that is sent
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        let (data, response) = try await URLSession.shared.data(for: request)
        if let http = response as? HTTPURLResponse, http.statusCode != 200 {
            throw URLError(.badServerResponse)
        }
        return try Firmware.parseGearlink(data)
    }

    /// The Rust core's request, made on a background thread (it blocks for up to its timeout).
    static func rustFetchFirmware() async throws -> [UInt16: Firmware.Published] {
        guard let rust else { throw CoreFailure(message: "Rust core unavailable") }
        let found: [PublishedFirmware]
        do {
            found = try await Task.detached { try rust.fetchFirmware() }.value
        } catch {
            throw CoreFailure(message: message(error))
        }
        var published: [UInt16: Firmware.Published] = [:]
        for p in found {
            published[p.pid] = Firmware.Published(device: p.device, receiver: p.receiver, tool: p.tool,
                                                  toolName: p.toolName, published: p.published)
        }
        return published
    }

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

extension MouseSettings {
    /// A Rust read. Spellings the app does not know (an LED zone, a colour) are left out; an unknown status is
    /// an error.
    init(_ r: MouseSettingsReading) {
        self.init(name: r.name, connection: Battery.Connection(rawValue: r.connection),
                  status: Status(rawValue: r.status) ?? .error)
        profile = r.profile.map(Int.init)
        dpiStage = r.dpiStage.map(Int.init)
        dpiStageCount = r.dpiStageCount.map(Int.init)
        dpi = r.dpi.map { $0.map(Int.init) }
        dpiXY = r.dpiXy.map { $0.map(Int.init) }
        dpiColors = r.dpiColors.compactMap { RGB(hex: $0) }
        pollingHz = r.pollingHz.map(Int.init)
        pollingRaw = r.pollingRaw
        debounceIndex = r.debounceIndex.map(Int.init)
        debounceMs = r.debounceMs.map(Int.init)
        angleSnapping = r.angleSnapping
        angleTuning = r.angleTuning.map(Int.init)
        liftoff = r.liftoff
        surfaceID = r.surfaceId
        surfaceParams = r.surfaceParams.map { $0.split(separator: " ").compactMap { UInt8($0, radix: 16) } }
        for led in r.leds {
            guard let zone = LEDZone(rawValue: led.zone), let color = RGB(hex: led.color) else { continue }
            leds[zone] = LEDState(mode: LEDMode(rustName: led.mode), brightness: Int(led.brightness), color: color)
        }
        powerOffMinutes = r.powerOffMinutes.map(Int.init)
        lowWarning = r.lowWarning.map(Int.init)
        firmware = r.firmware
        receiverFirmware = r.receiverFirmware
        raw = r.raw
    }
}

extension KeyboardSettings {
    /// A Rust read; an unknown status is an error.
    init(_ r: KeyboardSettingsReading) {
        self.init(name: r.name, connection: Battery.Connection(rawValue: r.connection),
                  status: Status(rawValue: r.status) ?? .error)
        profile = r.profile.map(Int.init)
        lightMode = r.lightMode
        layoutID = r.layoutId.map(Int.init)
        layout = r.layout
        iso = r.iso
        sleepMinutes = r.sleepMinutes.map(Int.init)
        lowWarning = r.lowWarning.map(Int.init)
        firmware = r.firmware
        receiverFirmware = r.receiverFirmware
        raw = r.raw
    }
}

extension LEDMode {
    /// A mode name as the Rust core spells it: a named mode, or `0x..` for a byte the model does not name.
    init(rustName name: String) {
        if let mode = LEDMode(name: name) {
            self = mode
        } else {
            self = .unknown(name.hasPrefix("0x") ? UInt8(name.dropFirst(2), radix: 16) ?? 0 : 0)
        }
    }
}

extension Edit {
    /// A mouse edit of the settings window, as the Rust core takes it.
    init(_ change: SettingChange) {
        switch change {
        case .led(let zone, let led):
            self = .led(zone: zone.rawValue, mode: led.mode.name, brightness: Int64(led.brightness), color: led.color.hex)
        case .power(let p): self = .power(offMinutes: p.offMinutes.map(Int64.init), lowWarning: Int64(p.lowWarning))
        case .angleSnapping(let on): self = .angleSnapping(on: on)
        case .angleTuning(let degrees): self = .angleTuning(degrees: Int64(degrees))
        case .liftoff(let value): self = .liftoff(liftoff: value)
        case .surface(let id): self = .surface(id: Int64(id))
        case .polling(let hz): self = .polling(hz: Int64(hz))
        case .dpi(let stage, let value): self = .dpi(stage: Int64(stage), dpi: Int64(value.dpi), color: value.color.hex)
        case .activeStage(let stage): self = .activeStage(stage: Int64(stage))
        case .stageCount(let count): self = .stageCount(count: Int64(count))
        }
    }

    /// A keyboard edit of the settings window, as the Rust core takes it.
    init(_ change: KeyboardChange) {
        switch change {
        case .sleep(let minutes): self = .kbSleep(minutes: minutes.map(Int64.init))
        case .warning(let percent): self = .kbWarning(percent: Int64(percent))
        case .light(let l):
            self = .kbLighting(light: LightingEdit(
                effect: l.effect, brightness: Int64(l.brightness), color: l.color, speed: l.speed, gradient: l.gradient,
                direction: l.direction, thickness: l.thickness, mode: l.mode, color2: l.color2, background: l.background))
        case .keys(let keys): self = .kbKeys(colours: keys)
        }
    }
}

/// A Rust core error with its message as the description the window shows.
struct CoreFailure: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

/// The Rust core's low-battery rule under a name that does not clash with `CoreSwitch.lowBattery`.
private func ffiLowBattery(_ batteries: [BatteryReading], _ notified: [String]) -> LowBatteryCheck {
    lowBattery(batteries: batteries, notified: notified)
}
