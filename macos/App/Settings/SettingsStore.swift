import Combine
import Foundation
import SquireCore

/// One model's page: the page class is chosen by the model's kind (like PAGE_CLASSES in linux/settings/window.py).
@MainActor
enum DevicePage {
    case mouse(MousePageState)
    case keyboard(KeyboardPageState)
    /// A game controller: its sleep and low-battery warning.
    case controller(ControllerPageState)
    /// A model whose settings Squire does not know: its battery level only (a status page, nothing to apply).
    case batteryOnly(DeviceModel)

    var model: DeviceModel {
        switch self {
        case .mouse(let page): return page.model
        case .keyboard(let page): return page.model
        case .controller(let page): return page.model
        case .batteryOnly(let model): return model
        }
    }
    /// The settings read's status; nil before the first read and for a battery-only model (no settings read).
    var status: MouseSettings.Status? {
        switch self {
        case .mouse(let page): return page.settings?.status
        case .keyboard(let page): return page.settings?.status
        case .controller(let page): return page.settings?.status
        case .batteryOnly: return nil
        }
    }
    var kind: Battery.Kind {
        switch self {
        case .mouse: return .mouse
        case .keyboard: return .keyboard
        case .controller: return .gamepad
        case .batteryOnly(let model): return model.batteryKind ?? .keyboard
        }
    }
    /// The settings as read, as the core's JSON (the device report); nil before a read and for a battery-only model.
    var settingsJSON: Data? {
        switch self {
        case .mouse(let page): return page.settings.flatMap { try? JSONEncoder().encode($0) }
        case .keyboard(let page): return page.settings.flatMap { try? JSONEncoder().encode($0) }
        case .controller(let page): return page.settings.flatMap { try? JSONEncoder().encode($0) }
        case .batteryOnly: return nil
        }
    }
}

/// The question before Apply sends untested writes to a model; `write` runs Apply once the user accepted.
struct UntestedQuestion {
    let device: String
    let title: String
    let text: String
    let write: () -> Void
}

/// State of the settings window. Reads when the window opens or on "Read again"; writes only on Apply.
/// Same behaviour as linux/settings/window.py: one page per model in devices.json, keyed by its model id; the sidebar
/// lists the models a read found; Apply, Revert and Show bytes act on the page shown.
@MainActor
final class SettingsStore: ObservableObject {
    static let shared = SettingsStore()

    /// `--demo`: show the captures from protocol.json (bundled); nothing is read or written.
    let demo = CommandLine.arguments.contains("--demo")

    /// One page per model, in devices.json order.
    let pages: [String: DevicePage]
    let order: [String]

    @Published private(set) var batteries: [String: Battery] = [:]
    /// Model id of the page shown; nil before the first read and when no device was found. `firmwarePage` = the
    /// "Firmware updates" entry below the devices.
    @Published var device: String?
    static let firmwarePage = "squire.firmware"

    /// The firmware version the window read for a model (shown on the firmware page for models without a source).
    func firmware(of model: String) -> String? {
        switch pages[model] {
        case .mouse(let p): return p.settings?.firmware
        case .keyboard(let p): return p.settings?.firmware
        case .controller(let p): return p.settings?.firmware
        case .batteryOnly, nil: return nil
        }
    }
    /// At least one read finished (before that the window says "Reading your devices…").
    @Published private(set) var hasRead = false
    @Published private(set) var loading = false
    @Published private(set) var applying = false
    @Published var toast: String?
    @Published var failure: String?
    @Published var showBytes = false
    /// "Show bytes" is a developer aid: its toggle appears once Option is held while the window is open (or while
    /// clicking Settings…), like the popover's debug section, and is hidden again when the window closes.
    @Published var bytesUnlocked = false
    /// Apply is waiting for the user to accept untested writes (the window asks).
    @Published var question: UntestedQuestion?
    /// The device report shown ("Report…" on an untested model's banner).
    @Published var report: DeviceReport?

    private var forwarding: [AnyCancellable] = []

    init(models: DeviceModels = RustCore.models) {
        var pages: [String: DevicePage] = [:]
        for model in models.devices {
            if let caps = RustCore.mice[model.id] {
                pages[model.id] = .mouse(MousePageState(caps: caps))
            } else if let caps = RustCore.keyboards[model.id] {
                pages[model.id] = .keyboard(KeyboardPageState(caps: caps))
            } else if let caps = RustCore.controllers[model.id] {
                pages[model.id] = .controller(ControllerPageState(caps: caps))
            } else if model.batteryKind != nil {
                pages[model.id] = .batteryOnly(model)
            }
        }
        self.pages = pages
        order = models.ids.filter { pages[$0] != nil }
        // the views observe the store; a page's edits redraw them too (apply bar, sidebar)
        for page in pages.values {
            let changes: ObservableObjectPublisher
            switch page {
            case .mouse(let p): changes = p.objectWillChange
            case .keyboard(let p): changes = p.objectWillChange
            case .controller(let p): changes = p.objectWillChange
            case .batteryOnly: continue
            }
            forwarding.append(changes.sink { [weak self] in self?.objectWillChange.send() })
        }
    }

