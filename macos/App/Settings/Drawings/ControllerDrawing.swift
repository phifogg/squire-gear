import SwiftUI
import SquireCore

/// Top view of the Raikiri II (own neutral artwork, no ASUS or Xbox marks: plain buttons, the Squire shield in the
/// middle) with its light zones lit: left and right a strip along each grip, logo the shield. Same shapes and
/// coordinates as controller_svg() in rust/crates/squire-ui/src/drawings/gamepad.rs (420 x 280).
struct ControllerDrawing: View {
    /// The zones as read, or as they will be after Apply (zone name -> light).
    let lights: [String: PadLight]

    static let size = CGSize(width: 420, height: 280)
    /// Where the drawing's top edge sits on the stage (gamepad::GP_Y).
    static let top: CGFloat = 150

    var body: some View {
        Canvas { context, _ in
            Self.draw(&context, lights)
        }
        .frame(width: Self.size.width, height: Self.size.height)
        .accessibilityLabel("Top view of the controller")
    }

    private static let edge = Color(hex: 0x3A404A)
    private static let dark = Color(hex: 0x14171B)

    private static func draw(_ context: inout GraphicsContext, _ lights: [String: PadLight]) {
        // bumpers behind the body
        for x in [92.0, 242.0] {
            let bumper = Path(roundedRect: CGRect(x: x, y: 30, width: 86, height: 22), cornerRadius: 10)
            context.fill(bumper, with: .color(Color(hex: 0x1C2026)))
            context.stroke(bumper, with: .color(edge), lineWidth: 1.2)
        }
        context.fill(body, with: .linearGradient(Gradient(colors: [Color(hex: 0x2A2F37), Color(hex: 0x1C2026)]),
                                                  startPoint: CGPoint(x: 0, y: 34), endPoint: CGPoint(x: 0, y: 272)))
        context.stroke(body, with: .color(edge), lineWidth: 1.5)

        // light strips along the grips: glow + line
        for (zone, strip) in [("left", leftStrip), ("right", rightStrip)] {
            guard let lit = paint(lights[zone], gradientFrom: CGPoint(x: 0, y: 122), to: CGPoint(x: 0, y: 230))
            else { continue }
            var glow = context
            glow.opacity = lit.opacity
            glow.addFilter(.blur(radius: 6))
            glow.stroke(strip, with: lit.shading, style: StrokeStyle(lineWidth: 12, lineCap: .round))
            var line = context
            line.opacity = lit.opacity
            line.stroke(strip, with: lit.shading, style: StrokeStyle(lineWidth: 4, lineCap: .round))
        }

        stick(&context, CGPoint(x: 130, y: 108), radius: 26)
        stick(&context, CGPoint(x: 258, y: 160), radius: 24)

        // cross pad
        let across = Path(roundedRect: CGRect(x: 146, y: 152, width: 44, height: 16), cornerRadius: 4)
        let down = Path(roundedRect: CGRect(x: 160, y: 138, width: 16, height: 44), cornerRadius: 4)
        for arm in [across, down] {
            context.fill(arm, with: .color(dark))
            context.stroke(arm, with: .color(edge), lineWidth: 1.2)
        }
        context.fill(Path(CGRect(x: 161, y: 153, width: 14, height: 14)), with: .color(dark))

        // four face buttons
        for (x, y) in [(290.0, 86.0), (270.0, 106.0), (310.0, 106.0), (290.0, 126.0)] {
            let button = Path(ellipseIn: CGRect(x: x - 10, y: y - 10, width: 20, height: 20))
            context.fill(button, with: .color(dark))
            context.stroke(button, with: .color(edge), lineWidth: 1.2)
        }
        // two small buttons
        for x in [182.0, 222.0] {
            let small = Path(roundedRect: CGRect(x: x, y: 104, width: 16, height: 9), cornerRadius: 4.5)
            context.fill(small, with: .color(dark))
            context.stroke(small, with: .color(edge), lineWidth: 1)
        }
        // the logo: the Squire shield in the light's colour, with glow; a dark imprint when off
        let shield = MouseDrawing.shield.applying(CGAffineTransform(translationX: 198, y: 56).scaledBy(x: 1.5, y: 1.5))
        let box = shield.boundingRect
        let logo = paint(lights["logo"], gradientFrom: box.origin, to: CGPoint(x: box.maxX, y: box.maxY))
        if let logo {
            var glow = context
            glow.opacity = logo.opacity * 0.7
            glow.addFilter(.blur(radius: 2.4))
            glow.fill(shield, with: logo.shading)
        }
        context.fill(shield, with: .color(dark), style: FillStyle(eoFill: true))
        context.stroke(shield, with: .color(edge), lineWidth: 0.75)
        if let logo {
            var c = context
            c.opacity = logo.opacity
            c.fill(shield, with: logo.shading, style: FillStyle(eoFill: true))
        }
    }

