import Foundation
@testable import SquireCore

// Model ids of the bundled devices.json, as in the Python tests (KB, MS).
let KB = "falchion-rx-lp"
let MS = "keris-ii-origin"

/// What the Rust core gives the app, from tests/golden/ui.json (the core's tests keep that file equal to what it
/// gives): the models, each model's options and the --demo settings parsed from protocol.json's captures.
enum UI {
    static let url = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appendingPathComponent("tests/golden/ui.json")

    nonisolated(unsafe) static let root: [String: Any] = {   // read-only after load
        (try? JSONSerialization.jsonObject(with: Data(contentsOf: url))) as? [String: Any] ?? [:]
    }()

    private static func json(_ value: Any?) -> Data {
        (try? JSONSerialization.data(withJSONObject: value ?? NSNull(), options: [.fragmentsAllowed])) ?? Data()
    }

    static let models: DeviceModels = (try? DeviceModels(json: json(root["devices"]))) ?? DeviceModels([])

    static func options(_ id: String) -> Data { json((root["options"] as? [String: Any])?[id]) }

    static let mouse: MouseCapabilities = MouseCapabilities(model: models.model(id: MS)!, options: options(MS))!

    /// The lighting value is taken as given and every gradient is a fixed rainbow: the core's own rules are its
    /// tests' business.
    static let keyboard: KeyboardCapabilities = KeyboardCapabilities(
        model: models.model(id: KB)!, options: options(KB), normalize: { $0 },
        stops: { _ in [(0, "ff0000"), (50, "00ff00"), (100, "0000ff")] })!

    private static var demo: [String: Any] { root["demo"] as? [String: Any] ?? [:] }

    static var batteries: [Battery] {
        (try? JSONDecoder().decode([Battery].self, from: json(demo["batteries"]))) ?? []
    }

    static func settings(_ id: String) -> Data { json((demo["settings"] as? [String: Any])?[id]) }

    /// The mouse as protocol.json's captures show it.
    static var mouseSettings: MouseSettings { try! JSONDecoder().decode(MouseSettings.self, from: settings(MS)) }

    /// The keyboard as protocol.json's captures show it.
    static var keyboardSettings: KeyboardSettings {
        try! JSONDecoder().decode(KeyboardSettings.self, from: settings(KB))
    }
}
