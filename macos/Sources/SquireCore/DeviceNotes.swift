import Foundation

/// What the window says about a model beyond its settings: the banner and question of an untested model, the device
/// report dialog and the page of a model known by its battery only. Same wording as squire-ui's pages/mod.rs.
public enum DeviceNotes {
    /// The banner above an untested model's page (instead of the page's own); nil for a tested model.
    public static func untestedBanner(_ model: DeviceModel) -> String? {
        guard model.isUntested else { return nil }
        return "Untested: nobody has checked the \(model.name) with Squire yet; its settings come from "
            + "\(sourceName(model.source)). Reading is safe, changing settings is at your own risk."
    }

    /// Title and text of the question before Apply sends an untested write to `model`; the answers are "Cancel"
    /// and `untestedAccept`.
    public static func untestedQuestion(_ model: DeviceModel) -> (title: String, text: String) {
        ("Write untested settings?",
         "Nobody has checked these settings on the \(model.name) with Squire yet. Squire reads every change back, but "
            + "an untested write could leave the \(model.noun) in a wrong state until you change it back or reset it."
            + "\n\nSquire will not ask again for this \(model.noun).")
    }

    /// The answer that sends untested writes (and accepts them for the model from now on).
    public static let untestedAccept = "Write anyway"

    /// The button on an untested model's banner that shows its device report.
    public static let reportButton = "Report…"

    /// Title and text of the device report dialog (the report itself below them).
    public static let reportDialog = (
        title: "Report this device",
        text: "Squire filled in what it read and how its writes read back on this computer. \"Open on GitHub\" opens "
            + "an issue form with it in your browser: check the feature lines, correct what you saw differently, and "
            + "submit it there. Squire sends nothing itself.")

    /// Title and text of the page of a model whose settings Squire does not know (its battery level only).
    public static func batteryOnly(_ model: DeviceModel) -> (title: String, text: String) {
        ("Battery level only for the \(model.name)",
         "Squire reads this \(model.noun)'s battery but knows none of its settings yet. If you know them, or a "
            + "capture of Armoury Crate has them, please open an issue.")
    }

    /// A devices.json `source` as people read it.
    static func sourceName(_ source: String?) -> String {
        switch source {
        case "g-helper": return "G-Helper's device data"
        case "gear-link": return "ASUS Gear Link's web page"
        case let other?: return other
        case nil: return "another tool"
        }
    }
}
