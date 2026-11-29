import SwiftUI
import SquireCore

/// Mouse LED zone (51 28): effect, brightness, colour, and "Same effect on all zones".
struct LEDEditor: View {
    @ObservedObject var page: MousePageState
    let zone: LEDZone
    let state: LEDState

    /// The writable effects, plus the current one if the mouse has an effect Squire cannot write (shown, not offered).
    private var modes: [LEDMode] {
        page.caps.ledZones.writable.contains(state.mode) ? page.caps.ledZones.writable : page.caps.ledZones.writable + [state.mode]
    }

    var body: some View {
        let linkable = page.canLink(zone)
        Toggle(isOn: Binding(get: { page.linkZones && linkable }, set: { page.setLinkZones($0, from: zone) })) {
            Text("Same effect on all zones")
            Text(linkable ? "One edit sets logo, scroll wheel and side light" : "Not for an effect Squire cannot write")
        }
        .disabled(!linkable)
        Picker("Effect", selection: Binding(get: { state.mode }, set: { mode in page.edit(zone) { $0.mode = mode } })) {
            ForEach(modes, id: \.self) { mode in
                Text(page.caps.ledZones.writable.contains(mode) ? mode.title : "\(mode.title) (read only)").tag(mode)
            }
        }
        if state.mode != .off {
            LabeledContent("Brightness") {
                HStack {
                    Slider(value: Binding(get: { Double(state.brightness) },
                                          set: { value in page.edit(zone) { $0.brightness = Int(value.rounded()) } }),
                           in: 0...100)   // no step: on macOS a step draws a tick mark per value
                        .frame(width: 150)
                    Text("\(state.brightness) %").monospacedDigit().frame(width: 44, alignment: .trailing)
                }
            }
        }
        if state.mode.showsColor {
            LabeledContent("Color") {
                LEDColorWell(color: state.color) { rgb in page.edit(zone) { $0.color = rgb } }
                    .frame(width: 44, height: 24)
            }
        }
    }
}
