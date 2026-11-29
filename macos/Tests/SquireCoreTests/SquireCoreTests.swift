import Foundation
import Testing
@testable import SquireCore

/// Mouse reply as the device sends it: [reportID?] 12 07 .. with fields at the documented offsets.
private func mouseReply(percent: UInt8, charging: Bool = false, warning: UInt8 = 20,
                        reportID: UInt8? = 0x03) -> [UInt8] {
    var payload = [UInt8](repeating: 0, count: 63)
    payload[0] = 0x12; payload[1] = 0x07
    payload[4] = percent
    payload[6] = warning
    payload[9] = charging ? 1 : 0
    return (reportID.map { [$0] } ?? []) + payload
}

/// Keyboard reply: [reportID?] 12 01 .. with the documented offsets.
private func keyboardReply(percent: UInt8, charging: Bool = false, warning: UInt8 = 20,
                           reportID: UInt8? = 0x02) -> [UInt8] {
    var payload = [UInt8](repeating: 0, count: 63)
    payload[0] = 0x12; payload[1] = 0x01
    payload[5] = percent
    payload[8] = charging ? 1 : 0
    payload[9] = warning
    payload[10] = percent
    return (reportID.map { [$0] } ?? []) + payload
}

@Suite struct KeyboardTests {
    @Test func omniKeyboardPacket() {
        #expect(Array(Target.omniKeyboard.packet(length: 64).prefix(3)) == [0x02, 0x12, 0x01])
    }

    @Test func wiredKeyboardPacketIsUnnumbered() {
        let packet = Target.wiredKeyboard.packet(length: 65)
        #expect(packet.count == 65)
        #expect(Array(packet.prefix(3)) == [0x00, 0x12, 0x01])
    }

    @Test func onlyDocumentedQueriesAreBuilt() {
        for target in Target.all {
            #expect(target.query == [0x12, 0x01] || target.query == [0x12, 0x07])
        }
    }

    @Test func omniKeyboard() {
        let b = ReplyParser.interpret(replies: [keyboardReply(percent: 82)], target: .omniKeyboard)
        #expect(b.percent == 82)
        #expect(!b.charging)
        #expect(b.lowWarning == 20)
    }

    @Test func replyWithoutReportID() {
        let b = ReplyParser.interpret(replies: [keyboardReply(percent: 55, charging: true, reportID: nil)],
                                      target: .omniKeyboard)
        #expect(b.percent == 55)
        #expect(b.charging)
    }

    @Test func fallsBackToByte5() {
        var reply = keyboardReply(percent: 70)
        reply[1 + 10] = 0xFF   // invalid percentage byte
        #expect(ReplyParser.interpret(replies: [reply], target: .omniKeyboard).percent == 70)
    }

    @Test func errorReplyMeansAsleep() {
        let reply: [UInt8] = [0x02, 0xFF, 0xAA] + [UInt8](repeating: 0, count: 61)
        #expect(ReplyParser.interpret(replies: [reply], target: .omniKeyboard).status == .asleep)
    }

    /// Seen on real hardware: `02 ff aa` immediately followed by the real reply.
    @Test func errorFollowedByValidReplyIsOk() {
        let error: [UInt8] = [0x02, 0xFF, 0xAA] + [UInt8](repeating: 0, count: 61)
        let b = ReplyParser.interpret(replies: [error, keyboardReply(percent: 78)], target: .omniKeyboard)
        #expect(b.status == .ok)
        #expect(b.percent == 78)
    }
}

@Suite struct PacketTests {
    @Test func omniMousePacket() {
        let packet = Target.omniMouse.packet(length: 64)
        #expect(packet.count == 64)
        #expect(Array(packet.prefix(3)) == [0x03, 0x12, 0x07])
        #expect(packet.dropFirst(3).allSatisfy { $0 == 0 })
    }

