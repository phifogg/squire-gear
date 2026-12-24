import Foundation
import Testing
@testable import SquireCore

/// The models from G-Helper's device data (untested): what the window takes from the core's model list and
/// options, and what it says about them. Same texts and rules as squire-ui's pages (Linux and Windows).
@Suite struct UntestedModelsTests {
    private let ace = "keris-ii-ace"
    private let azoth = "azoth"

    @Test func theModelListSaysWhatIsUntested() throws {
        let tested = try #require(UI.models.model(id: MS))
        #expect(!tested.isUntested && tested.untested.isEmpty && tested.source == nil)
        let mouse = try #require(UI.models.model(id: ace))
        #expect(mouse.isUntested && mouse.untested.contains("dpi") && mouse.source == "g-helper")
        let keyboard = try #require(UI.models.model(id: azoth))
        #expect(keyboard.untested.isEmpty && keyboard.isUntested, "battery reads alone are untested too")
    }

    @Test func bannerQuestionAndReportTexts() throws {
        #expect(DeviceNotes.untestedBanner(try #require(UI.models.model(id: MS))) == nil)
        let mouse = try #require(UI.models.model(id: ace))
        let banner = try #require(DeviceNotes.untestedBanner(mouse))
        #expect(banner.hasPrefix("Untested: nobody has checked the ROG Keris II Ace with Squire yet"))
        #expect(banner.contains("G-Helper's device data") && banner.hasSuffix("at your own risk."))
        let (title, text) = DeviceNotes.untestedQuestion(mouse)
        #expect(title == "Write untested settings?")
        #expect(text.contains("on the ROG Keris II Ace") && text.contains("leave the mouse in a wrong state"))
        #expect(text.hasSuffix("Squire will not ask again for this mouse."))
        #expect(DeviceNotes.untestedAccept == "Write anyway" && DeviceNotes.reportButton == "Report…")
        #expect(DeviceNotes.reportDialog.text.hasSuffix("Squire sends nothing itself."))
    }

    /// A keyboard known by its battery only has no keyboard capabilities: the window shows a status page for it.
    @Test func aBatteryOnlyKeyboard() throws {
        let model = try #require(UI.models.model(id: azoth))
        #expect(model.capabilities == ["battery"] && KeyboardZone.zones(model).isEmpty)
        #expect(KeyboardCapabilities(model: model, options: UI.options(azoth), normalize: { $0 }, stops: { _ in [] })
                == nil)
        let (title, text) = DeviceNotes.batteryOnly(model)
        #expect(title == "Battery level only for the ROG Azoth")
        #expect(text.hasPrefix("Squire reads this keyboard's battery"))
    }

    /// A mouse without surface settings and without the stage count write still gets its page: no lift-off in the
    /// sensor summary, and the active stage changes alone.
    @Test func aMouseWithoutSurfaceOrStageCount() throws {
        let model = try #require(UI.models.model(id: ace))
        let caps = try #require(MouseCapabilities(model: model, options: UI.options(ace)))
        #expect(caps.surface == nil && !caps.dpi.stageCount && caps.ledZones.zones == ["logo"])
        #expect(UI.mouse.surface != nil && UI.mouse.dpi.stageCount)
        #expect(SettingsZone.zones(model, ledZones: caps.ledZones.zones) == [.logo, .dpi, .sensor, .power])

        var s = UI.mouseSettings
        s.dpiStage = 1
        s.dpiStageCount = 2
        #expect(SettingsEditing.summary(s, .sensor, caps: caps) == "1000 Hz")
        #expect(SettingsEditing.summary(s, .sensor, caps: UI.mouse) == "1000 Hz · lift-off low")
        #expect(!SettingsEditing.canEditSurface(s, caps: caps) && !SettingsEditing.canEditLiftoff(s, caps: caps))
        let other = SettingsEditing.editDPIStages(OtherEdits(), s, active: 4, caps: caps)
        #expect(other.activeStage == 4 && other.stageCount == nil, "no stage count write for this model")
        #expect(SettingsEditing.editDPIStages(OtherEdits(), s, active: 4, caps: UI.mouse).stageCount == 4)
    }

    /// A game controller (Raikiri II): from Gear Link's web page, the battery read confirmed (#101), its power
    /// write untested (command line only); the window calls it "controller", shows its status page and keeps its
    /// reading (a gamepad battery used to be dropped as an unknown kind).
    @Test func aBatteryOnlyGamepad() throws {
        let model = try #require(UI.models.model(id: "raikiri-ii"))
        #expect(model.batteryKind == .gamepad && model.capabilities == ["battery", "power"] && model.noun == "controller")
        #expect(KeyboardZone.zones(model).isEmpty)
        #expect(try #require(DeviceNotes.untestedBanner(model)).contains("come from ASUS Gear Link's web page."))
        #expect(DeviceNotes.batteryOnly(model).text.hasPrefix("Squire reads this controller's battery"))
        #expect(Battery.Kind.gamepad.symbol == "gamecontroller")
        let json = #"{"device": "raikiri-ii", "kind": "gamepad", "name": "ROG Raikiri II Xbox Wireless", "#
            + #""connection": "dongle", "percent": 55, "status": "ok"}"#
        let b = try JSONDecoder().decode(Battery.self, from: Data(json.utf8))
        #expect(b.kind == .gamepad && b.percent == 55)
    }

    /// A mouse on its own USB dongle: the core says "dongle", the window says "USB receiver".
    @Test func aBatteryOnItsOwnDongle() throws {
        let json = #"{"device": "spatha-x", "kind": "mouse", "name": "ROG Spatha X", "connection": "dongle", "#
            + #""percent": 70, "status": "ok"}"#
        let b = try JSONDecoder().decode(Battery.self, from: Data(json.utf8))
        #expect(b.connection == .dongle && b.connection.label == "USB receiver" && b.percent == 70)
    }

    /// A mouse whose DPI stages have no colour (Gladius III Wireless): a stage is edited by its value alone, and
    /// the change carries no colour.
    @Test func aMouseWithoutStageColours() throws {
        let id = "gladius-iii-wireless"
        let model = try #require(UI.models.model(id: id))
        let caps = try #require(MouseCapabilities(model: model, options: UI.options(id)))
        #expect(!caps.dpi.colors && UI.mouse.dpi.colors)
        #expect(caps.sensor.tuningDegrees.isEmpty, "no angle tuning")

        var s = UI.mouseSettings
        s.dpiColors = []
        #expect(SettingsEditing.canEditDPI(s, stage: 1, colors: false))
        #expect(!SettingsEditing.canEditDPI(s, stage: 1), "a model with colours needs the colour read")
        let other = SettingsEditing.edit(OtherEdits(), s, caps: caps) { $0.dpi[1] = DPIStage(dpi: 1600, color: nil) }
        let changes = SettingsEditing.changes(s, pending: [:], other: other, caps: caps)
        #expect(changes == [.dpi(stage: 1, DPIStage(dpi: 1600, color: nil))])
        let after = changes[0].applied(to: s, caps: caps)
        #expect(after.dpiXY[0] == [1600, 1600] && after.dpiColors.isEmpty)
        #expect(changes[0].matches(after, caps: caps))
    }
}
