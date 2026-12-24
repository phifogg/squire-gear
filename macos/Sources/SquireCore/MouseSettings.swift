// A mouse's settings as the window holds them, and the edits it makes. The Rust core reads and parses them (JSON
// with the field names of `--settings --json`), builds and sends every packet; nothing here knows bytes.

public enum LEDZone: String, CaseIterable, Sendable {
    case logo, wheel, side
}

public enum LEDMode: Hashable, Sendable {
    case `static`, breathing, colorCycle, rainbow, react, comet, battery, off
    /// A mode the model does not name: the byte read.
    case unknown(UInt8)

    static let named: [LEDMode] = [.static, .breathing, .colorCycle, .rainbow, .react, .comet, .battery, .off]

    /// Names as devices.json and the core spell them.
    public var name: String {
        switch self {
        case .static: return "static"
        case .breathing: return "breathing"
        case .colorCycle: return "color-cycle"
        case .rainbow: return "rainbow"
        case .react: return "react"
        case .comet: return "comet"
        case .battery: return "battery"
        case .off: return "off"
        case .unknown(let byte): return "0x" + hexByte(byte)
        }
    }

    public init?(name: String) {
        guard let mode = Self.named.first(where: { $0.name == name }) else { return nil }
        self = mode
    }

    /// A name as the core spells it: a named mode, or `0x..` for a byte the model does not name.
    public init(coreName name: String) {
        if let mode = LEDMode(name: name) {
            self = mode
        } else {
            self = .unknown(name.hasPrefix("0x") ? UInt8(name.dropFirst(2), radix: 16) ?? 0 : 0)
        }
    }

    public var title: String {
        switch self {
        case .colorCycle: return "Color cycle"
        case .unknown: return name
        default: return name.prefix(1).uppercased() + name.dropFirst()
        }
    }

    /// Only one-colour effects have a colour; cycle, rainbow and battery pick their own.
    public var showsColor: Bool { [.static, .breathing, .react, .comet].contains(self) }
}

func hexByte(_ byte: UInt8) -> String { String(format: "%02x", byte) }

public struct RGB: Hashable, Sendable {
    public var r: UInt8, g: UInt8, b: UInt8
    public init(_ r: UInt8, _ g: UInt8, _ b: UInt8) { self.r = r; self.g = g; self.b = b }

    public init?(hex: String) {
        let digits = hex.hasPrefix("#") ? String(hex.dropFirst()) : hex
        guard digits.count == 6, let value = UInt32(digits, radix: 16) else { return nil }
        self.init(UInt8(value >> 16 & 0xFF), UInt8(value >> 8 & 0xFF), UInt8(value & 0xFF))
    }

    public var hex: String { "#" + [r, g, b].map(hexByte).joined() }
    public var isBlack: Bool { r == 0 && g == 0 && b == 0 }
}

public struct LEDState: Hashable, Sendable {
    public var mode: LEDMode
    public var brightness: Int   // 0-100 %
    public var color: RGB

    public init(mode: LEDMode, brightness: Int, color: RGB) {
        self.mode = mode
        self.brightness = brightness
        self.color = color
    }

    /// Does the device state `actual` show what was asked for? The mode; for a lit mode the brightness; the colour
    /// only for the modes that have one (the read-back rule of the write).
    public func matches(_ actual: LEDState?) -> Bool {
        guard let actual, actual.mode == mode else { return false }
        if mode == .off { return true }
        if actual.brightness != brightness { return false }
        return ![LEDMode.static, .breathing, .react].contains(mode) || actual.color == color
    }
}

/// One DPI stage: the value for X and Y, and the stage colour.
public struct DPIStage: Equatable, Hashable, Sendable {
    public var dpi: Int
    /// nil on a model without stage colours
    public var color: RGB?
    public init(dpi: Int, color: RGB?) {
        self.dpi = dpi
        self.color = color
    }
}

