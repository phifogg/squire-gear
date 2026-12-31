// The keyboard edits the window makes. The Rust core checks and normalises a lighting value, builds every packet,
// writes and reads back; this file holds the values and the effect groups the editor draws by.

/// One lighting setting as Squire writes it. Field names are those of the remembered lighting file the CLI and
/// the Linux window share. A field the effect does not use is nil.
public struct KeyboardLight: Hashable, Sendable, Codable {
    public var effect: String
    public var brightness: Int
    public var color: String?        // "#rrggbb"
    public var speed: String?
    public var gradient: String?     // preset name or "POS:RRGGBB,..."
    public var direction: String?
    public var thickness: String?
    public var mode: String?         // single / double / random, or scale / random (quicksand)
    public var color2: String?
    public var background: String?  // nil = off

    public init(effect: String, brightness: Int = 100, color: String? = "#ffffff", speed: String? = nil,
                gradient: String? = nil, direction: String? = nil, thickness: String? = nil, mode: String? = nil,
                color2: String? = nil, background: String? = nil) {
        self.effect = effect
        self.brightness = brightness
        self.color = color
        self.speed = speed
        self.gradient = gradient
        self.direction = direction
        self.thickness = thickness
        self.mode = mode
        self.color2 = color2
        self.background = background
    }
}

/// The groups of effects the editor shows options by (the choices themselves come from the model's options).
public enum KeyboardLighting {
    /// Armoury Crate's "off": a black static at low brightness; the keyboard then reads static.
    public static let off = "off"
    /// One-colour effects with a colour mode, a second colour and a background.
    public static let optionEffects: Set<String> = ["starry-night", "current", "raindrop"]
    /// Armoury Crate's second colour when switching to two colours.
    public static let secondColour = "#ff00ff"
    /// Effects with a gradient, a thickness and a direction.
    public static let gradientEffects: Set<String> = ["rainbow", "ripple"]
    /// Effects without a colour to pick.
    public static let colourless: Set<String> = ["color-cycle", "rainbow", "ripple", "quicksand", off]

    /// The effect the keyboard reports after `effect` was written ("off" is a black static).
    public static func effectRead(_ effect: String) -> String { effect == off ? "static" : effect }

    /// "#rrggbb" in lower case, or nil if it is not one.
    public static func rgbHex(_ color: String?) -> String? {
        guard let color, let rgb = RGB(hex: color.trimmingCharacters(in: .whitespaces)) else { return nil }
        return rgb.hex
    }
}

/// One keyboard write the settings window can make.
public enum KeyboardChange: Equatable, Hashable, Sendable {
    case sleep(Int?)          // minutes, nil = never
    case warning(Int)         // %, 0 = never
    case light(KeyboardLight)
    /// Per-key colours {key id: "#rrggbb"}: never saved, the keyboard cannot store them.
    case keys([UInt8: String])
    /// A game controller's sleep and warning, one write (ControllerEditing).
    case power(ControllerPower)
    /// One light zone of a game controller (`all`: every zone), as ControllerLights builds it.
    case padLight(PadLightWrite)
    /// A game controller's vibration: the motors changed, motor name -> strength in % (ControllerVibration).
    case padVibration([String: Int])

    /// Whether Apply saves it. Per-key colours are not: the keyboard's save stores nothing of them.
    public var isSaved: Bool {
        if case .keys = self { return false }
        return true
    }

    /// Does the keyboard (as read) already show this value? Sleep compares the code itself where the battery reply
    /// is known (an unknown code is not "never"); lighting shows only its effect.
    public func matches(_ k: KeyboardSettings, caps: KeyboardCapabilities) -> Bool {
        switch self {
        case .sleep(let minutes):
            let raw = hexBytes(k.raw["battery"] ?? "")
            if raw.count > caps.sleep.offset { return raw[caps.sleep.offset] == caps.sleep.codes[minutes] }
            return k.sleepMinutes == minutes
        case .warning(let percent): return k.lowWarning == percent
        case .light(let light): return k.lightMode == KeyboardLighting.effectRead(light.effect)
        case .keys: return false
        case .power(let p): return k.sleepMinutes == p.minutes && k.lowWarning == p.warning
        case .padLight, .padVibration: return false
        }
    }

    public var title: String {
        switch self {
        case .sleep: return "Sleep"
        case .warning: return "Low-battery warning"
        case .light: return "Lighting"
        case .keys: return "Per-key colors"
        case .power: return "Sleep and low-battery warning"
        case .padLight(let w): return ControllerLights.changeTitle(w.zone)
        case .padVibration: return "Vibration"
        }
    }
}

/// Outcome of one keyboard write (and the save with it).
public struct KeyboardWriteResult: Equatable, Sendable {
    public var status: WriteResult.Status
    public var sent: [String] = []
    /// The settings read back after the write (only the fields of that read are filled).
    public var after: KeyboardSettings?
    public var saved = false
    public var message = ""

    public init(status: WriteResult.Status, sent: [String] = [], saved: Bool = false, message: String = "") {
        self.status = status
        self.sent = sent
        self.saved = saved
        self.message = message
    }
}

/// Per-key presets: the core keeps the user's in Squire's state folder and makes the built-in ones; this is what
/// the window does with them.
public enum KeyPresets {
    /// Preset names sorted as the list shows them.
    public static func names(_ presets: [String: [UInt8: String]]) -> [String] {
        presets.keys.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending }
    }

    /// Every key of the layout; keys the preset does not name off (black).
    public static func full(_ keys: [UInt8: String], iso: Bool?, caps: KeyboardCapabilities) -> [UInt8: String] {
        Dictionary(uniqueKeysWithValues: KeyboardLayout.keyIDs(iso: iso, caps: caps).map { ($0, keys[$0] ?? "#000000") })
    }
}
