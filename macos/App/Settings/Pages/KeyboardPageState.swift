import Foundation
import SquireCore

/// The state of one keyboard model's page (like linux/settings/pages/keyboard.py KeyboardPage): its capabilities, what
/// was read, the zone shown and the edits not sent yet. The keyboard reports its effect but not its colour or
/// brightness: `known` is what Squire last saved to the active profile (the core keeps it in Squire's state folder,
/// shared with the CLI and the Linux window).
@MainActor
final class KeyboardPageState: ObservableObject {
    let model: DeviceModel
    let caps: KeyboardCapabilities
    /// The zones this page offers, from the model's capabilities (PageZones).
    let zones: [KeyboardZone]

    @Published private(set) var settings: KeyboardSettings?
    /// The battery reading of this model (HID, or Bluetooth when that is all there is).
    @Published private(set) var battery: Battery?
    /// The selected part of the page (keys = lighting, or a chip).
    @Published var zone: KeyboardZone = .light
    @Published private(set) var edits = KeyboardEdits()
    @Published private(set) var known: KeyboardLight?
    /// Per-key colours this window last sent (the keyboard cannot report them), the brush colour a click paints,
    /// the key preset last loaded or saved, the user's presets and Squire's built-in ones for the layout read (the
    /// core keeps the user's in Squire's state folder, shared with the CLI and the Linux window).
    @Published private(set) var keysActive: [UInt8: String]?
    @Published var brush = "#ff0000"
    @Published private(set) var preset: String?
    @Published private(set) var userKeyPresets: [String: [UInt8: String]] = [:]
    @Published private(set) var builtinKeyPresets: [String: [UInt8: String]] = [:]
    /// The built-in presets' names in the core's order.
    @Published private(set) var builtinKeyPresetNames: [String] = []

    init(caps: KeyboardCapabilities) {
        self.caps = caps
        model = caps.model
        zones = KeyboardZone.zones(caps.model)
        if let first = zones.first { zone = first }
        loadKeyPresets()
    }

    var id: String { model.id }
    var name: String { model.name }

    /// Read off the main thread (it blocks for up to a second).
    nonisolated static func read(_ id: String) -> KeyboardSettings {
        RustCore.readKeyboardSettings(id)
    }

    func load(_ settings: KeyboardSettings, battery: Battery?, demo: Bool) {
        self.settings = settings
        self.battery = battery
        if !zones.contains(zone), let first = zones.first { zone = first }
        known = demo ? nil : RustCore.rememberedLighting(id, profile: settings.profile, effect: settings.lightMode)
        loadKeyPresets()
    }

    var isDirty: Bool { !edits.changes(caps).isEmpty }

    func revert() { edits = KeyboardEdits() }

    var applyStatus: String { KeyboardEditing.applyStatus(edits, caps: caps) }

    var plannedPackets: [String] {
        guard let settings else { return [] }
        let (device, connection) = (id, settings.connection)
        let json = try? JSONEncoder().encode(settings)
        return KeyboardEditing.plannedPackets(
            edits, caps: caps,
            packets: { try RustCore.packets(Edit($0), device: device, settings: json, connection: connection) },
            save: RustCore.saveLine(device: device, connection: connection))
    }

    // MARK: lighting, sleep, warning

    /// The lighting as the editor shows it: the pending edit, else what Squire saved, else the effect read.
    var light: KeyboardLight? {
        settings.map { edits.light ?? KeyboardEditing.lightStart($0, known: known, caps: caps) }
    }

    var preview: (settings: KeyboardSettings, light: KeyboardLight?)? {
        settings.map { KeyboardEditing.preview($0, edits, known: known) }
    }

    func editLight(_ change: (inout KeyboardLight) -> Void) {
        guard let settings else { return }
        edits = KeyboardEditing.editLight(settings, edits, known: known, caps: caps, change)
    }

    func editSleep(_ minutes: Int?) {
        guard let settings else { return }
        edits = KeyboardEditing.editSleep(settings, edits, minutes, caps: caps)
    }

    func editWarning(_ percent: Int) {
        guard let settings else { return }
        edits = KeyboardEditing.editWarning(settings, edits, percent)
    }

    // MARK: per-key colours

    /// Per-key colours are being edited, or were sent last and no effect is pending.
    var perKeyMode: Bool { edits.keys != nil || (keysActive != nil && edits.light == nil) }

    /// The colours the editor works on: the pending edit, else what was sent last, else all keys off.
    var currentKeys: [UInt8: String] {
        edits.keys ?? settings.map { KeyboardEditing.keysStart($0, active: keysActive, caps: caps) } ?? [:]
    }

    /// What the drawing shows: per-key colours, or nil for the effect's glow.
    var shownKeys: [UInt8: String]? { KeyboardEditing.shownKeys(edits, active: keysActive, perKeyMode: perKeyMode) }

    /// The effect row: an effect, or "Per-key colors".
    func selectEffect(_ choice: String) {
        guard let settings else { return }
        if choice == KeyboardEditing.perKey {
            if !perKeyMode { edits = KeyboardEditing.selectPerKey(settings, edits, active: keysActive, caps: caps) }
            return
        }
        let leaving = perKeyMode
        edits.keys = nil
        editLight { $0.effect = choice }
        // leaving per-key colours: the effect is sent even if it is the one Squire knows
        if leaving && edits.light == nil && keysActive != nil {
            edits.light = KeyboardEditing.lightStart(settings, known: known, caps: caps)
        }
    }