/// Power-off and the low-battery warning, written together.
public struct PowerSetting: Equatable, Hashable, Sendable {
    public var offMinutes: Int?     // nil = never
    public var lowWarning: Int
    public init(offMinutes: Int?, lowWarning: Int) {
        self.offMinutes = offMinutes
        self.lowWarning = lowWarning
    }
}

public struct MouseSettings: Equatable, Sendable {
    public enum Status: String, Sendable {
        case ok, asleep, noResponse = "no-response", noAccess = "no-access", error, notFound = "not-found"
    }

    public var name: String
    public var connection: Battery.Connection?
    public var status: Status
    public var profile: Int?            // 1-based
    public var dpiStage: Int?           // active stage, 1-based
    public var dpiStageCount: Int?      // stages the DPI button cycles through
    public var dpi: [Int?] = []
    public var dpiXY: [[Int]] = []
    public var dpiColors: [RGB] = []
    public var pollingHz: Int?
    public var pollingRaw: UInt8?
    public var debounceIndex: Int?
    public var debounceMs: Int?
    public var angleSnapping: Bool?
    public var angleTuning: Int?
    public var liftoff: String?         // low | high
    public var surfaceID: UInt8?        // preset surface, or the model's "no surface" id
    public var surfaceParams: [UInt8]?  // its 3 parameter bytes, nil without a surface
    public var leds: [LEDZone: LEDState] = [:]
    public var powerOffMinutes: Int?    // nil with status ok = never
    public var lowWarning: Int?
    public var firmware: String?            // the mouse's own firmware
    public var receiverFirmware: String?    // the Omni receiver's (Omni only)
    /// read name -> reply hex (or status), for the debug view and new captures
    public var raw: [String: String] = [:]

    public init(name: String = "", connection: Battery.Connection? = nil, status: Status = .ok) {
        self.name = name
        self.connection = connection
        self.status = status
    }

    /// Stages the DPI button uses (count from the profile read, else all read).
    public var activeDPI: [Int] {
        Array(dpi.prefix(dpiStageCount ?? dpi.count)).compactMap { $0 }
    }
}

/// The core's settings JSON; an LED zone or colour the app does not know is left out, an unknown status is an error.
extension MouseSettings: Codable {
    enum CodingKeys: String, CodingKey {
        case name, connection, status, profile, dpiStage = "dpi_stage", dpiStageCount = "dpi_stage_count", dpi
        case dpiXY = "dpi_xy", dpiColors = "dpi_colors", pollingHz = "polling_hz", pollingRaw = "polling_raw"
        case debounceIndex = "debounce_index", debounceMs = "debounce_ms", angleSnapping = "angle_snapping"
        case angleTuning = "angle_tuning", liftoff, surfaceID = "surface_id", surfaceParams = "surface_params", leds
        case ledSpeedRaw = "led_speed_raw", powerOffMinutes = "power_off_minutes", lowWarning = "low_warning"
        case firmware, receiverFirmware = "receiver_firmware", raw
    }

