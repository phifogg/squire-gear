import Foundation
import Testing
@testable import SquireCore

/// The keyboard's settings as the core reads them (JSON) and as the page shows them. Parsing the replies is the
/// core's (its tests read protocol.json).
@Suite struct KeyboardSettingsTests {
    @Test func demoShowsProfileOne() throws {
        let k = UI.keyboardSettings
        #expect(k.profile == 1)
        #expect(k.lightMode == "reactive")
        #expect(k.layoutText == "CH-DE · ISO")
        #expect(k.lowWarning == 20)
        #expect(k.receiverFirmware == "07.00.08")
        #expect(KeyboardZone.power.summary(k, profiles: UI.keyboard.profiles).hasSuffix("warn at 20 %"))
    }

    @Test func unknownValuesStayRaw() {
        var k = KeyboardSettings(connection: .omni)
        k.layoutID = 0x63
        k.iso = false
        #expect(k.layoutText == "Unknown (id 99) · ANSI")
        k.lightMode = "host-driven"
        #expect(KeyboardSettings.effectTitle(k.lightMode) == "Controlled by an app")
        #expect(KeyboardSettings.effectTitle("starry-night") == "Starry night")
        #expect(KeyboardSettings.effectTitle("current") == "Current")
    }

    /// What the window encodes (Show bytes hands it to the core) decodes to the same settings.
    @Test func settingsRoundTripAsJSON() throws {
        let k = UI.keyboardSettings
        let again = try JSONDecoder().decode(KeyboardSettings.self, from: JSONEncoder().encode(k))
        #expect(again == k)
    }
}

@Suite struct KeyboardLayoutTests {
    @Test func everyRowIsSixteenUnits() {
        for rows in [KeyboardLayout.iso, KeyboardLayout.ansi] {
            for row in rows { #expect(row.reduce(0) { $0 + $1.width } == 16) }
        }
    }

    @Test func isoForChDeAnsiForUs() {
        var ch = KeyboardSettings(); ch.iso = true
        var us = KeyboardSettings(); us.iso = false
        let isoLegends = KeyboardLayout.rows(for: ch).flatMap { $0.map(\.legend) }
        let ansiLegends = KeyboardLayout.rows(for: us).flatMap { $0.map(\.legend) }
        #expect(isoLegends.contains("<") && isoLegends.contains("Z") && isoLegends.contains(KeyboardLayout.isoEnter))
        #expect(!ansiLegends.contains("<") && ansiLegends.contains("Enter"))
        #expect(KeyboardLayout.rows(for: nil) == KeyboardLayout.iso)   // not read yet: ISO
    }
}
