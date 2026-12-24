import SwiftUI
import SquireCore

struct MouseSettingsView: View {
    @ObservedObject var store: SettingsStore
    @ObservedObject var page: MousePageState
    let settings: MouseSettings

    var body: some View {
        HStack(spacing: 0) {
            // The stage has a fixed layout (same coordinates as on Linux); scale it down to fit narrow windows.
            Group {
                if Drawings.has(page.model) {
                    GeometryReader { geo in
                        let scale = min(1, geo.size.width / (StageView.size.width + 16), geo.size.height / (StageView.size.height + 16))
                        StageView(page: page, settings: settings, preview: page.preview ?? settings)
                            .scaleEffect(scale)
                            .frame(width: geo.size.width, height: geo.size.height)
                    }
                } else {
                    let preview = page.preview ?? settings
                    PlainStage(name: settings.name, battery: page.battery) {
                        ForEach(page.zones) { zone in
                            ZoneCard(zone: zone, value: SettingsEditing.summary(preview, zone, caps: page.caps),
                                     selected: zone == page.zone, width: 190) { page.zone = zone }
                        }
                    }
                }
            }
            .background(Color.primary.opacity(0.03))
            Divider()
            VStack(spacing: 0) {
                InspectorView(page: page, settings: settings)
                Divider()
                ApplyBar(store: store)
            }
            .frame(width: 360)
        }
    }
}

/// Where a mouse's parts are on the stage, per model (squire-ui drawings/mouse.rs `Layout`): only what is visible
/// from above gets a hotspot (the DPI button is on the underside).
struct MouseLayout {
    let hotspots: [(SettingsZone, CGRect)]
    let callouts: [(SettingsZone, CGPoint)]
    let lines: [(SettingsZone, CGPoint, CGFloat)]

    /// The Keris II Origin: logo, wheel and side light.
    static let keris = MouseLayout(
        hotspots: [
            (.wheel, CGRect(x: 314, y: 148, width: 32, height: 58)),
            (.logo, CGRect(x: 296, y: 322, width: 68, height: 68)),
            (.side, CGRect(x: 226, y: 278, width: 32, height: 140)),
        ],
        callouts: [
            (.wheel, CGPoint(x: 470, y: 152)), (.logo, CGPoint(x: 470, y: 332)), (.side, CGPoint(x: 48, y: 324)),
        ],
        lines: [
            (.wheel, CGPoint(x: 346, y: 176), 124), (.logo, CGPoint(x: 364, y: 356), 106),
            (.side, CGPoint(x: 198, y: 348), 28),
        ])

    /// The Harpe II Ace: the wheel is its only light.
    static let harpeIIAce = MouseLayout(
        hotspots: [(.wheel, CGRect(x: 314, y: 148, width: 32, height: 58))],
        callouts: [(.wheel, CGPoint(x: 470, y: 152))],
        lines: [(.wheel, CGPoint(x: 346, y: 176), 124)])

    static func of(_ model: String) -> MouseLayout {
        model == "harpe-ii-ace" ? harpeIIAce : keris
    }
}

/// Fixed 660 x 660 layout, same coordinates as the Linux window.
struct StageView: View {
    @ObservedObject var page: MousePageState
    let settings: MouseSettings
    let preview: MouseSettings

    static let size = CGSize(width: 660, height: 660)
    static let drawing = CGPoint(x: 230, y: 110)

    var body: some View {
        let layout = MouseLayout.of(page.model.id)
        ZStack(alignment: .topLeading) {
            Color.clear
            StageTitle(name: settings.name, battery: page.battery)
                .offset(x: 32, y: 24)

            MouseArt(model: page.model.id, settings: preview)
                .offset(x: Self.drawing.x, y: Self.drawing.y)

            ForEach(layout.lines, id: \.0) { zone, start, width in
                let selected = zone == page.zone
                Path { p in p.move(to: start); p.addLine(to: CGPoint(x: start.x + width, y: start.y)) }
                    .stroke(selected ? Color.accentColor : Color.primary.opacity(0.45),
                            style: StrokeStyle(lineWidth: 1, dash: selected ? [] : [3, 3]))
            }

            ForEach(layout.hotspots, id: \.0) { zone, rect in
                Hotspot(selected: zone == page.zone) { page.zone = zone }
                    .frame(width: rect.width, height: rect.height)
                    .help(zone.title)
                    .accessibilityLabel(zone.title)
                    .offset(x: rect.minX, y: rect.minY)
            }

            ForEach(layout.callouts, id: \.0) { zone, origin in
                ZoneCard(zone: zone, value: SettingsEditing.summary(preview, zone, caps: page.caps), selected: zone == page.zone,
                         width: 150) { page.zone = zone }
                    .offset(x: origin.x, y: origin.y)
            }

            VStack(spacing: 10) {
                Text("Click a highlighted part, or one of these:").foregroundStyle(.secondary)
                HStack(spacing: 10) {
                    ForEach(SettingsZone.chips) { zone in
                        ZoneCard(zone: zone, value: SettingsEditing.summary(preview, zone, caps: page.caps),
                                 selected: zone == page.zone, width: 190) { page.zone = zone }
                    }
                }
            }
            .frame(width: Self.size.width - 64)
            .offset(x: 32, y: 520)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
    }
}

/// The selected zone's editor (one per capability), and what Squire read about the mouse.
struct InspectorView: View {
    @ObservedObject var page: MousePageState
    let settings: MouseSettings

    var body: some View {
        let zone = page.zone
        Form {
            Section {
                if let led = zone.ledZone {
                    if let state = page.led(led) {
                        LEDEditor(page: page, zone: led, state: state)
                    } else {
                        InfoRow("Not read", "")
                    }
                } else if zone == .dpi {
                    DPIEditor(page: page, settings: settings)
                } else if zone == .sensor {
                    SensorEditor(page: page, settings: settings)
                } else if zone == .power {
                    PowerEditor(page: page, settings: settings)
                }
            } header: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(zone.title).font(.headline)
                    Text(zone.kind).font(.caption).foregroundStyle(.secondary)
                }
            }
            Section("Device") {
                InfoRow("Connection", settings.connection?.label ?? "–")
                InfoRow("Profile", settings.profile.map(String.init) ?? "–", subtitle: "Squire reads the active profile only")
                InfoRow("Firmware", settings.firmware ?? "–")
                if let receiver = settings.receiverFirmware { InfoRow("Receiver firmware", receiver) }
            }
        }
        .formStyle(.grouped)
    }
}
