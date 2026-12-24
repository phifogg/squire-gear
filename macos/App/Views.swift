import ServiceManagement
import SwiftUI
import SquireCore

/// Same thresholds as the Python/SwiftBar version: red at or below the device's warning level,
/// orange up to 30 %, green while charging.
func batteryColor(for battery: Battery) -> Color {
    guard let percent = battery.percent else { return .gray }
    if battery.charging { return .green }
    if percent <= (battery.lowWarning ?? Int(defaultLowWarning())) { return .red }
    return percent <= 30 ? .orange : .accentColor
}

struct MenuBarLabel: View {
    @ObservedObject var store: BatteryStore
    @AppStorage(BatteryStore.showPercentagesKey) private var showPercentages = true

    // MenuBarExtra only shows a single image or plain text: inline SF Symbols in Text are dropped and a
    // second HStack child is ignored. So the whole label is drawn into one template NSImage, which macOS
    // tints for light/dark mode.
    // Two separate views with their own identity: switching the mode rebuilds the status item. Reusing one Image
    // kept the old size, so the percentages came out squeezed and cut off after "shield only" was turned off.
    var body: some View {
        if showPercentages {
            Image(nsImage: render(percentages)).id("percentages")
        } else {
            Image(nsImage: render(shield)).id("shield")
        }
    }

    private var percentages: some View {
        HStack(spacing: 8) {
            // one part per model shown: those found, and the first of a kind with none found ("–"), like the
            // Linux tray label
            ForEach(RustCore.shownModels(store.batteries), id: \.id) { model in
                part(model.batteryKind == .keyboard ? "keyboard" : "computermouse",
                     store.batteries.first { $0.device == model.id })
            }
        }
        .font(.system(size: 13, weight: .medium))
    }

    /// Icon-only mode: the Squire shield (16 x 16 path), blade cut out.
    private var shield: some View {
        MouseDrawing.shield.fill(style: FillStyle(eoFill: true)).frame(width: 16, height: 16)
    }

    private func render(_ view: some View) -> NSImage {
        let content = view
            .frame(height: 18)          // same height in both modes
            .foregroundStyle(.black)    // template images use only the alpha channel
            .fixedSize()
        let renderer = ImageRenderer(content: content)
        renderer.scale = NSScreen.main?.backingScaleFactor ?? 2
        let image = renderer.nsImage ?? NSImage()
        image.isTemplate = true
        return image
    }

    private func part(_ symbol: String, _ battery: Battery?) -> some View {
        HStack(spacing: 3) {
            Image(systemName: symbol)
            Text(text(battery))
        }
    }

    private func text(_ battery: Battery?) -> String {
        guard let percent = battery?.percent else { return "–" }
        return "\(percent)%" + (battery?.charging == true ? "⚡︎" : "")
    }
}

struct PopoverView: View {
    @ObservedObject var store: BatteryStore
    @AppStorage(BatteryStore.notifyKey) private var notifyWhenLow = true
    @AppStorage(BatteryStore.showPercentagesKey) private var showPercentages = true
    @ObservedObject private var launchAtLogin = LaunchAtLogin.shared
    // Hidden: hold Option while clicking the menu bar item to show the debug section.
    @State private var showDebug = NSEvent.modifierFlags.contains(.option)
    @State private var flagsMonitor: Any?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            if store.batteries.isEmpty {
                Label(store.lastUpdate == nil ? "Looking for devices…" : "No ASUS devices found",
                      systemImage: "keyboard")
                    .foregroundStyle(.secondary)
            }
            ForEach(store.batteries, id: \.device) { DeviceRow(battery: $0) }
            Divider()
            Button("Settings…") { SettingsWindowController.shared.show() }
            Divider()
            Toggle("Notify when low", isOn: $notifyWhenLow)
            Toggle("Show percentages in menu bar", isOn: $showPercentages)
            Toggle("Launch at login", isOn: Binding(get: { launchAtLogin.enabled }, set: { launchAtLogin.set($0) }))
                .disabled(launchAtLogin.isBusy)
            if showDebug {
                Divider()
                VStack(alignment: .leading, spacing: 6) {
                    Text("Debug").font(.caption).bold().foregroundStyle(.secondary)
                    Text("Notifications: \(store.notificationStatus)").font(.caption).foregroundStyle(.secondary)
                    Text("Core: \(RustCore.label)").font(.caption).foregroundStyle(.secondary)
                    HStack {
                        Button("Send test notification") { store.sendTestNotification() }
                        Button("Reset state") { store.resetNotificationState() }
                    }
                }
            }
            Divider()
            HStack {
                Button("Refresh now") { store.refresh() }.disabled(store.isRefreshing)
                Spacer()
                Button("About") { showAboutPanel() }
                Button("Quit") { NSApplication.shared.terminate(nil) }
            }
        }
        .padding(14)
        .frame(width: 280)
        .onAppear {
            showDebug = NSEvent.modifierFlags.contains(.option)
            launchAtLogin.refresh()
            store.refreshNotificationStatus()
            flagsMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { event in
                if event.modifierFlags.contains(.option) { showDebug = true }
                return event
            }
        }
        .onDisappear {
            if let flagsMonitor { NSEvent.removeMonitor(flagsMonitor) }
            flagsMonitor = nil
        }
    }
}

/// The "Launch at login" switch. `SMAppService` asks a system service and can block for a long time (over a
/// minute was seen), so every call runs off the main thread; the toggle shows the last answer.
@MainActor
final class LaunchAtLogin: ObservableObject {
    static let shared = LaunchAtLogin()

    @Published private(set) var enabled = false
    /// A register / unregister is under way.
    @Published private(set) var isBusy = false

    private let queue = DispatchQueue(label: "io.github.phifogg.squire.login-item")

    private init() { refresh() }

    func refresh() {
        queue.async {
            let enabled = SMAppService.mainApp.status == .enabled
            Task { @MainActor in self.enabled = enabled }
        }
    }

    func set(_ enabled: Bool) {
        guard !isBusy, enabled != self.enabled else { return }
        isBusy = true
        self.enabled = enabled
        queue.async {
            do {
                if enabled { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            } catch {
                NSLog("Squire: launch at login: \(error)")
            }
            let now = SMAppService.mainApp.status == .enabled
            Task { @MainActor in
                self.enabled = now
                self.isBusy = false
            }
        }
    }
}

struct DeviceRow: View {
    let battery: Battery

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label(battery.name, systemImage: battery.kind == .keyboard ? "keyboard" : "computermouse")
                .font(.headline)
            if let percent = battery.percent {
                HStack {
                    ProgressView(value: Double(percent), total: 100).tint(batteryColor(for: battery))
                    Text("\(percent)%\(battery.charging ? " ⚡︎" : "")").monospacedDigit()
                }
                Text(caption)
                    .font(.caption).foregroundStyle(.secondary)
            } else {
                Text(statusText).foregroundStyle(.secondary)
            }
        }
    }

    private var caption: String {
        let connection = battery.connection.label
        // Bluetooth reports only the level: no charging flag, no device warning level.
        if battery.connection == .bluetooth { return "\(connection) · level only, no charging state" }
        if battery.lowWarning == 0 { return "\(connection) · no low-battery warning" }
        return "\(connection) · warning at \(battery.lowWarning ?? Int(defaultLowWarning()))%"
    }

    private var statusText: String {
        switch battery.status {
        case .asleep: return "Asleep / not connected"
        case .noResponse: return "No response"
        case .error: return "Error"
        case .ok: return "–"
        }
    }
}
