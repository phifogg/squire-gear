import Testing
@testable import SquireCore

/// The sidebar lists only the devices found (same cases as SidebarTests in test_squire_settings.py).
@Suite struct SettingsSidebarTests {
    private func battery(_ status: Battery.Status = .ok, _ percent: Int? = 80,
                         _ connection: Battery.Connection = .omni) -> Battery {
        Battery(device: MS, kind: .mouse, name: "ROG Keris II Origin", connection: connection, percent: percent, status: status)
    }

    @Test func foundByTheBatteryReadInAnyState() {
        for b in [battery(), battery(.asleep, nil), battery(.noResponse, nil), battery(.ok, 80, .bluetooth)] {
            #expect(SettingsSidebar.isPresent(battery: b, status: .notFound))
        }
    }

    @Test func notFoundOnBothReadsIsNotListed() {
        #expect(!SettingsSidebar.isPresent(battery: nil, status: .notFound))
        #expect(!SettingsSidebar.isPresent(battery: nil, status: nil))
        #expect(SettingsSidebar.isPresent(battery: nil, status: .ok))
        #expect(SettingsSidebar.isPresent(battery: nil, status: .error))       // the page says the read failed
        #expect(SettingsSidebar.isPresent(battery: nil, status: .noAccess))
    }

    @Test func selectionStaysWhileListed() {
        #expect(SettingsSidebar.pick([Battery.Kind.keyboard, .mouse], current: .mouse) == .mouse)
        #expect(SettingsSidebar.pick([Battery.Kind.keyboard], current: .mouse) == .keyboard)
        #expect(SettingsSidebar.pick([Battery.Kind.keyboard, .mouse], current: nil) == .keyboard)
        #expect(SettingsSidebar.pick([Battery.Kind](), current: .mouse) == nil)
    }

    @Test func subtitle() {
        #expect(SettingsSidebar.subtitle(battery()) == "Omni receiver · 80 %")
        #expect(SettingsSidebar.subtitle(battery(.ok, 55, .wired).with { $0.charging = true }) == "Wired · 55 % · charging")
        #expect(SettingsSidebar.subtitle(battery(.asleep, nil)) == "asleep")
        #expect(SettingsSidebar.subtitle(battery(.noResponse, nil)) == "no response")
        #expect(SettingsSidebar.subtitle(nil) == "not found")
    }

    @Test func orderIsDevicesJSON() {
        #expect(SettingsSidebar.kinds() == DeviceModels.bundled.devices.map { Battery.Kind(rawValue: $0.kind)! })
        #expect(Set(SettingsSidebar.kinds()) == [.keyboard, .mouse])
    }
}

private extension Battery {
    func with(_ change: (inout Battery) -> Void) -> Battery {
        var copy = self
        change(&copy)
        return copy
    }
}
