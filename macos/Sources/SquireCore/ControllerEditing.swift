import Foundation

// Logic of a game controller's page (Raikiri II), same as squire-ui's pages/keyboard_logic.rs for a model with the
// `power` capability: its sleep timer and low-battery warning, written together in one packet (the full-charge
// light byte in it is the core's business). UI-free so it can be tested.

/// The capabilities of one game controller model, from the core's options (`power`, `pad_lighting`,
/// `pad_vibration`).
public struct ControllerCapabilities: Sendable {
    public let model: DeviceModel
    /// Minutes until sleep, nil = never, in devices.json order.
    public let sleepMinutes: [Int?]
    /// In %, 0 = never.
    public let warningLevels: [Int]
    /// Its light zones, if it has any.
    public let lights: PadLighting?
    /// Its vibration motors in devices.json's order, if it has any.
    public let vibrationMotors: [String]?

    /// From the core's options for `model` (JSON); nil if the model is not a game controller with a power write.
    public init?(model: DeviceModel, options: Data) {
        guard model.batteryKind == .gamepad, let o = try? JSONDecoder().decode(ControllerOptions.self, from: options),
              let power = o.power else { return nil }
        self.model = model
        sleepMinutes = power.powerOffMinutes
        warningLevels = power.warningLevels
        lights = o.padLighting
        vibrationMotors = o.padVibration?.motors
    }

    /// The warning levels as offered: 10..50 %, then never (0).
    public var warningChoices: [Int] {
        warningLevels.filter { $0 > 0 }.sorted() + (warningLevels.contains(0) ? [0] : [])
    }
}

/// A controller's sleep (minutes, nil = never) and warning (%, 0 = never) as Apply writes them: always both.
public struct ControllerPower: Equatable, Hashable, Sendable {
    public var minutes: Int?
    public var warning: Int
    public init(minutes: Int?, warning: Int) {
        self.minutes = minutes
        self.warning = warning
    }
}

public enum ControllerEditing {
    /// One write carries both values, so both must be ones Squire can write back.
    public static func canEdit(_ k: KeyboardSettings, caps: ControllerCapabilities) -> Bool {
        guard let warning = k.lowWarning, caps.warningLevels.contains(warning) else { return false }
        return caps.sleepMinutes.contains(k.sleepMinutes)
    }

    /// Sleep chosen: kept pending with the warning, or dropped when both are back to what the controller has.
    public static func editSleep(_ k: KeyboardSettings, _ pending: ControllerPower?, _ minutes: Int?) -> ControllerPower? {
        var next = pending ?? current(k)
        next.minutes = minutes
        return next == current(k) ? nil : next
    }

    /// Warning chosen: kept pending with the sleep, or dropped when both are back to what the controller has.
    public static func editWarning(_ k: KeyboardSettings, _ pending: ControllerPower?, _ percent: Int) -> ControllerPower? {
        var next = pending ?? current(k)
        next.warning = percent
        return next == current(k) ? nil : next
    }

    /// The values as read.
    public static func current(_ k: KeyboardSettings) -> ControllerPower {
        ControllerPower(minutes: k.sleepMinutes, warning: k.lowWarning ?? 0)
    }

    /// The settings as they will be after Apply (the card's summary).
    public static func preview(_ k: KeyboardSettings, _ pending: ControllerPower?) -> KeyboardSettings {
        var p = k
        if let pending {
            p.sleepMinutes = pending.minutes
            p.lowWarning = pending.warning
        }
        return p
    }

    public static func applyStatus(_ pending: ControllerPower?) -> String {
        applyStatus(changes: pending.map { [KeyboardChange.power($0)] } ?? [])
    }

    /// The line above Revert / Apply for the changes Apply writes.
    public static func applyStatus(changes: [KeyboardChange]) -> String {
        guard !changes.isEmpty else {
            return "Showing the values read from the controller. Nothing is sent until you click Apply."
        }
        return "Not sent yet: \(changes.map(\.title).joined(separator: ", ")). Apply writes it to the controller, "
            + "reads it back and saves it."
    }

