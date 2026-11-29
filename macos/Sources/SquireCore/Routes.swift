// Route layer (same as squirelib/routes.py): how one device is reached. The Omni receiver is a route several devices
// share (report IDs 02 / 03 on one interface); each device is tried via the Omni first, then on the cable (a device
// on the cable answers ff aa on the receiver). Bluetooth has no vendor collection: Bluetooth.merge fills in a device
// without a HID value. The routes are read from devices.json (DeviceModels.bundled).

/// One way of querying one device: connection, PID, report ID, packet lengths.
public struct Target: Equatable, Sendable {
    /// Model id from devices.json: the identity (the allowlist, results and the window are keyed by it).
    public let device: String
    /// Only for icons and wording.
    public let kind: Battery.Kind
    public let name: String
    public let connection: Battery.Connection
    public let productID: UInt16
    /// nil = unnumbered report (leading 0x00 in the write, no report ID in the reply).
    public let reportID: UInt8?
    /// The battery read of the model (12 01 / 12 07), also the "is it awake" check before every session.
    public let query: [UInt8]
    /// Where the model's battery reply carries percent, charging flag and warning level.
    public let battery: DeviceModels.BatteryLayout
    /// Candidate total write sizes (including the report-ID byte), tried in order.
    public let reportLengths: [Int]

    public init(device: String, kind: Battery.Kind, name: String, connection: Battery.Connection, productID: UInt16,
                reportID: UInt8?, query: [UInt8], battery: DeviceModels.BatteryLayout, reportLengths: [Int]) {
        self.device = device
        self.kind = kind
        self.name = name
        self.connection = connection
        self.productID = productID
        self.reportID = reportID
        self.query = query
        self.battery = battery
        self.reportLengths = reportLengths
    }

    /// Every HID route from devices.json (DeviceModels.bundled), in file order: per device the Omni first, the cable
    /// as fallback (a device on the cable answers `ff aa` on the receiver).
    public static let all: [Target] = {
        do { return try DeviceModels.bundled.hidTargets() } catch { fatalError("devices.json: \(error)") }
    }()

    /// The HID routes of one model, in priority order.
    public static func routes(of device: String) -> [Target] { all.filter { $0.device == device } }

    /// One model's route over one connection; nil if the model has none (e.g. no Omni route).
    public static func route(_ device: String, _ connection: Battery.Connection) -> Target? {
        all.first { $0.device == device && $0.connection == connection }
    }

    /// Report ID byte followed by the query, zero-padded to `length`.
    public func packet(length: Int) -> [UInt8] {
        SquireProtocol.frame(reportID: reportID, bytes: query, length: length)
    }
}
