import Foundation

// The device models and what each capability offers the window, as the Rust core gives them (its `devices` and
// `options` JSON). Nothing here knows bytes: the core builds, checks and sends every packet. The app decodes these
// from the core; the tests from tests/golden/ui.json, which the core's tests keep equal to what it gives.

/// One device model: its id (the identity of everything the app keeps per device), name, kind and capabilities.
public struct DeviceModel: Decodable, Equatable, Sendable {
    public let id: String
    public let name: String
    /// keyboard | mouse | gamepad: icons and wording only.
    public let kind: String
    /// devices.json capability names, in its order.
    public let capabilities: [String]
    /// Squire can check its firmware (Gear Link).
    public let firmwareSource: Bool
    /// The capabilities whose writes nobody checked on this model with Squire; empty for a tested model.
    public let untested: [String]
    /// Where the model's untested commands come from (devices.json `source`, "g-helper"); nil when none is.
    public let source: String?

    enum CodingKeys: String, CodingKey {
        case id, name, kind, capabilities, firmwareSource = "firmware_source", untested, source
    }

    public init(id: String, name: String, kind: String, capabilities: [String], firmwareSource: Bool = false,
                untested: [String] = [], source: String? = nil) {
        self.id = id
        self.name = name
        self.kind = kind
        self.capabilities = capabilities
        self.firmwareSource = firmwareSource
        self.untested = untested
        self.source = source
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decode(String.self, forKey: .name)
        kind = try c.decode(String.self, forKey: .kind)
        capabilities = try c.decode([String].self, forKey: .capabilities)
        firmwareSource = try c.decode(Bool.self, forKey: .firmwareSource)
        untested = try c.decodeIfPresent([String].self, forKey: .untested) ?? []
        source = try c.decodeIfPresent(String.self, forKey: .source)
    }

    /// Any of the model's commands is untested (reads included: a battery-only model too).
    public var isUntested: Bool { source != nil || !untested.isEmpty }

    public var batteryKind: Battery.Kind? { Battery.Kind(rawValue: kind) }
    /// The kind in a sentence ("the controller").
    public var noun: String { batteryKind?.noun ?? kind }

    public func has(_ capability: String) -> Bool { capabilities.contains(capability) }
}

/// The models, in devices.json order.
public struct DeviceModels: Sendable {
    public let devices: [DeviceModel]

    public init(_ devices: [DeviceModel]) { self.devices = devices }

    /// From the core's `devices` JSON.
    public init(json: Data) throws { devices = try JSONDecoder().decode([DeviceModel].self, from: json) }

    public var ids: [String] { devices.map(\.id) }
    public func model(id: String) -> DeviceModel? { devices.first { $0.id == id } }
}

/// The core refused a value; `message` says why.
public struct Refused: Error, Equatable, CustomStringConvertible {
    public let message: String
    public init(_ message: String) { self.message = message }
    public var description: String { message }
}

// MARK: mouse

/// What a mouse model's capabilities offer (the core's options for it).
public struct MouseCapabilities: Sendable {
    public struct LEDZones: Sendable {
        public let zones: [String]
        /// Effects Squire may write, in devices.json order.
        public let writable: [LEDMode]
    }
    public struct DPI: Sendable {
        public let stages: Int
        public let range: ClosedRange<Int>
        public let step: Int
        /// The model can change how many stages its DPI button cycles through (else it cycles through all).
        public let stageCount: Bool
        /// Each stage has a colour, written with it (else the stages have none).
        public let colors: Bool
    }
    public struct Polling: Sendable {
        /// Hz -> the code in the low 3 bits of the polling byte read.
        public let writeHz: [Int: UInt8]
    }
    public struct Sensor: Sendable {
        public let tuningDegrees: [Int]
    }
    public struct Surface: Sendable {
        /// The id read when no surface is set.
        public let noSurface: UInt8
        let noSurfaceName: String
        public let surfaces: [UInt8: String]
        /// The parameters written with each preset; nil for "no surface".
        public let surfaceParams: [UInt8: [UInt8]?]
        /// "No surface" and the presets, in devices.json order.
        public let choices: [UInt8]
        /// Lift-off names (low, high).
        public let liftoffs: [String]

