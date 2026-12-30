import Foundation
import SquireCore

/// The app's one way to the Rust core (squire-ffi, docs/rust-core.md): the device models and their options, battery
/// and settings reads, Apply's verified writes, Show bytes, the lighting value check, presets, the remembered
/// lighting, the low-battery rule and the firmware check. Calls that talk to a device block (device lock, replies):
/// make them off the main thread. Bluetooth levels are read by BluetoothReader (CoreBluetooth) and merged here.
enum RustCore {
    /// One core for the app's lifetime (it holds no open device between calls); nil if it could not start.
    static let core: Core? = {
        do {
            return try Core()
        } catch {
            NSLog("Squire: Rust core unavailable: \(error)")
            return nil
        }
    }()

    /// Shown in the popover's hidden debug section and About.
    static var label: String { "Rust \(coreVersion())" }

    /// The bundled device models, in devices.json order (none if the core could not start).
    static let models: DeviceModels = {
        guard let core, let json = try? core.devices(), let models = try? DeviceModels(json: Data(json.utf8)) else {
            return DeviceModels([])
        }
        return models
    }()

    /// Each mouse model's capabilities, by model id.
    static let mice: [String: MouseCapabilities] = Dictionary(uniqueKeysWithValues: models.devices.compactMap { model in
        guard model.batteryKind == .mouse, let options = try? core?.options(device: model.id),
              let caps = MouseCapabilities(model: model, options: Data(options.utf8)) else { return nil }
        return (model.id, caps)
    })

    /// Each game controller model's capabilities (its sleep and warning), by model id.
    static let controllers: [String: ControllerCapabilities] = Dictionary(
        uniqueKeysWithValues: models.devices.compactMap { model in
            guard model.batteryKind == .gamepad, let options = try? core?.options(device: model.id),
                  let caps = ControllerCapabilities(model: model, options: Data(options.utf8)) else { return nil }
            return (model.id, caps)
        })

    /// Each keyboard model's capabilities, by model id; the lighting value is checked by the core.
    static let keyboards: [String: KeyboardCapabilities] = Dictionary(uniqueKeysWithValues: models.devices.compactMap {
        model in
        guard model.batteryKind == .keyboard, let core, let options = try? core.options(device: model.id) else {
            return nil
        }
        let id = model.id
        let caps = KeyboardCapabilities(
            model: model, options: Data(options.utf8),
            normalize: { light in
                do {
                    return KeyboardLight(try core.lightingValue(device: id, value: LightingEdit(light)))
                } catch {
                    throw Refused(message(error))
                }
            },
            stops: { gradient in
                do {
                    return try core.gradientStops(device: id, gradient: gradient).map { (Int($0.position), $0.color) }
                } catch {
                    throw Refused(message(error))
                }
            })
        return caps.map { (id, $0) }
    })

    /// The reason a Rust call failed, without the error type around it.
    static func message(_ error: Error) -> String {
        if case CoreError.Failed(let message) = error { return message }
        return "\(error)"
    }

    // MARK: batteries

    /// The batteries of every device found over HID, in devices.json order. Blocks.
    static func readBatteries() -> [Battery] {
        guard let core else { return [] }
        do {
            return try core.readBatteries().compactMap(Battery.init)
        } catch {
            NSLog("Squire: battery read failed: \(message(error))")
            return []
        }
    }

    /// The models with a Bluetooth route (Squire reads their GATT level).
    static let bluetoothIds: [String] = core?.bluetoothModels().map(\.device) ?? []

    /// One menu bar poll: HID first; Bluetooth only for a model with a Bluetooth route and no value from a
    /// receiver or the cable (the core's rule in read_all). Blocks: call it from one background queue at a time
    /// (BluetoothReader's rule).
    static func poll(bluetooth: BluetoothReader) -> [Battery] {
        let hid = readBatteries()
        let missing = bluetoothIds.filter { device in hid.first { $0.device == device }?.percent == nil }
        let ble = missing.isEmpty ? [] : bluetooth.read().batteries
        return merge(hid: hid, bluetooth: ble)
    }

    /// Per model in `order`: HID when it has a value, else the Bluetooth reading, else HID's status.
    static func merge(hid: [Battery], bluetooth: [Battery], order: [String] = models.ids) -> [Battery] {
        guard let core else { return hid }
        let merged = core.mergeBluetooth(hid: hid.map(BatteryReading.init), bluetooth: bluetooth.map(BatteryReading.init))
            .compactMap(Battery.init)
        return order.compactMap { id in merged.first { $0.device == id } }
    }

