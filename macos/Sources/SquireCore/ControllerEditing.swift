import Foundation

// Logic of a game controller's page (Raikiri II), same as squire-ui's pages/keyboard_logic.rs for a model with the
// `power` capability: its sleep timer and low-battery warning, written together in one packet (the full-charge
// light byte in it is the core's business). UI-free so it can be tested.

/// The capabilities of one game controller model, from the core's options (`power`).
public struct ControllerCapabilities: Sendable {
    public let model: DeviceModel
    /// Minutes until sleep, nil = never, in devices.json order.
    public let sleepMinutes: [Int?]
    /// In %, 0 = never.
    public let warningLevels: [Int]

    /// From the core's options for `model` (JSON); nil if the model is not a game controller with a power write.
    public init?(model: DeviceModel, options: Data) {
        guard model.batteryKind == .gamepad, let o = try? JSONDecoder().decode(MouseOptions.self, from: options),
              let power = o.power else { return nil }
        self.model = model
        sleepMinutes = power.powerOffMinutes
        warningLevels = power.warningLevels
    }

    /// The warning levels as offered: 10..50 %, then never (0).
    public var warningChoices: [Int] {
        warningLevels.filter { $0 > 0 }.sorted() + (warningLevels.contains(0) ? [0] : [])
    }
}

/// A controller's sleep (minutes, nil = never) and warning (%, 0 = never) as Apply writes them: always both.
public struct ControllerPower: Equatable, Hashable, Sendable {
    public var minutes: Int?
    public var warning: Int
    public init(minutes: Int?, warning: Int) {
        self.minutes = minutes
        self.warning = warning
    }
}

public enum ControllerEditing {
    /// One write carries both values, so both must be ones Squire can write back.
    public static func canEdit(_ k: KeyboardSettings, caps: ControllerCapabilities) -> Bool {
        guard let warning = k.lowWarning, caps.warningLevels.contains(warning) else { return false }
        return caps.sleepMinutes.contains(k.sleepMinutes)
    }

    /// Sleep chosen: kept pending with the warning, or dropped when both are back to what the controller has.
    public static func editSleep(_ k: KeyboardSettings, _ pending: ControllerPower?, _ minutes: Int?) -> ControllerPower? {
        var next = pending ?? current(k)
        next.minutes = minutes
        return next == current(k) ? nil : next
    }

    /// Warning chosen: kept pending with the sleep, or dropped when both are back to what the controller has.
    public static func editWarning(_ k: KeyboardSettings, _ pending: ControllerPower?, _ percent: Int) -> ControllerPower? {
        var next = pending ?? current(k)
        next.warning = percent
        return next == current(k) ? nil : next
    }

    /// The values as read.
    public static func current(_ k: KeyboardSettings) -> ControllerPower {
        ControllerPower(minutes: k.sleepMinutes, warning: k.lowWarning ?? 0)
    }

    /// The settings as they will be after Apply (the card's summary).
    public static func preview(_ k: KeyboardSettings, _ pending: ControllerPower?) -> KeyboardSettings {
        var p = k
        if let pending {
            p.sleepMinutes = pending.minutes
            p.lowWarning = pending.warning
        }
        return p
    }

    public static func applyStatus(_ pending: ControllerPower?) -> String {
        guard let pending else {
            return "Showing the values read from the controller. Nothing is sent until you click Apply."
        }
        return "Not sent yet: \(KeyboardChange.power(pending).title). Apply writes it to the controller, reads it "
            + "back and saves it."
    }

    /// The alert line for a write that did not go through.
    public static func failureText(_ result: KeyboardWriteResult) -> String {
        let texts: [WriteResult.Status: String] = [
            .asleep: "The controller is asleep. Press a button and click Apply again.",
            .ok: "Written to the controller's memory but not saved (lost when it is switched off).",
            .mismatch: "The controller did not take the new value (read back differs). Nothing was saved.",
            .noResponse: "The controller did not answer. Press a button and click Apply again.",
        ]
        let text = texts[result.status] ?? "\(result.status.rawValue) \(result.message)"
        let detail = result.status == .ok && !result.message.isEmpty ? " (\(result.message))" : ""
        return "Sleep and low-battery warning: \(text)\(detail)"
    }
}
