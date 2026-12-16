import Foundation
import SquireCore

/// The state of one mouse model's page (like linux/settings/pages/mouse.py MousePage): its capabilities, what was read,
/// the zone shown and the edits not sent yet. Every edit becomes a change of this model's capabilities; Show bytes and
/// Apply go through the Rust core, which builds and checks this model's packets.
@MainActor
final class MousePageState: ObservableObject {
    let model: DeviceModel
    let caps: MouseCapabilities
    /// The zones this page offers, from the model's capabilities (PageZones).
    let zones: [SettingsZone]

    @Published private(set) var settings: MouseSettings?
    /// The battery reading of this model (HID, or Bluetooth when that is all there is).
    @Published private(set) var battery: Battery?
    @Published var zone: SettingsZone = .logo
    @Published private(set) var pending: [LEDZone: LEDState] = [:]
    /// Pending power, DPI and sensor edits.
    @Published private(set) var other = OtherEdits()
    /// "Same effect on all zones": every edit sets logo, scroll wheel and side light.
    @Published private(set) var linkZones = false

    init(caps: MouseCapabilities) {
        self.caps = caps
        model = caps.model
        zones = SettingsZone.zones(caps.model, ledZones: caps.ledZones.zones)
        if let first = zones.first { zone = first }
    }

    var id: String { model.id }
    var name: String { model.name }

    /// Read off the main thread (it blocks for up to a second).
    nonisolated static func read(_ id: String) -> MouseSettings { RustCore.readMouseSettings(id) }

    func load(_ settings: MouseSettings, battery: Battery?) {
        self.settings = settings
        self.battery = battery
        if !zones.contains(zone), let first = zones.first { zone = first }
        // keep pending edits only for zones the mouse still reports
        pending = pending.filter { settings.leds[$0.key] != nil }
        other = SettingsEditing.edit(other, settings, caps: caps) { _ in }   // drop what now matches
    }

    var preview: MouseSettings? {
        settings.map { SettingsEditing.preview($0, pending: pending, other: other, caps: caps) }
    }
    var changes: [SettingChange] {
        settings.map { SettingsEditing.changes($0, pending: pending, other: other, caps: caps) } ?? []
    }
    var isDirty: Bool { !changes.isEmpty }

    // MARK: editing

    func led(_ zone: LEDZone) -> LEDState? { pending[zone] ?? settings?.leds[zone] }

    func edit(_ zone: LEDZone, _ change: (inout LEDState) -> Void) {
        guard let settings else { return }
        pending = SettingsEditing.edit(settings, pending, zone: zone, linked: linkZones, change: change)
    }

    func canLink(_ zone: LEDZone) -> Bool {
        settings.map { SettingsEditing.canLink($0, pending: pending, zone: zone, caps: caps) } ?? false
    }

    /// Turning it on copies this zone to the others.
    func setLinkZones(_ on: Bool, from zone: LEDZone) {
        linkZones = on
        if on { edit(zone) { _ in } }
    }

    /// Power, DPI or sensor edit.
    func editOther(_ change: (inout OtherEdits) -> Void) {
        guard let settings else { return }
        other = SettingsEditing.edit(other, settings, caps: caps, change: change)
    }

    /// Active stage or stage count (they stay consistent).
    func editDPIStages(active: Int? = nil, count: Int? = nil) {
        guard let settings else { return }
        other = SettingsEditing.editDPIStages(other, settings, active: active, count: count, caps: caps)
    }

    /// Power as it will be after Apply (pending edit, else what the mouse has).
    var power: PowerSetting? {
        if let power = other.power { return power }
        guard let s = settings, let warning = s.lowWarning else { return nil }
        return PowerSetting(offMinutes: s.powerOffMinutes, lowWarning: warning)
    }

    func revert() {
        pending.removeAll()
        other = OtherEdits()
        linkZones = false
    }