    /// The models the menu bar shows for these readings, in devices.json order: those found, and the first model
    /// of a kind with none found (the core's rule, as the Linux and Windows trays). Without the core: none.
    static func shownModels(_ batteries: [Battery]) -> [DeviceModel] {
        guard let core else { return [] }
        return core.shownModels(batteries: batteries.map(BatteryReading.init)).compactMap { models.model(id: $0) }
    }

    /// The low-battery notices of one poll and the devices notified from now on.
    static func lowBattery(_ batteries: [Battery], notified: Set<String>) -> (notices: [LowBatteryNotice], notified: Set<String>) {
        let check = SquireCore_lowBattery(batteries.map(BatteryReading.init), notified.sorted())
        return (check.notices, Set(check.notified))
    }

    // MARK: settings

    /// The settings of mouse model `id`, as the settings window shows them. Blocks.
    static func readMouseSettings(_ id: String) -> MouseSettings {
        decode(MouseSettings.self, { try core?.readSettings(device: id) }) ?? MouseSettings(status: .error)
    }

    /// The settings of keyboard model `id`. Blocks.
    static func readKeyboardSettings(_ id: String) -> KeyboardSettings {
        decode(KeyboardSettings.self, { try core?.readSettings(device: id) }) ?? KeyboardSettings(status: .error)
    }

    private static func decode<T: Decodable>(_ type: T.Type, _ json: () throws -> String?) -> T? {
        do {
            guard let text = try json() else { return nil }
            return try JSONDecoder().decode(type, from: Data(text.utf8))
        } catch {
            NSLog("Squire: settings read failed: \(message(error))")
            return nil
        }
    }

    /// What the window shows with `--demo`: protocol.json's captures (bundled), parsed by the core. Sends nothing.
    static func demo() -> (batteries: [Battery], settings: [String: Data])? {
        struct Demo: Decodable { let batteries: [Battery] }
        guard let core, let url = Bundle.main.url(forResource: "protocol", withExtension: "json"),
              let text = try? String(contentsOf: url, encoding: .utf8), let json = try? core.demo(protocol: text),
              let data = json.data(using: .utf8), let demo = try? JSONDecoder().decode(Demo.self, from: data),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let settings = object["settings"] as? [String: Any] else { return nil }
        var parts: [String: Data] = [:]
        for (id, value) in settings { parts[id] = try? JSONSerialization.data(withJSONObject: value) }
        return (demo.batteries, parts)
    }

    // MARK: Apply and Show bytes

    /// One verified write of a mouse edit (Apply). Blocks.
    static func writeMouse(_ change: SettingChange, save: Bool, device: String) -> WriteResult {
        guard let core else { return WriteResult(status: .error, message: "Rust core unavailable") }
        do {
            let out = try core.write(device: device, edit: Edit(change), save: save)
            var result = WriteResult(status: WriteResult.Status(rawValue: out.status) ?? .error, sent: out.sent,
                                     saved: out.saved, message: out.message)
            if let back = out.after.flatMap({ try? JSONDecoder().decode(MouseSettings.self, from: Data($0.utf8)) }) {
                result.readBack = back
                if case .led(let zone, _) = change { result.after = back.leds[zone] }
            }
            return result
        } catch {
            return WriteResult(status: .error, message: message(error))
        }
    }

    /// One verified write of a keyboard edit (Apply). Blocks.
    static func writeKeyboard(_ change: KeyboardChange, save: Bool, device: String) -> KeyboardWriteResult {
        guard let core else { return KeyboardWriteResult(status: .error, message: "Rust core unavailable") }
        do {
            let out = try core.write(device: device, edit: Edit(change), save: save)
            var result = KeyboardWriteResult(status: WriteResult.Status(rawValue: out.status) ?? .error, sent: out.sent,
                                             saved: out.saved, message: out.message)
            result.after = out.after.flatMap { try? JSONDecoder().decode(KeyboardSettings.self, from: Data($0.utf8)) }
            return result
        } catch {
            return KeyboardWriteResult(status: .error, message: message(error))
        }
    }

