import Foundation

/// Firmware update check, same rules as squirelib/firmware.py (tests: protocol.json `firmware`, read by both).
/// Pure: the app reads the installed versions (the settings reads Squire already makes) and sends the one request.
/// Squire never downloads or applies firmware.
///
/// Source (devices.json `firmware_updates`): ASUS Gear Link asks
/// `/api/v1/firmware-update-tools/manifests?pids[]=<cable pid, decimal>&os=Windows` for a device's newest update tool:
/// deviceFWVersion, and dongleFWVersion for the receiver the device ships with. The request carries the pid only.
public enum Firmware {
    public static let gearlink = "https://gearlink.asus.com/api/v1/firmware-update-tools/manifests"
    /// The daily check (off by default: the app's setting turns it on).
    public static let checkInterval: TimeInterval = 24 * 3600
    /// After a failed check (no network, device asleep) try again in an hour.
    public static let retryInterval: TimeInterval = 3600
    /// Shown with every notice: Squire only reports, ASUS's tools apply the update.
    public static let howToUpdate = "Update with Armoury Crate or ASUS Gear Link (Windows)."

    /// What ASUS publishes for one device (Gear Link's manifest entry).
    public struct Published: Equatable, Sendable {
        public var device: String?
        public var receiver: String?
        public var tool: String?
        public var toolName: String?
        public var published: String?
        public init(device: String? = nil, receiver: String? = nil, tool: String? = nil, toolName: String? = nil,
                    published: String? = nil) {
            self.device = device; self.receiver = receiver; self.tool = tool; self.toolName = toolName
            self.published = published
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
    }

    /// The versions read from one device.
    public struct Installed: Equatable, Sendable {
        public var firmware: String?
        public var receiverFirmware: String?
        public init(firmware: String?, receiverFirmware: String?) {
            self.firmware = firmware; self.receiverFirmware = receiverFirmware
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

    // MARK: versions

    /// "01.00.10" / "v1.00.10" -> [1, 0, 10]; nil for anything else.
    public static func versionParts(_ version: String) -> [Int]? {
        var text = version.trimmingCharacters(in: .whitespaces)
        if text.first == "v" || text.first == "V" { text.removeFirst() }
        let parts = text.split(separator: ".", omittingEmptySubsequences: false)
        guard !parts.isEmpty, parts.allSatisfy({ !$0.isEmpty && $0.allSatisfy(\.isASCII) && $0.allSatisfy(\.isNumber) })
        else { return nil }
        return parts.compactMap { Int($0) }
    }

    /// A version as the devices report it, two digits per part: Gear Link's "1.00.10" -> "01.00.10", so the
    /// installed and published columns line up. Anything that is not a version is shown as it is.
    public static func shown(_ version: String?, missing: String = "–") -> String {
        guard let version, !version.isEmpty else { return missing }
        guard let parts = versionParts(version) else { return version }
        return parts.map { String(format: "%02d", $0) }.joined(separator: ".")
    }

    /// True only if both are versions and published is higher (part by part, as numbers, like Gear Link).
    public static func isNewer(_ published: String?, than installed: String?) -> Bool {
        guard let published, let installed, let a = versionParts(published), let b = versionParts(installed)
        else { return false }
        let n = max(a.count, b.count)
        let x = a + Array(repeating: 0, count: n - a.count), y = b + Array(repeating: 0, count: n - b.count)
        return y.lexicographicallyPrecedes(x)
    }

    // MARK: Gear Link

    /// The manifest URL for cable pids, sent as decimal numbers (literal brackets get a 400).
    public static func gearlinkURL(pids: [UInt16]) -> URL {
        let query = (pids.map { "pids%5B%5D=\($0)" } + ["os=Windows"]).joined(separator: "&")
        return URL(string: "\(gearlink)?\(query)")!
    }

    /// Gear Link's answer -> [cable pid: Published]. Entries without a numeric pid are skipped.
    public static func parseGearlink(_ data: Data) throws -> [UInt16: Published] {
        guard let list = try JSONSerialization.jsonObject(with: data) as? [Any] else {
            throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "Gear Link answered something other than a list"))
        }
        var found: [UInt16: Published] = [:]
        for case let entry as [String: Any] in list {
            guard let pidText = entry["pid"] as? String, let pid = UInt16(pidText) else { continue }
            func text(_ key: String) -> String? { (entry[key] as? String).flatMap { $0.isEmpty ? nil : $0 } }
            found[pid] = Published(device: text("deviceFWVersion"), receiver: text("dongleFWVersion"),
                                   tool: text("toolVersion"), toolName: text("filename"), published: text("lastModified"))
        }
        return found
    }

    /// Cable pids to ask Gear Link for: the models with a "gearlink" source, sorted.
    public static func gearlinkPIDs(_ models: DeviceModels) -> [UInt16] {
        Set(models.devices.compactMap { $0.firmwareUpdates }.filter { $0.source == "gearlink" }.map(\.pid.value)).sorted()
    }

