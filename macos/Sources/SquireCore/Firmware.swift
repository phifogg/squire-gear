import Foundation

/// What the app does with the firmware update check: keeps the last result (UserDefaults), notifies once per device
/// and published version, and shows rows and a status line. The Rust core reads the installed versions, asks Gear
/// Link and compares; its version rules arrive as `Rules`. Squire never downloads or applies firmware.
public enum Firmware {
    /// The core's rules for versions and checks (the app passes the Rust core's; tests their own).
    public struct Rules: Sendable {
        /// What a check's row shows: its status and a short text.
        public let status: @Sendable (Check) -> (Status, String)
        /// A version as shown, two digits per part; the second argument for none.
        public let shown: @Sendable (String?, String) -> String
        /// A check counts (and waits a day) only if it read an installed version of a device.
        public let succeeded: @Sendable ([Check]) -> Bool

        public init(status: @escaping @Sendable (Check) -> (Status, String),
                    shown: @escaping @Sendable (String?, String) -> String,
                    succeeded: @escaping @Sendable ([Check]) -> Bool) {
            self.status = status
            self.shown = shown
            self.succeeded = succeeded
        }
    }

    /// One device or receiver: installed vs published version.
    public struct Check: Codable, Equatable, Sendable {
        public var device: String          // model id, or the receiver id
        public var name: String
        public var installed: String?      // as read from the device (nil: not read, e.g. asleep)
        public var published: String?      // newest ASUS publishes (nil: nothing published)
        public var update = false          // published is newer than installed
        public var note = ""
        public var receiverOf: String?     // model id whose update tool carries this receiver's firmware

        enum CodingKeys: String, CodingKey {
            case device, name, installed, published, update, note, receiverOf = "receiver_of"
        }

        public init(device: String, name: String, installed: String?, published: String?, update: Bool = false,
                    note: String = "", receiverOf: String? = nil) {
            self.device = device
            self.name = name
            self.installed = installed
            self.published = published
            self.update = update
            self.note = note
            self.receiverOf = receiverOf
        }
    }

    /// What the app keeps between runs (UserDefaults): last success, last attempt, notified versions, last result.
    public struct State: Codable, Equatable, Sendable {
        public var checked: TimeInterval?      // seconds since 1970
        public var attempted: TimeInterval?
        public var notified: [String: String] = [:]
        public var checks: [Check] = []
        public init() {}
    }

    /// Records a finished check in `state` and returns the updates not notified yet (once per device and version).
    public static func record(_ checks: [Check], in state: inout State, now: TimeInterval, rules: Rules) -> [Check] {
        state.attempted = now
        if rules.succeeded(checks) {
            state.checked = now
            state.checks = checks
        }
        var fresh: [Check] = []
        for check in checks where check.update && state.notified[check.device] != check.published {
            state.notified[check.device] = check.published
            fresh.append(check)
        }
        return fresh
    }

    // MARK: settings window page

    /// What a row's icon shows.
    public enum Status: String, Sendable {
        case ok, newer, update, unknown
    }

    /// One row of the settings window's firmware page.
    public struct Row: Equatable, Sendable {
        public var name: String
        public var installed: String
        public var published: String
        public var status: Status
        public var text: String
    }

    /// Rows in devices.json order for the models the window found (`found`, model ids): a model not found has no
    /// row. From the last successful check; installed = [model id: version the window read] for the models without
    /// a source (and before the first check). Same as the Linux window's page rows.
    public static func pageRows(_ models: DeviceModels, found: [String], state: State, installed: [String: String],
                                rules: Rules) -> [Row] {
        var rows: [Row] = []
        for model in models.devices where found.contains(model.id) {
            guard model.firmwareSource else {
                rows.append(Row(name: model.name, installed: rules.shown(installed[model.id], "–"), published: "–",
                                status: .unknown, text: "No source known yet"))
                continue
            }
            let mine = state.checks.filter { $0.device == model.id || $0.receiverOf == model.id }
            rows += mine.map { check in
                let (status, text) = rules.status(check)
                return Row(name: check.name, installed: rules.shown(check.installed, "–"),
                           published: rules.shown(check.published, "–"), status: status, text: text)
            }
            if mine.isEmpty {
                rows.append(Row(name: model.name, installed: rules.shown(installed[model.id], "–"), published: "–",
                                status: .unknown, text: "Not checked yet"))
            }
        }
        return rows
    }

    /// One line for the menu: what the last check found.
    public static func statusLine(_ state: State, rules: Rules) -> String {
        guard let checked = state.checked else { return "Firmware: not checked yet" }
        let updates = state.checks.filter(\.update)
        if !updates.isEmpty {
            return "Firmware update: " + updates.map { "\($0.name) \(rules.shown($0.published, "?"))" }
                .joined(separator: ", ")
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        return "Firmware up to date (checked \(formatter.string(from: Date(timeIntervalSince1970: checked))))"
    }
}