    var page: DevicePage? { device.flatMap { pages[$0] } }

    /// The first page of a kind (`--screenshot ZONE|keyboard`: the development aid picks the one it shows).
    func firstPage(of kind: Battery.Kind) -> DevicePage? {
        order.lazy.compactMap { self.pages[$0] }.first { page in
            if case .batteryOnly = page { return false }
            return page.kind == kind
        }
    }

    func mousePage(_ id: String?) -> MousePageState? {
        if case .mouse(let page) = id.flatMap({ pages[$0] }) { return page }
        return nil
    }

    func keyboardPage(_ id: String?) -> KeyboardPageState? {
        if case .keyboard(let page) = id.flatMap({ pages[$0] }) { return page }
        return nil
    }

    /// The devices the sidebar lists, in devices.json order: the ones a read found (SettingsSidebar.isPresent).
    var listed: [String] {
        order.filter { id in
            pages[id].map { SettingsSidebar.isPresent(battery: batteries[id], status: $0.status) } ?? false
        }
    }

    // MARK: reading

    func refresh() {
        guard !loading, !applying else { return }
        loading = true
        let demo = demo
        // the models with settings to read (a battery-only model has none: its battery is all there is)
        let kinds: [(String, Battery.Kind)] = order.compactMap { id in
            switch pages[id] {
            case .mouse: return (id, .mouse)
            case .keyboard: return (id, .keyboard)
            case .controller: return (id, .gamepad)
            case .batteryOnly, nil: return nil
            }
        }
        DispatchQueue.global(qos: .userInitiated).async {
            var batteries: [Battery] = []
            var mice: [String: MouseSettings] = [:]
            var keyboards: [String: KeyboardSettings] = [:]
            var controllers: [String: KeyboardSettings] = [:]
            if demo {
                let data = RustCore.demo()
                batteries = data?.batteries ?? []
                // a model without captures is not in the demo (not found), one whose captures do not parse an error
                for (id, kind) in kinds {
                    let json = data?.settings[id]
                    let missing: MouseSettings.Status = json == nil ? .notFound : .error
                    switch kind {
                    case .mouse:
                        mice[id] = json.flatMap { try? JSONDecoder().decode(MouseSettings.self, from: $0) }
                            ?? MouseSettings(status: missing)
                    case .keyboard:
                        keyboards[id] = json.flatMap { try? JSONDecoder().decode(KeyboardSettings.self, from: $0) }
                            ?? KeyboardSettings(status: missing)
                    case .gamepad:
                        controllers[id] = json.flatMap { try? JSONDecoder().decode(KeyboardSettings.self, from: $0) }
                            ?? KeyboardSettings(status: missing)
                    }
                }
            } else {
                // Device reads take up to a second or so: keep them off the main thread.
                batteries = RustCore.readBatteries()
                for (id, kind) in kinds {
                    switch kind {
                    case .mouse: mice[id] = MousePageState.read(id)
                    case .keyboard: keyboards[id] = KeyboardPageState.read(id)
                    case .gamepad: controllers[id] = ControllerPageState.read(id)
                    }
                }
            }
            DispatchQueue.main.async {
                self.loaded(batteries, mice: mice, keyboards: keyboards, controllers: controllers)
            }
        }
    }

    private func loaded(_ batteries: [Battery], mice: [String: MouseSettings], keyboards: [String: KeyboardSettings],
                        controllers: [String: KeyboardSettings]) {
        loading = false
        hasRead = true
        // Over Bluetooth only the menu bar's reading exists (no settings): show that level in the sidebar.
        let bluetooth = demo ? [] : BatteryStore.shared.batteries.filter { $0.connection == .bluetooth }
        let merged = RustCore.merge(hid: batteries, bluetooth: bluetooth, order: order)
        self.batteries = Dictionary(merged.map { ($0.device, $0) }, uniquingKeysWith: { first, _ in first })
        for (id, page) in pages {
            switch page {
            case .mouse(let p): if let s = mice[id] { p.load(s, battery: self.batteries[id]) }
            case .keyboard(let p): if let k = keyboards[id] { p.load(k, battery: self.batteries[id], demo: demo) }
            case .controller(let p): if let k = controllers[id] { p.load(k, battery: self.batteries[id]) }
            case .batteryOnly: break
            }
        }
        if device != Self.firmwarePage { device = SettingsSidebar.pick(listed, current: device) }
    }

