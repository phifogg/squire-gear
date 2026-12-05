import Foundation
import Testing
@testable import SquireCore

/// Firmware update check: the same vectors as test_firmware.py (protocol.json `firmware`).
@Suite struct FirmwareTests {
    nonisolated(unsafe) private static let vectors: [String: Any] = {   // read-only after load
        let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("protocol.json")
        let root = try! JSONSerialization.jsonObject(with: Data(contentsOf: url)) as! [String: Any]
        return root["firmware"] as! [String: Any]
    }()
    private static var gearlink: [String: Any] { vectors["gearlink"] as! [String: Any] }
    private static var answer: Data { try! JSONSerialization.data(withJSONObject: gearlink["answer"]!) }
    private let mouse = "keris-ii-origin"
    private let day = Firmware.checkInterval, hour = Firmware.retryInterval

    private func installed(_ json: Any?) -> [String: Firmware.Installed] {
        var result: [String: Firmware.Installed] = [:]
        for (model, versions) in (json as? [String: [String?]]) ?? [:] {
            result[model] = Firmware.Installed(firmware: versions[0], receiverFirmware: versions[1])
        }
        return result
    }

    private func checks(_ versions: [String: Firmware.Installed], answer: Data = FirmwareTests.answer) throws
        -> [Firmware.Check] {
        Firmware.compare(DeviceModels.bundled, installed: versions, published: try Firmware.parseGearlink(answer))
    }

    @Test func versionVectors() {
        for case let v as [Any] in Self.vectors["versions"] as! [Any] {
            #expect(Firmware.isNewer(v[0] as? String, than: v[1] as? String) == (v[2] as! Bool), "\(v)")
        }
        #expect(Firmware.versionParts("v1.00.10") == [1, 0, 10])
        #expect(Firmware.versionParts("1.0a") == nil)
    }

    @Test func urlAndPIDs() {
        #expect(Firmware.gearlinkPIDs(DeviceModels.bundled) == [0x1c0c])
        #expect(Firmware.gearlinkURL(pids: [0x1c0c]).absoluteString == Self.gearlink["url"] as! String)
    }

