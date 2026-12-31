import Foundation
import SwiftUI
import SquireCore

/// The cards of a controller's page.
enum ControllerCard: String, Hashable {
    case lights, power, vibration

    var title: String {
        switch self {
        case .lights: return "Lights"
        case .power: return "Power"
        case .vibration: return "Vibration"
        }
    }

    /// The line below the editor's heading.
    var note: String {
        switch self {
        case .lights: return "One zone, or all of them at once"
        case .power: return "Battery"
        case .vibration: return "Strength of each motor"
        }
    }
}

/// The state of a game controller's page (like squire-ui's keyboard page for a model with `power` and
/// `pad_lighting`, `pad_vibration`): its capabilities, what was read, the card shown and the edits not sent yet:
/// sleep and warning (one write carries both), the light zones (one write per zone) and the vibration motors
/// (written together).
@MainActor
final class ControllerPageState: ObservableObject {
    let model: DeviceModel
    let caps: ControllerCapabilities

    @Published private(set) var settings: KeyboardSettings?
    /// The battery reading of this model (HID, or Bluetooth when that is all there is).
    @Published private(set) var battery: Battery?
    @Published private(set) var pending: ControllerPower?
    /// The light zones' edits not sent yet (ControllerLights).
    @Published private(set) var lights: [PadLightEdit] = []
    /// The vibration motors changed, not sent yet (ControllerVibration).
    @Published private(set) var vibration: [String: Int] = [:]
    /// The light zone the editor shows.
    @Published var lightZone: String
    @Published var selected: ControllerCard

    init(caps: ControllerCapabilities) {
        self.caps = caps
        model = caps.model
        lightZone = caps.lights?.sharedZone ?? ""
        selected = caps.lights == nil ? .power : .lights
    }

    var id: String { model.id }

    /// The cards the model has: its lights first, its vibration last.
    var cards: [ControllerCard] {
        (caps.lights == nil ? [] : [.lights]) + [.power] + (caps.vibrationMotors == nil ? [] : [.vibration])
    }

    /// Read off the main thread (it blocks for up to a second). A controller's settings are keyboard-shaped.
    nonisolated static func read(_ id: String) -> KeyboardSettings {
        RustCore.readKeyboardSettings(id)
    }

    func load(_ settings: KeyboardSettings, battery: Battery?) {
        self.settings = settings
        self.battery = battery
        if let l = caps.lights { lightZone = ControllerLights.firstZone(l, settings) }
    }

    var isDirty: Bool { pending != nil || !lights.isEmpty || !vibration.isEmpty }

    func revert() {
        pending = nil
        lights = []
        vibration = [:]
    }

    /// What Apply writes, in order: sleep and warning, then each light zone, then the vibration; the last one is
    /// saved.
    var changes: [KeyboardChange] {
        var out: [KeyboardChange] = pending.map { [.power($0)] } ?? []
        if let l = caps.lights { out += lights.map { .padLight(ControllerLights.write(l, $0)) } }
        if !vibration.isEmpty { out.append(.padVibration(vibration)) }
        return out
    }

    var applyStatus: String { ControllerEditing.applyStatus(changes: changes) }

    /// The settings as they will be after Apply (the cards' summaries).
    var preview: KeyboardSettings? {
        guard let settings else { return nil }
        let p = ControllerVibration.preview(ControllerEditing.preview(settings, pending), vibration)
        guard let l = caps.lights else { return p }
        return ControllerLights.preview(l, p, lights)
    }

    /// Show bytes: each write as it goes out, then the controller's save.
    var plannedPackets: [String] {
        guard let settings else { return [] }
        let work = changes
        guard !work.isEmpty else { return [] }
        let json = try? JSONEncoder().encode(settings)
        var lines: [String] = []
        for change in work {
            do {
                lines += try RustCore.packets(Edit(change), device: id, settings: json, connection: settings.connection)
            } catch {
                lines.append("\(change.title): not sent (\(error))")
            }
        }
        return lines + [RustCore.saveLine(device: id, connection: settings.connection)].compactMap { $0 }
    }

