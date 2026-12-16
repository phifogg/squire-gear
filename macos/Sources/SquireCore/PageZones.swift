/// The zones a settings page offers, from the model's capabilities (same as mouse_zones and keyboard_zones in
/// linux/settings/pages/). An LED zone needs a LEDZone case to be shown; a model with another zone name needs one
/// more case.
extension SettingsZone {
    /// Page order: the model's LED zones (devices.json order), DPI, sensor (polling, sensor, surface), power.
    public static func zones(_ model: DeviceModel, ledZones: [String]) -> [SettingsZone] {
        var zones = model.has("led_zones") ? ledZones.compactMap { SettingsZone(rawValue: $0) } : []
        if model.has("dpi") { zones.append(.dpi) }
        if model.has("polling") || model.has("sensor") || model.has("surface") { zones.append(.sensor) }
        if model.has("power") { zones.append(.power) }
        return zones
    }
}

extension KeyboardZone {
    /// Lighting (effects or per-key colours), profile, layout, power (sleep, warning).
    public static func zones(_ model: DeviceModel) -> [KeyboardZone] {
        let wanted: [(KeyboardZone, Bool)] = [
            (.light, model.has("kb_lighting") || model.has("per_key")), (.profile, model.has("kb_profile")),
            (.layout, model.has("kb_layout")), (.power, model.has("kb_sleep") || model.has("kb_warning")),
        ]
        return wanted.filter(\.1).map(\.0)
    }
}