        /// The name shown; "unknown (0x..)" for a surface Squire does not know.
        public func name(_ id: UInt8?) -> String? {
            guard let id else { return nil }
            if id == noSurface { return noSurfaceName }
            return surfaces[id] ?? String(format: "unknown (0x%02x)", id)
        }
    }
    public struct Power: Sendable {
        /// Minutes until power-off, nil = never, in devices.json order.
        public let offMinutes: [Int?]
        public let warningLevels: [Int]
    }

    public let model: DeviceModel
    public let ledZones: LEDZones
    public let dpi: DPI
    public let polling: Polling
    public let sensor: Sensor
    /// Surface and lift-off; nil for a model without them.
    public let surface: Surface?
    public let power: Power

    /// From the core's options for `model` (JSON); nil if the model is not a mouse with these capabilities.
    public init?(model: DeviceModel, options: Data) {
        guard let o = try? JSONDecoder().decode(MouseOptions.self, from: options),
              let led = o.ledZones, let dpi = o.dpi, let polling = o.polling, let sensor = o.sensor,
              let power = o.power else { return nil }
        self.model = model
        ledZones = LEDZones(zones: led.zones, writable: led.writeModes.map { LEDMode(name: $0) ?? .off })
        self.dpi = DPI(stages: dpi.stages, range: dpi.min...dpi.max, step: dpi.step,
                       stageCount: dpi.stageCount ?? true, colors: dpi.colors ?? true)
        self.polling = Polling(writeHz: Dictionary(uniqueKeysWithValues: zip(polling.writeHz, polling.writeCodes)))
        self.sensor = Sensor(tuningDegrees: sensor.tuningDegrees)
        self.surface = o.surface.map { surface in
            var params: [UInt8: [UInt8]?] = [surface.noSurface: nil]
            for s in surface.surfaces { params[s.id] = s.params.map(hexBytes) }
            return Surface(noSurface: surface.noSurface, noSurfaceName: surface.noSurfaceName,
                           surfaces: Dictionary(uniqueKeysWithValues: surface.surfaces.map { ($0.id, $0.name) }),
                           surfaceParams: params, choices: [surface.noSurface] + surface.surfaces.map(\.id),
                           liftoffs: surface.liftoff)
        }
        self.power = Power(offMinutes: power.powerOffMinutes, warningLevels: power.warningLevels)
    }
}

struct MouseOptions: Decodable {
    struct LEDZones: Decodable {
        let zones: [String]
        let writeModes: [String]
        enum CodingKeys: String, CodingKey { case zones, writeModes = "write_modes" }
    }
    struct DPI: Decodable {
        let stages: Int, min: Int, max: Int, step: Int
        let stageCount: Bool?
        let colors: Bool?
        enum CodingKeys: String, CodingKey { case stages, min, max, step, stageCount = "stage_count", colors }
    }
    struct Polling: Decodable {
        let writeHz: [Int]
        let writeCodes: [UInt8]
        enum CodingKeys: String, CodingKey { case writeHz = "write_hz", writeCodes = "write_codes" }
    }
    struct Sensor: Decodable {
        let tuningDegrees: [Int]
        enum CodingKeys: String, CodingKey { case tuningDegrees = "tuning_degrees" }
    }
    struct SurfacePreset: Decodable { let id: UInt8, name: String, params: String? }
    struct Surface: Decodable {
        let noSurface: UInt8
        let noSurfaceName: String
        let surfaces: [SurfacePreset]
        let liftoff: [String]
        enum CodingKeys: String, CodingKey {
            case noSurface = "no_surface", noSurfaceName = "no_surface_name", surfaces, liftoff
        }
    }
    struct Power: Decodable {
        let powerOffMinutes: [Int?]
        let warningLevels: [Int]
        enum CodingKeys: String, CodingKey { case powerOffMinutes = "power_off_minutes", warningLevels = "warning_levels" }
    }
    let ledZones: LEDZones?
    let dpi: DPI?
    let polling: Polling?
    let sensor: Sensor?
    let surface: Surface?
    let power: Power?
    enum CodingKeys: String, CodingKey {
        case ledZones = "led_zones", dpi, polling, sensor, surface, power
    }
}

/// "1c 34 16" -> bytes.
func hexBytes(_ text: String) -> [UInt8] { text.split(separator: " ").compactMap { UInt8($0, radix: 16) } }

// MARK: keyboard

