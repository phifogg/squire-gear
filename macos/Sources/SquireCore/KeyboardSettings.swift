// A keyboard's settings as the window holds them, the parts of its page and the key rows of its drawing. The
// Rust core reads and parses them (JSON with the field names of `--settings --json`).

public struct KeyboardSettings: Equatable, Sendable {
    public typealias Status = MouseSettings.Status

    public var name: String
    public var connection: Battery.Connection?
    public var status: Status
    public var profile: Int?            // 1-based (01/02/05 = profile 1/2/5 confirmed)
    public var profiles: Int?           // a controller's profile count as it reports it; nil for a keyboard
    public var lightMode: String?       // effect the keyboard runs now (names as in squire.py)
    public var layoutID: Int?
    public var layout: String?          // e.g. CH-DE; nil for an id Squire does not know
    public var iso: Bool?
    public var sleepMinutes: Int?       // nil with status ok = never
    public var lowWarning: Int?         // 0 = never
    public var firmware: String?        // the keyboard's, 12 00 [11..13] via the Omni, [4..6] wired
    public var receiverFirmware: String?
    /// query name -> reply hex (or status), for the debug view and new captures
    public var raw: [String: String] = [:]
    /// A game controller's light zones (left, right, logo) as read.
    public var lights: [String: PadLight] = [:]
    /// A game controller's vibration motors (motor name -> strength in %) as read.
    public var vibration: [String: Int] = [:]

    public init(name: String = "", connection: Battery.Connection? = nil, status: Status = .ok) {
        self.name = name
        self.connection = connection
        self.status = status
    }

    /// The effect as shown in the window.
    public static func effectTitle(_ mode: String?) -> String {
        guard let mode else { return "–" }
        switch mode {
        case "host-driven": return "Controlled by an app"
        case "starry-night": return "Starry night"
        case "color-cycle": return "Color cycle"
        case "off": return "Off"
        default:
            let words = mode.replacingOccurrences(of: "-", with: " ")
            return words.prefix(1).uppercased() + words.dropFirst()
        }
    }

    /// "20 %", "never" (0) or "–" (not read).
    public static func warningText(_ level: Int?) -> String {
        guard let level else { return "–" }
        return level == 0 ? "never" : "\(level) %"
    }

    public var layoutText: String {
        guard let layoutID else { return "–" }
        return (layout ?? "Unknown (id \(layoutID))") + (iso == true ? " · ISO" : " · ANSI")
    }
}

/// The parts of the keyboard page: the keys (lighting) and three chips. Same as KB_ZONE_TITLES on Linux.
public enum KeyboardZone: String, CaseIterable, Sendable, Identifiable {
    case light, profile, layout, power
    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .light: return "Lighting"
        case .profile: return "Profile"
        case .layout: return "Layout"
        case .power: return "Power"
        }
    }

    public static let chips: [KeyboardZone] = [.profile, .layout, .power]

    /// Short value under the callout or chip.
    public func summary(_ k: KeyboardSettings, profiles: Int) -> String {
        switch self {
        case .light: return KeyboardSettings.effectTitle(k.lightMode)
        case .profile: return k.profile.map { "\($0) of \(profiles)" } ?? "not read"
        case .layout: return k.layoutID == nil ? "not read" : k.layoutText
        case .power:
            let sleep = k.sleepMinutes.map { "sleep \($0) min" } ?? "never sleeps"
            return "\(sleep) · " + (k.lowWarning == 0 ? "never warns" : "warn at \(KeyboardSettings.warningText(k.lowWarning))")
        }
    }

    /// Rows for the inspector: (title, value, subtitle). Shown only.
    public func rows(_ k: KeyboardSettings, profiles: Int) -> [(String, String, String)] {
        switch self {
        case .light: return [("Effect", KeyboardSettings.effectTitle(k.lightMode), "Its color cannot be read yet")]
        case .profile:
            return [("Active profile", k.profile.map { "\($0) of \(profiles)" } ?? "–",
                     "Switch profiles on the keyboard")]
        case .layout: return [("Layout", k.layoutText, "Set at the factory")]
        case .power:
            return [("Sleep", k.sleepMinutes.map { "After \($0) min" } ?? "Never", ""),
                    ("Low-battery warning", KeyboardSettings.warningText(k.lowWarning).capitalized, "")]
        }
    }
}

/// Key rows of the drawing (own neutral artwork): a 65 % board, 16 units per row. ISO rows follow the CH-DE layout
/// the owner's keyboard reports; ANSI rows are the US shape. Same as rows() in squire-ui's drawings/keyboard.rs.
public enum KeyboardLayout {
    public struct Key: Equatable, Sendable {
        public let legend: String
        public let width: Double
        public init(_ legend: String, _ width: Double = 1) { self.legend = legend; self.width = width }
    }

    /// The ISO Enter spans rows 2 and 3: drawn once from the top part; the lower part only takes up its space.
    public static let isoEnter = "ISO-ENTER"
    public static let isoEnterLow = "ISO-ENTER-LOW"

    private static func keys(_ legends: String) -> [Key] { legends.map { Key(String($0)) } }

