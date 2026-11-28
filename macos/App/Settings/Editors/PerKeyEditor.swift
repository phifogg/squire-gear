import SwiftUI
import SquireCore

/// Per-key colours (c0 81): brush colour, fill / off, key presets kept by Squire (same rows as the Linux window).
/// Clicks and drags on the drawing paint keys with the brush.
struct KeyboardKeysEditor: View {
    @ObservedObject var store: SettingsStore
    let settings: KeyboardSettings
    @State private var naming = false
    @State private var name = ""
    @State private var confirmDelete = false
    @State private var saveError: String?

    var body: some View {
        if store.keyboardKeysActive != nil && store.keyboardEdits.keys == nil {
            InfoRow("On the keyboard", "Per-key colors",
                    subtitle: "Sent from this window; Squire cannot tell whether the keyboard still shows them")
        }
        LabeledContent {
            LEDColorWell(color: RGB(hex: store.keyboardBrush) ?? RGB(0xFF, 0, 0)) { rgb in store.keyboardBrush = rgb.hex }
                .frame(width: 44, height: 24)
        } label: {
            Text("Brush color")
            Text("Click or drag over keys in the drawing to paint them")
        }
        LabeledContent {
            HStack {
                Button("Fill") { fill(store.keyboardBrush) }
                Button("Off") { fill("#000000") }
            }
        } label: {
            Text("All keys")
            Text("Paint every key with the brush color, or turn all off")
        }
        let builtin = KeyPresets.builtinNames
        let own = KeyPresets.names(store.userKeyPresets)
        Picker(selection: Binding(get: { store.keyboardPreset ?? "" },
                                  set: { if !$0.isEmpty { store.loadKeyPreset($0) } })) {
            Text("–").tag("")
            if !own.isEmpty {
                Section("Yours") { ForEach(own, id: \.self) { Text($0).tag($0) } }
            }
            Section("Squire defaults") { ForEach(builtin, id: \.self) { Text($0).tag($0) } }
        } label: {
            Text("Preset")
            Text("Squire defaults, or your own saved on this computer")
        }
        LabeledContent("Manage presets") {
            HStack {
                Button("Save as…") {
                    name = store.keyboardPreset.flatMap { builtin.contains($0) ? nil : $0 } ?? ""
                    naming = true
                }
                Button("Delete", role: .destructive) { confirmDelete = true }
                    .disabled(store.keyboardPreset.map { store.userKeyPresets[$0] == nil } ?? true)
            }
        }
        .alert("Save key preset", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") { saveError = store.saveKeyPreset(name) }
                .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
        } message: {
            Text("Stored by Squire on this computer, not on the keyboard. The same name replaces a preset.")
        }
        .alert("Not saved", isPresented: Binding(get: { saveError != nil }, set: { if !$0 { saveError = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(saveError ?? "")
        }
        .confirmationDialog("Delete \u{201C}\(store.keyboardPreset ?? "")\u{201D}?", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) { store.deleteKeyPreset() }
        } message: {
            Text("Only the preset in Squire is deleted.")
        }
    }

    private func fill(_ colour: String) {
        store.paintKeys(Dictionary(uniqueKeysWithValues: KeyboardLayout.keyIDs(iso: settings.iso).map { ($0, colour) }))
    }
}
