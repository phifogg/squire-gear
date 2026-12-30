import AppKit
import SwiftUI
import SquireCore

/// The settings window, opened from "Settings…" in the popover. Same layout as the Linux window: devices on the
/// left; the selected device drawn in the middle with clickable zones and callouts; the selected zone's settings
/// on the right, with Show bytes / Revert / Apply below (mouse and keyboard).
///
/// An AppKit-managed window (not a SwiftUI `Window` scene): it opens only on request, never at launch.
@MainActor
final class SettingsWindowController: NSObject, NSWindowDelegate {
    static let shared = SettingsWindowController()
    private var window: NSWindow?
    private var flagsMonitor: Any?

    func show() {
        if window == nil {
            let host = NSHostingController(rootView: SettingsView(store: SettingsStore.shared))
            let window = NSWindow(contentViewController: host)
            window.title = "Squire"
            window.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            window.setContentSize(NSSize(width: 1320, height: 800))
            window.contentMinSize = NSSize(width: 1000, height: 640)
            // Kept after closing on purpose: a window rebuilt on every open drew the switch and slider knobs
            // only after a focus change (owner, 2026-11-13). The few MB are not worth it.
            window.isReleasedWhenClosed = false
            // The window is kept after closing; without this it reopens on the Space it was first shown on,
            // not on the desktop where "Settings…" was clicked.
            window.collectionBehavior.insert(.moveToActiveSpace)
            window.delegate = self
            window.center()
            window.setFrameAutosaveName("SquireSettings")
            self.window = window
        }
        // LSUIElement keeps Squire out of the Dock and ⌘-Tab; while the window is open it is a regular app, so the
        // window can be found there like any other (and like the Linux window in GNOME's dock / Alt+Tab).
        NSApp.setActivationPolicy(.regular)
        if NSEvent.modifierFlags.contains(.option) { SettingsStore.shared.bytesUnlocked = true }
        if flagsMonitor == nil {
            flagsMonitor = NSEvent.addLocalMonitorForEvents(matching: .flagsChanged) { [weak self] event in
                if event.modifierFlags.contains(.option), let window = self?.window, event.window === window {
                    Task { @MainActor in SettingsStore.shared.bytesUnlocked = true }
                }
                return event
            }
        }
        NSApp.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
        SettingsStore.shared.refresh()
    }

    /// Back to menu bar only once the window is closed.
    func windowWillClose(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        SettingsStore.shared.bytesUnlocked = false   // the developer aid hides again (the window object is kept)
        SettingsStore.shared.showBytes = false
    }

    /// `--screenshot PATH`: save the window as PNG (development aid, like the Linux window's --screenshot).
    func screenshot(to path: String) {
        guard let view = window?.contentView, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
    }
}

struct SettingsView: View {
    @ObservedObject var store: SettingsStore
    /// The firmware check (top bar button and its progress on the firmware page).
    @ObservedObject private var updates = BatteryStore.shared