    /// Shading and opacity of a light zone, as the controller would roughly look (gamepad::paint): off or unread =
    /// nil, colour cycle and rainbow a gradient, battery green, the rest its colour.
    static func paint(_ light: PadLight?, gradientFrom start: CGPoint, to end: CGPoint)
        -> (shading: GraphicsContext.Shading, opacity: Double)? {
        guard let light, light.effect != "off", light.brightness > 0 else { return nil }
        let opacity = 0.35 + Double(min(light.brightness, 100)) / 100 * 0.65
        switch light.effect {
        case "color-cycle", "rainbow":
            let colors = [Color(hex: 0xFF5A5A), Color(hex: 0x3CCF7A), Color(hex: 0x3D8BFF)]
            return (.linearGradient(Gradient(colors: colors), startPoint: start, endPoint: end), opacity)
        case "battery":
            return (.color(Color(hex: 0x3CCF7A)), opacity)
        default:
            guard let rgb = RGB(hex: light.color) else { return nil }
            return (.color(Color(rgb)), opacity)
        }
    }

    /// The light strip along the left grip (gamepad::LEFT_STRIP) and its mirror image on the right.
    static let leftStrip = strip(x0: 46, x1: 38, x2: 34, x: 36)
    static let rightStrip = strip(x0: 374, x1: 382, x2: 386, x: 384)

    private static func strip(x0: CGFloat, x1: CGFloat, x2: CGFloat, x: CGFloat) -> Path {
        var p = Path()
        p.move(to: CGPoint(x: x0, y: 122))
        p.addCurve(to: CGPoint(x: x, y: 230), control1: CGPoint(x: x1, y: 160), control2: CGPoint(x: x2, y: 198))
        return p
    }

    /// A stick: ring and cap.
    private static func stick(_ context: inout GraphicsContext, _ c: CGPoint, radius r: CGFloat) {
        let ring = Path(ellipseIn: CGRect(x: c.x - r, y: c.y - r, width: 2 * r, height: 2 * r))
        context.fill(ring, with: .color(dark))
        context.stroke(ring, with: .color(edge), lineWidth: 1.5)
        let cap = Path(ellipseIn: CGRect(x: c.x - r + 8, y: c.y - r + 8, width: 2 * r - 16, height: 2 * r - 16))
        context.fill(cap, with: .color(Color(hex: 0x262B33)))
        context.stroke(cap, with: .color(Color(hex: 0x0F1115)), lineWidth: 1)
    }

    /// The outline: a symmetric body with two grips (gamepad::BODY).
    static let body: Path = {
        var p = Path()
        p.move(to: CGPoint(x: 120, y: 46))
        let curves: [(CGFloat, CGFloat, CGFloat, CGFloat, CGFloat, CGFloat)] = [
            (160, 34, 260, 34, 300, 46), (345, 52, 372, 70, 384, 110), (396, 150, 408, 210, 400, 240),
            (392, 268, 362, 276, 344, 258), (326, 240, 314, 212, 296, 200), (270, 190, 150, 190, 124, 200),
            (106, 212, 94, 240, 76, 258), (58, 276, 28, 268, 20, 240), (12, 210, 24, 150, 36, 110),
            (48, 70, 75, 52, 120, 46),
        ]
        for (x1, y1, x2, y2, x, y) in curves {
            p.addCurve(to: CGPoint(x: x, y: y), control1: CGPoint(x: x1, y: y1), control2: CGPoint(x: x2, y: y2))
        }
        p.closeSubpath()
        return p
    }()
}
