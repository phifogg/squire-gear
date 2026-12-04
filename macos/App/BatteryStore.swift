import Foundation
import SquireCore
import SquireHID
import UserNotifications

/// Polls keyboard and mouse in the background and publishes the result. Read-only: see HIDMouseReader.
@MainActor
final class BatteryStore: NSObject, ObservableObject, UNUserNotificationCenterDelegate {
    static let shared = BatteryStore()

    static let pollInterval: TimeInterval = 60
    static let notifyKey = "notifyWhenLow"
    /// Off: the menu bar shows only the Squire shield, no percentages.
    static let showPercentagesKey = "showPercentages"
    /// Daily firmware check against ASUS Gear Link: off until the user turns it on (a web request).
    static let checkFirmwareKey = "checkFirmwareDaily"
    private static let stateKey = "notificationState"
    private static let firmwareStateKey = "firmwareState"

    /// One reading per model found, in devices.json order (keyed by model id, so two mice do not collide).
    @Published private(set) var batteries: [Battery] = []
    @Published private(set) var lastUpdate: Date?
    @Published private(set) var isRefreshing = false
    /// Notification permission as macOS reports it (shown in the hidden debug section).
    @Published private(set) var notificationStatus = "unknown"
    /// The last firmware check (status line in the popover) and whether one is running.
    @Published private(set) var firmwareState: Firmware.State = {
        UserDefaults.standard.data(forKey: BatteryStore.firmwareStateKey)
            .flatMap { try? JSONDecoder().decode(Firmware.State.self, from: $0) } ?? Firmware.State()
    }()
    @Published private(set) var isCheckingFirmware = false
    /// Why the last check from the settings window failed (shown there); nil after a success.
    @Published private(set) var firmwareError: String?

    private var timer: Timer?
    /// One central manager for the app's lifetime; only used on `pollQueue`.
    private let bluetooth = BluetoothReader()
    private let pollQueue = DispatchQueue(label: "io.github.phifogg.squire.poll", qos: .utility)
    private var notificationState: NotificationState = {
        UserDefaults.standard.data(forKey: BatteryStore.stateKey)
            .flatMap { try? JSONDecoder().decode(NotificationState.self, from: $0) } ?? NotificationState()
    }()

