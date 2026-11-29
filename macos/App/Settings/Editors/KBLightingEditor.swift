import SwiftUI
import SquireCore

/// Lighting of the keyboard: effect and the options that effect has (same rows as the Linux window).
struct KeyboardLightEditor: View {
    @ObservedObject var page: KeyboardPageState
    let settings: KeyboardSettings
    /// The last background colour, kept while the switch is off.
    @State private var lastBackground = "#ffffff"

    var body: some View {
        if let light = page.light {
            let editing = KeyboardEditing.isEditing(settings, page.edits, caps: page.caps)
            if let mode = settings.lightMode, page.caps.lighting.speeds[mode] == nil {
                InfoRow("On the keyboard", KeyboardSettings.effectTitle(mode),
                        subtitle: "Squire cannot write this effect yet; pick one below to replace it")
            }
            let perKey = page.perKeyMode
            Picker("Effect", selection: Binding(get: { perKey ? KeyboardEditing.perKey : editing ? light.effect : "" },
                                                set: { choice in page.selectEffect(choice) })) {
                if !editing && !perKey { Text("–").tag("") }
                ForEach(KeyboardEditing.effectChoices(page.caps), id: \.self) {
                    Text(KeyboardEditing.effectChoiceTitle($0)).tag($0)
                }
            }
            if perKey {
                KeyboardKeysEditor(page: page, settings: settings)
            } else if editing {
                rows(light)
            }
        }
    }

    @ViewBuilder private func rows(_ light: KeyboardLight) -> some View {
        let effect = light.effect
        let known = page.known != nil || page.edits.light != nil
        let options = KeyboardLighting.optionEffects.contains(effect)
        let twoColours = options && light.mode != nil && light.mode != "single"
        if effect == KeyboardLighting.off {
            InfoRow("Off", "Black at 4 %", subtitle: "How Armoury Crate turns the keyboard lighting off")
        } else {
            LabeledContent {
                HStack {
                    Slider(value: Binding(get: { Double(light.brightness) },
                                          set: { value in page.editLight { $0.brightness = Int(value.rounded()) } }),
                           in: 0...100)   // no step: on macOS a step draws a tick mark per value
                        .frame(width: 150)
                    Text("\(light.brightness) %").monospacedDigit().frame(width: 44, alignment: .trailing)
                }
            } label: {
                Text("Brightness")
                if !known { Text("Not readable from the keyboard") }
            }
            if options {
                choice("Colors", page.caps.lighting.colourModes.map(\.0), KeyboardEditing.modeNames, light.mode ?? "single") { mode in
                    page.editLight { $0.mode = mode }
                }
            }
            if !KeyboardLighting.colourless.contains(effect) {
                colorRow(twoColours ? "First color" : "Color", light.color) { hex in page.editLight { $0.color = hex } }
            }
            if twoColours {
                colorRow("Second color", light.color2 ?? KeyboardLighting.secondColour) { hex in
                    page.editLight { $0.color2 = hex }
                }
            }
            if options {
                Toggle(isOn: Binding(get: { light.background != nil }, set: { on in
                    if let bg = light.background { lastBackground = bg }
                    let value = on ? lastBackground : nil
                    page.editLight { $0.background = value }
                })) {
                    Text("Background")
                    Text("Lights the keys that are not animated")
                }
                if let bg = light.background {
                    colorRow("Background color", bg) { hex in
                        lastBackground = hex
                        page.editLight { $0.background = hex }
                    }
                }
            }
            if KeyboardLighting.gradientEffects.contains(effect) {
                let current = light.gradient ?? "spectrum"
                let presets = page.caps.lighting.gradients.map(\.0)
                let names = KeyboardEditing.gradientNames.merging([current: "Custom"]) { old, _ in old }
                choice("Colors", subtitle: "Gradients from Armoury Crate", presets.contains(current) ? presets : presets + [current],
                       names, current) { gradient in page.editLight { $0.gradient = gradient } }
                choice("Thickness", page.caps.lighting.thicknesses.map(\.0), KeyboardEditing.thicknessNames,
                       light.thickness ?? "strong") { value in page.editLight { $0.thickness = value } }
            } else if effect == "quicksand" {
                choice("Colors", subtitle: "The six-color scale Armoury Crate uses by default", page.caps.lighting.quicksandModes.map(\.0),
                       KeyboardEditing.modeNames, light.mode ?? "scale") { mode in page.editLight { $0.mode = mode } }
            }
            if let directions = page.caps.lighting.directions[effect]?.map(\.0), directions.count > 1 {
                choice("Direction", directions, KeyboardEditing.directionNames, light.direction ?? directions[0]) { way in
                    page.editLight { $0.direction = way }
                }
            }
            if let speeds = page.caps.lighting.speeds[effect]?.map(\.0), speeds.count > 1 {
                choice("Speed", speeds, KeyboardEditing.speedNames, light.speed ?? "normal") { speed in
                    page.editLight { $0.speed = speed }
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
