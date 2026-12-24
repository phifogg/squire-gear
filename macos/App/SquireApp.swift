import SwiftUI
import SquireCore

@main
struct SquireApp: App {
    @StateObject private var store = BatteryStore.shared
    /// No menu bar item for a screenshot run or a second copy (a build or `--demo` run next to the installed app):
    /// macOS keeps the slot of a second item of the same app after it quits, as an empty gap next to the first.
    @State private var showsMenuBarItem = !(CommandLine.arguments.contains("--screenshot") || Self.anotherCopyRuns)

    /// Another process with this bundle id, e.g. the installed app while a build runs.
    private static let anotherCopyRuns: Bool = {
        guard let id = Bundle.main.bundleIdentifier else { return false }
        let me = ProcessInfo.processInfo.processIdentifier
        return NSRunningApplication.runningApplications(withBundleIdentifier: id).contains { $0.processIdentifier != me }
    }()

    init() {
        // Development aid: prints the Rust core's version and quits; sends nothing.
        if CommandLine.arguments.contains("--rust-core") {
            print("Rust core \(coreVersion())")
            exit(0)
        }
        // a plain second launch has nothing to show: hand over to the copy already running
        if Self.anotherCopyRuns && !CommandLine.arguments.contains("--settings")
            && !CommandLine.arguments.contains("--screenshot") {
            NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
                .first { $0.processIdentifier != ProcessInfo.processInfo.processIdentifier }?.activate()
            exit(0)
        }
        BatteryStore.shared.start()   // poll from launch, not only when the popover opens
        Self.handleLaunchArguments()
    }

    /// Development aids: `--settings` opens the settings window at launch; `--screenshot PATH [ZONE|keyboard|firmware] [edit] [linked]`
    /// (`keyboard edit`: a sample lighting edit on the keyboard page, `keyboard keys`: a per-key preset; never sent)
    /// also saves it as PNG and quits (`linked`: the edit with "Same effect on all zones" on; `clean`: no bytes shown,
    /// for README pictures); `--demo` shows the
    /// protocol.json captures and sends nothing; `--plain` shows the plain stage (no drawing) for every model.
    private static func handleLaunchArguments() {
        let args = CommandLine.arguments
        guard args.contains("--settings") || args.contains("--screenshot") else { return }
        DispatchQueue.main.async {
            SettingsWindowController.shared.show()
            guard let i = args.firstIndex(of: "--screenshot"), i + 1 < args.count else { return }
            // the development aid shows the first mouse / keyboard model in devices.json
            let store = SettingsStore.shared
            let mouse: MousePageState? = { if case .mouse(let p) = store.firstPage(of: .mouse) { return p }; return nil }()
            let keyboard: KeyboardPageState? = {
                if case .keyboard(let p) = store.firstPage(of: .keyboard) { return p }; return nil
            }()
            let keyboardShot = i + 2 < args.count && args[i + 2] == "keyboard"
            if i + 2 < args.count, let zone = SettingsZone(rawValue: args[i + 2]), let mouse {   // a mouse zone
                mouse.zone = zone
                store.device = mouse.id
            }
            if keyboardShot, let keyboard { store.device = keyboard.id }
            if i + 2 < args.count, args[i + 2] == "firmware" { store.device = SettingsStore.firmwarePage }
            if args.contains("keys"), let keyboard {   // sample per-key edit, never sent: the "Fixed rainbow" preset
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                    keyboard.zone = .light
                    keyboard.selectEffect(KeyboardEditing.perKey)
                    keyboard.loadKeyPreset("Fixed rainbow")
                    store.showBytes = !args.contains("clean")
                }
            }
            if args.contains("edit") {   // sample edit, never sent: static blue on the selected light
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                    if keyboardShot, let keyboard {   // sample: raindrop, two colours, green background
                        keyboard.zone = .light
                        keyboard.editLight {
                            $0.effect = "raindrop"; $0.mode = "double"; $0.color = "#3d8bff"; $0.color2 = "#ff00ff"
                            $0.background = "#1bff00"
                        }
                        store.showBytes = !args.contains("clean")
                        return
                    }
                    guard let mouse else { return }
                    store.device = mouse.id
                    if let zone = mouse.zone.ledZone {
                        if args.contains("linked") { mouse.setLinkZones(true, from: zone) }
                        mouse.edit(zone) { $0 = LEDState(mode: .static, brightness: 100, color: RGB(0x3D, 0x8B, 0xFF)) }
                    } else if mouse.zone == .power {   // sample: off after 10 min, warn at 30 %
                        mouse.editOther { $0.power = PowerSetting(offMinutes: 10, lowWarning: 30) }
                    } else if mouse.zone == .dpi {     // sample: stage 3 700 DPI in blue, active
                        mouse.editOther { $0.dpi[3] = DPIStage(dpi: 700, color: RGB(0x00, 0x3D, 0xFF)) }
                        mouse.editDPIStages(active: 3)
                    } else if mouse.zone == .sensor {  // sample: snapping on, tuning -5°, lift-off high
                        mouse.editOther { $0.angleSnapping = true; $0.angleTuning = -5; $0.liftoff = "high" }
                    }
                    store.showBytes = !args.contains("clean")
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) {
                SettingsWindowController.shared.screenshot(to: args[i + 1])
                NSApplication.shared.terminate(nil)
            }
        }
    }

    var body: some Scene {
        MenuBarExtra(isInserted: $showsMenuBarItem) {
            PopoverView(store: store)
        } label: {
            MenuBarLabel(store: store)
        }
        .menuBarExtraStyle(.window)
    }
}
