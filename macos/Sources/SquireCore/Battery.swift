/// Battery state of one peripheral, as reported by the device.
public struct Battery: Equatable, Sendable {
    /// Keyboard, mouse or gamepad: only for icons and wording. The identity is `device` (the model id).
    public enum Kind: String, Sendable {
        case keyboard, mouse, gamepad

        /// The SF Symbol of the kind.
        public var symbol: String {
            switch self {
            case .keyboard: return "keyboard"
            case .mouse: return "computermouse"
            case .gamepad: return "gamecontroller"
            }
        }

        /// The kind in a sentence ("the controller"), as squire-ui's `kind_noun`.
        public var noun: String { self == .gamepad ? "controller" : rawValue }
    }
    /// dongle = the model's own USB receiver (unnumbered reports, like the cable)
    public enum Connection: String, Sendable { case omni, dongle, wired, bluetooth }
    public enum Status: String, Sendable { case ok, asleep, noResponse = "no-response", error }

    /// Model id from devices.json ("keris-ii-origin"): the identity, so two models of one kind do not collide.
    public var device: String
    public var kind: Kind
    public var name: String
    public var connection: Connection
    /// nil = not reachable (asleep, no response, error).
    public var percent: Int?
    public var charging: Bool
    public var status: Status
    /// Low-battery warning level (%) configured on the device, if the reply carried a plausible one.
    public var lowWarning: Int?
    public var raw: String

    public init(device: String, kind: Kind, name: String, connection: Connection, percent: Int? = nil,
                charging: Bool = false, status: Status = .ok, lowWarning: Int? = nil, raw: String = "") {
        self.device = device
        self.kind = kind
        self.name = name
        self.connection = connection
        self.percent = percent
        self.charging = charging
        self.status = status
        self.lowWarning = lowWarning
        self.raw = raw
    }
}

extension Battery: Decodable {
    enum CodingKeys: String, CodingKey {
        case device, kind, name, connection, percent, charging, status, lowWarning = "low_warning", raw
    }

    /// From the core's JSON. A status the app does not know (Linux's "no-access") counts as an error.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(device: try c.decode(String.self, forKey: .device),
                  kind: try c.decode(Kind.self, forKey: .kind),
                  name: try c.decode(String.self, forKey: .name),
                  connection: try c.decode(Connection.self, forKey: .connection),
                  percent: try c.decodeIfPresent(Int.self, forKey: .percent),
                  charging: try c.decodeIfPresent(Bool.self, forKey: .charging) ?? false,
                  status: Status(rawValue: try c.decode(String.self, forKey: .status)) ?? .error,
                  lowWarning: try c.decodeIfPresent(Int.self, forKey: .lowWarning),
                  raw: try c.decodeIfPresent(String.self, forKey: .raw) ?? "")
    }
}

extension Battery.Kind: Decodable {}
extension Battery.Connection: Decodable {}

extension Battery.Connection {
    /// Shown in the popover and the settings window.
    public var label: String {
        switch self {
        case .omni: return "Omni receiver"
        case .dongle: return "USB receiver"
        case .wired: return "Wired"
        case .bluetooth: return "Bluetooth"
        }
    }
}