    @Test func wiredMousePacketIsUnnumbered() {
        let packet = Target.wiredMouse.packet(length: 65)
        #expect(packet.count == 65)
        #expect(Array(packet.prefix(3)) == [0x00, 0x12, 0x07])
    }

    @Test func onlyTheDocumentedQueryIsEverBuilt() {
        for target in Target.routes(of: MS) {
            #expect(target.query == [0x12, 0x07])
        }
    }

    @Test func readTimeoutIsNeverZero() {
        #expect(SquireProtocol.readTimeoutMs > 0)   // 0 = block forever
    }
}

@Suite struct InterpretTests {
    private let omni = Target.omniMouse
    private let wired = Target.wiredMouse

    @Test func omniMouse() {
        let b = ReplyParser.interpret(replies: [mouseReply(percent: 64, charging: true)], target: omni)
        #expect(b.percent == 64)
        #expect(b.charging)
        #expect(b.status == .ok)
        #expect(b.lowWarning == 20)
    }

    @Test func wiredReplyHasNoReportID() {
        let b = ReplyParser.interpret(replies: [mouseReply(percent: 76, charging: true, reportID: nil)], target: wired)
        #expect(b.percent == 76)
        #expect(b.charging)
    }

    @Test func skipsUnrelatedReports() {
        let event: [UInt8] = [0x03, 0x12, 0x01, 0x05] + [UInt8](repeating: 0, count: 60)
        let b = ReplyParser.interpret(replies: [event, mouseReply(percent: 40)], target: omni)
        #expect(b.percent == 40)
    }

    @Test func errorReplyMeansAsleep() {
        let reply: [UInt8] = [0x03, 0xFF, 0xAA] + [UInt8](repeating: 0, count: 61)
        let b = ReplyParser.interpret(replies: [reply], target: omni)
        #expect(b.percent == nil)
        #expect(b.status == .asleep)
    }

    @Test func zeroAndNotChargingMeansAsleep() {
        #expect(ReplyParser.interpret(replies: [mouseReply(percent: 0)], target: omni).status == .asleep)
    }

    @Test func zeroButChargingIsValid() {
        let b = ReplyParser.interpret(replies: [mouseReply(percent: 0, charging: true)], target: omni)
        #expect(b.percent == 0)
        #expect(b.charging)
        #expect(b.status == .ok)
    }

    @Test func noResponse() {
        #expect(ReplyParser.interpret(replies: [], target: omni).status == .noResponse)
        #expect(ReplyParser.interpret(replies: [[]], target: omni).status == .noResponse)
    }

    @Test func implausiblePercentIsAsleep() {
        #expect(ReplyParser.interpret(replies: [mouseReply(percent: 200)], target: omni).status == .asleep)
    }

    @Test(arguments: [0, 101, 255])
    func implausibleWarningLevelIsNil(value: Int) {
        let b = ReplyParser.interpret(replies: [mouseReply(percent: 50, warning: UInt8(value))], target: omni)
        #expect(b.lowWarning == nil)
    }
}

@Suite struct LowBatteryTests {
    private func mouse(_ percent: Int?, charging: Bool = false, warning: Int? = 20,
                       status: Battery.Status = .ok) -> Battery {
        Battery(device: MS, kind: .mouse, name: "ROG Keris II Origin", connection: .omni, percent: percent,
                charging: charging, status: status, lowWarning: warning)
    }

    @Test func notifiesAtDeviceLevelNotAFixedOne() {
        let result = LowBattery.evaluate([mouse(25, warning: 30)], state: .init())
        #expect(result.toNotify.count == 1)
    }

    @Test func noNotificationAboveDeviceLevel() {
        #expect(LowBattery.evaluate([mouse(25, warning: 20)], state: .init()).toNotify.isEmpty)
    }

    @Test func notifiesOnceUntilRecovered() {
        var state = NotificationState()
        var sent = 0
        for battery in [mouse(19), mouse(18), mouse(18, charging: true), mouse(17)] {
            let result = LowBattery.evaluate([battery], state: state)
            sent += result.toNotify.count
            state = result.state
        }
        #expect(sent == 2)
    }

