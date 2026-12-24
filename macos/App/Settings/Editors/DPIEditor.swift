import SwiftUI
import SquireCore

/// DPI stages (value, and colour on a model with stage colours), the active stage and the stage count.
struct DPIEditor: View {
    @ObservedObject var page: MousePageState
    let settings: MouseSettings

    var body: some View {
        let preview = page.preview ?? settings
        let count = page.caps.dpi.stageCount ? preview.dpiStageCount ?? preview.dpi.count : preview.dpi.count
        ForEach(0..<min(page.caps.dpi.stages, preview.dpi.count), id: \.self) { i in
            let stage = i + 1
            let note = preview.dpiStage == stage ? "active" : stage > count ? "not on the DPI button" : ""
            let colors = page.caps.dpi.colors
            if SettingsEditing.canEditDPI(settings, stage: stage, colors: colors), i < preview.dpiXY.count,
               !colors || i < preview.dpiColors.count {
                let value = DPIStage(dpi: preview.dpiXY[i][0], color: colors ? preview.dpiColors[i] : nil)
                let set = { (v: DPIStage) in page.editOther { $0.dpi[stage] = v } }
                LabeledContent {
                    HStack(spacing: 6) {
                        TextField("DPI", value: Binding(get: { value.dpi }, set: { set(DPIStage(dpi: snapDPI($0), color: value.color)) }),
                                  format: .number.grouping(.never))
                            .labelsHidden()
                            .multilineTextAlignment(.trailing)
                            .frame(width: 70)
                        Stepper("DPI", value: Binding(get: { value.dpi }, set: { set(DPIStage(dpi: snapDPI($0), color: value.color)) }),
                                in: page.caps.dpi.range, step: page.caps.dpi.step)
                            .labelsHidden()
                        if let color = value.color {
                            LEDColorWell(color: color) { rgb in set(DPIStage(dpi: value.dpi, color: rgb)) }
                                .frame(width: 44, height: 24)
                                .help("Stage colour")
                        }
                    }
                } label: {
                    Text("Stage \(stage)")
                    if !note.isEmpty { Text(note) }
                }
            } else {
                let xy = i < settings.dpiXY.count ? settings.dpiXY[i] : nil
                let subtitle = [note.isEmpty ? nil : note, xy.map { "X \($0[0]) / Y \($0[1]), shown only" }]
                    .compactMap { $0 }.joined(separator: " · ")
                InfoRow("Stage \(stage)", settings.dpi[i].map { "\($0) DPI" } ?? "–", subtitle: subtitle,
                        swatch: colors && i < settings.dpiColors.count ? settings.dpiColors[i] : nil)
            }
        }
        Picker(selection: Binding(get: { preview.dpiStage ?? 1 }, set: { page.editDPIStages(active: $0) })) {
            ForEach(1...page.caps.dpi.stages, id: \.self) { Text("Stage \($0)").tag($0) }
        } label: {
            Text("Active stage")
            Text("The stage in use now")
        }
        if page.caps.dpi.stageCount {   // else the model cycles through every stage
            Picker(selection: Binding(get: { count }, set: { page.editDPIStages(count: $0) })) {
                ForEach(1...page.caps.dpi.stages, id: \.self) { Text("\($0)").tag($0) }
            } label: {
                Text("Stages on the DPI button")
                Text("The button cycles through these")
            }
        }
    }

    /// Nearest allowed value of this model (Keris II Origin: 100...42000 in steps of 50).
    private func snapDPI(_ value: Int) -> Int {
        let dpi = page.caps.dpi
        return min(max(Int((Double(value) / Double(dpi.step)).rounded()) * dpi.step, dpi.range.lowerBound),
                   dpi.range.upperBound)
    }
}
