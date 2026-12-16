import Foundation
import SquireCore
import UserNotifications

/// Polls keyboard and mouse in the background and publishes the result. Read-only: the Rust core reads.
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
        // Device reads block for up to ~1 s: keep them off the main thread.
        let bluetooth = self.bluetooth
        pollQueue.async {
            let batteries = RustCore.poll(bluetooth: bluetooth)
            DispatchQueue.main.async { self.apply(batteries) }
        }
    }

    private func apply(_ batteries: [Battery]) {
        isRefreshing = false
        lastUpdate = Date()
        self.batteries = batteries
        guard UserDefaults.standard.bool(forKey: Self.notifyKey) else { return }
        let outcome = RustCore.lowBattery(batteries, notified: notificationState.notified)
        for notice in outcome.notices {
            post(title: notice.title, body: notice.body, identifier: "low-\(notice.device)")
        }
        saveState(NotificationState(notified: outcome.notified))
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
              RustCore.firmwareIsDue(firmwareState, now: Date().timeIntervalSince1970) else { return }
        checkFirmware(manual: false)
    }

    /// Reads the installed versions (the settings reads, read-only) and asks Gear Link once, on the poll queue.
    /// `manual` (Check now in the settings window): a failure is shown there (`firmwareError`). New versions are
    /// notified either way, once each.
    func checkFirmware(manual: Bool) {
        guard !isCheckingFirmware else { return }
        isCheckingFirmware = true
        pollQueue.async {
            let result = Result { try RustCore.checkFirmware() }
            Task { @MainActor in self.finishFirmwareCheck(result, manual: manual) }
        }
    }

    private func finishFirmwareCheck(_ result: Result<[Firmware.Check], Error>, manual: Bool) {
        let now = Date().timeIntervalSince1970
        var state = firmwareState
        switch result {
        case .success(let checks):
            let fresh = Firmware.record(checks, in: &state, now: now, rules: RustCore.firmwareRules)
            for check in fresh {
                let text = RustCore.firmwareNotice(check)
                post(title: text.title, body: text.body, identifier: "firmware-\(check.device)")
            }
            firmwareError = RustCore.firmwareRules.succeeded(checks) || !manual ? nil
                : "No device answered (asleep or not connected?). Move the mouse, then check again."
        case .failure(let error):
            state.attempted = now   // retry in an hour
            firmwareError = manual ? "Check failed: \(RustCore.message(error))" : nil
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

/// Which devices have already been notified of a low battery (UserDefaults, between runs).
private struct NotificationState: Equatable, Codable {
    var notified: Set<String> = []
}