/// What a keyboard model's capabilities offer (the core's options for it). The lighting value is checked and
/// normalised by the core: `normalize` and `stops` are its calls (the app passes the Rust core's).
public struct KeyboardCapabilities: Sendable {
    public struct Lighting: Sendable {
        /// Effect names Squire writes, "off" included.
        public let effects: [String]
        /// Effect -> speed names (one "none" for an effect without speeds).
        public let speeds: [String: [String]]
        /// Effect -> direction names, for the effects that have any.
        public let directions: [String: [String]]
        public let thicknesses: [String]
        public let colourModes: [String]
        public let quicksandModes: [String]
        /// Gradient preset names, in Armoury Crate's order.
        public let gradients: [String]
        /// Quicksand's six-colour scale, `rrggbb`.
        public let quicksandScale: [String]
        let normalizer: @Sendable (KeyboardLight) throws -> KeyboardLight
        let stopper: @Sendable (String?) throws -> [(Int, String)]

        /// The lighting as it is written: defaults filled in, colours `#rrggbb` lower case, unused fields nil.
        /// Throws when the keyboard would refuse it.
        public func normalized(_ light: KeyboardLight) throws -> KeyboardLight { try normalizer(light) }

        /// (position %, "rrggbb") of a preset or a custom "POS:RRGGBB,..." gradient.
        public func stops(_ gradient: String?) throws -> [(Int, String)] { try stopper(gradient) }
    }
    public struct Sleep: Sendable {
        /// Minutes (nil = never) -> the code the battery read shows.
        public let codes: [Int?: UInt8]
        /// Where that code is in the battery reply, from the echoed command on.
        public let offset: Int
    }
    public struct PerKey: Sendable {
        public let keys: Set<UInt8>
        /// Key ids row by row as drawn ("iso", "ansi"); the ISO Enter's id is in two rows.
        public let layouts: [String: [[UInt8]]]
    }

    public let model: DeviceModel
    public let profiles: Int
    public let lighting: Lighting
    public let sleep: Sleep
    public let warningLevels: [Int]
    public let perKey: PerKey

    /// From the core's options for `model` (JSON); nil if the model is not a keyboard with these capabilities.
    public init?(model: DeviceModel, options: Data,
                 normalize: @escaping @Sendable (KeyboardLight) throws -> KeyboardLight,
                 stops: @escaping @Sendable (String?) throws -> [(Int, String)]) {
        guard let o = try? JSONDecoder().decode(KeyboardOptions.self, from: options),
              let profile = o.kbProfile, let l = o.kbLighting, let sleep = o.kbSleep, let warning = o.kbWarning,
              let perKey = o.perKey else { return nil }
        self.model = model
        profiles = profile.profiles
        lighting = Lighting(effects: l.effects, speeds: l.speeds, directions: l.directions, thicknesses: l.thickness,
                            colourModes: l.colourModes, quicksandModes: l.quicksandModes, gradients: l.gradients,
                            quicksandScale: l.quicksandScale, normalizer: normalize, stopper: stops)
        self.sleep = Sleep(codes: Dictionary(uniqueKeysWithValues: zip(sleep.minutes, sleep.codes)), offset: sleep.offset)
        warningLevels = warning.levels
        self.perKey = PerKey(keys: Set(perKey.keys), layouts: perKey.rows)
    }
}

struct KeyboardOptions: Decodable {
    struct Profile: Decodable { let profiles: Int }
    struct Lighting: Decodable {
        let effects: [String]
        let speeds: [String: [String]]
        let directions: [String: [String]]
        let thickness: [String]
        let colourModes: [String]
        let quicksandModes: [String]
        let gradients: [String]
        let quicksandScale: [String]
        enum CodingKeys: String, CodingKey {
            case effects, speeds, directions, thickness, colourModes = "colour_modes", quicksandModes = "quicksand_modes"
            case gradients, quicksandScale = "quicksand_scale"
        }
    }
    struct Sleep: Decodable { let minutes: [Int?], codes: [UInt8], offset: Int }
    struct Warning: Decodable { let levels: [Int] }
    struct PerKey: Decodable { let keys: [UInt8], rows: [String: [[UInt8]]] }
    let kbProfile: Profile?
    let kbLighting: Lighting?
    let kbSleep: Sleep?
    let kbWarning: Warning?
    let perKey: PerKey?
    enum CodingKeys: String, CodingKey {
        case kbProfile = "kb_profile", kbLighting = "kb_lighting", kbSleep = "kb_sleep", kbWarning = "kb_warning"
        case perKey = "per_key"
    }
}
