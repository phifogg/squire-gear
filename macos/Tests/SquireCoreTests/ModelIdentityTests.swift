import Foundation
import Testing
@testable import SquireCore

/// Devices are named by model id, not kind: a second mouse model is a second device, and a device needs no Omni route
/// (report IDs and lengths come from its own routes). Same cases as ModelIdentityTests in test_squire.py.
@Suite struct ModelIdentityTests {
    /// The bundled devices.json plus "test-mouse": a copy of the Keris with only a cable route (pid 1c99).
    private func twoMice() throws -> DeviceModels {
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("devices.json")
        var root = try #require(try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        var devices = try #require(root["devices"] as? [[String: Any]])
        var second = try #require(devices.first { $0["kind"] as? String == "mouse" })
        second["id"] = "test-mouse"
        second["name"] = "Test Mouse"
        second["routes"] = [["connection": "wired", "pid": "1c99", "interface": 0, "report_lengths": [65]]]
        devices.append(second)
        root["devices"] = devices
        return try DeviceModels.decode(JSONSerialization.data(withJSONObject: root))
    }

    private func reply(_ percent: UInt8, reportID: UInt8?) -> [UInt8] {
        var payload = [UInt8](repeating: 0, count: 63)
        payload[0] = 0x12; payload[1] = 0x07; payload[4] = percent; payload[6] = 20
        return (reportID.map { [$0] } ?? []) + payload
    }

    @Test func twoMiceAreTwoDevices() throws {
        let models = try twoMice()
        let targets = try models.hidTargets()
        #expect(targets.map(\.device) == [KB, KB, MS, MS, "test-mouse"])
        #expect(targets.map(\.kind) == [.keyboard, .keyboard, .mouse, .mouse, .mouse])
        let replies: [String: [UInt8]] = [KB: [0x02, 0x12, 0x01, 0, 0, 0, 90, 0, 0, 0, 20, 90, 0, 0],
                                          MS: reply(12, reportID: 0x03), "test-mouse": reply(55, reportID: nil)]
        var found: [String: Battery] = [:]
        for target in targets where found[target.device] == nil {
            found[target.device] = ReplyParser.interpret(replies: [replies[target.device]!], target: target)
        }
        let results = models.ids.compactMap { found[$0] }
        #expect(results.map { [$0.device, $0.kind.rawValue, $0.connection.rawValue, "\($0.percent ?? -1)"] }
                == [[KB, "keyboard", "omni", "90"], [MS, "mouse", "omni", "12"], ["test-mouse", "mouse", "wired", "55"]])
        // "the" mouse is ambiguous now: code that picks the one mouse must not guess
        #expect(models.model(.mouse) == nil)
        #expect(models.model(id: "test-mouse")?.name == "Test Mouse")
    }

    @Test func aDeviceWithoutAnOmniRoute() throws {
        let table = try Allowlist.Table(try twoMice())
        #expect(table.reportIDs["test-mouse"] == [nil])
        let command = try Command.setPower(PowerSetting(offMinutes: 3, lowWarning: 20))
        #expect(Array(try table.packet(device: "test-mouse", reportID: nil, command: command, length: 65).prefix(2))
                == [0x00, 0x51])
        // 03 is the Keris's report ID on the Omni, not this mouse's
        #expect(throws: CommandError.self) {
            try table.packet(device: "test-mouse", reportID: 0x03, command: command, length: 64)
        }
        // each model has its own lists: the keyboard still refuses the mouse write, an unknown id refuses everything
        #expect(throws: CommandError.self) { try table.packet(device: KB, reportID: nil, command: command, length: 65) }
        #expect(throws: CommandError.self) { try table.packet(device: "nope", reportID: nil, command: command, length: 65) }
        #expect(table.isAllowed(command, for: MS) && table.isAllowed(command, for: "test-mouse"))
    }

    @Test func bestReadingKeepsTwoMiceApart() {
        let hid = [Battery(device: MS, kind: .mouse, name: "Keris", connection: .omni, status: .asleep),
                   Battery(device: "test-mouse", kind: .mouse, name: "Test", connection: .wired, percent: 40)]
        let ble = [Battery(device: MS, kind: .mouse, name: "Keris", connection: .bluetooth, percent: 70)]
        let merged = Bluetooth.merge(hid: hid, bluetooth: ble, order: [KB, MS, "test-mouse"])
        #expect(merged.map { "\($0.device) \($0.connection.rawValue) \($0.percent ?? -1)" }
                == ["\(MS) bluetooth 70", "test-mouse wired 40"])
    }

    @Test func batteryReplyFollowsTheModelLayout() throws {
        // the same bytes read through each model's devices.json layout, not a switch on keyboard / mouse
        let kb = try #require(DeviceModels.bundled.model(id: KB)).capabilities.battery
        let ms = try #require(DeviceModels.bundled.model(id: MS)).capabilities.battery
        let p: [UInt8] = [0x12, 0x07, 0, 0, 64, 0x45, 30, 0, 0, 1, 77]
        #expect(ReplyParser.parse(ms, p, base: 0) == (64, true, 30))
        #expect(ReplyParser.parse(kb, p, base: 0) == (77, false, 1))   // [10] percent, [8] charging, [9] warning
        // the keyboard's copy at [5] when [10] is implausible; the mouse's warning starts at 1
        #expect(ReplyParser.parse(kb, Array(p.prefix(10)) + [0xFF], base: 0).percent == 0x45)
        #expect(ReplyParser.parse(ms, [0x12, 0x07, 0, 0, 50, 0, 0], base: 0).lowWarning == nil)
    }
}
