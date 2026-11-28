/// Which devices the settings window's sidebar lists, and what it says about them. Same rules as
/// linux/settings/pages/__init__.py (is_present, pick, sidebar_text, NO_DEVICES).
public enum SettingsSidebar {
    /// Listed when the battery read found the device (also asleep or over Bluetooth only), or its settings read did
    /// not say "not found" (a read that failed with an error is listed, so the page can say so). "Not found" on both
    /// = not connected.
    public static func isPresent(battery: Battery?, status: MouseSettings.Status?) -> Bool {
        if battery != nil { return true }
        guard let status else { return false }
        return status != .notFound
    }

    /// The page to show after a read: the one shown before while it is still listed, else the first listed.
    public static func pick<ID: Equatable>(_ listed: [ID], current: ID?) -> ID? {
        if let current, listed.contains(current) { return current }
        return listed.first
    }

    /// The kinds of the models in devices.json, in file order (the sidebar's order).
    public static func kinds(_ models: DeviceModels = .bundled) -> [Battery.Device] {
        models.devices.compactMap { Battery.Device(rawValue: $0.kind) }
    }

    /// The line under a device's name.
    public static func subtitle(_ battery: Battery?) -> String {
        guard let battery else { return "not found" }
        guard let percent = battery.percent else {
            return battery.status == .noResponse ? "no response" : battery.status.rawValue
        }
        return "\(battery.connection.label) · \(percent) %" + (battery.charging ? " · charging" : "")
    }

    public static let noDevices = (
        title: "No devices found",
        text: "Squire found no supported device. Plug in the Omni receiver or the USB cable, or connect a device "
            + "over Bluetooth, then read again."
    )
}