    struct Led: Codable { let mode: String, brightness: Int, color: String }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(name: try c.decodeIfPresent(String.self, forKey: .name) ?? "",
                  connection: (try c.decodeIfPresent(String.self, forKey: .connection)).flatMap(Battery.Connection.init),
                  status: Status(rawValue: try c.decodeIfPresent(String.self, forKey: .status) ?? "") ?? .error)
        profile = try c.decodeIfPresent(Int.self, forKey: .profile)
        dpiStage = try c.decodeIfPresent(Int.self, forKey: .dpiStage)
        dpiStageCount = try c.decodeIfPresent(Int.self, forKey: .dpiStageCount)
        dpi = try c.decodeIfPresent([Int?].self, forKey: .dpi) ?? []
        dpiXY = try c.decodeIfPresent([[Int]].self, forKey: .dpiXY) ?? []
        dpiColors = (try c.decodeIfPresent([String].self, forKey: .dpiColors) ?? []).compactMap { RGB(hex: $0) }
        pollingHz = try c.decodeIfPresent(Int.self, forKey: .pollingHz)
        pollingRaw = try c.decodeIfPresent(UInt8.self, forKey: .pollingRaw)
        debounceIndex = try c.decodeIfPresent(Int.self, forKey: .debounceIndex)
        debounceMs = try c.decodeIfPresent(Int.self, forKey: .debounceMs)
        angleSnapping = try c.decodeIfPresent(Bool.self, forKey: .angleSnapping)
        angleTuning = try c.decodeIfPresent(Int.self, forKey: .angleTuning)
        liftoff = try c.decodeIfPresent(String.self, forKey: .liftoff)
        surfaceID = try c.decodeIfPresent(UInt8.self, forKey: .surfaceID)
        surfaceParams = (try c.decodeIfPresent(String.self, forKey: .surfaceParams)).map(hexBytes)
        for (zone, led) in try c.decodeIfPresent([String: Led].self, forKey: .leds) ?? [:] {
            guard let zone = LEDZone(rawValue: zone), let color = RGB(hex: led.color) else { continue }
            leds[zone] = LEDState(mode: LEDMode(coreName: led.mode), brightness: led.brightness, color: color)
        }
        powerOffMinutes = try c.decodeIfPresent(Int.self, forKey: .powerOffMinutes)
        lowWarning = try c.decodeIfPresent(Int.self, forKey: .lowWarning)
        firmware = try c.decodeIfPresent(String.self, forKey: .firmware)
        receiverFirmware = try c.decodeIfPresent(String.self, forKey: .receiverFirmware)
        raw = try c.decodeIfPresent([String: String].self, forKey: .raw) ?? [:]
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(connection?.rawValue ?? "", forKey: .connection)
        try c.encode(status.rawValue, forKey: .status)
        try c.encode(profile, forKey: .profile)
        try c.encode(dpiStage, forKey: .dpiStage)
        try c.encode(dpiStageCount, forKey: .dpiStageCount)
        try c.encode(dpi, forKey: .dpi)
        try c.encode(dpiXY, forKey: .dpiXY)
        try c.encode(dpiColors.map(\.hex), forKey: .dpiColors)
        try c.encode(pollingHz, forKey: .pollingHz)
        try c.encode(debounceIndex, forKey: .debounceIndex)
        try c.encode(debounceMs, forKey: .debounceMs)
        try c.encode(pollingRaw, forKey: .pollingRaw)
        try c.encode(angleSnapping, forKey: .angleSnapping)
        try c.encode(angleTuning, forKey: .angleTuning)
        try c.encode(liftoff, forKey: .liftoff)
        try c.encode(surfaceID, forKey: .surfaceID)
        try c.encode(surfaceParams.map { $0.map(hexByte).joined(separator: " ") }, forKey: .surfaceParams)
        var leds: [String: Led] = [:]
        for (zone, led) in self.leds {
            leds[zone.rawValue] = Led(mode: led.mode.name, brightness: led.brightness, color: led.color.hex)
        }
        try c.encode(leds, forKey: .leds)
        try c.encode([String: Int](), forKey: .ledSpeedRaw)
        try c.encode(powerOffMinutes, forKey: .powerOffMinutes)
        try c.encode(lowWarning, forKey: .lowWarning)
        try c.encode(firmware, forKey: .firmware)
        try c.encode(receiverFirmware, forKey: .receiverFirmware)
        try c.encode(raw, forKey: .raw)
    }
}

/// One write the settings window can make. The core builds its packets, writes and reads it back; here it only
/// says whether the mouse already has the value and how the settings look once it is written.
public enum SettingChange: Equatable, Hashable, Sendable {
    case led(LEDZone, LEDState)
    case power(PowerSetting)
    case angleSnapping(Bool)
    case angleTuning(Int)
    case liftoff(String)        // low | high; keeps the surface
    case surface(UInt8)         // preset id or the "no surface" id; keeps the lift-off
    case polling(Int)           // Hz
    case dpi(stage: Int, DPIStage)  // 1-based stage; X and Y alike
    case activeStage(Int)       // 1-based
    case stageCount(Int)

