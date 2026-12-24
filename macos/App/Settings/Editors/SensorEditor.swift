import SwiftUI
import SquireCore

/// Polling, lift-off and surface (a model with the surface capability only), angle snapping and tuning; debounce
/// shown only.
struct SensorEditor: View {
    @ObservedObject var page: MousePageState
    let settings: MouseSettings

    var body: some View {
        let preview = page.preview ?? settings
        if SettingsEditing.canEditPolling(settings, caps: page.caps), let hz = preview.pollingHz {
            Picker(selection: Binding(get: { hz }, set: { value in page.editOther { $0.polling = value } })) {
                ForEach(page.caps.polling.writeHz.keys.sorted(), id: \.self) { Text("\($0) Hz").tag($0) }
            } label: {
                Text("Polling rate")
                Text("How often the mouse reports its position")
            }
        } else {
            InfoRow("Polling rate", settings.pollingHz.map { "\($0) Hz" } ?? "–",
                    subtitle: "raw 0x\(String(format: "%02x", settings.pollingRaw ?? 0))")
        }
        if let surface = page.caps.surface {   // a model without surface settings has no lift-off either
            surfaceRows(surface, preview: preview)
        }
        if let snapping = preview.angleSnapping {
            Toggle(isOn: Binding(get: { snapping }, set: { on in page.editOther { $0.angleSnapping = on } })) {
                Text("Angle snapping")
                Text("Straightens nearly horizontal and vertical movements")
            }
        }
        if let tuning = preview.angleTuning {
            Picker(selection: Binding(get: { tuning }, set: { degrees in page.editOther { $0.angleTuning = degrees } })) {
                ForEach(page.caps.sensor.tuningDegrees + (page.caps.sensor.tuningDegrees.contains(tuning) ? [] : [tuning]),
                        id: \.self) { degrees in
                    Text(page.caps.sensor.tuningDegrees.contains(degrees) ? "\(degrees)°" : "\(degrees)° (read only)").tag(degrees)
                }
            } label: {
                Text("Angle tuning")
                Text("Rotates the sensor's axes, in steps of 5°")
            }
        }
        InfoRow("Button response", settings.debounceMs.map { "\($0) ms" } ?? "index \(settings.debounceIndex ?? 0)")
    }

    /// Lift-off distance and surface preset, each editable only from a surface Squire knows.
    @ViewBuilder private func surfaceRows(_ surface: MouseCapabilities.Surface, preview: MouseSettings) -> some View {
        if SettingsEditing.canEditLiftoff(settings, caps: page.caps), let liftoff = preview.liftoff {
            Picker(selection: Binding(get: { liftoff }, set: { value in page.editOther { $0.liftoff = value } })) {
                Text("Low").tag("low")
                Text("High").tag("high")
            } label: {
                Text("Lift-off distance")
                Text("The surface setting stays as it is")
            }
        } else {
            InfoRow("Lift-off distance", settings.liftoff.map { $0.prefix(1).uppercased() + $0.dropFirst() } ?? "–",
                    subtitle: "Shown only: the surface is not one Squire knows, so it is left alone")
        }
        if SettingsEditing.canEditSurface(settings, caps: page.caps), let id = preview.surfaceID {
            Picker(selection: Binding(get: { id }, set: { id in page.editOther { $0.surface = id } })) {
                ForEach(surface.choices, id: \.self) { Text(surface.name($0) ?? "").tag($0) }
            } label: {
                Text("Surface")
                Text("Mouse pad preset; the lift-off stays as it is")
            }
        } else {
            InfoRow("Surface", surface.name(settings.surfaceID) ?? "–",
                    subtitle: "Not a preset Squire knows (a calibration?), so it is left alone")
        }
    }
}
