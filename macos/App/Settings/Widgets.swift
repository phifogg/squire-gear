import AppKit
import SwiftUI
import SquireCore

/// Small views the pages and editors share (like linux/settings/widgets.py).

/// The device's name and battery at the top left of a stage.
struct StageTitle: View {
    let name: String
    let battery: Battery?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(name).font(.title2).bold()
            if let b = battery, let percent = b.percent {
                Text("Battery \(percent) %" + (b.charging ? " · charging" : "")).foregroundStyle(.secondary)
            }
        }
    }
}

/// The stage of a model without a drawing: name and battery, then one card per setting (three per row).
struct PlainStage<Cards: View>: View {
    let name: String
    let battery: Battery?
    @ViewBuilder let cards: () -> Cards

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                StageTitle(name: name, battery: battery)
                Text("Squire has no drawing of this model yet. Pick a setting:").foregroundStyle(.secondary)
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(190), spacing: 10, alignment: .top), count: 3),
                          alignment: .leading, spacing: 10) {
                    cards()
                }
            }
            .padding(.top, 24).padding(.horizontal, 32)
            .frame(width: StageView.size.width, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
    }
}

struct Hotspot: View {
    let selected: Bool
    /// false for a large hotspot over coloured parts (the keyboard's keys): a tint would look like an LED colour.
    var tinted = true
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            RoundedRectangle(cornerRadius: 12)
                .fill(Color.accentColor.opacity(tinted ? (selected ? 0.16 : hovering ? 0.12 : 0.001) : 0.001))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .strokeBorder(selected ? Color.accentColor : Color.primary.opacity(0.45),
                                      style: StrokeStyle(lineWidth: 2, dash: selected ? [] : [5, 4]))
                )
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
    }
}

struct ZoneCard: View {
    let zone: SettingsZone
    let value: String
    let selected: Bool
    let width: CGFloat
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                Text(zone.shortTitle).font(.headline)
                Text(value).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 10).padding(.vertical, 8)
            .frame(width: width, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color(nsColor: .controlBackgroundColor)))
            .overlay(RoundedRectangle(cornerRadius: 8)
                .strokeBorder(selected ? Color.accentColor : Color.primary.opacity(0.12), lineWidth: selected ? 2 : 1))
            .contentShape(RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.plain)
    }
}

struct KeyboardZoneCard: View {
    let title: String
    let value: String
    let selected: Bool
    let width: CGFloat
    let action: () -> Void

    init(zone: KeyboardZone, value: String, selected: Bool, width: CGFloat, action: @escaping () -> Void) {
        self.init(title: zone.title, value: value, selected: selected, width: width, action: action)
    }

    /// A card that is no keyboard zone (a controller's Lights).
    init(title: String, value: String, selected: Bool, width: CGFloat, action: @escaping () -> Void) {
        self.title = title
        self.value = value
        self.selected = selected
        self.width = width
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.headline)
                Text(value).font(.caption).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.horizontal, 10).padding(.vertical, 8)
            .frame(width: width, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 8).fill(Color(nsColor: .controlBackgroundColor)))
            .overlay(RoundedRectangle(cornerRadius: 8)
                .strokeBorder(selected ? Color.accentColor : Color.primary.opacity(0.12), lineWidth: selected ? 2 : 1))
            .contentShape(RoundedRectangle(cornerRadius: 8))
        }
        .buttonStyle(.plain)
    }
}

struct InfoRow: View {
    let title: String
    let value: String
    var subtitle = ""
    var swatch: RGB?

    init(_ title: String, _ value: String, subtitle: String = "", swatch: RGB? = nil) {
        self.title = title
        self.value = value
        self.subtitle = subtitle
        self.swatch = swatch
    }

    var body: some View {
        LabeledContent {
            HStack(spacing: 8) {
                if let swatch { Swatch(color: swatch) }
                Text(value).textSelection(.enabled)
            }
        } label: {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                if !subtitle.isEmpty { Text(subtitle).font(.caption).foregroundStyle(.secondary).textSelection(.enabled) }
            }
        }
    }
}

/// Colour dot; black (= no light) as a dashed ring.
struct Swatch: View {
    let color: RGB

    var body: some View {
        Group {
            if color.isBlack {
                Circle().strokeBorder(Color.secondary, style: StrokeStyle(lineWidth: 1.5, dash: [3, 2]))
            } else {
                Circle().fill(Color(color)).overlay(Circle().strokeBorder(Color.black.opacity(0.2)))
            }
        }
        .frame(width: 18, height: 18)
    }
}

// MARK: - colour well

/// Colour well for an LED colour. Replaces SwiftUI's ColorPicker, which wrote every edit back into the colour
/// panel as 8-bit sRGB: the panel's cursor then jumped to the clamped colour, so parts of the wheel outside sRGB
/// seemed unreachable. Here the well only gets a new colour when the stored one really differs (Revert, another
/// zone), and the panel opens next to the settings window instead of where it was last left.
struct LEDColorWell: NSViewRepresentable {
    let color: RGB
    let onChange: (RGB) -> Void

    func makeNSView(context: Context) -> PlacedColorWell {
        let well = PlacedColorWell()
        well.color = color.nsColor
        well.target = context.coordinator
        well.action = #selector(Coordinator.changed(_:))
        return well
    }

    func updateNSView(_ well: PlacedColorWell, context: Context) {
        context.coordinator.onChange = onChange
        if RGB(well.color) != color { well.color = color.nsColor }
    }

    func makeCoordinator() -> Coordinator { Coordinator(onChange: onChange) }

    final class Coordinator: NSObject {
        var onChange: (RGB) -> Void
        init(onChange: @escaping (RGB) -> Void) { self.onChange = onChange }
        @objc func changed(_ sender: NSColorWell) { onChange(RGB(sender.color)) }
    }
}

final class PlacedColorWell: NSColorWell {
    override func activate(_ exclusive: Bool) {
        let panel = NSColorPanel.shared
        panel.showsAlpha = false
        super.activate(exclusive)
        guard let window, let screen = window.screen ?? NSScreen.main else { return }
        // right of the settings window if there is room, else over its right edge; top-aligned, on screen
        let visible = screen.visibleFrame
        var frame = panel.frame
        frame.origin.x = window.frame.maxX + 8
        if frame.maxX > visible.maxX { frame.origin.x = window.frame.maxX - frame.width - 16 }
        frame.origin.y = window.frame.maxY - frame.height - 40
        frame.origin.x = min(max(frame.origin.x, visible.minX), visible.maxX - frame.width)
        frame.origin.y = min(max(frame.origin.y, visible.minY), visible.maxY - frame.height)
        panel.setFrameOrigin(frame.origin)
    }
}
