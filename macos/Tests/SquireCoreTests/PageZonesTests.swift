import Foundation
import Testing
@testable import SquireCore

/// A page's zones come from the model's capabilities (same as PlainPageTests in test_squire_settings.py).
@Suite struct PageZonesTests {
    /// One of the bundled models with some capabilities left out.
    private func model(_ id: String, without: Set<String>) throws -> DeviceModel {
        let m = try #require(UI.models.model(id: id))
        return DeviceModel(id: m.id, name: m.name, kind: m.kind, capabilities: m.capabilities.filter { !without.contains($0) },
                           firmwareSource: m.firmwareSource)
    }

    @Test func bothModelsHaveEveryZone() throws {
        #expect(SettingsZone.zones(try #require(UI.models.model(id: MS)), ledZones: UI.mouse.ledZones.zones)
            == [.logo, .wheel, .side, .dpi, .sensor, .power])
        #expect(KeyboardZone.zones(try #require(UI.models.model(id: KB))) == [.light, .profile, .layout, .power])
    }

    @Test func aMouseWithFewerCapabilitiesHasFewerZones() throws {
        let m = try model(MS, without: ["dpi", "power"])
        #expect(SettingsZone.zones(m, ledZones: ["logo", "wheel"]) == [.logo, .wheel, .sensor])
    }

    @Test func aKeyboardWithoutLightingHasNoLightZone() throws {
        let k = try model(KB, without: ["kb_lighting", "per_key", "kb_sleep"])
        #expect(KeyboardZone.zones(k) == [.profile, .layout, .power])   // the warning alone keeps power
    }
}
