/// Battery state of one peripheral, as reported by the device.
public struct Battery: Equatable, Sendable {
    /// Keyboard or mouse: only for icons and wording. The identity is `device` (the model id).
    public enum Kind: String, Sendable { case keyboard, mouse }
    public enum Connection: String, Sendable { case omni, wired, bluetooth }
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