    func editSleep(_ minutes: Int?) {
        guard let settings else { return }
        pending = ControllerEditing.editSleep(settings, pending, minutes)
    }

    func editWarning(_ percent: Int) {
        guard let settings else { return }
        pending = ControllerEditing.editWarning(settings, pending, percent)
    }

    /// What vibration motor `motor` shows: its edit, or what was read.
    func vibrationLevel(_ motor: String) -> Int? {
        guard let settings else { return nil }
        return ControllerVibration.level(settings, vibration, motor: motor)
    }

    /// An edit of one vibration motor.
    func editVibration(_ motor: String, _ percent: Int) {
        guard let settings else { return }
        vibration = ControllerVibration.edit(settings, vibration, motor: motor, percent: percent)
    }

    /// What light zone `zone` shows: its edit, or what was read.
    func light(_ zone: String) -> PadLight? {
        guard let l = caps.lights, let settings else { return nil }
        return ControllerLights.shown(l, settings, lights, zone: zone)
    }

    /// An edit of the light zone the editor shows.
    func editLight(_ change: (inout PadLight) -> Void) {
        guard let l = caps.lights, let settings else { return }
        lights = ControllerLights.edit(l, settings, lights, zone: lightZone, change)
    }

    // MARK: Apply

    /// Each change written and read back, the last one saved with the controller's own save, and only if every one
    /// matched. Runs off the main thread.
    nonisolated static func write(_ work: [KeyboardChange], device: String,
                                  demo: Bool) -> [(KeyboardChange, KeyboardWriteResult)] {
        var results: [(KeyboardChange, KeyboardWriteResult)] = []
        for (i, change) in work.enumerated() {
            let last = i == work.count - 1
            let result = demo
                ? KeyboardWriteResult(status: .ok, saved: last, message: "demo")   // nothing is sent
                : RustCore.writeKeyboard(change, save: last, device: device)
            results.append((change, result))
            if result.status != .ok { break }
        }
        let saved = results.count == work.count && results.allSatisfy { $0.1.status == .ok }
            && results.last?.1.saved == true
        for i in results.indices { results[i].1.saved = saved }
        return results
    }

    /// Takes the results in; nil when all went through, else the text for the "Not applied" alert.
    func applied(_ results: [(KeyboardChange, KeyboardWriteResult)]) -> String? {
        var failed: [String] = []
        for (change, result) in results {
            guard result.status == .ok, result.saved else {
                failed.append(ControllerEditing.failureText(change, result))
                continue
            }
            switch change {
            case .power(let power):
                settings?.sleepMinutes = power.minutes
                settings?.lowWarning = power.warning
                if let raw = result.after?.raw["battery"] { settings?.raw["battery"] = raw }
                pending = nil
            case .padVibration(let levels):
                if var s = settings {
                    s = ControllerVibration.preview(s, levels)
                    settings = s
                }
                vibration = [:]
            case .padLight(let w):
                guard let l = caps.lights, let i = lights.firstIndex(where: { $0.zone == w.zone }) else { continue }
                let edit = lights.remove(at: i)
                if var s = settings {
                    ControllerLights.accept(l, &s, edit)
                    settings = s
                }
            default:
                break
            }
        }
        return failed.isEmpty ? nil : failed.joined(separator: "\n")
    }
}

/// The stage (the drawing, or the plain stage) with the cards, the selected card's editor and the apply bar.
struct ControllerSettingsView: View {
    @ObservedObject var store: SettingsStore
    @ObservedObject var page: ControllerPageState
    let settings: KeyboardSettings

    private func summary(_ card: ControllerCard, _ p: KeyboardSettings) -> String {
        switch card {
        case .power: return KeyboardZone.power.summary(p, profiles: 0)
        case .lights: return page.caps.lights.map { ControllerLights.summary($0, p) } ?? ""
        case .vibration: return ControllerVibration.summary(p)
        }
    }