    /// The alert line for a write that did not go through.
    public static func failureText(_ change: KeyboardChange, _ result: KeyboardWriteResult) -> String {
        let texts: [WriteResult.Status: String] = [
            .asleep: "The controller is asleep. Press a button and click Apply again.",
            .ok: "Written to the controller's memory but not saved (lost when it is switched off).",
            .mismatch: "The controller did not take the new value (read back differs). Nothing was saved.",
            .noResponse: "The controller did not answer. Press a button and click Apply again.",
        ]
        let text = texts[result.status] ?? "\(result.status.rawValue) \(result.message)"
        let detail = result.status == .ok && !result.message.isEmpty ? " (\(result.message))" : ""
        return "\(change.title): \(text)\(detail)"
    }
}

/// The parts of the core's options a controller's page uses.
struct ControllerOptions: Decodable {
    let power: MouseOptions.Power?
    let padLighting: PadLighting?
    let padVibration: Vibration?
    struct Vibration: Decodable { let motors: [String] }
    enum CodingKeys: String, CodingKey { case power, padLighting = "pad_lighting", padVibration = "pad_vibration" }
}

// MARK: lights

/// One light zone as the controller reports it (the core's PadLight; effect, direction and speed are devices.json
/// names, or `0x..` for a byte the model does not name).
public struct PadLight: Hashable, Sendable, Codable {
    public var effect: String
    public var brightness: Int
    public var color: String
    public var direction: String
    public var random: Bool
    public var speed: String

    public init(effect: String, brightness: Int, color: String, direction: String = "clockwise",
                random: Bool = false, speed: String = "normal") {
        self.effect = effect
        self.brightness = brightness
        self.color = color
        self.direction = direction
        self.random = random
        self.speed = speed
    }
}

/// One effect of a controller's lights and what it shows (the core's options).
public struct PadEffect: Hashable, Sendable, Decodable {
    public let name: String
    public let writable: Bool
    /// Only for every zone at once.
    public let allOnly: Bool
    public let direction: Bool
    public let color: Bool
    public let speed: Bool
    enum CodingKeys: String, CodingKey { case name, writable, allOnly = "all_only", direction, color, speed }
}

/// A controller's light zones as the core's options give them.
public struct PadLighting: Hashable, Sendable, Decodable {
    /// Every zone, the shared one first.
    public let zones: [String]
    /// The zone that sets every zone at once (no read of its own).
    public let sharedZone: String
    public let effects: [PadEffect]
    public let speeds: [String]
    public let defaultSpeed: String
    public let directions: [String]
    enum CodingKeys: String, CodingKey {
        case zones, sharedZone = "shared_zone", effects, speeds, defaultSpeed = "default_speed", directions
    }

    /// The zones with a read of their own (left, right, logo).
    public var readZones: [String] { zones.filter { $0 != sharedZone } }

    public func effect(_ name: String) -> PadEffect? { effects.first { $0.name == name } }
}

/// One light zone's write, as the core's `pad_light` edit takes it.
public struct PadLightWrite: Hashable, Sendable {
    public var zone: String
    public var effect: String
    public var brightness: Int
    public var color: String
    /// nil = the model's default.
    public var speed: String?
    /// Only for an effect with one.
    public var direction: String?
}

/// A light zone's edit not sent yet.
public struct PadLightEdit: Hashable, Sendable {
    public var zone: String
    public var light: PadLight
    public init(zone: String, light: PadLight) {
        self.zone = zone
        self.light = light
    }
}

/// A controller's lights on its page, same as squire-ui's pad_logic.rs: the shared zone (all) sets every zone at
/// once and shows the first zone read; an edit of it replaces the single zones' edits, a single zone's edit after it
/// is written after it; an edit back to what the zone shows is dropped.
public enum ControllerLights {
    public static func zoneName(_ zone: String) -> String {
        zone == "all" ? "All zones" : zone.prefix(1).uppercased() + zone.dropFirst()
    }

    public static func changeTitle(_ zone: String) -> String { "Lights: \(zoneName(zone))" }

    public static func effectName(_ effect: String) -> String {
        switch effect {
        case "color-cycle": return "Color cycle"
        case "battery": return "Battery level"
        default:
            if effect.hasPrefix("0x") { return "Unknown (\(effect))" }
            let words = effect.replacingOccurrences(of: "-", with: " ")
            return words.prefix(1).uppercased() + words.dropFirst()
        }
    }

