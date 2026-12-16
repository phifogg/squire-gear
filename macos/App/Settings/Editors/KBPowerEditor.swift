import SwiftUI
import SquireCore

/// Sleep and low-battery warning of the keyboard, editable when the value read is one Squire can
/// write back.
struct KeyboardPowerEditor: View {
    @ObservedObject var page: KeyboardPageState
    let settings: KeyboardSettings

    var body: some View {
        let p = page.preview?.settings ?? settings
        if let b = page.battery, let percent = b.percent {
            InfoRow("Battery", "\(percent) %", subtitle: b.charging ? "charging" : "")
        }
        if KeyboardEditing.canEditSleep(settings, caps: page.caps) {
            Picker("Sleep after", selection: Binding(get: { p.sleepMinutes ?? 0 },
                                                     set: { page.editSleep($0 == 0 ? nil : $0) })) {
                ForEach(page.caps.sleep.codes.keys.compactMap { $0 }.sorted(), id: \.self) { Text("\($0) min").tag($0) }
                Text("Never").tag(0)
            }
        } else {
            InfoRow("Sleep after", settings.sleepMinutes.map { "\($0) min" } ?? "Never",
                    subtitle: "Not a value Squire can write back, so it is shown only")
        }
        if KeyboardEditing.canEditWarning(settings, caps: page.caps) {
            Picker(selection: Binding(get: { p.lowWarning ?? Int(defaultLowWarning()) }, set: { page.editWarning($0) })) {
                ForEach(page.caps.warningLevels, id: \.self) { Text($0 == 0 ? "Never" : "\($0) %").tag($0) }
            } label: {
                Text("Low-battery warning")
                Text("Squire's notification uses this level")
            }
        } else {
            InfoRow("Low-battery warning", KeyboardSettings.warningText(settings.lowWarning),
                    subtitle: "Not a level Squire can write back (10–50 % or never), so it is shown only")
        }
    }
}