    // MARK: the page shown (apply bar)

    var isDirty: Bool {
        switch page {
        case .mouse(let p): return p.isDirty
        case .keyboard(let p): return p.isDirty
        case .controller(let p): return p.isDirty
        case .batteryOnly, nil: return false
        }
    }

    var applyStatus: String {
        if applying { return "Applying…" }
        switch page {
        case .mouse(let p): return p.applyStatus
        case .keyboard(let p): return p.applyStatus
        case .controller(let p): return p.applyStatus
        case .batteryOnly, nil: return ""
        }
    }

    var plannedPackets: [String] {
        switch page {
        case .mouse(let p): return p.plannedPackets
        case .keyboard(let p): return p.plannedPackets
        case .controller(let p): return p.plannedPackets
        case .batteryOnly, nil: return []
        }
    }

    func revert() {
        switch page {
        case .mouse(let p): p.revert()
        case .keyboard(let p): p.revert()
        case .controller(let p): p.revert()
        case .batteryOnly, nil: break
        }
    }

    /// Apply on the page shown: every change written and read back, one save with the last, only if all matched.
    /// An untested write the user has not accepted for this model is asked about first (never in the demo).
    func apply() {
        guard !applying, let device, let page else { return }
        let edits: [(Edit, Bool)]
        switch page {
        case .mouse(let p):
            let work = p.changes
            edits = work.enumerated().map { (Edit($1), $0 == work.count - 1) }
        case .keyboard(let p):
            let work = p.edits.changes(p.caps)
            let lastSaved = work.lastIndex(where: \.isSaved)
            edits = work.enumerated().map { (Edit($1), $0 == lastSaved) }
        case .controller(let p):
            let work = p.changes
            edits = work.enumerated().map { (Edit($1), $0 == work.count - 1) }
        case .batteryOnly:
            return
        }
        guard !edits.isEmpty else { return }
        if !demo, RustCore.needsAcceptance(device: device, edits: edits) {
            let (title, text) = DeviceNotes.untestedQuestion(page.model)
            question = UntestedQuestion(device: device, title: title, text: text) { [weak self] in
                RustCore.acceptUntested(device: device)
                self?.write()
            }
        } else {
            write()
        }
    }

    /// The device report of the model shown, for the report dialog.
    func showReport() {
        guard let device, let page else { return }
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "?"
        do {
            report = try RustCore.report(device: device, settings: page.settingsJSON, version: version)
        } catch {
            failure = "The report could not be made: \(RustCore.message(error))"
        }
    }

    /// Apply's writes, off the main thread.
    private func write() {
        guard !applying else { return }
        let demo = demo
        switch page {
        case .mouse(let p):
            let work = p.changes
            guard !work.isEmpty else { return }
            applying = true
            let (id, caps) = (p.id, p.caps)
            DispatchQueue.global(qos: .userInitiated).async {
                let results = MousePageState.write(work, device: id, caps: caps, demo: demo)
                DispatchQueue.main.async {
                    self.applying = false
                    self.finish(p.applied(results), success: "Saved to the mouse")
                }
            }
        case .keyboard(let p):
            let work = p.edits.changes(p.caps)
            guard !work.isEmpty else { return }
            applying = true
            let onlyKeys = !work.contains(where: \.isSaved)
            let (id, caps) = (p.id, p.caps)
            DispatchQueue.global(qos: .userInitiated).async {
                let results = KeyboardPageState.write(work, device: id, caps: caps, demo: demo)
                DispatchQueue.main.async {
                    self.applying = false
                    self.finish(p.applied(results, demo: demo),
                                success: onlyKeys ? "Sent to the keyboard (not stored on it)" : "Saved to the keyboard")
                }
            }
        case .controller(let p):
            let work = p.changes
            guard !work.isEmpty else { return }
            applying = true
            let id = p.id
            DispatchQueue.global(qos: .userInitiated).async {
                let results = ControllerPageState.write(work, device: id, demo: demo)
                DispatchQueue.main.async {
                    self.applying = false
                    self.finish(p.applied(results), success: "Saved to the controller")
                }
            }
        case .batteryOnly, nil:
            return
        }
    }

    private func finish(_ failure: String?, success: String) {
        if let failure {
            self.failure = failure
        } else {
            show(toast: success + (demo ? " (demo, nothing sent)" : ""))
        }
    }

    func show(toast text: String) {
        toast = text
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self] in
            if self?.toast == text { self?.toast = nil }
        }
    }
}
