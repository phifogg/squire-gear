import SquireCore

/// Drawings per model (devices.json id), not per kind: a second mouse looks different. A model without one gets the
/// plain stage (a card per setting, same editors), so a new device is usable before a drawing exists. Same as
/// linux/settings/drawings/__init__.py.
enum Drawings {
    static let models: Set<String> = ["keris-ii-origin", "harpe-ii-ace", "falchion-rx-lp", "raikiri-ii"]
    /// `--plain`: the plain stage for every model (development aid, like the Linux window's --plain).
    static let plain = CommandLine.arguments.contains("--plain")

    static func has(_ model: DeviceModel?) -> Bool {
        guard let model, !plain else { return false }
        return models.contains(model.id)
    }
}