    /// Whether Apply's `edits` (each with whether it saves) would send an untested write to `device` that the user
    /// has not accepted: the window asks first. An edit the core refuses counts as asking (Apply reports it).
    static func needsAcceptance(device: String, edits: [(Edit, Bool)]) -> Bool {
        guard let core else { return false }
        return edits.contains { edit, save in (try? core.needsAcceptance(device: device, edit: edit, save: save)) ?? true }
    }

    /// The user accepted untested writes for `device`: now and in later runs (the state folder's untested.json,
    /// shared with the CLI). Accepted for this run even if it could not be kept.
    static func acceptUntested(device: String) {
        do {
            try core?.acceptUntested(device: device)
        } catch {
            NSLog("Squire: could not remember the choice: \(message(error))")
        }
    }

    /// The device report of `device`: the window's last read (`settings`, the core's JSON) and the write log.
    static func report(device: String, settings: Data?, version: String) throws -> DeviceReport {
        guard let core else { throw Refused("Rust core unavailable") }
        return try core.report(device: device, settings: settings.map { String(decoding: $0, as: UTF8.self) },
                               version: version)
    }

    /// A change's packets as they go out to `device` (report ID + command, the padding left out), for Show bytes.
    /// One built on a read is built on `settings`.
    static func packets(_ edit: Edit, device: String, settings: Data?, connection: Battery.Connection?) throws -> [String] {
        guard let core else { throw Refused("Rust core unavailable") }
        do {
            let json = settings.map { String(decoding: $0, as: UTF8.self) }
            guard let commands = try core.planned(device: device, edit: edit, settings: json) else { return [] }
            return try commands.map { try line(core, device, $0, connection) + " …" }
        } catch let refused as Refused {
            throw refused
        } catch {
            throw Refused(message(error))
        }
    }

    /// The save as it goes out to `device`, for Show bytes; nil for a model without one.
    static func saveLine(device: String, connection: Battery.Connection?) -> String? {
        guard let core, let options = try? core.options(device: device),
              let object = try? JSONSerialization.jsonObject(with: Data(options.utf8)) as? [String: Any],
              let save = object["save_command"] as? String else { return nil }
        return (try? line(core, device, save, connection)).map { $0 + " …  (save)" }
    }

    /// `command` (hex) framed for the route, cut to the report ID and the command.
    private static func line(_ core: Core, _ device: String, _ command: String, _ connection: Battery.Connection?) throws
        -> String {
        // the cable and a dongle frame alike (no report ID); everything else goes as on the Omni
        let route = connection == .wired || connection == .dongle ? connection!.rawValue : "omni"
        let packet = try core.packet(device: device, connection: route, command: command)
        let count = command.split(separator: " ").count + 1
        return packet.split(separator: " ").prefix(count).joined(separator: " ")
    }

    // MARK: keyboard memory and presets (Squire's state folder, shared with the CLI and the Linux window)

    /// The lighting Squire last saved to `profile`, if the keyboard still runs `effect`.
    static func rememberedLighting(_ device: String, profile: Int?, effect: String?) -> KeyboardLight? {
        (try? core?.rememberedLighting(device: device, profile: profile.map(Int64.init), effect: effect))
            .flatMap { $0 }.map(KeyboardLight.init)
    }

    static func rememberLighting(_ device: String, _ light: KeyboardLight, profile: Int) {
        do {
            try core?.rememberLighting(device: device, profile: Int64(profile), value: LightingEdit(light))
        } catch {
            NSLog("Squire: lighting not remembered: \(message(error))")
        }
    }

    /// The user's presets, {name: {key id: "#rrggbb"}}, and the built-in ones for the layout in the core's order.
    static func keyPresets(_ device: String, iso: Bool?)
        -> (saved: [String: [UInt8: String]], builtin: [(name: String, keys: [UInt8: String])]) {
        let all = (try? core?.keyPresets(device: device, iso: iso)) ?? []
        var saved: [String: [UInt8: String]] = [:]
        for preset in all where !preset.builtin { saved[preset.name] = preset.keys }
        return (saved, all.filter(\.builtin).map { ($0.name, $0.keys) })
    }

    static func saveKeyPreset(_ device: String, name: String, keys: [UInt8: String]) throws {
        guard let core else { throw Refused("Rust core unavailable") }
        do {
            try core.saveKeyPreset(device: device, name: name, keys: keys)
        } catch {
            throw Refused(message(error))
        }
    }

