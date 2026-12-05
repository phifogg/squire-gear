import Combine
import Foundation
import SquireCore
import SquireHID

/// One model's page: the page class is chosen by the model's kind (like PAGE_CLASSES in linux/settings/window.py).
@MainActor
enum DevicePage {
    case mouse(MousePageState)
    case keyboard(KeyboardPageState)

    var model: DeviceModels.Model {
        switch self {
        case .mouse(let page): return page.model
        case .keyboard(let page): return page.model
        }
    }
    var battery: Battery? {
        switch self {
        case .mouse(let page): return page.battery
        case .keyboard(let page): return page.battery
        }
    }
    /// The settings read's status; nil before the first read.
    var status: MouseSettings.Status? {
        switch self {
        case .mouse(let page): return page.settings?.status
        case .keyboard(let page): return page.settings?.status
        }
    }
    var kind: Battery.Kind {
        switch self {
        case .mouse: return .mouse
        case .keyboard: return .keyboard
        }
    }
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
        case nil: return nil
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

    private var forwarding: [AnyCancellable] = []

    init(models: DeviceModels = .bundled) {
        var pages: [String: DevicePage] = [:]
        for model in models.devices {
            if let caps = MouseCapabilities.of(model.id) {
                pages[model.id] = .mouse(MousePageState(caps: caps))
            } else if let caps = KeyboardCapabilities.of(model.id) {
                pages[model.id] = .keyboard(KeyboardPageState(caps: caps))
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
            }
            forwarding.append(changes.sink { [weak self] in self?.objectWillChange.send() })
        }
    }

    var page: DevicePage? { device.flatMap { pages[$0] } }

    /// The first page of a kind (`--screenshot ZONE|keyboard`: the development aid picks the one it shows).
    func firstPage(of kind: Battery.Kind) -> DevicePage? {
        order.lazy.compactMap { self.pages[$0] }.first { $0.kind == kind }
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
        let kinds = order.compactMap { id in pages[id].map { (id, $0.kind) } }
        DispatchQueue.global(qos: .userInitiated).async {
            var batteries: [Battery] = []
            var mice: [String: MouseSettings] = [:]
            var keyboards: [String: KeyboardSettings] = [:]
            if demo {
                let data = Self.demoData()
                batteries = data?.batteries ?? []
                for (id, kind) in kinds {
                    switch kind {
                    case .mouse: mice[id] = data?.settings ?? MouseSettings(status: .error)
                    case .keyboard: keyboards[id] = data?.keyboard ?? KeyboardSettings(status: .error)
                    }
                }
            } else {
                // IOKit reads pump a run loop for up to a second or so: keep them off the main thread.
                batteries = HIDReader().read().batteries
                for (id, kind) in kinds {
                    switch kind {
                    case .mouse: mice[id] = MousePageState.read(id)
                    case .keyboard: keyboards[id] = KeyboardPageState.read(id)
                    }
                }
            }
            DispatchQueue.main.async { self.loaded(batteries, mice: mice, keyboards: keyboards) }
        }
    }

    private func loaded(_ batteries: [Battery], mice: [String: MouseSettings], keyboards: [String: KeyboardSettings]) {
        loading = false
        hasRead = true
        // Over Bluetooth only the menu bar's reading exists (no settings): show that level in the sidebar.
        let bluetooth = demo ? [] : BatteryStore.shared.batteries.filter { $0.connection == .bluetooth }
        let merged = Bluetooth.merge(hid: batteries, bluetooth: bluetooth, order: order)
        self.batteries = Dictionary(merged.map { ($0.device, $0) }, uniquingKeysWith: { first, _ in first })
        for (id, page) in pages {
            switch page {
            case .mouse(let p): if let s = mice[id] { p.load(s, battery: self.batteries[id]) }
            case .keyboard(let p): if let k = keyboards[id] { p.load(k, battery: self.batteries[id], demo: demo) }
            }
        }
        if device != Self.firmwarePage { device = SettingsSidebar.pick(listed, current: device) }
    }

    private nonisolated static func demoData()
        -> (batteries: [Battery], settings: MouseSettings, keyboard: KeyboardSettings)? {
        guard let url = Bundle.main.url(forResource: "protocol", withExtension: "json"),
              let captures = try? ProtocolCaptures.load(url) else { return nil }
        let demo = captures.demo()
        return (demo.batteries, demo.settings, captures.demoKeyboard())
    }

    // MARK: the page shown (apply bar)

    var isDirty: Bool {
        switch page {
        case .mouse(let p): return p.isDirty
        case .keyboard(let p): return p.isDirty
        case nil: return false
        }
    }

    var applyStatus: String {
        if applying { return "Applying…" }
        switch page {
        case .mouse(let p): return p.applyStatus
        case .keyboard(let p): return p.applyStatus
        case nil: return ""
        }
    }

    var plannedPackets: [String] {
        switch page {
        case .mouse(let p): return p.plannedPackets
        case .keyboard(let p): return p.plannedPackets
        case nil: return []
        }
    }

    func revert() {
        switch page {
        case .mouse(let p): p.revert()
        case .keyboard(let p): p.revert()
        case nil: break
        }
    }

    /// Apply on the page shown: every change written and read back, one save with the last, only if all matched.
    func apply() {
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
        case nil:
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
