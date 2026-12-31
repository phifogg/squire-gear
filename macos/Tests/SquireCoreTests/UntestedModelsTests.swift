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

    /// A game controller (Raikiri II): from Gear Link's web page, power, lights and vibration confirmed (#101), so no
    /// banner (its untested profile read alone does not mark it); the window calls it "controller" and keeps its reading (a
    /// gamepad battery used to be dropped as an unknown kind).
    @Test func aGamepad() throws {
        let model = try #require(UI.models.model(id: "raikiri-ii"))
        #expect(model.batteryKind == .gamepad
            && model.capabilities == ["battery", "profile", "power", "pad_lighting", "pad_vibration"]
            && model.noun == "controller")
        #expect(KeyboardZone.zones(model).isEmpty)
        #expect(DeviceNotes.untestedBanner(model) == nil)
        #expect(Battery.Kind.gamepad.symbol == "gamecontroller")
        let json = #"{"device": "raikiri-ii", "kind": "gamepad", "name": "ROG Raikiri II Xbox Wireless", "#
            + #""connection": "dongle", "percent": 55, "status": "ok"}"#
        let b = try JSONDecoder().decode(Battery.self, from: Data(json.utf8))
        #expect(b.kind == .gamepad && b.percent == 55)
    }

    /// The controller's profile count comes with its settings (`profiles`, the core's device info read); a keyboard
    /// has none, and its settings encode without it.
    @Test func aControllersProfileCount() throws {
        let json = #"{"name": "ROG Raikiri II Xbox Wireless", "connection": "dongle", "status": "ok", "profile": 2, "#
            + #""profiles": 5, "firmware": "03.32.03.27", "receiver_firmware": "01.00.07.08"}"#
        let k = try JSONDecoder().decode(KeyboardSettings.self, from: Data(json.utf8))
        #expect(k.profile == 2 && k.profiles == 5 && k.receiverFirmware == "01.00.07.08")
        let keyboard = try JSONEncoder().encode(KeyboardSettings(status: .ok))
        #expect(!String(decoding: keyboard, as: UTF8.self).contains("profiles"))
    }

    /// The controller's vibration, same as squire-ui's vib_logic.rs: left before right, top before bottom; an edit
    /// back to what a motor shows is dropped; a motor not read is not edited.
    @Test func aControllersVibration() throws {
        let model = try #require(UI.models.model(id: "raikiri-ii"))
        let caps = try #require(ControllerCapabilities(model: model, options: UI.options("raikiri-ii")))
        let motors = try #require(caps.vibrationMotors)
        #expect(ControllerVibration.motors(motors) == ["top-left", "bottom-left", "top-right", "bottom-right"])
        #expect(ControllerVibration.motorName("bottom-right") == "Bottom right")
        var k = KeyboardSettings(status: .ok)
        #expect(ControllerVibration.summary(k) == "not read")
        #expect(ControllerVibration.edit(k, [:], motor: "top-left", percent: 20).isEmpty, "not read")
        for m in motors { k.vibration[m] = 80 }
        #expect(ControllerVibration.summary(k) == "80 % each motor")
        var p = ControllerVibration.edit(k, [:], motor: "bottom-left", percent: 20)
        p = ControllerVibration.edit(k, p, motor: "top-right", percent: 50)
        #expect(p == ["bottom-left": 20, "top-right": 50])
        #expect(ControllerVibration.level(k, p, motor: "bottom-left") == 20)
        #expect(ControllerVibration.summary(ControllerVibration.preview(k, p)) == "Different per motor")
        #expect(ControllerVibration.edit(k, p, motor: "top-right", percent: 80) == ["bottom-left": 20])
        #expect(ControllerVibration.edit(k, p, motor: "top-left", percent: 101) == p, "0-100 only")
        #expect(KeyboardChange.padVibration(p).title == "Vibration")
    }

    /// The controller's page: sleep and warning are one write (the core's `power` edit), pending together and
    /// dropped once both are back to what the controller has; same as squire-ui's keyboard_logic.rs.
    @Test func aControllerWritesSleepAndWarningTogether() throws {
        let model = try #require(UI.models.model(id: "raikiri-ii"))
        let caps = try #require(ControllerCapabilities(model: model, options: UI.options("raikiri-ii")))
        #expect(caps.sleepMinutes == [1, 2, 3, 5, 10, nil])
        #expect(caps.warningChoices == [10, 20, 30, 40, 50, 0])
        #expect(ControllerCapabilities(model: try #require(UI.models.model(id: "keris-ii-origin")),
                                       options: UI.options("keris-ii-origin")) == nil, "a mouse is no controller")
        var k = KeyboardSettings(status: .ok)
        k.sleepMinutes = 3
        k.lowWarning = 20
        #expect(ControllerEditing.canEdit(k, caps: caps))
        var p = ControllerEditing.editSleep(k, nil, 5)
        p = ControllerEditing.editWarning(k, p, 30)
        #expect(p == ControllerPower(minutes: 5, warning: 30))
        #expect(ControllerEditing.preview(k, p).lowWarning == 30)
        #expect(ControllerEditing.applyStatus(p).hasPrefix("Not sent yet: Sleep and low-battery warning. Apply writes it to the controller"))
        #expect(ControllerEditing.applyStatus(nil).hasPrefix("Showing the values read from the controller"))
        p = ControllerEditing.editSleep(k, p, 3)
        #expect(ControllerEditing.editWarning(k, p, 20) == nil, "back to what the controller has")
        #expect(ControllerEditing.editSleep(k, nil, nil) == ControllerPower(minutes: nil, warning: 20), "never sleep")
        k.lowWarning = 25
        #expect(!ControllerEditing.canEdit(k, caps: caps), "not a level Gear Link offers")
    }

    /// The controller's lights, same as squire-ui's pad_logic.rs: all zones first while they are alike, rainbow only
    /// for all zones, all zones replace a single zone's edit, a zone edited after all zones is written after it, an
    /// edit back to what a zone shows is dropped. The bytes are the core's (#101 confirmed them).
    @Test func aControllersLights() throws {
        let model = try #require(UI.models.model(id: "raikiri-ii"))
        let caps = try #require(ControllerCapabilities(model: model, options: UI.options("raikiri-ii")))
        let l = try #require(caps.lights)
        #expect(l.zones == ["all", "left", "right", "logo"] && l.sharedZone == "all")
        #expect(l.effect("rainbow")?.speed == true && l.effect("comet")?.color == true)
        var k = KeyboardSettings(status: .ok)
        for zone in l.readZones { k.lights[zone] = PadLight(effect: "static", brightness: 50, color: "#0000ff") }
        #expect(ControllerLights.firstZone(l, k) == "all")
        #expect(ControllerLights.summary(l, k) == "Static · 50 %")
        #expect(ControllerLights.zoneNote(l, k, zone: "all") == "Rainbow and Comet only for all zones.")
        #expect(ControllerLights.effectChoices(l, zone: "left", shown: "battery")
            == ["battery", "static", "breathing", "color-cycle", "reactive", "off"])

        var p = ControllerLights.edit(l, k, [], zone: "logo") { $0.brightness = 100; $0.color = "#ff0000" }
        #expect(p.count == 1)
        #expect(ControllerLights.write(l, p[0]) == PadLightWrite(zone: "logo", effect: "static", brightness: 100,
                                                                 color: "#ff0000", speed: "normal", direction: nil))
        p = ControllerLights.edit(l, k, p, zone: "all") { $0.effect = "rainbow"; $0.direction = "counter-clockwise" }
        #expect(p.map(\.zone) == ["all"], "all zones replace the logo's edit")
        #expect(ControllerLights.write(l, p[0]).direction == "counter-clockwise")
        let refused = ControllerLights.edit(l, k, p, zone: "left") { $0.effect = "rainbow" }
        #expect(refused == p, "rainbow only for all zones")
        p = ControllerLights.edit(l, k, p, zone: "left") { $0.effect = "off" }
        #expect(p.map(\.zone) == ["all", "left"])
        #expect(ControllerLights.summary(l, ControllerLights.preview(l, k, p)) == "Different per zone")
        let changes = p.map { KeyboardChange.padLight(ControllerLights.write(l, $0)) }
        #expect(changes.map(\.title) == ["Lights: All zones", "Lights: Left"])
        #expect(ControllerEditing.applyStatus(changes: changes)
            .hasPrefix("Not sent yet: Lights: All zones, Lights: Left. Apply writes it to the controller"))
        p = ControllerLights.edit(l, k, p, zone: "all") { $0.effect = "static"; $0.brightness = 50; $0.color = "#0000ff" }
        #expect(p.isEmpty, "back to what every zone shows")

        var after = k
        ControllerLights.accept(l, &after, PadLightEdit(zone: "all", light: PadLight(effect: "off", brightness: 0,
                                                                                    color: "#000000")))
        #expect(ControllerLights.summary(l, after) == "Off")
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
