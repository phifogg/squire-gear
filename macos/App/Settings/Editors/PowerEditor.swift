import SwiftUI
import SquireCore

/// Mouse power (51 37): turn off after, low-battery warning.
struct PowerEditor: View {
    @ObservedObject var page: MousePageState
    let settings: MouseSettings

    var body: some View {
        if let b = page.battery, let percent = b.percent {
            InfoRow("Battery", "\(percent) %", subtitle: b.charging ? "charging" : "")
        }
        if SettingsEditing.canEditPower(settings, caps: page.caps), let power = page.power {
            Picker("Turn off after", selection: Binding(get: { power.offMinutes ?? 0 }, set: { minutes in
                page.editOther { $0.power = PowerSetting(offMinutes: minutes == 0 ? nil : minutes, lowWarning: power.lowWarning) }
            })) {
                ForEach(page.caps.power.powerOffCodes.keys.compactMap { $0 }.sorted(), id: \.self) { Text("\($0) min").tag($0) }
                Text("Never").tag(0)
            }
            Picker(selection: Binding(get: { power.lowWarning }, set: { warning in
                page.editOther { $0.power = PowerSetting(offMinutes: power.offMinutes, lowWarning: warning) }
            })) {
                ForEach(page.caps.power.warningLevels, id: \.self) { Text("\($0) %").tag($0) }
            } label: {
                Text("Low-battery warning")
                Text("Squire's notification uses this level")
            }
        } else {
            InfoRow("Turn off after", settings.powerOffMinutes.map { "\($0) min" } ?? "Never")
            InfoRow("Low-battery warning", settings.lowWarning.map { "\($0) %" } ?? "–",
                    subtitle: "Not one Squire can write back (10–50 %), so power is shown only")
        }
    }
}
