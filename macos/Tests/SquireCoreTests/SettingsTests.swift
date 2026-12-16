import Foundation
import Testing
@testable import SquireCore

private let caps = UI.mouse

/// The packets of a change, as a stand-in for the core's: its title and what the mouse holds when it is built
/// (the stage count and the surface, which some writes are built on).
private func packets(_ change: SettingChange, _ current: MouseSettings) -> [String] {
    ["\(change.title) [count \(current.dpiStageCount ?? 0), surface \(current.surfaceID ?? 0)]"]
}

/// The lines without what each was built on.
private func titles(_ lines: [String]) -> [String] {
    lines.map { $0.components(separatedBy: " [").first ?? $0 }
}

private func planned(_ s: MouseSettings, pending: [LEDZone: LEDState], other: OtherEdits = .init()) -> [String] {
    SettingsEditing.plannedPackets(s, pending: pending, other: other, caps: caps, packets: { packets($0, $1) },
                                   save: "save")
}

/// The mouse's settings as the core reads them (JSON) and as the page shows them. Parsing the replies and the bytes
/// written are the core's (its tests read protocol.json).
@Suite struct MouseSettingsTests {
    @Test func demoDataComesFromTheCaptures() throws {
        let s = UI.mouseSettings
        #expect(s.status == .ok && s.profile == 1 && s.dpiStage == 4 && s.dpiStageCount == 4)
        #expect(s.activeDPI == [400, 800, 650, 3200])
        #expect(s.leds[.side]?.mode == .colorCycle)
        #expect(s.powerOffMinutes == 3 && s.lowWarning == 20)
        #expect(UI.batteries.map(\.device) == [KB, MS])
        #expect(UI.batteries.map(\.kind) == [.keyboard, .mouse])
    }

    @Test func summaries() throws {
        let s = UI.mouseSettings
        #expect(SettingsEditing.summary(s, .dpi) == "400 / 800 / 650 / 3200 DPI")
        #expect(SettingsEditing.summary(s, .logo) == "Color cycle · 50 %")
        #expect(SettingsEditing.summary(s, .sensor) == "1000 Hz · lift-off low")
        #expect(SettingsEditing.summary(s, .power) == "off after 3 min · warn at 20 %")
        #expect(SettingsEditing.summary(MouseSettings(), .wheel) == "not read")
    }

    /// What the window encodes (Show bytes hands it to the core) decodes to the same settings.
    @Test func settingsRoundTripAsJSON() throws {
        let s = UI.mouseSettings
        #expect(try JSONDecoder().decode(MouseSettings.self, from: JSONEncoder().encode(s)) == s)
    }

    /// A mode the core names but Squire cannot write is shown, not lost.
    @Test func modesSquireDoesNotWriteAreKept() {
        #expect(LEDMode(coreName: "rainbow") == .rainbow)
        #expect(!caps.ledZones.writable.contains(.rainbow) && caps.ledZones.writable.contains(.static))
    }

    @Test func settingChangeReadBackAndMatch() {
        var s = MouseSettings()
        s.powerOffMinutes = nil; s.lowWarning = 20; s.angleSnapping = false; s.angleTuning = -5
        #expect(SettingChange.power(PowerSetting(offMinutes: nil, lowWarning: 20)).matches(s, caps: caps))
        #expect(!SettingChange.power(PowerSetting(offMinutes: 3, lowWarning: 20)).matches(s, caps: caps))
        #expect(SettingChange.angleSnapping(false).matches(s, caps: caps))
        #expect(!SettingChange.angleSnapping(true).matches(s, caps: caps))
        #expect(SettingChange.angleTuning(-5).matches(s, caps: caps))
        var after = UI.mouseSettings
        let blue = DPIStage(dpi: 900, color: RGB(0, 0, 0xFF))
        #expect(!SettingChange.dpi(stage: 3, blue).matches(after, caps: caps))
        after.dpiXY[2] = [900, 900]; after.dpiColors[2] = RGB(0, 0, 0xFF)
        #expect(SettingChange.dpi(stage: 3, blue).matches(after, caps: caps))
    }

    @Test func aSurfaceBringsItsParameters() {
        var s = UI.mouseSettings
        s = SettingChange.surface(0x0B).applied(to: s, caps: caps)
        #expect(s.surfaceID == 0x0B && s.surfaceParams == [0x1A, 0x32, 0x20])
        #expect(caps.surface.name(0x01) == "ROG Sheath" && caps.surface.name(0x02) == "unknown (0x02)")
    }
}

@Suite struct EditingTests {
    private func settings() throws -> MouseSettings { UI.mouseSettings }

    @Test func editAndRevertBySettingBack() throws {
        let s = try settings()
        let current = s.leds[.logo]!
        var pending = SettingsEditing.edit([:], zone: .logo, current: current) { $0.mode = .static }
        #expect(SettingsEditing.changedZones(s, pending: pending) == [.logo])
        pending = SettingsEditing.edit(pending, zone: .logo, current: current) { $0.mode = .colorCycle }
        #expect(pending.isEmpty)
    }

