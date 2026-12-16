import SwiftUI
import SquireCore

/// Per-key colours: brush colour, fill / off, key presets kept by Squire (same rows as the Linux window).
/// Clicks and drags on the drawing paint keys with the brush.
struct KeyboardKeysEditor: View {
    @ObservedObject var page: KeyboardPageState
    let settings: KeyboardSettings
    @State private var naming = false
    @State private var name = ""
    @State private var confirmDelete = false
    @State private var saveError: String?

    var body: some View {
        if page.keysActive != nil && page.edits.keys == nil {
            InfoRow("On the keyboard", "Per-key colors",
                    subtitle: "Sent from this window; Squire cannot tell whether the keyboard still shows them")
        }
        LabeledContent {
            LEDColorWell(color: RGB(hex: page.brush) ?? RGB(0xFF, 0, 0)) { rgb in page.brush = rgb.hex }
                .frame(width: 44, height: 24)
        } label: {
            Text("Brush color")
            Text("Click or drag over keys in the drawing to paint them")
        }
        LabeledContent {
            HStack {
                Button("Fill") { fill(page.brush) }
                Button("Off") { fill("#000000") }
            }
        } label: {
            Text("All keys")
            Text("Paint every key with the brush color, or turn all off")
        }
        let builtin = page.builtinKeyPresetNames
        let own = KeyPresets.names(page.userKeyPresets)
        Picker(selection: Binding(get: { page.preset ?? "" },
                                  set: { if !$0.isEmpty { page.loadKeyPreset($0) } })) {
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
                    name = page.preset.flatMap { builtin.contains($0) ? nil : $0 } ?? ""
                    naming = true
                }
                Button("Delete", role: .destructive) { confirmDelete = true }
                    .disabled(page.preset.map { page.userKeyPresets[$0] == nil } ?? true)
            }
        }
        .alert("Save key preset", isPresented: $naming) {
            TextField("Name", text: $name)
            Button("Cancel", role: .cancel) {}
            Button("Save") {
                do {
                    let saved = try page.saveKeyPreset(name)
                    SettingsStore.shared.show(toast: "Preset \u{201C}\(saved)\u{201D} saved in Squire")
                } catch {
                    saveError = "\(error)"
                }
            }
                .disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
        } message: {
            Text("Stored by Squire on this computer, not on the keyboard. The same name replaces a preset.")
        }
        .alert("Not saved", isPresented: Binding(get: { saveError != nil }, set: { if !$0 { saveError = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(saveError ?? "")
        }
        .confirmationDialog("Delete \u{201C}\(page.preset ?? "")\u{201D}?", isPresented: $confirmDelete) {
            Button("Delete", role: .destructive) { page.deleteKeyPreset() }
        } message: {
            Text("Only the preset in Squire is deleted.")
        }
    }

    private func fill(_ colour: String) {
        page.paintKeys(Dictionary(uniqueKeysWithValues: KeyboardLayout.keyIDs(iso: settings.iso, caps: page.caps).map { ($0, colour) }))
    }
}