    func start() {
        guard timer == nil else { return }
        UserDefaults.standard.register(defaults: [Self.notifyKey: true, Self.showPercentagesKey: true,
                                                  Self.checkFirmwareKey: false])
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        center.requestAuthorization(options: [.alert, .sound]) { _, _ in }
        refresh()
        checkFirmwareIfDue()
        timer = Timer.scheduledTimer(withTimeInterval: Self.pollInterval, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.refresh()
                self?.checkFirmwareIfDue()
            }
        }
    }

    func refresh() {
        guard !isRefreshing else { return }
        isRefreshing = true
        // IOKit reads pump a run loop for up to ~1 s: keep them off the main thread.
        let bluetooth = self.bluetooth
        pollQueue.async {
            let hid = HIDReader().read().batteries
            // Bluetooth only for a device without a value from the Omni or the cable.
            let missing = DeviceModels.bundled.ids.filter { device in
                hid.first { $0.device == device }?.percent == nil
            }
            let ble = missing.isEmpty ? [] : bluetooth.read().batteries
            let batteries = Bluetooth.merge(hid: hid, bluetooth: ble)
            DispatchQueue.main.async { self.apply(batteries) }
        }
    }

    private func apply(_ batteries: [Battery]) {
        isRefreshing = false
        lastUpdate = Date()
        self.batteries = batteries
        guard UserDefaults.standard.bool(forKey: Self.notifyKey) else { return }
        let outcome = LowBattery.evaluate(batteries, state: notificationState)
        for battery in outcome.toNotify {
            let level = battery.lowWarning ?? SquireProtocol.defaultLowWarning
            post(title: "\(battery.name): battery low",
                 body: "\(battery.percent ?? 0)% left (device warning level \(level)%)",
                 identifier: "low-\(battery.device)")
        }
        saveState(outcome.state)
    }

    private func post(title: String, body: String, identifier: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: identifier, content: content, trigger: nil))
    }

    private func saveState(_ state: NotificationState) {
        guard state != notificationState else { return }
        notificationState = state
        if let data = try? JSONEncoder().encode(state) {
            UserDefaults.standard.set(data, forKey: Self.stateKey)
        }
    }

    // MARK: firmware

    /// The daily check, only when the user turned it on.
    func checkFirmwareIfDue() {
        guard UserDefaults.standard.bool(forKey: Self.checkFirmwareKey),
              Firmware.isDue(firmwareState, now: Date().timeIntervalSince1970) else { return }
        checkFirmware(manual: false)
    }

    /// Reads the installed versions (the settings reads, read-only) on the poll queue, then asks Gear Link once.
    /// `manual` (Check now in the settings window): a failure is shown there (`firmwareError`). New versions are
    /// notified either way, once each.
    func checkFirmware(manual: Bool) {
        guard !isCheckingFirmware else { return }
        isCheckingFirmware = true
        let models = DeviceModels.bundled
        pollQueue.async {
            var installed: [String: Firmware.Installed] = [:]
            let reader = HIDReader()
            for model in models.devices where model.firmwareUpdates != nil {
                switch model.batteryKind {
                case .mouse:
                    let s = reader.readMouseSettings(device: model.id).settings
                    installed[model.id] = Firmware.Installed(firmware: s.firmware, receiverFirmware: s.receiverFirmware)
                case .keyboard:
                    let s = reader.readKeyboardSettings(device: model.id).settings
                    installed[model.id] = Firmware.Installed(firmware: s.firmware, receiverFirmware: s.receiverFirmware)
                case nil:
                    break
                }
            }
            Task { @MainActor in await self.finishFirmwareCheck(installed: installed, manual: manual) }
        }
    }

    private func finishFirmwareCheck(installed: [String: Firmware.Installed], manual: Bool) async {
        let models = DeviceModels.bundled
        let now = Date().timeIntervalSince1970
        var state = firmwareState
        do {
            var published: [UInt16: Firmware.Published] = [:]
            let pids = Firmware.gearlinkPIDs(models)
            if !pids.isEmpty {
                var request = URLRequest(url: Firmware.gearlinkURL(pids: pids), timeoutInterval: 10)
                request.setValue("Squire", forHTTPHeaderField: "User-Agent")   // the pid is all that is sent
                request.setValue("application/json", forHTTPHeaderField: "Accept")
                let (data, response) = try await URLSession.shared.data(for: request)
                if let http = response as? HTTPURLResponse, http.statusCode != 200 {
                    throw URLError(.badServerResponse)
                }
                published = try Firmware.parseGearlink(data)
            }
            let checks = Firmware.compare(models, installed: installed, published: published)
            let fresh = Firmware.record(checks, in: &state, now: now)
            for check in fresh {
                let text = Firmware.notice(check)
                post(title: text.title, body: text.body, identifier: "firmware-\(check.device)")
            }
            firmwareError = Firmware.succeeded(checks) || !manual ? nil
                : "No device answered (asleep or not connected?). Move the mouse, then check again."
        } catch {
            state.attempted = now   // retry in an hour
            firmwareError = manual ? "Check failed: \(error.localizedDescription)" : nil
        }
        saveFirmwareState(state)
        isCheckingFirmware = false
    }

    private func saveFirmwareState(_ state: Firmware.State) {
        firmwareState = state
        if let data = try? JSONEncoder().encode(state) {
            UserDefaults.standard.set(data, forKey: Self.firmwareStateKey)
        }
    }

    // MARK: hidden debug helpers (hold Option while opening the popover)

    /// Same banner path as a real low-battery alert, without a real low battery and without touching the state.
    func sendTestNotification() {
        post(title: "Squire test: battery low", body: "This is a test notification. No real battery is low.",
             identifier: "test-\(UUID().uuidString)")
        refreshNotificationStatus()
    }

    /// Re-arms the real alert: forget which devices were already notified.
    func resetNotificationState() {
        saveState(NotificationState())
    }

    func refreshNotificationStatus() {
        UNUserNotificationCenter.current().getNotificationSettings { settings in
            let text: String
            switch settings.authorizationStatus {
            case .authorized, .provisional: text = "allowed (\(settings.alertStyle == .none ? "alert style: none" : "banners/alerts"))"
            case .denied: text = "denied: enable Squire in System Settings → Notifications"
            case .notDetermined: text = "not asked yet"
            @unknown default: text = "unknown"
            }
            DispatchQueue.main.async { self.notificationStatus = text }
        }
    }

    // Show banners even though the app is "active" (menu bar apps always are).
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                            withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .sound])
    }
}