    @Test func colourIsIgnoredForMultiColourEffects() throws {
        let s = try settings()
        let pending = SettingsEditing.edit([:], zone: .wheel, current: s.leds[.wheel]!) { $0.color = RGB(1, 2, 3) }
        #expect(SettingsEditing.changedZones(s, pending: pending).isEmpty)
    }

    /// Same plan as test_squire_settings.py test_power_and_sensor_edits_plan_exact_bytes: the order Apply writes in.
    @Test func powerAndSensorEditsPlanInOrder() throws {
        let s = try settings()   // off after 3 min, warning 20 %, snapping off, tuning 0°
        var other = SettingsEditing.edit(OtherEdits(), s, caps: caps) {
            $0.power = PowerSetting(offMinutes: 10, lowWarning: 30)
            $0.angleSnapping = true
            $0.angleTuning = -5
        }
        let blue = LEDState(mode: .static, brightness: 100, color: RGB(0x3D, 0x8B, 0xFF))
        #expect(titles(planned(s, pending: [.logo: blue], other: other))
                == ["Logo light", "Power", "Angle snapping", "Angle tuning", "save"])
        #expect(SettingsEditing.applyStatus(s, pending: [:], other: other, caps: caps)
            .contains("Power, Angle snapping, Angle tuning"))
        let preview = SettingsEditing.preview(s, pending: [:], other: other, caps: caps)
        #expect(SettingsEditing.summary(preview, .power) == "off after 10 min · warn at 30 %")
        // back to the mouse's values: dropped
        other = SettingsEditing.edit(other, s, caps: caps) {
            $0.power = PowerSetting(offMinutes: 3, lowWarning: 20)
            $0.angleSnapping = false
            $0.angleTuning = 0
        }
        #expect(other.isEmpty)
        #expect(SettingsEditing.canEditPower(s, caps: caps))
        var odd = s
        odd.lowWarning = 15
        #expect(!SettingsEditing.canEditPower(odd, caps: caps))
    }

    /// Same plan as test_squire_settings.py test_liftoff_edit_keeps_the_surface.
    @Test func liftoffEditKeepsTheSurface() throws {
        let s = try settings()   // demo capture: no surface, lift-off low
        #expect(s.surfaceID == 0xFF && s.liftoff == "low" && SettingsEditing.canEditLiftoff(s, caps: caps))
        let other = SettingsEditing.edit(OtherEdits(), s, caps: caps) { $0.liftoff = "high" }
        #expect(planned(s, pending: [:], other: other) == ["Lift-off distance [count 4, surface 255]", "save"])
        #expect(SettingsEditing.summary(SettingsEditing.preview(s, pending: [:], other: other, caps: caps), .sensor)
                == "1000 Hz · lift-off high")
        var sheath = s
        sheath.surfaceID = 0x01; sheath.surfaceParams = [0x1C, 0x34, 0x16]
        #expect(planned(sheath, pending: [:], other: other).first == "Lift-off distance [count 4, surface 1]")
        #expect(SettingsEditing.edit(other, s, caps: caps) { $0.liftoff = "low" }.isEmpty)
        var unknown = s
        unknown.surfaceID = 0x02; unknown.surfaceParams = [0x1C, 0x34, 0x16]
        #expect(!SettingsEditing.canEditLiftoff(unknown, caps: caps))
    }

    /// Same plan as test_squire_settings.py test_polling_and_surface_plan_exact_bytes: the lift-off is built on
    /// the surface written just before it.
    @Test func pollingAndSurfacePlanInOrder() throws {
        var s = try settings()
        s.surfaceID = 0x01; s.surfaceParams = [0x1C, 0x34, 0x16]
        let other = SettingsEditing.edit(OtherEdits(), s, caps: caps) { $0.polling = 500; $0.surface = 0x0B; $0.liftoff = "high" }
        #expect(planned(s, pending: [:], other: other)
                == ["Polling rate [count 4, surface 1]", "Surface [count 4, surface 1]",
                    "Lift-off distance [count 4, surface 11]", "save"])
        let preview = SettingsEditing.preview(s, pending: [:], other: other, caps: caps)
        #expect(preview.pollingHz == 500 && preview.surfaceID == 0x0B && preview.surfaceParams == [0x1A, 0x32, 0x20])
        #expect(SettingsEditing.edit(OtherEdits(), s, caps: caps) { $0.surface = 0x01 }.isEmpty)
        #expect(SettingsEditing.canEditSurface(s, caps: caps) && SettingsEditing.canEditPolling(s, caps: caps))
    }

    /// Same plan as test_squire_settings.py test_dpi_edits_plan_exact_bytes.
    @Test func dpiEditsPlanInOrder() throws {
        let s = try settings()   // 400 / 800 / 650 / 3200, #ff0000 #c100ff #000000 #31ff00, stage 4 of 4
        var other = SettingsEditing.edit(OtherEdits(), s, caps: caps) {
            $0.dpi[3] = DPIStage(dpi: 700, color: RGB(0, 0, 0))
            $0.dpi[1] = DPIStage(dpi: 400, color: RGB(0x3D, 0x8B, 0xFF))   // colour only
        }
        other = SettingsEditing.editDPIStages(other, s, active: 3, caps: caps)
        #expect(titles(planned(s, pending: [:], other: other)) == ["DPI stage 1", "DPI stage 3", "Active DPI stage", "save"])
        let preview = SettingsEditing.preview(s, pending: [:], other: other, caps: caps)
        #expect(SettingsEditing.summary(preview, .dpi) == "400 / 800 / 700 / 3200 DPI")
        #expect(SettingsEditing.edit(OtherEdits(), s, caps: caps) {
            $0.dpi[2] = DPIStage(dpi: 800, color: RGB(0xC1, 0x00, 0xFF))
        }.isEmpty)
    }

    /// The active stage never goes beyond the count: fewer stages after the active one moved down, more before it
    /// moves up.
    @Test func activeStageAndCountStayConsistent() throws {
        let s = try settings()
        let fewer = SettingsEditing.editDPIStages(OtherEdits(), s, count: 2, caps: caps)
        #expect(fewer.activeStage == 2 && fewer.stageCount == 2)
        #expect(Array(planned(s, pending: [:], other: fewer).prefix(2))
                == ["Active DPI stage [count 4, surface 255]", "DPI stages [count 4, surface 255]"])
        var two = s
        two.dpiStage = 2; two.dpiStageCount = 2
        let more = SettingsEditing.editDPIStages(OtherEdits(), two, active: 4, caps: caps)
        #expect(Array(planned(two, pending: [:], other: more).prefix(2))
                == ["DPI stages [count 2, surface 255]", "Active DPI stage [count 4, surface 255]"])
        #expect(SettingsEditing.editDPIStages(more, two, active: 2, count: 2, caps: caps).isEmpty)
    }

    /// A change the core refuses is listed with its reason, and no save follows.
    @Test func aRefusedChangeIsListedNotSent() throws {
        let s = try settings()
        let other = SettingsEditing.edit(OtherEdits(), s, caps: caps) { $0.polling = 500; $0.angleSnapping = true }
        let lines = SettingsEditing.plannedPackets(s, pending: [:], other: other, caps: caps, packets: { change, _ in
            if case .polling = change { throw Refused("polling 500 Hz") }
            return ["ok"]
        }, save: "save")
        #expect(lines == ["ok", "Polling rate: not sent (polling 500 Hz)"])   // no save: Apply would stop there
    }

    @Test func linkedEditSetsEveryZone() throws {
        let s = try settings()
        let blue = LEDState(mode: .static, brightness: 100, color: RGB(0x3D, 0x8B, 0xFF))
        let pending = SettingsEditing.edit(s, [:], zone: .logo, linked: true) { $0 = blue }
        #expect(SettingsEditing.changedZones(s, pending: pending) == [.logo, .wheel, .side])
        #expect(LEDZone.allCases.allSatisfy { pending[$0] == blue })
        let lines = planned(s, pending: pending)
        #expect(lines.count == 4 && lines.last == "save")
        // not linked: only the edited zone
        #expect(Array(SettingsEditing.edit(s, [:], zone: .side, linked: false) { $0 = blue }.keys) == [.side])
    }

    @Test func linkingCopiesTheZoneAndSkipsZonesThatAlreadyMatch() throws {
        var s = try settings()   // all three: colour cycle 50 %
        let orange = LEDState(mode: .static, brightness: 80, color: RGB(0xF7, 0x80, 0x13))
        s.leds[.logo] = orange
        s.leds[.side] = orange
        let pending = SettingsEditing.edit(s, [:], zone: .logo, linked: true)   // the switch turned on
        #expect(SettingsEditing.changedZones(s, pending: pending) == [.wheel])
        #expect(pending[.wheel] == orange)
    }

    @Test func effectSquireCannotWriteIsNotLinked() throws {
        var s = try settings()
        s.leds[.logo] = LEDState(mode: .rainbow, brightness: 50, color: RGB(0xFF, 0, 0))
        #expect(!SettingsEditing.canLink(s, pending: [:], zone: .logo, caps: caps))
        #expect(SettingsEditing.canLink(s, pending: [.logo: LEDState(mode: .static, brightness: 50, color: RGB(0xFF, 0, 0))],
                                        zone: .logo, caps: caps))
        #expect(SettingsEditing.canLink(s, pending: [:], zone: .wheel, caps: caps))
    }

    @Test func plannedPacketsWriteEachZoneAndSaveOnce() throws {
        let s = try settings()
        let blue = LEDState(mode: .static, brightness: 100, color: RGB(0x3D, 0x8B, 0xFF))
        #expect(titles(planned(s, pending: [.side: blue, .logo: blue])) == ["Logo light", "Side light", "save"])
        #expect(planned(s, pending: [:]).isEmpty)
        #expect(SettingsEditing.applyStatus(s, pending: [.side: blue], caps: caps).hasPrefix("Not sent yet: Side light."))
    }

    @Test func previewShowsPendingValues() throws {
        let s = try settings()
        let off = LEDState(mode: .off, brightness: 50, color: RGB(0, 0, 0))
        #expect(SettingsEditing.summary(SettingsEditing.preview(s, pending: [.logo: off], caps: caps), .logo) == "Off")
    }
}