    static func deleteKeyPreset(_ device: String, name: String) {
        _ = try? core?.deleteKeyPreset(device: device, name: name)
    }

    // MARK: firmware

    /// The installed versions (the settings reads) and one request to Gear Link, compared. Blocks.
    static func checkFirmware() throws -> [Firmware.Check] {
        guard let core else { throw Refused("Rust core unavailable") }
        do {
            return try core.checkFirmware().map(Firmware.Check.init)
        } catch {
            throw Refused(message(error))
        }
    }

    /// The core's version rules for the firmware page and notices.
    static let firmwareRules = Firmware.Rules(
        status: { check in
            let s = firmwareStatus(check: FirmwareCheck(check))
            return (Firmware.Status(rawValue: s.status) ?? .unknown, s.text)
        },
        shown: { version, missing in firmwareShown(version: version, missing: missing) },
        succeeded: { checks in firmwareSucceeded(checks: checks.map(FirmwareCheck.init)) })

    static func firmwareNotice(_ check: Firmware.Check) -> (title: String, body: String) {
        let n = SquireCore_firmwareNotice(FirmwareCheck(check))
        return (n.title, n.body)
    }

    static func firmwareIsDue(_ state: Firmware.State, now: TimeInterval) -> Bool {
        SquireCore_firmwareIsDue(state.checked, state.attempted, now)
    }
}

// The generated free functions under names that do not clash with RustCore's.
private func SquireCore_lowBattery(_ batteries: [BatteryReading], _ notified: [String]) -> LowBatteryCheck {
    lowBattery(batteries: batteries, notified: notified)
}

private func SquireCore_firmwareNotice(_ check: FirmwareCheck) -> FirmwareNotice { firmwareNotice(check: check) }

private func SquireCore_firmwareIsDue(_ checked: Double?, _ attempted: Double?, _ now: Double) -> Bool {
    firmwareIsDue(checked: checked, attempted: attempted, now: now)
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

extension LightingEdit {
    init(_ l: KeyboardLight) {
        self.init(effect: l.effect, brightness: Int64(l.brightness), color: l.color, speed: l.speed, gradient: l.gradient,
                  direction: l.direction, thickness: l.thickness, mode: l.mode, color2: l.color2, background: l.background)
    }
}

extension KeyboardLight {
    init(_ l: LightingEdit) {
        self.init(effect: l.effect, brightness: Int(l.brightness), color: l.color, speed: l.speed, gradient: l.gradient,
                  direction: l.direction, thickness: l.thickness, mode: l.mode, color2: l.color2, background: l.background)
    }
}

extension FirmwareCheck {
    init(_ c: Firmware.Check) {
        self.init(device: c.device, name: c.name, installed: c.installed, published: c.published, update: c.update,
                  note: c.note, receiverOf: c.receiverOf)
    }
}

extension Firmware.Check {
    init(_ c: FirmwareCheck) {
        self.init(device: c.device, name: c.name, installed: c.installed, published: c.published, update: c.update,
                  note: c.note, receiverOf: c.receiverOf)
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
        case .dpi(let stage, let value): self = .dpi(stage: Int64(stage), dpi: Int64(value.dpi), color: value.color?.hex)
        case .activeStage(let stage): self = .activeStage(stage: Int64(stage))
        case .stageCount(let count): self = .stageCount(count: Int64(count))
        }
    }

    /// A keyboard edit of the settings window, as the Rust core takes it.
    init(_ change: KeyboardChange) {
        switch change {
        case .sleep(let minutes): self = .kbSleep(minutes: minutes.map(Int64.init))
        case .warning(let percent): self = .kbWarning(percent: Int64(percent))
        case .light(let l): self = .kbLighting(light: LightingEdit(l))
        case .keys(let keys): self = .kbKeys(colours: keys)
        case .power(let p): self = .power(offMinutes: p.minutes.map(Int64.init), lowWarning: Int64(p.warning))
        case .padLight(let w):
            self = .padLight(zone: w.zone, effect: w.effect, brightness: Int64(w.brightness), color: w.color,
                             speed: w.speed, direction: w.direction)
        case .padVibration(let levels):
            self = .padVibration(levels: levels.mapValues { Int64($0) })
        }
    }
}