    var applyStatus: String {
        settings.map { SettingsEditing.applyStatus($0, pending: pending, other: other, caps: caps) } ?? ""
    }

    var plannedPackets: [String] {
        guard let settings else { return [] }
        let (device, connection) = (id, settings.connection)
        return SettingsEditing.plannedPackets(
            settings, pending: pending, other: other, caps: caps,
            // each write sees the mouse as the earlier ones left it (the core reads it again right before each write)
            packets: { change, current in
                try RustCore.packets(Edit(change), device: device, settings: try? JSONEncoder().encode(current),
                                     connection: connection)
            },
            save: RustCore.saveLine(device: device, connection: connection))
    }

    // MARK: Apply

    /// Writes every change, reads each one back, and saves once with the last one, only if all earlier ones
    /// matched. Stops at the first failure: nothing more is written and nothing is saved. Runs off the main thread.
    nonisolated static func write(_ work: [SettingChange], device: String, caps: MouseCapabilities,
                                  demo: Bool) -> [(SettingChange, WriteResult)] {
        var results: [(SettingChange, WriteResult)] = []
        for (i, change) in work.enumerated() {
            let result = demo
                ? demoResult(change, caps: caps)   // nothing is sent
                : RustCore.writeMouse(change, save: i == work.count - 1, device: device)
            results.append((change, result))
            if result.status != .ok { break }
        }
        let saved = results.count == work.count && results.allSatisfy { $0.1.status == .ok }
            && results.last?.1.saved == true
        for i in results.indices { results[i].1.saved = saved }
        return results
    }

    private nonisolated static func demoResult(_ change: SettingChange, caps: MouseCapabilities) -> WriteResult {
        var r = WriteResult(status: .ok, saved: true, message: "demo")
        if case .led(_, let led) = change { r.after = led }
        r.readBack = change.applied(to: MouseSettings(), caps: caps)
        return r
    }

    /// Takes the results in; nil when all were saved, else the text for the "Not applied" alert.
    func applied(_ results: [(SettingChange, WriteResult)]) -> String? {
        var failed: [(SettingChange, WriteResult)] = []
        for (change, result) in results {
            guard result.status == .ok, result.saved else { failed.append((change, result)); continue }
            settings = settings.map { change.applied(to: $0, caps: caps) }
            switch change {
            case .led(let zone, let led):
                settings?.leds[zone] = result.after ?? led
                pending[zone] = nil
            case .power: other.power = nil
            case .angleSnapping: other.angleSnapping = nil
            case .angleTuning: other.angleTuning = nil
            case .liftoff:
                if let back = result.readBack, back.surfaceID != nil {   // the surface as read back with it
                    settings?.surfaceID = back.surfaceID
                    settings?.surfaceParams = back.surfaceParams
                }
                other.liftoff = nil
            case .surface: other.surface = nil
            case .polling(let hz):
                if let raw = settings?.pollingRaw, let index = caps.polling.writeHz[hz] {
                    settings?.pollingRaw = raw & 0xF8 | index
                }
                other.polling = nil
            case .dpi(let stage, _): other.dpi[stage] = nil
            case .activeStage: other.activeStage = nil
            case .stageCount: other.stageCount = nil
            }
        }
        guard !failed.isEmpty else { return nil }
        let texts: [WriteResult.Status: String] = [
            .asleep: "The mouse is asleep. Move it and click Apply again.",
            .ok: "Written to the mouse's memory but not saved (lost when it is switched off).",
            .mismatch: "The mouse did not take the new value (read back differs). Nothing was saved.",
            .noResponse: "The mouse did not answer. Move it and click Apply again.",
        ]
        return failed.map { (change: SettingChange, result: WriteResult) -> String in
            let text: String = texts[result.status] ?? "\(result.status.rawValue) \(result.message)"
            let detail: String = result.status == .ok && !result.message.isEmpty ? " (\(result.message))" : ""
            return "\(change.title): \(text)\(detail)"
        }.joined(separator: "\n")
    }
}