    var body: some View {
        let p = page.preview ?? settings
        let cards = page.cards.map { ControllerCardValue(card: $0, value: summary($0, p)) }
        HStack(spacing: 0) {
            Group {
                if Drawings.has(page.model) {
                    GeometryReader { geo in
                        let scale = min(1, geo.size.width / (StageView.size.width + 16),
                                        geo.size.height / (StageView.size.height + 16))
                        ControllerStageView(name: settings.name, battery: page.battery, lights: p.lights,
                                            cards: cards, selected: page.selected) { page.selected = $0 }
                            .scaleEffect(scale)
                            .frame(width: geo.size.width, height: geo.size.height)
                    }
                } else {
                    PlainStage(name: settings.name, battery: page.battery) {
                        ForEach(cards, id: \.card) { c in
                            KeyboardZoneCard(title: c.card.title, value: c.value, selected: page.selected == c.card,
                                             width: 190) { page.selected = c.card }
                        }
                    }
                }
            }
            .background(Color.primary.opacity(0.03))
            Divider()
            VStack(spacing: 0) {
                Form {
                    Section {
                        switch page.selected {
                        case .lights: ControllerLightsEditor(page: page, settings: settings)
                        case .power: ControllerPowerEditor(page: page, settings: settings)
                        case .vibration: ControllerVibrationEditor(page: page)
                        }
                    } header: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(page.selected.title).font(.headline)
                            Text(page.selected.note).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    Section("Device") {
                        InfoRow("Connection", settings.connection?.label ?? "–")
                        if let profile = settings.profile, let profiles = settings.profiles {
                            InfoRow("Active profile", "\(profile) of \(profiles)")
                        }
                        if let firmware = settings.firmware { InfoRow("Firmware", firmware) }
                        if let receiver = settings.receiverFirmware { InfoRow("Receiver firmware", receiver) }
                    }
                }
                .formStyle(.grouped)
                Divider()
                ApplyBar(store: store)
            }
            .frame(width: 360)
        }
    }
}

/// A card and the value it shows.
struct ControllerCardValue: Hashable {
    let card: ControllerCard
    let value: String
}

/// Same 660 x 660 stage as the Linux page: the title, the drawing with its lights as they will be after Apply, the
/// cards below.
struct ControllerStageView: View {
    let name: String
    let battery: Battery?
    let lights: [String: PadLight]
    let cards: [ControllerCardValue]
    let selected: ControllerCard
    let select: (ControllerCard) -> Void

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.clear
            StageTitle(name: name, battery: battery)
                .offset(x: 32, y: 24)
            ControllerDrawing(lights: lights)
                .offset(x: (StageView.size.width - ControllerDrawing.size.width) / 2, y: ControllerDrawing.top)
            VStack(spacing: 10) {
                Text("Pick a setting:").foregroundStyle(.secondary)
                HStack(spacing: 10) {
                    ForEach(cards, id: \.card) { c in
                        KeyboardZoneCard(title: c.card.title, value: c.value, selected: selected == c.card,
                                         width: 190) { select(c.card) }
                    }
                }
            }
            .frame(width: StageView.size.width - 64)
            .offset(x: 32, y: 520)
        }
        .frame(width: StageView.size.width, height: StageView.size.height, alignment: .topLeading)
    }
}

/// A controller's lights: the zone (all at once, or one), its effect, and brightness, colour, speed and direction
/// where the effect has them.
struct ControllerLightsEditor: View {
    @ObservedObject var page: ControllerPageState
    let settings: KeyboardSettings

