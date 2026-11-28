import Foundation
import Testing
@testable import SquireCore

/// A page's zones come from the model's capabilities (same as PlainPageTests in test_squire_settings.py).
@Suite struct PageZonesTests {
    /// The bundled devices.json with one model's capabilities changed.
    private func model(_ id: String, _ change: (inout [String: Any]) -> Void) throws -> DeviceModels.Model {
        var root = try JSONSerialization.jsonObject(with: Data(contentsOf: #require(DeviceModels.bundledURL))) as! [String: Any]
        var devices = root["devices"] as! [[String: Any]]
        let i = try #require(devices.firstIndex { $0["id"] as? String == id })
        var caps = devices[i]["capabilities"] as! [String: Any]
        change(&caps)
        devices[i]["capabilities"] = caps
        root["devices"] = devices
        let models = try DeviceModels.decode(JSONSerialization.data(withJSONObject: root))
        return try #require(models.devices.first { $0.id == id })
    }

    @Test func bothModelsHaveEveryZone() throws {
        #expect(SettingsZone.zones(DeviceModels.bundled.required(.mouse)) == [.logo, .wheel, .side, .dpi, .sensor, .power])
        #expect(KeyboardZone.zones(DeviceModels.bundled.required(.keyboard)) == [.light, .profile, .layout, .power])
    }

    @Test func aMouseWithFewerCapabilitiesHasFewerZones() throws {
        let m = try model("keris-ii-origin") { caps in
            var leds = caps["led_zones"] as! [String: Any]
            leds["zones"] = (leds["zones"] as! [[String: Any]]).filter { $0["name"] as? String != "side" }
            caps["led_zones"] = leds
            caps["dpi"] = nil
            caps["power"] = nil
        }
        #expect(SettingsZone.zones(m) == [.logo, .wheel, .sensor])
    }

    @Test func aKeyboardWithoutLightingHasNoLightZone() throws {
        let k = try model("falchion-rx-lp") { caps in
            caps["kb_lighting"] = nil
            caps["per_key"] = nil
            caps["kb_sleep"] = nil
        }
        #expect(KeyboardZone.zones(k) == [.profile, .layout, .power])   // the warning alone keeps power
    }
}
