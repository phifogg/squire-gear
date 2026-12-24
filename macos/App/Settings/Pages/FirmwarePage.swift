import SwiftUI
import SquireCore

/// "Firmware updates" below the devices in the sidebar, same as the Linux window: the daily switch (off by default),
/// the result of the last check and the versions. "Check for new firmware" is the window's top bar button here. The check itself lives in BatteryStore (the menu bar app runs the
/// daily one and posts the notices, once per new version).
struct FirmwarePage: View {
    @ObservedObject var updates: BatteryStore
    @ObservedObject var store: SettingsStore
    @AppStorage(BatteryStore.checkFirmwareKey) private var daily = false

    var body: some View {
        Form {
            Section {
                Toggle(isOn: $daily) {
                    Text("Check daily")
                    Text("Notifies once per new version")
                }
                .onChange(of: daily) { _ in updates.checkFirmwareIfDue() }
                VStack(alignment: .leading, spacing: 2) {
                    Text(updates.isCheckingFirmware ? "Checking…" : Firmware.statusLine(updates.firmwareState, rules: RustCore.firmwareRules))
                    if let error = updates.firmwareError {
                        Text(error).font(.caption).foregroundStyle(.red)
                    }
                }
            } header: {
                Text("Firmware updates")
            } footer: {
                Text("Squire asks ASUS Gear Link (gearlink.asus.com) for the newest firmware of each device. "
                     + "It sends the device's USB product id, nothing else.")
                    .foregroundStyle(.secondary)
            }

            Section {
                // Device | Installed | Published | Status: the versions in their own columns
                Grid(alignment: .leading, horizontalSpacing: 24, verticalSpacing: 10) {
                    GridRow {
                        ForEach(["Device", "Installed", "Published", "Status"], id: \.self) {
                            Text($0).font(.caption).bold().foregroundStyle(.secondary)
                        }
                    }
                    Divider().gridCellUnsizedAxes(.horizontal)
                    if rows.isEmpty {
                        Text(store.hasRead ? SettingsSidebar.noDevices.title : "Reading your devices…")
                            .foregroundStyle(.secondary)
                    }
                    ForEach(rows, id: \.name) { row in
                        GridRow {
                            Text(row.name).frame(maxWidth: .infinity, alignment: .leading)
                            Text(row.installed).font(.body.monospacedDigit())
                            Text(row.published).font(.body.monospacedDigit())
                            Label {
                                Text(row.text).foregroundStyle(row.status == .ok ? Color.primary : Self.color(row.status))
                            } icon: {
                                Image(systemName: Self.icon(row.status)).foregroundStyle(Self.color(row.status))
                            }
                        }
                    }
                }
                .padding(.vertical, 4)
            } header: {
                Text("Versions")
            } footer: {
                Text(firmwareHowToUpdate() + " Squire does not install firmware.").foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    /// Green check: up to date; yellow: newer than published (updated elsewhere); blue arrow: update available.
    static func icon(_ status: Firmware.Status) -> String {
        switch status {
        case .ok: return "checkmark.circle.fill"
        case .newer: return "exclamationmark.circle.fill"
        case .update: return "arrow.down.circle.fill"
        case .unknown: return "minus.circle"
        }
    }

    static func color(_ status: Firmware.Status) -> Color {
        switch status {
        case .ok: return .green
        case .newer: return .yellow
        case .update: return .accentColor
        case .unknown: return .secondary
        }
    }

    private var rows: [Firmware.Row] {
        let installed = Dictionary(uniqueKeysWithValues: RustCore.models.ids.compactMap { id in
            store.firmware(of: id).map { (id, $0) }
        })
        return Firmware.pageRows(RustCore.models, found: store.listed, state: updates.firmwareState,
                                  installed: installed, rules: RustCore.firmwareRules)
    }
}