    /// Does the mouse (as read) already have this value?
    public func matches(_ s: MouseSettings, caps: MouseCapabilities) -> Bool {
        switch self {
        case .led(let zone, let led): return led.matches(s.leds[zone])
        case .power(let p): return s.lowWarning == p.lowWarning && s.powerOffMinutes == p.offMinutes && s.status == .ok
        case .angleSnapping(let on): return s.angleSnapping == on
        case .angleTuning(let degrees): return s.angleTuning == degrees
        case .liftoff(let value): return s.liftoff == value
        case .surface(let id): return s.surfaceID == id && s.surfaceParams == caps.surface?.surfaceParams[id] ?? nil
        case .polling(let hz): return s.pollingHz == hz
        case .dpi(let stage, let value):
            let i = stage - 1
            return i < s.dpiXY.count && s.dpiXY[i] == [value.dpi, value.dpi]
                && (value.color == nil || (i < s.dpiColors.count && s.dpiColors[i] == value.color))
        case .activeStage(let stage): return s.dpiStage == stage
        case .stageCount(let count): return s.dpiStageCount == count
        }
    }

    /// The settings as they are once this change is written (for planning a sequence of writes).
    public func applied(to settings: MouseSettings, caps: MouseCapabilities) -> MouseSettings {
        var s = settings
        switch self {
        case .led(let zone, let led): s.leds[zone] = led
        case .power(let p):
            s.powerOffMinutes = p.offMinutes
            s.lowWarning = p.lowWarning
        case .angleSnapping(let on): s.angleSnapping = on
        case .angleTuning(let degrees): s.angleTuning = degrees
        case .liftoff(let value): s.liftoff = value
        case .surface(let id):
            s.surfaceID = id
            s.surfaceParams = caps.surface?.surfaceParams[id] ?? nil
        case .polling(let hz): s.pollingHz = hz
        case .dpi(let stage, let value):
            let i = stage - 1
            if i < s.dpiXY.count { s.dpiXY[i] = [value.dpi, value.dpi] }
            if let color = value.color, i < s.dpiColors.count { s.dpiColors[i] = color }
            if i < s.dpi.count { s.dpi[i] = value.dpi }
        case .activeStage(let stage): s.dpiStage = stage
        case .stageCount(let count): s.dpiStageCount = count
        }
        return s
    }

    /// Short name for messages.
    public var title: String {
        switch self {
        case .led(let zone, _): return SettingsZone(rawValue: zone.rawValue)?.title ?? zone.rawValue
        case .power: return "Power"
        case .angleSnapping: return "Angle snapping"
        case .angleTuning: return "Angle tuning"
        case .liftoff: return "Lift-off distance"
        case .surface: return "Surface"
        case .polling: return "Polling rate"
        case .dpi(let stage, _): return "DPI stage \(stage)"
        case .activeStage: return "Active DPI stage"
        case .stageCount: return "DPI stages"
        }
    }
}

public struct WriteResult: Equatable, Sendable {
    public enum Status: String, Sendable {
        case ok, mismatch, asleep, noResponse = "no-response", noAccess = "no-access", notFound = "not-found"
        case error
    }
    public var status: Status
    public var sent: [String] = []
    public var after: LEDState?
    /// The settings as read back after the write (only the fields of that read are filled).
    public var readBack: MouseSettings?
    public var saved = false
    public var message = ""

    public init(status: Status, sent: [String] = [], after: LEDState? = nil, saved: Bool = false, message: String = "") {
        self.status = status
        self.sent = sent
        self.after = after
        self.saved = saved
        self.message = message
    }
}
