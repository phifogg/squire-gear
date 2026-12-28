import Foundation
import SwiftUI
import SquireCore

/// The state of a game controller's page (like squire-ui's keyboard page for a model with `power`): its
/// capabilities, what was read and the sleep / warning edit not sent yet. One write carries both values.
@MainActor
final class ControllerPageState: ObservableObject {
    let model: DeviceModel
    let caps: ControllerCapabilities

    @Published private(set) var settings: KeyboardSettings?
    /// The battery reading of this model (HID, or Bluetooth when that is all there is).
    @Published private(set) var battery: Battery?
    @Published private(set) var pending: ControllerPower?

    init(caps: ControllerCapabilities) {
        self.caps = caps
        model = caps.model
    }

    var id: String { model.id }

    /// Read off the main thread (it blocks for up to a second). A controller's settings are keyboard-shaped.
    nonisolated static func read(_ id: String) -> KeyboardSettings {
        RustCore.readKeyboardSettings(id)
    }

    func load(_ settings: KeyboardSettings, battery: Battery?) {
        self.settings = settings
        self.battery = battery
    }

    var isDirty: Bool { pending != nil }

    func revert() { pending = nil }

    var applyStatus: String { ControllerEditing.applyStatus(pending) }

    /// What Apply writes: the one power change.
    var changes: [KeyboardChange] { pending.map { [.power($0)] } ?? [] }

    var preview: KeyboardSettings? { settings.map { ControllerEditing.preview($0, pending) } }

    /// Show bytes: the write as it goes out, then the controller's save.
    var plannedPackets: [String] {
        guard let settings, let pending else { return [] }
        let change = KeyboardChange.power(pending)
        do {
            let lines = try RustCore.packets(Edit(change), device: id, settings: try? JSONEncoder().encode(settings),
                                             connection: settings.connection)
            return lines + [RustCore.saveLine(device: id, connection: settings.connection)].compactMap { $0 }
        } catch {
            return ["\(change.title): not sent (\(error))"]
        }
    }

    func editSleep(_ minutes: Int?) {
        guard let settings else { return }
        pending = ControllerEditing.editSleep(settings, pending, minutes)
    }

    func editWarning(_ percent: Int) {
        guard let settings else { return }
        pending = ControllerEditing.editWarning(settings, pending, percent)
    }

    // MARK: Apply

    /// Written, read back and saved with the controller's own save. Runs off the main thread.
    nonisolated static func write(_ power: ControllerPower, device: String, demo: Bool) -> KeyboardWriteResult {
        demo ? KeyboardWriteResult(status: .ok, saved: true, message: "demo")   // nothing is sent
            : RustCore.writeKeyboard(.power(power), save: true, device: device)
    }

    /// Takes the result in; nil when it went through, else the text for the "Not applied" alert.
    func applied(_ power: ControllerPower, _ result: KeyboardWriteResult) -> String? {
        guard result.status == .ok, result.saved else { return ControllerEditing.failureText(result) }
        settings?.sleepMinutes = power.minutes
        settings?.lowWarning = power.warning
        if let raw = result.after?.raw["battery"] { settings?.raw["battery"] = raw }
        pending = nil
        return nil
    }
}

/// The stage (the drawing, or the plain stage) with the one Power card, the editor and the apply bar.
struct ControllerSettingsView: View {
    @ObservedObject var store: SettingsStore
    @ObservedObject var page: ControllerPageState
    let settings: KeyboardSettings

    var body: some View {
        let summary = KeyboardZone.power.summary(page.preview ?? settings, profiles: 0)
        HStack(spacing: 0) {
            Group {
                if Drawings.has(page.model) {
                    GeometryReader { geo in
                        let scale = min(1, geo.size.width / (StageView.size.width + 16),
                                        geo.size.height / (StageView.size.height + 16))
                        ControllerStageView(name: settings.name, battery: page.battery, summary: summary)
                            .scaleEffect(scale)
                            .frame(width: geo.size.width, height: geo.size.height)
                    }
                } else {
                    PlainStage(name: settings.name, battery: page.battery) {
                        KeyboardZoneCard(zone: .power, value: summary, selected: true, width: 190) {}
                    }
                }
            }
            .background(Color.primary.opacity(0.03))
            Divider()
            VStack(spacing: 0) {
                Form {
                    Section {
                        ControllerPowerEditor(page: page, settings: settings)
                    } header: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(KeyboardZone.power.title).font(.headline)
                            Text("Battery").font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    Section("Device") {
                        InfoRow("Connection", settings.connection?.label ?? "–")
                        if let firmware = settings.firmware { InfoRow("Firmware", firmware) }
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

/// Same 660 x 660 stage as the Linux page: the title, the still picture, the Power card below.
struct ControllerStageView: View {
    let name: String
    let battery: Battery?
    let summary: String

    var body: some View {
        ZStack(alignment: .topLeading) {
            Color.clear
            StageTitle(name: name, battery: battery)
                .offset(x: 32, y: 24)
            ControllerDrawing()
                .offset(x: (StageView.size.width - ControllerDrawing.size.width) / 2, y: ControllerDrawing.top)
            VStack(spacing: 10) {
                Text("Pick a setting:").foregroundStyle(.secondary)
                KeyboardZoneCard(zone: .power, value: summary, selected: true, width: 190) {}
            }
            .frame(width: StageView.size.width - 64)
            .offset(x: 32, y: 520)
        }
        .frame(width: StageView.size.width, height: StageView.size.height, alignment: .topLeading)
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