    var body: some View {
        NavigationSplitView {
            // only the devices found, in devices.json order (SettingsStore.listed), one row per model id
            List(selection: $store.device) {
                ForEach(store.listed, id: \.self) { device in
                    if let page = store.pages[device] {
                        DeviceSidebarRow(model: page.model, kind: page.kind, battery: store.batteries[device]).tag(device)
                    }
                }
                if store.listed.isEmpty && store.hasRead {
                    Text(SettingsSidebar.noDevices.title).foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity).padding(.vertical, 12)   // no tag: not selectable
                }
            }
            // pinned to the bottom, below a divider: stays put while the devices are read in above it
            .safeAreaInset(edge: .bottom, spacing: 0) {
                VStack(spacing: 0) {
                    Divider()
                    FirmwareSidebarRow(selected: store.device == SettingsStore.firmwarePage) {
                        store.device = SettingsStore.firmwarePage
                    }
                    .padding(10)
                }
            }
            .navigationSplitViewColumnWidth(min: 220, ideal: 250, max: 300)
        } detail: {
            VStack(spacing: 0) {
                header
                Divider()
                content
            }
        }
        .overlay(alignment: .bottom) {
            if let toast = store.toast {
                Text(toast)
                    .padding(.horizontal, 16).padding(.vertical, 10)
                    .background(.regularMaterial, in: Capsule())
                    .shadow(radius: 4)
                    .padding(.bottom, 24)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.easeInOut(duration: 0.2), value: store.toast)
        .alert("Not applied", isPresented: Binding(get: { store.failure != nil }, set: { if !$0 { store.failure = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(store.failure ?? "")
        }
        // before the first untested write to a model: asked once per model
        .alert(store.question?.title ?? "", isPresented: Binding(get: { store.question != nil },
                                                                set: { if !$0 { store.question = nil } }),
               presenting: store.question) { question in
            // Return answers Cancel, as on Linux: only a click on "Write anyway" sends an untested write
            Button("Cancel", role: .cancel) {}.keyboardShortcut(.defaultAction)
            Button(DeviceNotes.untestedAccept, role: .destructive) { question.write() }
        } message: { question in
            Text(question.text)
        }
        .sheet(isPresented: Binding(get: { store.report != nil }, set: { if !$0 { store.report = nil } })) {
            if let report = store.report {
                ReportSheet(report: report) { store.report = nil }
            }
        }
    }

    private var header: some View {
        VStack(spacing: 0) {
            HStack {
                // one button, the page's action: read the devices again, or (firmware page) check for new firmware
                if store.device == SettingsStore.firmwarePage {
                    Button {
                        updates.checkFirmware(manual: true)
                    } label: {
                        Label("Check for new firmware", systemImage: "arrow.clockwise")
                    }
                    .disabled(updates.isCheckingFirmware)
                    .help("Read the installed versions and ask ASUS Gear Link for the newest")
                    if updates.isCheckingFirmware { ProgressView().controlSize(.small) }
                } else {
                    Button {
                        store.refresh()
                    } label: {
                        Label("Read devices again", systemImage: "arrow.clockwise")
                    }
                    .disabled(store.loading || store.applying)
                    .help("Read the settings again")
                    if store.loading && store.hasRead { ProgressView().controlSize(.small) }
                }
                Spacer()
                if store.demo { Text("Demo: protocol.json captures, nothing is sent").font(.caption).foregroundStyle(.secondary) }
            }
            .padding(.horizontal, 12).padding(.vertical, 8)
            if let page = store.page {   // nothing to apply without a device
                // an untested model says so instead of the page's own banner, with a button for the device report
                let untested = bluetoothOnly ? nil : DeviceNotes.untestedBanner(page.model)
                HStack(spacing: 12) {
                    Text(bluetoothOnly ? "Connected over Bluetooth: battery level only, no settings."
                         : untested ?? Self.banners[page.kind] ?? "")
                        .font(.callout)
                        .multilineTextAlignment(.center)
                        .lineLimit(3)
                    if untested != nil {
                        Button(DeviceNotes.reportButton) { store.showReport() }
                            .help("A report of what Squire read and how its writes read back, for a GitHub issue")
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 6).padding(.horizontal, 12)
                .background((untested != nil ? Color.orange : Color.accentColor).opacity(0.15))
            }
        }
    }

    @ViewBuilder private var content: some View {
        if store.device == SettingsStore.firmwarePage {
            FirmwarePage(updates: updates, store: store)
        } else {
            deviceContent
        }
    }

    @ViewBuilder private var deviceContent: some View {
        switch store.page {
        case nil:
            if !store.hasRead {   // before the first read
                StatusPage(systemImage: nil, title: "Reading your devices…",
                           text: "Squire reads the current settings. This takes about a second.")
            } else {
                StatusPage(systemImage: "magnifyingglass", title: SettingsSidebar.noDevices.title,
                           text: SettingsSidebar.noDevices.text)
            }
        case .keyboard(let page):
            if let keyboard = page.settings {
                if keyboard.status == .ok {
                    KeyboardSettingsView(store: store, page: page, settings: keyboard)
                } else {
                    statusPage(.keyboard, keyboard.status)
                }
            } else {
                StatusPage(systemImage: nil, title: "Reading the keyboard…",
                           text: "Squire reads the current settings. This takes about a second.")
            }
        case .controller(let page):
            if let controller = page.settings {
                if controller.status == .ok {
                    ControllerSettingsView(store: store, page: page, settings: controller)
                } else {
                    statusPage(.gamepad, controller.status)
                }
            } else {
                StatusPage(systemImage: nil, title: "Reading the controller…",
                           text: "Squire reads the current settings. This takes about a second.")
            }
        case .mouse(let page):
            if let settings = page.settings {
                if settings.status == .ok {
                    MouseSettingsView(store: store, page: page, settings: settings)
                } else {
                    statusPage(.mouse, settings.status)
                }
            } else {
                StatusPage(systemImage: nil, title: "Reading the mouse…",
                           text: "Squire reads the current settings. This takes about a second.")
            }
        case .batteryOnly(let model):
            if let page = bluetoothPage() {
                page
            } else {
                let (title, text) = DeviceNotes.batteryOnly(model)
                StatusPage(systemImage: model.batteryKind?.symbol ?? "keyboard", title: title,
                           text: text + "\n\n" + SettingsSidebar.subtitle(store.batteries[model.id]))
            }
        }
    }

    /// A device whose settings could not be read: over Bluetooth say so, else why.
    private func statusPage(_ kind: Battery.Kind, _ status: MouseSettings.Status) -> StatusPage {
        if let page = bluetoothPage() { return page }
        let texts = kind == .keyboard ? Self.keyboardStatusTexts : kind == .gamepad ? Self.controllerStatusTexts
            : Self.statusTexts
        let (title, text) = texts[status] ?? ("Could not read the \(kind.noun)", status.rawValue)
        return StatusPage(systemImage: kind.symbol, title: title, text: text)
    }

    /// The selected device has no settings read (HID) but a Bluetooth battery level.
    private var bluetoothOnly: Bool {
        if case .batteryOnly = store.page { return bluetoothPage() != nil }
        guard let status = store.page?.status, status != .ok else { return false }
        return bluetoothPage() != nil
    }

    /// No settings over Bluetooth (no vendor HID collection there), but the device is connected: say so instead of
    /// "not found" / "asleep".
    private func bluetoothPage() -> StatusPage? {
        guard let device = store.device, let kind = store.page?.kind, let battery = store.batteries[device],
              battery.connection == .bluetooth, battery.percent != nil else {
            return nil
        }
        let name = kind.noun
        return StatusPage(systemImage: kind.symbol,
                          title: "The \(name) is connected over Bluetooth",
                          text: "Over Bluetooth Squire can only read the battery level. To change settings, connect the "
                              + "\(name) through the Omni receiver or the USB cable, then read again.")
    }

    static let statusTexts: [MouseSettings.Status: (String, String)] = [
        .asleep: ("The mouse is asleep", "Move the mouse, then read again."),
        .noResponse: ("No answer from the mouse", "Move the mouse, then read again."),
        .notFound: ("Mouse not found", "Plug in the Omni receiver or the USB cable."),
        .noAccess: ("No access to the receiver", "macOS refused to open the receiver."),
    ]

    /// The line above a device's page, by kind.
    static let banners: [Battery.Kind: String] = [
        .mouse: "Lights, DPI, sensor and power settings can be changed. Nothing is sent until you click Apply.",
        .keyboard: "Lighting, sleep and the low-battery warning can be changed. Nothing is sent until you click Apply.",
        .gamepad: "Lights, sleep, the low-battery warning and vibration can be changed. Nothing is sent until you "
            + "click Apply.",
    ]

    static let controllerStatusTexts: [MouseSettings.Status: (String, String)] = [
        .asleep: ("The controller is asleep", "Press a button on the controller, then read again."),
        .noResponse: ("No answer from the controller", "Press a button on the controller, then read again."),
        .notFound: ("Controller not found", "Plug in its USB receiver or the USB cable."),
        .noAccess: ("No access to the receiver", "macOS refused to open the receiver."),
    ]

    static let keyboardStatusTexts: [MouseSettings.Status: (String, String)] = [
        .asleep: ("The keyboard is asleep", "Press a key, then read again."),
        .noResponse: ("No answer from the keyboard", "Press a key, then read again."),
        .notFound: ("Keyboard not found", "Plug in the Omni receiver or the USB cable."),
        .noAccess: ("No access to the receiver", "macOS refused to open the receiver."),
    ]
}

struct DeviceSidebarRow: View {
    let model: DeviceModel
    /// Only for the icon.
    let kind: Battery.Kind
    let battery: Battery?

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: 2) {
                Text(model.name)
                Text(SettingsSidebar.subtitle(battery)).font(.caption).foregroundStyle(.secondary)
            }
        } icon: {
            Image(systemName: kind.symbol)
        }
        .padding(.vertical, 3)
    }
}

/// "Firmware updates" at the bottom of the sidebar, outside the device list; drawn like a selected list row.
struct FirmwareSidebarRow: View {
    let selected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Label {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Firmware updates")
                    Text("Newest firmware from ASUS").font(.caption)
                        .foregroundStyle(selected ? Color.white.opacity(0.85) : Color.secondary)
                }
            } icon: {
                Image(systemName: "arrow.down.circle")
            }
            .foregroundStyle(selected ? Color.white : Color.primary)
            .padding(.vertical, 6).padding(.horizontal, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.accentColor : Color.clear, in: RoundedRectangle(cornerRadius: 6))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

struct StatusPage: View {
    let systemImage: String?
    let title: String
    let text: String

