import Foundation
import Testing
@testable import SquireCore

/// What the app does with a firmware check: notify once per version, the page's rows, the status line. Reading,
/// asking Gear Link, comparing and the version rules are the core's (its tests read protocol.json `firmware`); here
/// they are stand-ins.
@Suite struct FirmwareTests {
    private let mouse = MS

    /// Stand-ins for the core's rules: a status from `update` alone, versions shown as given.
    private static let rules = Firmware.Rules(
        status: { c in
            c.installed == nil ? (.unknown, "Not read (asleep?)") : c.update ? (.update, "Update available") : (.ok, "Up to date")
        },
        shown: { version, missing in version.flatMap { $0.isEmpty ? nil : $0 } ?? missing },
        succeeded: { checks in checks.contains { $0.installed != nil && $0.receiverOf == nil } })

    private func checks(mouse installed: String?, published: String = "01.00.10", receiver: String? = "07.00.08")
        -> [Firmware.Check] {
        [Firmware.Check(device: mouse, name: "ROG Keris II Origin", installed: installed, published: published,
                        update: installed.map { $0 < published } ?? false),
         Firmware.Check(device: "rog-omni", name: "ROG Omni receiver", installed: receiver, published: "07.00.07",
                        update: receiver.map { $0 < "07.00.07" } ?? false, receiverOf: mouse)]
    }

    @Test func notifyOncePerPublishedVersion() {
        var state = Firmware.State()
        let old = checks(mouse: "01.00.09", receiver: "07.00.02")
        #expect(Firmware.record(old, in: &state, now: 1000, rules: Self.rules).map(\.device) == [mouse, "rog-omni"])
        #expect(Firmware.record(old, in: &state, now: 2000, rules: Self.rules).isEmpty)
        let fresh = Firmware.record(checks(mouse: "01.00.09", published: "01.00.11", receiver: "07.00.02"),
                                    in: &state, now: 3000, rules: Self.rules)
        #expect(fresh.map { [$0.device, $0.published!] } == [[mouse, "01.00.11"]])
    }

    @Test func aCheckWithoutAnswerIsOnlyAttempted() {
        var state = Firmware.State()
        _ = Firmware.record(checks(mouse: nil, receiver: nil), in: &state, now: 1000, rules: Self.rules)
        #expect(state.checked == nil && state.attempted == 1000 && state.checks.isEmpty)
    }

    /// Only the models the window found have rows (owner, 2026-12-24): not every model Squire knows.
    @Test func pageRows() {
        let found = [KB, MS]
        #expect(Firmware.pageRows(UI.models, found: [], state: Firmware.State(), installed: [:], rules: Self.rules).isEmpty)
        let before = Firmware.pageRows(UI.models, found: found, state: Firmware.State(), installed: [KB: "05.00.13"],
                                       rules: Self.rules)
        #expect(before.map { [$0.name, $0.installed, $0.published, $0.status.rawValue, $0.text] } == [
            ["ROG Falchion RX LP", "05.00.13", "–", "unknown", "No source known yet"],
            ["ROG Keris II Origin", "–", "–", "unknown", "Not checked yet"]])
        var state = Firmware.State()
        _ = Firmware.record(checks(mouse: "01.00.09"), in: &state, now: 1000, rules: Self.rules)
        let after = Firmware.pageRows(UI.models, found: found, state: state, installed: [:], rules: Self.rules)
        #expect(Firmware.pageRows(UI.models, found: [KB], state: state, installed: [:], rules: Self.rules).map(\.name)
                    == ["ROG Falchion RX LP"])
        #expect(after.dropFirst().map { [$0.name, $0.installed, $0.published, $0.status.rawValue] } == [
            ["ROG Keris II Origin", "01.00.09", "01.00.10", "update"],
            ["ROG Omni receiver", "07.00.08", "07.00.07", "ok"]])
    }

    @Test func statusLineDate() {   // ISO date, not a German day.month
        var state = Firmware.State()
        let parts = DateComponents(year: 2026, month: 12, day: 5, hour: 21, minute: 39)
        state.checked = Calendar.current.date(from: parts)!.timeIntervalSince1970
        #expect(Firmware.statusLine(state, rules: Self.rules) == "Firmware up to date (checked 2026-12-05 21:39)")
    }

    @Test func statusLine() {
        var state = Firmware.State()
        #expect(Firmware.statusLine(state, rules: Self.rules) == "Firmware: not checked yet")
        _ = Firmware.record(checks(mouse: "01.00.09"), in: &state, now: 1000, rules: Self.rules)
        #expect(Firmware.statusLine(state, rules: Self.rules) == "Firmware update: ROG Keris II Origin 01.00.10")
        _ = Firmware.record(checks(mouse: "01.00.10"), in: &state, now: 2000, rules: Self.rules)
        #expect(Firmware.statusLine(state, rules: Self.rules).hasPrefix("Firmware up to date (checked "))
    }

    /// The state the app keeps in UserDefaults still decodes (same keys as before the move to Rust).
    @Test func stateKeepsItsKeys() throws {
        let json = #"{"checked":1000,"attempted":1000,"notified":{"keris-ii-origin":"1.00.10"},"checks":[{"device":"rog-omni","name":"ROG Omni receiver","installed":"07.00.08","published":"7.00.07","update":false,"note":"","receiver_of":"keris-ii-origin"}]}"#
        let state = try JSONDecoder().decode(Firmware.State.self, from: Data(json.utf8))
        #expect(state.checks.first?.receiverOf == MS && state.notified[MS] == "1.00.10")
    }
}
