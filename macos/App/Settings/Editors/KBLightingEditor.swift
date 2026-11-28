import SwiftUI
import SquireCore

/// Lighting of the keyboard: effect and the options that effect has (same rows as the Linux window).
struct KeyboardLightEditor: View {
    @ObservedObject var store: SettingsStore
    let settings: KeyboardSettings
    /// The last background colour, kept while the switch is off.
    @State private var lastBackground = "#ffffff"

    var body: some View {
        if let light = store.keyboardLight {
            let editing = KeyboardEditing.isEditing(settings, store.keyboardEdits)
            if let mode = settings.lightMode, KeyboardLighting.speeds[mode] == nil {
                InfoRow("On the keyboard", KeyboardSettings.effectTitle(mode),
                        subtitle: "Squire cannot write this effect yet; pick one below to replace it")
            }
            let perKey = store.perKeyMode
            Picker("Effect", selection: Binding(get: { perKey ? KeyboardEditing.perKey : editing ? light.effect : "" },
                                                set: { choice in store.selectEffect(choice) })) {
                if !editing && !perKey { Text("–").tag("") }
                ForEach(KeyboardEditing.effectChoices, id: \.self) {
                    Text(KeyboardEditing.effectChoiceTitle($0)).tag($0)
                }
            }
            if perKey {
                KeyboardKeysEditor(store: store, settings: settings)
            } else if editing {
                rows(light)
            }
        }
    }

    @ViewBuilder private func rows(_ light: KeyboardLight) -> some View {
        let effect = light.effect
        let known = store.keyboardKnown != nil || store.keyboardEdits.light != nil
        let options = KeyboardLighting.optionEffects.contains(effect)
        let twoColours = options && light.mode != nil && light.mode != "single"
        if effect == KeyboardLighting.off {
            InfoRow("Off", "Black at 4 %", subtitle: "How Armoury Crate turns the keyboard lighting off")
        } else {
            LabeledContent {
                HStack {
                    Slider(value: Binding(get: { Double(light.brightness) },
                                          set: { value in store.editKeyboardLight { $0.brightness = Int(value.rounded()) } }),
                           in: 0...100)   // no step: on macOS a step draws a tick mark per value
                        .frame(width: 150)
                    Text("\(light.brightness) %").monospacedDigit().frame(width: 44, alignment: .trailing)
                }
            } label: {
                Text("Brightness")
                if !known { Text("Not readable from the keyboard") }
            }
            if options {
                choice("Colors", KeyboardLighting.colourModes.map(\.0), KeyboardEditing.modeNames, light.mode ?? "single") { mode in
                    store.editKeyboardLight { $0.mode = mode }
                }
            }
            if !KeyboardLighting.colourless.contains(effect) {
                colorRow(twoColours ? "First color" : "Color", light.color) { hex in store.editKeyboardLight { $0.color = hex } }
            }
            if twoColours {
                colorRow("Second color", light.color2 ?? KeyboardLighting.secondColour) { hex in
                    store.editKeyboardLight { $0.color2 = hex }
                }
            }
            if options {
                Toggle(isOn: Binding(get: { light.background != nil }, set: { on in
                    if let bg = light.background { lastBackground = bg }
                    let value = on ? lastBackground : nil
                    store.editKeyboardLight { $0.background = value }
                })) {
                    Text("Background")
                    Text("Lights the keys that are not animated")
                }
                if let bg = light.background {
                    colorRow("Background color", bg) { hex in
                        lastBackground = hex
                        store.editKeyboardLight { $0.background = hex }
                    }
                }
            }
            if KeyboardLighting.gradientEffects.contains(effect) {
                let current = light.gradient ?? "spectrum"
                let presets = KeyboardLighting.gradients.map(\.0)
                let names = KeyboardEditing.gradientNames.merging([current: "Custom"]) { old, _ in old }
                choice("Colors", subtitle: "Gradients from Armoury Crate", presets.contains(current) ? presets : presets + [current],
                       names, current) { gradient in store.editKeyboardLight { $0.gradient = gradient } }
                choice("Thickness", KeyboardLighting.thicknesses.map(\.0), KeyboardEditing.thicknessNames,
                       light.thickness ?? "strong") { value in store.editKeyboardLight { $0.thickness = value } }
            } else if effect == "quicksand" {
                choice("Colors", subtitle: "The six-color scale Armoury Crate uses by default", KeyboardLighting.quicksandModes.map(\.0),
                       KeyboardEditing.modeNames, light.mode ?? "scale") { mode in store.editKeyboardLight { $0.mode = mode } }
            }
            if let directions = KeyboardLighting.directions[effect]?.map(\.0), directions.count > 1 {
                choice("Direction", directions, KeyboardEditing.directionNames, light.direction ?? directions[0]) { way in
                    store.editKeyboardLight { $0.direction = way }
                }
            }
            if let speeds = KeyboardLighting.speeds[effect]?.map(\.0), speeds.count > 1 {
                choice("Speed", speeds, KeyboardEditing.speedNames, light.speed ?? "normal") { speed in
                    store.editKeyboardLight { $0.speed = speed }
                }
            }
        }
    }

    private func choice(_ title: String, subtitle: String = "", _ values: [String], _ names: [String: String],
                        _ current: String, set: @escaping (String) -> Void) -> some View {
        Picker(selection: Binding(get: { current }, set: set)) {
            ForEach(values, id: \.self) { Text(names[$0] ?? $0).tag($0) }
        } label: {
            Text(title)
            if !subtitle.isEmpty { Text(subtitle) }
        }
    }

    private func colorRow(_ title: String, _ hex: String?, set: @escaping (String) -> Void) -> some View {
        LabeledContent(title) {
            LEDColorWell(color: RGB(hex: hex ?? "#ffffff") ?? RGB(0xFF, 0xFF, 0xFF)) { rgb in set(rgb.hex) }
                .frame(width: 44, height: 24)
        }
    }
}