    func paintKeys(_ changes: [UInt8: String]) {
        guard let settings else { return }
        let base = edits.keys == nil ? currentKeys : [:]
        edits = KeyboardEditing.paint(settings, edits, active: keysActive, base.merging(changes) { _, new in new },
                                      caps: caps)
    }

    func paintKey(_ id: UInt8) {
        if currentKeys[id] != brush.lowercased() { paintKeys([id: brush]) }
    }

    func loadKeyPreset(_ name: String) {
        guard let settings, let keys = userKeyPresets[name] ?? builtinKeyPresets[name] else { return }
        preset = name
        paintKeys(KeyboardEditing.fullKeys(settings, keys, caps: caps))
    }

    /// Stores the current colours as a preset in Squire (never on the keyboard); the name it was saved under.
    func saveKeyPreset(_ name: String) throws -> String {
        let name = name.trimmingCharacters(in: .whitespaces)
        try RustCore.saveKeyPreset(id, name: name, keys: currentKeys)
        loadKeyPresets()
        preset = name
        return preset ?? name
    }

    func deleteKeyPreset() {
        guard let name = preset, userKeyPresets[name] != nil else { return }
        RustCore.deleteKeyPreset(id, name: name)
        loadKeyPresets()
        preset = nil
    }

    private func loadKeyPresets() {
        let presets = RustCore.keyPresets(id, iso: settings?.iso)
        userKeyPresets = presets.saved
        builtinKeyPresets = Dictionary(presets.builtin.map { ($0.name, $0.keys) }, uniquingKeysWith: { a, _ in a })
        builtinKeyPresetNames = presets.builtin.map(\.name)
    }

    // MARK: Apply

    /// Same as the mouse: sleep, warning, then the lighting; every chunk echoed, read back, and one save with the
    /// last of them, only if all earlier ones matched. Per-key colours go last and are never saved. Runs off the
    /// main thread.
    nonisolated static func write(_ work: [KeyboardChange], device: String, caps: KeyboardCapabilities,
                                  demo: Bool) -> [(KeyboardChange, KeyboardWriteResult)] {
        let savedWork = work.filter(\.isSaved)
        var results: [(KeyboardChange, KeyboardWriteResult)] = []
        for change in work {
            let result = demo
                ? KeyboardWriteResult(status: .ok, saved: change.isSaved, message: "demo")   // nothing is sent
                : RustCore.writeKeyboard(change, save: change == savedWork.last, device: device)
            results.append((change, result))
            if result.status != .ok { break }
        }
        let savedResults = results.filter { $0.0.isSaved }
        let saved = savedResults.count == savedWork.count && savedResults.allSatisfy { $0.1.status == .ok }
            && (savedWork.isEmpty || savedResults.last?.1.saved == true)
        for i in results.indices where results[i].0.isSaved { results[i].1.saved = saved }
        return results
    }

    /// Takes the results in; nil when all went through, else the text for the "Not applied" alert.
    func applied(_ results: [(KeyboardChange, KeyboardWriteResult)], demo: Bool) -> String? {
        var failed: [(KeyboardChange, KeyboardWriteResult)] = []
        for (change, result) in results {
            if case .keys(let keys) = change {
                if result.status == .ok {
                    keysActive = keys
                    edits.keys = nil
                } else {
                    failed.append((change, result))
                }
                continue
            }
            guard result.status == .ok, result.saved else { failed.append((change, result)); continue }
            switch change {
            case .sleep(let minutes):
                settings?.sleepMinutes = minutes
                if let raw = result.after?.raw["battery"] { settings?.raw["battery"] = raw }
                edits.sleep = nil
            case .warning(let percent):
                settings?.lowWarning = percent
                if let raw = result.after?.raw["battery"] { settings?.raw["battery"] = raw }
                edits.warning = nil
            case .light(let light):
                settings?.lightMode = KeyboardLighting.effectRead(light.effect)
                if !demo, let profile = result.after?.profile ?? settings?.profile {
                    RustCore.rememberLighting(id, light, profile: profile)
                }
                known = light
                edits.light = nil
                keysActive = nil          // the effect replaces per-key colours (confirmed 2026-11-25)
            case .keys:
                break                     // handled above
            case .power, .padLight, .padVibration:
                break                     // a controller's (ControllerPageState), never a keyboard's
            }
        }
        guard !failed.isEmpty else { return nil }
        let texts: [WriteResult.Status: String] = [
            .asleep: "The keyboard is asleep. Press a key and click Apply again.",
            .ok: "Written to the keyboard's memory but not saved (lost when it is switched off).",
            .mismatch: "The keyboard did not take the new value (read back differs). Nothing was saved.",
            .noResponse: "The keyboard did not answer. Press a key and click Apply again.",
        ]
        return failed.map { (change: KeyboardChange, result: KeyboardWriteResult) -> String in
            let text: String = texts[result.status] ?? "\(result.status.rawValue) \(result.message)"
            let detail: String = result.status == .ok && !result.message.isEmpty ? " (\(result.message))" : ""
            return "\(change.title): \(text)\(detail)"
        }.joined(separator: "\n")
    }
}