    @Test func parse() throws {
        let p = try Firmware.parseGearlink(Self.answer)
        #expect(Array(p.keys) == [0x1c0c])
        #expect(p[0x1c0c] == Firmware.Published(device: "1.00.10", receiver: "7.00.07", tool: "1.00.06",
                                                toolName: "ROG KERIS II ORIGIN Firmware Update Tool v1.0.0.6.zip",
                                                published: "Mon, 15 Jun 2026 07:28:41 GMT"))
        #expect(try Firmware.parseGearlink(Data("[]".utf8)).isEmpty)
        #expect(try Firmware.parseGearlink(Data(#"[{"pid":"x"},"junk",{"pid":"6862","deviceFWVersion":5}]"#.utf8))
                == [0x1ace: Firmware.Published()])
        #expect(throws: (any Error).self) { try Firmware.parseGearlink(Data(#"{"error":"Bad Request"}"#.utf8)) }
    }

    @Test func caseVectors() throws {
        for case let c as [String: Any] in Self.vectors["cases"] as! [Any] {
            let result = try checks(installed(c["installed"]))
            let expect = (c["expect"] as! [[Any]]).map { e in
                [e[0] as! String, (e[1] as? String) ?? "nil", (e[2] as? String) ?? "nil", "\(e[3] as! Bool)"]
            }
            #expect(result.map { [$0.device, $0.installed ?? "nil", $0.published ?? "nil", "\($0.update)"] } == expect,
                    "\(c["notes"]!)")
        }
    }

    @Test func notesAndNothingPublished() throws {
        let omni = try checks(installed(["keris-ii-origin": ["01.00.10", "07.00.08"]]))[1]
        #expect(omni.receiverOf == mouse && omni.note.contains("newer"))
        let none = try checks(installed(["keris-ii-origin": ["01.00.10", "07.00.08"]]), answer: Data("[]".utf8))
        #expect(none.count == 1 && none[0].note == "nothing published" && !none[0].update)
    }

    @Test func dailyWithHourlyRetry() {
        let now: TimeInterval = 1_800_000_000
        var s = Firmware.State()
        #expect(Firmware.isDue(s, now: now))
        s.checked = now - day + 60
        #expect(!Firmware.isDue(s, now: now))
        s.checked = now - day
        #expect(Firmware.isDue(s, now: now))
        s.checked = now - 2 * day; s.attempted = now - hour + 60
        #expect(!Firmware.isDue(s, now: now))
        s.attempted = now - hour
        #expect(Firmware.isDue(s, now: now))
    }

    @Test func notifyOncePerPublishedVersion() throws {
        var state = Firmware.State()
        let old = installed(["keris-ii-origin": ["01.00.09", "07.00.02"]])
        #expect(Firmware.record(try checks(old), in: &state, now: 1000).map(\.device) == [mouse, "rog-omni"])
        #expect(Firmware.record(try checks(old), in: &state, now: 1000 + day).isEmpty)
        var entry = (Self.gearlink["answer"] as! [[String: Any]])[0]
        entry["deviceFWVersion"] = "1.00.11"
        let newer = try JSONSerialization.data(withJSONObject: [entry])
        let fresh = Firmware.record(try checks(old, answer: newer), in: &state, now: 1000 + 2 * day)
        #expect(fresh.map { [$0.device, $0.published!] } == [[mouse, "1.00.11"]])
    }

    @Test func asleepRetriesInAnHour() throws {
        var state = Firmware.State()
        let result = try checks([:])
        _ = Firmware.record(result, in: &state, now: 1000)
        #expect(state.checked == nil && state.attempted == 1000)
        #expect(!Firmware.isDue(state, now: 1060))
        #expect(Firmware.isDue(state, now: 1000 + hour))
        #expect(!Firmware.succeeded(result))
    }

    @Test func pageRows() throws {
        let before = Firmware.pageRows(DeviceModels.bundled, state: Firmware.State(),
                                       installed: ["falchion-rx-lp": "05.00.13"])
        #expect(before.map { [$0.name, $0.installed, $0.published, $0.status.rawValue, $0.text] } == [
            ["ROG Falchion RX LP", "05.00.13", "–", "unknown", "No source known yet"],
            ["ROG Keris II Origin", "–", "–", "unknown", "Not checked yet"]])
        var state = Firmware.State()
        _ = Firmware.record(try checks(installed(["keris-ii-origin": ["01.00.09", "07.00.08"]])), in: &state, now: 1000)
        let after = Firmware.pageRows(DeviceModels.bundled, state: state, installed: [:])
        #expect(after.dropFirst().map { [$0.name, $0.installed, $0.published, $0.status.rawValue, $0.text] } == [
            ["ROG Keris II Origin", "01.00.09", "01.00.10", "update", "Update available"],
            ["ROG Omni receiver", "07.00.08", "07.00.07", "newer", "Newer than published"]])
    }

    @Test func status() throws {
        func one(_ firmware: String?, answer: Data = FirmwareTests.answer) throws -> String {
            let (status, text) = Firmware.status(try checks(
                firmware.map { ["keris-ii-origin": Firmware.Installed(firmware: $0, receiverFirmware: nil)] } ?? [:],
                answer: answer)[0])
            return "\(status.rawValue): \(text)"
        }
        #expect(try one("01.00.10") == "ok: Up to date")
        #expect(try one("01.00.11") == "newer: Newer than published")
        #expect(try one("01.00.09") == "update: Update available")
        #expect(try one(nil) == "unknown: Not read (asleep?)")
        #expect(try one("01.00.10", answer: Data("[]".utf8)) == "unknown: Nothing published")
    }

    @Test func shown() {   // Gear Link writes 1.00.10, the devices 01.00.10: shown alike
        #expect(["1.00.10", "01.00.10", "v7.0.7", nil, "", "beta"].map { Firmware.shown($0) }
                == ["01.00.10", "01.00.10", "07.00.07", "–", "–", "beta"])
        #expect(Firmware.shown(nil, missing: "?") == "?")
    }

    @Test func statusLineDate() {   // ISO date, not a German day.month
        var state = Firmware.State()
        let parts = DateComponents(year: 2026, month: 12, day: 5, hour: 21, minute: 39)
        state.checked = Calendar.current.date(from: parts)!.timeIntervalSince1970
        #expect(Firmware.statusLine(state) == "Firmware up to date (checked 2026-12-05 21:39)")
    }

    @Test func texts() throws {
        let old = try checks(installed(["keris-ii-origin": ["01.00.09", "07.00.08"]]))
        #expect(Firmware.notice(old[0]) == ("ROG Keris II Origin: firmware 01.00.10 available",
                                            "Installed: 01.00.09. " + Firmware.howToUpdate))
        let current = try checks(installed(["keris-ii-origin": ["01.00.10", "07.00.08"]]))
        var state = Firmware.State()
        #expect(Firmware.statusLine(state) == "Firmware: not checked yet")
        _ = Firmware.record(old, in: &state, now: 1000)
        #expect(Firmware.statusLine(state) == "Firmware update: ROG Keris II Origin 01.00.10")
        _ = Firmware.record(current, in: &state, now: 2000)
        #expect(Firmware.statusLine(state).hasPrefix("Firmware up to date (checked "))
    }
}
