import Foundation
import Testing
@testable import SquireCore

private let iso = KeyboardSettings(connection: .omni)
private let caps = UI.keyboard

/// Per-key colours on the page: the drawing's key ids, painting, the order Show bytes lists the changes in. The
/// packets, the allowlist and the presets file are the core's (its tests).
@Suite struct KeyboardKeysTests {
    @Test func keyIDsMatchTheDrawing() {
        #expect(KeyboardLayout.keyIDs(iso: true, caps: caps).count == 69)
        #expect(KeyboardLayout.keyIDs(iso: false, caps: caps).count == 68)
        var ansi = iso
        ansi.iso = false
        for (rows, k) in [(KeyboardLayout.iso, iso), (KeyboardLayout.ansi, ansi)] {
            #expect(rows.map(\.count) == KeyboardLayout.ids(for: k, caps: caps).map(\.count))
        }
        #expect(KeyboardLayout.iso[0][0].legend == "Esc")
        #expect(KeyboardLayout.iso[0].last?.legend == "Ins")
        let u = 36.0, pad = 18.0
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: pad + 5, y: pad + 5) == 0x01)                    // Esc
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: pad + 15 * u + 5, y: pad + 5) == 0x71)           // Insert
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: pad + 15 * u + 5, y: pad + 4 * u + 5) == 0x75)   // bottom right
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: pad + 14.2 * u, y: pad + 2.5 * u) == 0x6B)       // ISO Enter
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: 2, y: 2) == nil)
        #expect(KeyboardEditing.keyAt(iso, caps: caps, x: pad + u - 2, y: pad + 5) == nil)                 // gap
    }

    @Test func presetsFillTheLayout() {
        let full = KeyPresets.full([0x01: "#ff0000"], iso: true, caps: caps)
        #expect(full.count == 69 && full[0x01] == "#ff0000" && full[0x09] == "#000000")
        #expect(KeyPresets.names(["b": [:], "A": [:], "c": [:]]) == ["A", "b", "c"])
    }

    @Test func editingAndApplyOrder() throws {
        var edits = KeyboardEditing.editLight(iso, KeyboardEdits(), known: nil, caps: caps) { $0.effect = "static" }
        edits = KeyboardEditing.selectPerKey(iso, edits, active: nil, caps: caps)
        #expect(edits.light == nil)
        #expect(edits.keys?.count == 69 && Set(edits.keys!.values) == ["#000000"])
        edits = KeyboardEditing.paint(iso, edits, active: nil, [0x01: "#FF0000"], caps: caps)
        #expect(edits.keys?[0x01] == "#ff0000")
        let active = edits.keys!
        let changed = KeyboardEditing.paint(iso, KeyboardEdits(), active: active, [0x09: "#00ff00"], caps: caps)
        #expect(changed.keys?[0x09] == "#00ff00")
        #expect(KeyboardEditing.paint(iso, changed, active: active, [0x09: "#000000"], caps: caps).keys == nil)

        edits = KeyboardEditing.editSleep(iso, edits, 5, caps: caps)
        #expect(edits.changes(caps).map(\.title) == ["Sleep", "Per-key colors"])
        #expect(edits.savedChanges(caps).map(\.title) == ["Sleep"])
        // the packets stand in for the core's: one line per change, the per-key colours in two
        let packets: (KeyboardChange) throws -> [String] = { change in
            if case .keys = change { return ["keys 1", "keys 2"] }
            return [change.title]
        }
        let lines = KeyboardEditing.plannedPackets(edits, caps: caps, packets: packets, save: "save")
        #expect(lines == ["Sleep", "save", "keys 1", "keys 2  (per-key colors, not saved)"])
        var onlyKeys = KeyboardEdits()
        onlyKeys.keys = active
        #expect(!KeyboardEditing.plannedPackets(onlyKeys, caps: caps, packets: packets, save: "save").contains("save"))
        #expect(KeyboardEditing.applyStatus(onlyKeys, caps: caps).contains("until it is switched off"))
    }

    @Test func aRefusedChangeIsListedNotSent() {
        var edits = KeyboardEdits()
        edits.sleep = KeyboardSleep(5)
        let lines = KeyboardEditing.plannedPackets(edits, caps: caps, packets: { _ in throw Refused("no") }, save: "save")
        #expect(lines == ["Sleep: not sent (no)"])
    }

    @Test func effectChoicesSorted() {
        let names = KeyboardEditing.effectChoices(caps).map(KeyboardEditing.effectChoiceTitle)
        #expect(Array(names.suffix(2)) == ["Per-key colors", "Off"])
        let effects = Array(names.dropLast(2))
        #expect(effects == effects.sorted { $0.localizedCaseInsensitiveCompare($1) == .orderedAscending })
    }
}