    // Top left is Esc, the right column Ins / Del / PgUp / PgDn (G-Helper's key list; Insert confirmed 2026-11-25).
    private static let row0: [Key] = [Key("Esc")] + keys("1234567890") + [Key("'"), Key("^"), Key("⌫", 2), Key("Ins")]
    private static let row4: [Key] = [Key("Ctrl", 1.25), Key("❖", 1.25), Key("Alt", 1.25), Key("", 6.25), Key("Alt"),
                                      Key("Fn"), Key("Ctrl"), Key("←"), Key("↓"), Key("→")]

    public static let iso: [[Key]] = [
        row0,
        [Key("Tab", 1.5)] + keys("QWERTZUIOPü¨") + [Key(isoEnter, 1.5), Key("Del")],
        [Key("Caps", 1.75)] + keys("ASDFGHJKLöä$") + [Key(isoEnterLow, 1.25), Key("PgUp")],
        [Key("⇧", 1.25), Key("<")] + keys("YXCVBNM,.-") + [Key("⇧", 1.75), Key("↑"), Key("PgDn")],
        row4,
    ]

    public static let ansi: [[Key]] = [
        [Key("Esc")] + keys("1234567890") + [Key("-"), Key("="), Key("⌫", 2), Key("Ins")],
        [Key("Tab", 1.5)] + keys("QWERTYUIOP[]") + [Key("\\", 1.5), Key("Del")],
        [Key("Caps", 1.75)] + keys("ASDFGHJKL;'") + [Key("Enter", 2.25), Key("PgUp")],
        [Key("⇧", 2.25)] + keys("ZXCVBNM,./") + [Key("⇧", 1.75), Key("↑"), Key("PgDn")],
        row4,
    ]

    /// ISO unless the keyboard reports an ANSI layout.
    public static func rows(for k: KeyboardSettings?) -> [[Key]] { k?.iso == false ? ansi : iso }

    /// Key id of each key, row by row, as drawn (same count per row as `iso` / `ansi`), from the model's per-key
    /// options. The ISO Enter spans two rows and has one id, listed in both.
    public static func ids(for k: KeyboardSettings?, caps: KeyboardCapabilities) -> [[UInt8]] {
        caps.perKey.layouts[k?.iso == false ? "ansi" : "iso"] ?? []
    }

    /// Every key id of the layout once, in drawing order (ISO unless the keyboard reports ANSI).
    public static func keyIDs(iso: Bool?, caps: KeyboardCapabilities) -> [UInt8] {
        var seen: [UInt8] = []
        for row in caps.perKey.layouts[iso == false ? "ansi" : "iso"] ?? [] {
            for id in row where !seen.contains(id) { seen.append(id) }
        }
        return seen
    }
}

extension KeyboardSettings: Codable {
    enum CodingKeys: String, CodingKey {
        case name, connection, status, profile, profiles, lightMode = "light_mode", layoutID = "layout_id", layout, iso
        case sleepMinutes = "sleep_minutes", lowWarning = "low_warning", firmware
        case receiverFirmware = "receiver_firmware", raw, lights, vibration
    }

    /// The core's settings JSON; an unknown status is an error.
    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.init(name: try c.decodeIfPresent(String.self, forKey: .name) ?? "",
                  connection: (try c.decodeIfPresent(String.self, forKey: .connection)).flatMap(Battery.Connection.init),
                  status: Status(rawValue: try c.decodeIfPresent(String.self, forKey: .status) ?? "") ?? .error)
        profile = try c.decodeIfPresent(Int.self, forKey: .profile)
        profiles = try c.decodeIfPresent(Int.self, forKey: .profiles)
        lightMode = try c.decodeIfPresent(String.self, forKey: .lightMode)
        layoutID = try c.decodeIfPresent(Int.self, forKey: .layoutID)
        layout = try c.decodeIfPresent(String.self, forKey: .layout)
        iso = try c.decodeIfPresent(Bool.self, forKey: .iso)
        sleepMinutes = try c.decodeIfPresent(Int.self, forKey: .sleepMinutes)
        lowWarning = try c.decodeIfPresent(Int.self, forKey: .lowWarning)
        firmware = try c.decodeIfPresent(String.self, forKey: .firmware)
        receiverFirmware = try c.decodeIfPresent(String.self, forKey: .receiverFirmware)
        raw = try c.decodeIfPresent([String: String].self, forKey: .raw) ?? [:]
        lights = try c.decodeIfPresent([String: PadLight].self, forKey: .lights) ?? [:]
        vibration = try c.decodeIfPresent([String: Int].self, forKey: .vibration) ?? [:]
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        try c.encode(connection?.rawValue ?? "", forKey: .connection)
        try c.encode(status.rawValue, forKey: .status)
        try c.encode(profile, forKey: .profile)
        try c.encodeIfPresent(profiles, forKey: .profiles)
        try c.encode(lightMode, forKey: .lightMode)
        try c.encode(layoutID, forKey: .layoutID)
        try c.encode(layout, forKey: .layout)
        try c.encode(iso, forKey: .iso)
        try c.encode(sleepMinutes, forKey: .sleepMinutes)
        try c.encode(lowWarning, forKey: .lowWarning)
        try c.encode(firmware, forKey: .firmware)
        try c.encode(receiverFirmware, forKey: .receiverFirmware)
        try c.encode(raw, forKey: .raw)
        if !lights.isEmpty { try c.encode(lights, forKey: .lights) }
        if !vibration.isEmpty { try c.encode(vibration, forKey: .vibration) }
    }
}