    /// A speed or direction for people.
    public static func choiceName(_ name: String) -> String {
        name == "counter-clockwise" ? "Counter-clockwise" : name.prefix(1).uppercased() + name.dropFirst()
    }

    /// The effects offered for `zone`: the writable ones (rainbow and comet only for every zone at once); the one
    /// shown first if Squire does not write it.
    public static func effectChoices(_ l: PadLighting, zone: String, shown: String?) -> [String] {
        let shared = zone == l.sharedZone
        var out = l.effects.filter { $0.writable && (shared || !$0.allOnly) }.map(\.name)
        if let shown, !out.contains(shown) { out.insert(shown, at: 0) }
        return out
    }

    public static func writable(_ l: PadLighting, zone: String, effect: String) -> Bool {
        effectChoices(l, zone: zone, shown: nil).contains(effect)
    }

    private static func readZones(_ l: PadLighting, _ k: KeyboardSettings) -> [String] {
        l.readZones.filter { k.lights[$0] != nil }
    }

    /// Whether two lights look the same: the effect and what it shows; off shows nothing else.
    public static func same(_ l: PadLighting, _ a: PadLight, _ b: PadLight) -> Bool {
        guard a.effect == b.effect else { return false }
        if a.effect == "off" { return true }
        let e = l.effect(a.effect)
        return a.brightness == b.brightness
            && (e?.color != true || a.color == b.color)
            && (e?.speed != true || a.speed == b.speed)
            && (e?.direction != true || a.direction == b.direction)
    }

    /// Whether every zone read shows the same light.
    public static func alike(_ l: PadLighting, _ k: KeyboardSettings) -> Bool {
        let lights = readZones(l, k).compactMap { k.lights[$0] }
        guard let first = lights.first else { return false }
        return lights.allSatisfy { same(l, first, $0) }
    }

    /// The zone the editor shows first: all zones while they show the same, else the first zone.
    public static func firstZone(_ l: PadLighting, _ k: KeyboardSettings) -> String {
        if alike(l, k) || k.lights.isEmpty { return l.sharedZone }
        return readZones(l, k).first ?? l.sharedZone
    }

    /// What `zone` shows: its edit, else the edit of every zone, else what was read; the shared zone shows the
    /// first zone read. nil: not read.
    public static func shown(_ l: PadLighting, _ k: KeyboardSettings, _ pending: [PadLightEdit], zone: String)
        -> PadLight? {
        func edited(_ z: String) -> PadLight? { pending.first { $0.zone == z }?.light }
        if let v = edited(zone) { return v }
        if zone == l.sharedZone { return readZones(l, k).first.flatMap { k.lights[$0] } }
        return edited(l.sharedZone) ?? k.lights[zone]
    }

    /// The lights as they will be after Apply.
    public static func preview(_ l: PadLighting, _ k: KeyboardSettings, _ pending: [PadLightEdit]) -> KeyboardSettings {
        var p = k
        for zone in l.readZones { if let v = shown(l, k, pending, zone: zone) { p.lights[zone] = v } }
        return p
    }

    /// An edit of `zone`. A new effect keeps brightness and colour (full brightness after off), gets the first
    /// direction or the default speed when the shown one is none of the model's. Unchanged when not read or when
    /// the effect cannot be written there.
    public static func edit(_ l: PadLighting, _ k: KeyboardSettings, _ pending: [PadLightEdit], zone: String,
                            _ change: (inout PadLight) -> Void) -> [PadLightEdit] {
        guard var v = shown(l, k, pending, zone: zone) else { return pending }
        let before = v.effect
        change(&v)
        if v.effect != before {
            if before == "off" && v.brightness == 0 { v.brightness = 100 }
            if !l.directions.contains(v.direction) { v.direction = l.directions.first ?? "" }
            if !l.speeds.contains(v.speed) { v.speed = l.defaultSpeed }
        }
        v.random = false   // never written
        guard writable(l, zone: zone, effect: v.effect), (0...100).contains(v.brightness) else { return pending }
        var next = pending
        if zone == l.sharedZone {
            let zones = readZones(l, k)
            let unchanged = !zones.isEmpty && zones.allSatisfy { z in k.lights[z].map { same(l, $0, v) } ?? false }
            return unchanged ? [] : [PadLightEdit(zone: zone, light: v)]
        }
        next.removeAll { $0.zone == zone }
        if let base = shown(l, k, next, zone: zone), same(l, base, v) { return next }
        next.append(PadLightEdit(zone: zone, light: v))
        return next.sorted { (l.zones.firstIndex(of: $0.zone) ?? 0) < (l.zones.firstIndex(of: $1.zone) ?? 0) }
    }

