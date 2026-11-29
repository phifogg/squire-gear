import SwiftUI
import SquireCore

/// Polling (51 31 04), lift-off and surface (51 35), angle snapping and tuning (51 31 06 / 0b); debounce shown only.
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
                    subtitle: "raw 0x\(ReplyParser.hex([settings.pollingRaw ?? 0]))")
        }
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
        if SettingsEditing.canEditSurface(settings, caps: page.caps), let surface = preview.surfaceID {
            Picker(selection: Binding(get: { surface }, set: { id in page.editOther { $0.surface = id } })) {
                ForEach(page.caps.surface.choices, id: \.self) { Text(page.caps.surface.name($0) ?? "").tag($0) }
            } label: {
                Text("Surface")
                Text("Mouse pad preset; the lift-off stays as it is")
            }
        } else {
            InfoRow("Surface", page.caps.surface.name(settings.surfaceID) ?? "–",
                    subtitle: "Not a preset Squire knows (a calibration?), so it is left alone")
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
}