    // MARK: checks

    /// The checks for every model with a source. installed: [model id: versions read]; published: from parseGearlink.
    public static func compare(_ models: DeviceModels, installed: [String: Installed],
                               published: [UInt16: Published]) -> [Check] {
        var checks: [Check] = []
        for model in models.devices {
            guard let source = model.firmwareUpdates else { continue }
            let p = published[source.pid.value]
            let mine = installed[model.id]?.firmware
            var check = Check(device: model.id, name: model.name, installed: mine, published: p?.device)
            check.update = isNewer(check.published, than: mine)
            if p == nil {
                check.note = "nothing published"
            } else if mine == nil {
                check.note = "installed version not read (asleep or not connected?)"
            }
            checks.append(check)
            if let receiver = source.receiver, let theirsPublished = p?.receiver {
                let theirs = installed[model.id]?.receiverFirmware
                var r = Check(device: receiver, name: models.receiver(receiver)?.name ?? receiver, installed: theirs,
                              published: theirsPublished, receiverOf: model.id)
                r.update = isNewer(theirsPublished, than: theirs)
                if theirs == nil {
                    r.note = "receiver version not read (the device is not on it?)"
                } else if !r.update && isNewer(theirs, than: theirsPublished) {
                    r.note = "newer than this tool's (updated elsewhere)"
                }
                checks.append(r)
            }
        }
        return checks
    }

    // MARK: schedule, notices

    /// Daily: due when the last successful check is a day old and the last attempt at least an hour.
    public static func isDue(_ state: State, now: TimeInterval) -> Bool {
        (state.checked.map { now - $0 >= checkInterval } ?? true)
            && (state.attempted.map { now - $0 >= retryInterval } ?? true)
    }

    /// A check counts (and waits a day) only if at least one installed version was read: an asleep mouse retries.
    public static func succeeded(_ checks: [Check]) -> Bool {
        checks.contains { $0.receiverOf == nil && $0.installed != nil }
    }

    /// Records a finished check in `state` and returns the updates not notified yet (once per device and version).
    public static func record(_ checks: [Check], in state: inout State, now: TimeInterval) -> [Check] {
        state.attempted = now
        if succeeded(checks) {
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

    /// Notification title and body for one available update.
    public static func notice(_ check: Check) -> (title: String, body: String) {
        ("\(check.name): firmware \(shown(check.published, missing: "?")) available",
         "Installed: \(shown(check.installed, missing: "?")). \(howToUpdate)")
    }

    // MARK: settings window page

    /// What a row's icon shows (Mac and Linux alike, squirelib.firmware.status).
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

    /// Status and short text of one check, from the versions: update available, newer than published (updated
    /// elsewhere, e.g. by Armoury Crate), up to date, or unknown (not read / nothing published).
    public static func status(_ check: Check) -> (Status, String) {
        if check.update { return (.update, "Update available") }
        guard let installed = check.installed else { return (.unknown, "Not read (asleep?)") }
        guard let published = check.published else { return (.unknown, "Nothing published") }
        if isNewer(installed, than: published) { return (.newer, "Newer than published") }
        return (.ok, "Up to date")
    }

    /// Rows in devices.json order, from the last successful check; installed = [model id: version the window read]
    /// for the models without a source (and before the first check). Same as squirelib.firmware.page_rows.
    public static func pageRows(_ models: DeviceModels, state: State, installed: [String: String]) -> [Row] {
        var rows: [Row] = []
        for model in models.devices {
            guard model.firmwareUpdates != nil else {
                rows.append(Row(name: model.name, installed: shown(installed[model.id]), published: "–",
                                status: .unknown, text: "No source known yet"))
                continue
            }
            let mine = state.checks.filter { $0.device == model.id || $0.receiverOf == model.id }
            rows += mine.map { check in
                let (status, text) = Self.status(check)
                return Row(name: check.name, installed: shown(check.installed), published: shown(check.published),
                           status: status, text: text)
            }
            if mine.isEmpty {
                rows.append(Row(name: model.name, installed: shown(installed[model.id]), published: "–",
                                status: .unknown, text: "Not checked yet"))
            }
        }
        return rows
    }

    /// One line for the menu: what the last check found.
    public static func statusLine(_ state: State) -> String {
        guard let checked = state.checked else { return "Firmware: not checked yet" }
        let updates = state.checks.filter(\.update)
        if !updates.isEmpty {
            return "Firmware update: " + updates.map { "\($0.name) \(shown($0.published, missing: "?"))" }.joined(separator: ", ")
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "yyyy-MM-dd HH:mm"
        return "Firmware up to date (checked \(formatter.string(from: Date(timeIntervalSince1970: checked))))"
    }
}