    var body: some View {
        if let l = page.caps.lights {
            let zone = page.lightZone
            let note = ControllerLights.zoneNote(l, settings, zone: zone)
            Picker(selection: Binding(get: { page.lightZone }, set: { page.lightZone = $0 })) {
                ForEach(l.zones, id: \.self) { Text(ControllerLights.zoneName($0)).tag($0) }
            } label: {
                Text("Zone")
                if !note.isEmpty { Text(note) }
            }
            if let v = page.light(zone) {
                let writable = ControllerLights.writable(l, zone: zone, effect: v.effect)
                let effect = l.effect(v.effect)
                Picker(selection: Binding(get: { v.effect }, set: { e in page.editLight { $0.effect = e } })) {
                    ForEach(ControllerLights.effectChoices(l, zone: zone, shown: v.effect), id: \.self) {
                        Text(ControllerLights.effectName($0)).tag($0)
                    }
                } label: {
                    Text("Effect")
                    if !writable { Text("Squire cannot write this effect: pick another one") }
                }
                if writable && v.effect != "off" {
                    LabeledContent("Brightness") {
                        HStack {
                            Slider(value: Binding(get: { Double(v.brightness) },
                                                  set: { value in page.editLight { $0.brightness = Int(value.rounded()) } }),
                                   in: 0...100)   // no step: on macOS a step draws a tick mark per value
                                .frame(width: 150)
                            Text("\(v.brightness) %").monospacedDigit().frame(width: 44, alignment: .trailing)
                        }
                    }
                    if effect?.color == true {
                        LabeledContent("Color") {
                            LEDColorWell(color: RGB(hex: v.color) ?? RGB(255, 255, 255)) { rgb in
                                page.editLight { $0.color = rgb.hex }
                            }
                            .frame(width: 44, height: 24)
                        }
                    }
                    if effect?.speed == true {
                        Picker("Speed", selection: Binding(get: { v.speed }, set: { s in page.editLight { $0.speed = s } })) {
                            ForEach(l.speeds, id: \.self) { Text(ControllerLights.choiceName($0)).tag($0) }
                        }
                    }
                    if effect?.direction == true {
                        Picker("Direction", selection: Binding(get: { v.direction },
                                                               set: { d in page.editLight { $0.direction = d } })) {
                            ForEach(l.directions, id: \.self) { Text(ControllerLights.choiceName($0)).tag($0) }
                        }
                    }
                }
            } else {
                InfoRow("Lights", "not read")
            }
        }
    }
}

/// A controller's vibration: a slider per motor, left before right, top before bottom ("Top left", ...).
struct ControllerVibrationEditor: View {
    @ObservedObject var page: ControllerPageState

    var body: some View {
        ForEach(ControllerVibration.motors(page.caps.vibrationMotors ?? []), id: \.self) { motor in
            if let level = page.vibrationLevel(motor) {
                LabeledContent(ControllerVibration.motorName(motor)) {
                    HStack {
                        Slider(value: Binding(get: { Double(level) },
                                              set: { page.editVibration(motor, Int($0.rounded())) }),
                               in: 0...100)   // no step: on macOS a step draws a tick mark per value
                            .frame(width: 150)
                        Text("\(level) %").monospacedDigit().frame(width: 44, alignment: .trailing)
                    }
                }
            } else {
                InfoRow(ControllerVibration.motorName(motor), "not read")
            }
        }
    }
}

/// Sleep and low-battery warning of the controller, editable when both values read are ones Squire can write back.
struct ControllerPowerEditor: View {
    @ObservedObject var page: ControllerPageState
    let settings: KeyboardSettings

    var body: some View {
        let p = page.preview ?? settings
        if let b = page.battery, let percent = b.percent {
            InfoRow("Battery", "\(percent) %", subtitle: b.charging ? "charging" : "")
        }
        if ControllerEditing.canEdit(settings, caps: page.caps) {
            Picker("Sleep after", selection: Binding(get: { p.sleepMinutes ?? 0 },
                                                     set: { page.editSleep($0 == 0 ? nil : $0) })) {
                ForEach(page.caps.sleepMinutes.compactMap { $0 }, id: \.self) { Text("\($0) min").tag($0) }
                if page.caps.sleepMinutes.contains(nil) { Text("Never").tag(0) }
            }
            Picker(selection: Binding(get: { p.lowWarning ?? 0 }, set: { page.editWarning($0) })) {
                ForEach(page.caps.warningChoices, id: \.self) { Text($0 == 0 ? "Never" : "\($0) %").tag($0) }
            } label: {
                Text("Low-battery warning")
                Text("Squire's notification uses this level")
            }
        } else {
            InfoRow("Sleep after", settings.sleepMinutes.map { "\($0) min" } ?? "Never",
                    subtitle: "Not a value Squire can write back, so it is shown only")
            InfoRow("Low-battery warning", KeyboardSettings.warningText(settings.lowWarning),
                    subtitle: "Not a level Squire can write back, so it is shown only")
        }
    }
}
