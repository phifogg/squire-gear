/// The zones a settings page offers, from the model's capabilities in devices.json (same as mouse_zones and
/// keyboard_zones in linux/settings/pages/). An LED zone needs a LEDZone case to be shown; a model with another
/// zone name needs one more case (stage 5).
extension SettingsZone {
    /// Page order: the model's LED zones (devices.json order), DPI, sensor (polling, sensor, surface), power.
    public static func zones(_ model: DeviceModels.Model) -> [SettingsZone] {
        let c = model.capabilities
        var zones = (c.ledZones?.zones ?? []).compactMap { SettingsZone(rawValue: $0.name) }
        if c.dpi != nil { zones.append(.dpi) }
        if c.polling != nil || c.sensor != nil || c.surface != nil { zones.append(.sensor) }
        if c.power != nil { zones.append(.power) }
        return zones
    }
}

extension KeyboardZone {
    /// Lighting (effects or per-key colours), profile, layout, power (sleep, warning).
    public static func zones(_ model: DeviceModels.Model) -> [KeyboardZone] {
        let c = model.capabilities
        let wanted: [(KeyboardZone, Bool)] = [
            (.light, c.kbLighting != nil || c.perKey != nil), (.profile, c.kbProfile != nil),
            (.layout, c.kbLayout != nil), (.power, c.kbSleep != nil || c.kbWarning != nil),
        ]
        return wanted.filter(\.1).map(\.0)
    }
}