    var body: some View {
        VStack(spacing: 12) {
            if let systemImage {
                Image(systemName: systemImage).font(.system(size: 48)).foregroundStyle(.secondary)
            } else {
                ProgressView()
            }
            Text(title).font(.title2).bold()
            Text(text).foregroundStyle(.secondary).multilineTextAlignment(.center)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: - apply bar

struct ApplyBar: View {
    @ObservedObject var store: SettingsStore

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(store.applyStatus).font(.caption).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                if store.bytesUnlocked || store.showBytes {   // hidden until Option is held (developer aid)
                    Toggle("Show bytes", isOn: $store.showBytes).toggleStyle(.button)
                        .help("The packets Apply will send")
                }
                Spacer()
                Button("Revert") { store.revert() }
                    .disabled(!store.isDirty || store.applying)
                Button("Apply") { store.apply() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!store.isDirty || store.applying)
            }
            if store.showBytes {
                let lines = store.plannedPackets
                Text(lines.isEmpty ? "Nothing to send." : lines.joined(separator: "\n"))
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(12)
    }
}

// MARK: - device report

/// The device report of an untested model: the text to check, Copy, and "Open on GitHub" (the browser opens the
/// prefilled issue form; Squire sends nothing).
struct ReportSheet: View {
    let report: DeviceReport
    let close: () -> Void
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(DeviceNotes.reportDialog.title).font(.title2).bold()
            Text(DeviceNotes.reportDialog.text).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            ScrollView {
                Text(report.text)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(8)
            }
            .frame(minHeight: 280)
            .background(Color.primary.opacity(0.04), in: RoundedRectangle(cornerRadius: 6))
            HStack {
                Button("Close", action: close).keyboardShortcut(.cancelAction)
                Spacer()
                Button(copied ? "Copied" : "Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(report.text, forType: .string)
                    copied = true
                }
                Button("Open on GitHub") {
                    if let url = URL(string: report.url) { NSWorkspace.shared.open(url) }
                }
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 620, height: 520)
    }
}