    @Test func asleepDeviceKeepsState() {
        var state = LowBattery.evaluate([mouse(10)], state: .init()).state
        state = LowBattery.evaluate([mouse(nil, warning: nil, status: .asleep)], state: state).state
        #expect(LowBattery.evaluate([mouse(9)], state: state).toNotify.isEmpty)
    }

    @Test func fallsBackToDefaultWithoutDeviceLevel() {
        let result = LowBattery.evaluate([mouse(SquireProtocol.defaultLowWarning, warning: nil)], state: .init())
        #expect(result.toNotify.count == 1)
    }

    @Test func stateRoundTripsThroughJSON() throws {
        let state = NotificationState(notified: ["mouse"])
        let decoded = try JSONDecoder().decode(NotificationState.self, from: JSONEncoder().encode(state))
        #expect(decoded == state)
    }
}

/// Real replies captured from hardware, shared with the Python implementation via protocol.json.
@Suite struct RealCaptureTests {
    struct Vectors: Decodable {
        struct Vector: Decodable {
            struct Expect: Decodable {
                let percent: Int
                let charging: Bool
                let lowWarning: Int?
                enum CodingKeys: String, CodingKey { case percent, charging, lowWarning = "low_warning" }
            }
            let device: String
            let connection: String
            let reportId: Int?
            let reply: String
            let expect: Expect
            enum CodingKeys: String, CodingKey { case device, connection, reportId = "report_id", reply, expect }
        }
        let vectors: [Vector]
    }

    static func load() throws -> Vectors {
        // macos/Tests/SquireCoreTests/<this file> -> repo root
        let root = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        return try JSONDecoder().decode(Vectors.self, from: Data(contentsOf: root.appendingPathComponent("protocol.json")))
    }

    @Test func allVectors() throws {
        let vectors = try Self.load().vectors
        #expect(vectors.filter { $0.device == "mouse" }.count >= 3)      // omni, omni charging, wired charging
        #expect(vectors.filter { $0.device == "keyboard" }.count >= 3)   // omni, omni charging, wired charging
        for vector in vectors {
            let bytes = vector.reply.split(separator: " ").compactMap { UInt8($0, radix: 16) }
            let target = Target.all.first {
                $0.kind.rawValue == vector.device && $0.connection.rawValue == vector.connection
            }!
            let battery = ReplyParser.interpret(replies: [bytes], target: target)
            let label = "\(vector.device) \(vector.connection)"
            #expect(battery.percent == vector.expect.percent, "\(label)")
            #expect(battery.charging == vector.expect.charging, "\(label)")
            #expect(battery.lowWarning == vector.expect.lowWarning, "\(label)")
        }
    }
}

/// Refactor stage 2: one framing for every packet (SquireProtocol.frame), used by Target and Packet.build alike.
@Suite struct FramingTests {
    @Test func frameIsReportIDPlusCommandZeroPadded() {
        #expect(SquireProtocol.frame(reportID: 0x03, bytes: [0x12, 0x07], length: 6) == [0x03, 0x12, 0x07, 0, 0, 0])
        #expect(SquireProtocol.frame(reportID: nil, bytes: [0x12, 0x01], length: 4) == [0x00, 0x12, 0x01, 0])
        #expect(SquireProtocol.frame(reportID: 0x02, bytes: [0x12, 0x01, 0x00], length: 2) == [0x02, 0x12, 0x01, 0x00])
    }

    @Test func allowlistedPacketsUseTheSameFraming() throws {
        for target in Target.all {
            for length in target.reportLengths {
                let built = try Packet.build(device: target.device, reportID: target.reportID, command: target.command,
                                             length: length)
                #expect(built == target.packet(length: length))
                #expect(built == SquireProtocol.frame(reportID: target.reportID, bytes: target.query, length: length))
            }
        }
    }
}