    /// The write the core makes for one edit: the speed if it is one of the model's, the direction only for an
    /// effect with one.
    public static func write(_ l: PadLighting, _ e: PadLightEdit) -> PadLightWrite {
        let directed = l.effect(e.light.effect)?.direction == true
        return PadLightWrite(zone: e.zone, effect: e.light.effect, brightness: e.light.brightness, color: e.light.color,
                             speed: l.speeds.contains(e.light.speed) ? e.light.speed : nil,
                             direction: directed ? e.light.direction : nil)
    }

    /// A written change becomes the value read: every zone for the shared one.
    public static func accept(_ l: PadLighting, _ k: inout KeyboardSettings, _ e: PadLightEdit) {
        for zone in e.zone == l.sharedZone ? l.readZones : [e.zone] { k.lights[zone] = e.light }
    }

    /// One light for people: "Static · 100 %", "Off".
    public static func lightText(_ v: PadLight) -> String {
        v.effect == "off" ? "Off" : "\(effectName(v.effect)) · \(v.brightness) %"
    }

    /// The card's value: the light every zone shows, or that they differ.
    public static func summary(_ l: PadLighting, _ k: KeyboardSettings) -> String {
        guard let first = readZones(l, k).first.flatMap({ k.lights[$0] }) else { return "not read" }
        return alike(l, k) ? lightText(first) : "Different per zone"
    }

    /// The text below the zone row.
    public static func zoneNote(_ l: PadLighting, _ k: KeyboardSettings, zone: String) -> String {
        let allOnly = l.effects.filter { $0.writable && $0.allOnly }.map { effectName($0.name) }
        let only = allOnly.isEmpty ? "" : "\(allOnly.joined(separator: " and ")) only for all zones."
        if zone == l.sharedZone && !alike(l, k) && !k.lights.isEmpty {
            return "The zones differ now: Apply sets all of them alike. " + only
        }
        return only
    }
}

// MARK: vibration

/// A controller's vibration on its page, same as squire-ui's vib_logic.rs: a strength per motor (0-100 %), the
/// motors changed kept pending together and written as one change; an edit back to what was read is dropped.
public enum ControllerVibration {
    /// The motors as the editor lists them: left before right, top before bottom (as Gear Link groups them), any
    /// other motor after them.
    public static func motors(_ all: [String]) -> [String] {
        let known = ["top-left", "bottom-left", "top-right", "bottom-right"].filter(all.contains)
        return known + all.filter { !known.contains($0) }
    }

    /// "top-left" -> "Top left".
    public static func motorName(_ motor: String) -> String { capitalized(motor.replacingOccurrences(of: "-", with: " ")) }

    private static func capitalized(_ s: String) -> String { s.prefix(1).uppercased() + s.dropFirst() }

    /// What motor `motor` shows: its edit, else what was read.
    public static func level(_ k: KeyboardSettings, _ pending: [String: Int], motor: String) -> Int? {
        pending[motor] ?? k.vibration[motor]
    }

    /// An edit of one motor (0-100 %): dropped when it is back to what was read; unchanged if not read.
    public static func edit(_ k: KeyboardSettings, _ pending: [String: Int], motor: String,
                            percent: Int) -> [String: Int] {
        guard let read = k.vibration[motor], (0...100).contains(percent) else { return pending }
        var next = pending
        next[motor] = percent == read ? nil : percent
        return next
    }

    /// The settings as they will be after Apply.
    public static func preview(_ k: KeyboardSettings, _ pending: [String: Int]) -> KeyboardSettings {
        var p = k
        for (motor, percent) in pending { p.vibration[motor] = percent }
        return p
    }

    /// The card's text: one strength for every motor, or that they differ.
    public static func summary(_ k: KeyboardSettings) -> String {
        let levels = Set(k.vibration.values)
        if k.vibration.isEmpty { return "not read" }
        return levels.count == 1 ? "\(levels.first!) % each motor" : "Different per motor"
    }
}
