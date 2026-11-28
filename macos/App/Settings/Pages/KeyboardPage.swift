import SwiftUI
import SquireCore

struct KeyboardSettingsView: View {
    @ObservedObject var store: SettingsStore
    let settings: KeyboardSettings

    var body: some View {
        HStack(spacing: 0) {
            Group {
                if Drawings.has(DeviceModels.bundled.model(.keyboard)) {
                    GeometryReader { geo in
                        let scale = min(1, geo.size.width / (StageView.size.width + 16), geo.size.height / (StageView.size.height + 16))
                        KeyboardStageView(store: store, settings: settings)
                            .scaleEffect(scale)
                            .frame(width: geo.size.width, height: geo.size.height)
                    }
                } else {
                    // per-key colours by Fill / Off / presets: there are no keys to paint
                    let (preview, light) = store.keyboardPreview ?? (settings, nil)
                    PlainStage(name: settings.name, battery: store.batteries[.keyboard]) {
                        ForEach(store.keyboardZones) { zone in
                            KeyboardZoneCard(zone: zone, value: zone != .light ? zone.summary(preview)
                                                 : store.perKeyMode ? "Per-key colors"
                                                 : KeyboardEditing.lightSummary(preview, light: light),
                                             selected: zone == store.keyboardZone, width: 190) { store.keyboardZone = zone }
                        }
                    }
                }
            }
            .background(Color.primary.opacity(0.03))
            Divider()
            VStack(spacing: 0) {
                KeyboardInspectorView(store: store, settings: settings)
                Divider()
                ApplyBar(store: store)
            }
            .frame(width: 360)
        }
    }
}

/// Same 660 x 660 stage and coordinates as the Linux keyboard page.
struct KeyboardStageView: View {
    @ObservedObject var store: SettingsStore
    let settings: KeyboardSettings

    static let drawing = CGPoint(x: (StageView.size.width - KeyboardDrawing.size.width) / 2, y: 230)

    var body: some View {
        let d = Self.drawing, size = KeyboardDrawing.size, pad = KeyboardDrawing.pad
        let lightSelected = store.keyboardZone == .light
        let (preview, light) = store.keyboardPreview ?? (settings, nil)
        ZStack(alignment: .topLeading) {
            Color.clear
            StageTitle(name: settings.name, battery: store.batteries[.keyboard])
                .offset(x: 32, y: 24)

            let painting = store.perKeyMode && lightSelected
            KeyboardDrawing(settings: preview, light: light, keys: store.shownKeys,
                            onPaint: painting ? { (id: UInt8) in store.paintKey(id) } : nil)
                .offset(x: d.x, y: d.y)

            // the keys are the lighting zone: one outline over all of them, with a callout above
            Path { p in
                p.move(to: CGPoint(x: StageView.size.width / 2, y: d.y - 20))
                p.addLine(to: CGPoint(x: StageView.size.width / 2, y: d.y + pad - 4))
            }
            .stroke(lightSelected ? Color.accentColor : Color.primary.opacity(0.45),
                    style: StrokeStyle(lineWidth: 1, dash: lightSelected ? [] : [3, 3]))
            if !painting {   // while painting, clicks on the keys paint them
                Hotspot(selected: lightSelected, tinted: false) { store.keyboardZone = .light }
                    .frame(width: size.width - 2 * pad + 8, height: size.height - 2 * pad + 8)
                    .help("Lighting")
                    .accessibilityLabel("Lighting")
                    .offset(x: d.x + pad - 4, y: d.y + pad - 4)
            }
            KeyboardZoneCard(zone: .light, value: store.perKeyMode ? "Per-key colors"
                                 : KeyboardEditing.lightSummary(preview, light: light),
                             selected: lightSelected, width: 170) {
                store.keyboardZone = .light
            }
            .offset(x: StageView.size.width / 2 - 85, y: d.y - 76)

            VStack(spacing: 10) {
                Text("Click the keys, or one of these:").foregroundStyle(.secondary)
                HStack(spacing: 10) {
                    ForEach(KeyboardZone.chips) { zone in
                        KeyboardZoneCard(zone: zone, value: zone.summary(preview), selected: zone == store.keyboardZone,
                                         width: 190) { store.keyboardZone = zone }
                    }
                }
            }
            .frame(width: StageView.size.width - 64)
            .offset(x: 32, y: 520)
        }
        .frame(width: StageView.size.width, height: StageView.size.height, alignment: .topLeading)
    }
}

struct KeyboardInspectorView: View {
    @ObservedObject var store: SettingsStore
    let settings: KeyboardSettings

    var body: some View {
        let zone = store.keyboardZone
        Form {
            Section {
                if zone == .light {
                    KeyboardLightEditor(store: store, settings: settings)
                } else if zone == .power {
                    KeyboardPowerEditor(store: store, settings: settings)
                } else {
                    ForEach(Array(zone.rows(settings).enumerated()), id: \.offset) { _, row in
                        InfoRow(row.0, row.1, subtitle: row.2)
                    }
                }
            } header: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(zone.title).font(.headline)
                    Text(zone == .light ? (store.perKeyMode ? KeyboardEditing.perKeyNote
                                           : "The keyboard reports its effect but not its color or brightness")
                         : zone == .power ? "Battery" : "Shown only")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("Device") {
                InfoRow("Connection", settings.connection?.label ?? "–")
                if let firmware = settings.firmware { InfoRow("Firmware", firmware) }
                if let receiver = settings.receiverFirmware { InfoRow("Receiver firmware", receiver) }
            }
        }
        .formStyle(.grouped)
    }
}
