import RMCore
import SwiftUI

/// The picture on a cartridge, drawn with Canvas in a 100 × 100 box: lit in the accent when the module is
/// on, in the off ink when it is not. `level` (0...1) lights part of the glyphs that show one.
struct ModuleGlyph: View {
    let id: ModuleID
    var on: Bool
    var level: Double? = nil

    var body: some View {
        Canvas { ctx, size in
            let k = min(size.width, size.height) / 100
            let pen = GlyphPen(k: k, ox: (size.width - 100 * k) / 2, oy: (size.height - 100 * k) / 2)
            let ink = GlyphInk(on: on)
            GlyphArt.draw(id, &ctx, pen, ink, level: level ?? (on ? 1 : 0))
        }
        .accessibilityHidden(true)
    }
}

/// Colours of one glyph.
struct GlyphInk {
    let lit: Color
    let ink: Color
    let faint: Color

    init(on: Bool) {
        lit = on ? Color.accentColor : Color.secondary.opacity(0.5)
        ink = Color.primary.opacity(on ? 0.8 : 0.4)
        faint = Color.secondary.opacity(0.22)
    }
}

/// Coordinates of the 100 × 100 box in the canvas.
struct GlyphPen {
    let k: CGFloat
    let ox: CGFloat
    let oy: CGFloat

    func p(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: ox + x * k, y: oy + y * k) }
    func r(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat) -> CGRect { CGRect(x: ox + x * k, y: oy + y * k, width: w * k, height: h * k) }
    func w(_ v: CGFloat) -> CGFloat { max(v * k, 0.75) }

    func round(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ radius: CGFloat) -> Path {
        Path(roundedRect: r(x, y, w, h), cornerRadius: radius * k, style: .continuous)
    }

    func circle(_ cx: CGFloat, _ cy: CGFloat, _ radius: CGFloat) -> Path {
        Path(ellipseIn: r(cx - radius, cy - radius, radius * 2, radius * 2))
    }

    func poly(_ pts: [(CGFloat, CGFloat)], closed: Bool = false) -> Path {
        var path = Path()
        for (i, q) in pts.enumerated() {
            if i == 0 { path.move(to: p(q.0, q.1)) } else { path.addLine(to: p(q.0, q.1)) }
        }
        if closed { path.closeSubpath() }
        return path
    }

    /// An arc from angle `a0` to `a1` (radians, 0 = right, growing clockwise on screen), sampled.
    func arc(_ cx: CGFloat, _ cy: CGFloat, _ radius: CGFloat, _ a0: CGFloat, _ a1: CGFloat) -> Path {
        var path = Path()
        let steps = 40
        for i in 0...steps {
            let a = a0 + (a1 - a0) * CGFloat(i) / CGFloat(steps)
            let q = p(cx + radius * cos(a), cy + radius * sin(a))
            if i == 0 { path.move(to: q) } else { path.addLine(to: q) }
        }
        return path
    }

    func stroke(_ width: CGFloat) -> StrokeStyle {
        StrokeStyle(lineWidth: w(width), lineCap: .round, lineJoin: .round)
    }
}

enum GlyphArt {
    static func draw(_ id: ModuleID, _ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk, level: Double) {
        switch id {
        case .bluetooth: headphones(&ctx, g, c)
        case .earbuds: earbuds(&ctx, g, c)
        case .insights: insights(&ctx, g, c)
        case .achievements: medal(&ctx, g, c)
        case .godsEye: cube(&ctx, g, c)
        case .admin: admin(&ctx, g, c, level: level)
        case .usb: plug(&ctx, g, c)
        case .micCamera: micCamera(&ctx, g, c)
        case .updates: updates(&ctx, g, c)
        case .thermal: thermometer(&ctx, g, c, level: level)
        }
    }

    static func headphones(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        ctx.stroke(g.arc(50, 56, 34, .pi, 2 * .pi), with: .color(c.ink), style: g.stroke(6))
        ctx.stroke(g.poly([(16, 56), (16, 66)]), with: .color(c.ink), style: g.stroke(6))
        ctx.stroke(g.poly([(84, 56), (84, 66)]), with: .color(c.ink), style: g.stroke(6))
        ctx.fill(g.round(8, 54, 20, 34, 7), with: .color(c.lit))
        ctx.fill(g.round(72, 54, 20, 34, 7), with: .color(c.lit))
    }

    static func earbuds(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        for x in [CGFloat(27), 73] {
            ctx.fill(g.circle(x, 22, 11), with: .color(c.lit))
            ctx.fill(g.round(x - (x < 50 ? 6 : 2), 24, 8, 28, 4), with: .color(c.lit))
        }
        ctx.stroke(g.round(28, 60, 44, 30, 11), with: .color(c.ink), style: g.stroke(4))
        ctx.stroke(g.poly([(28, 70), (72, 70)]), with: .color(c.ink), style: g.stroke(3))
        ctx.fill(g.circle(50, 80, 2.6), with: .color(c.lit))
    }

    static func insights(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        ctx.stroke(g.circle(46, 56, 30), with: .color(c.faint), style: g.stroke(9))
        ctx.stroke(g.arc(46, 56, 30, -.pi / 2, .pi), with: .color(c.lit), style: g.stroke(9))
        // A four-point spark.
        let (x, y, s): (CGFloat, CGFloat, CGFloat) = (80, 18, 13)
        ctx.fill(g.poly([(x, y - s), (x + s * 0.28, y - s * 0.28), (x + s, y), (x + s * 0.28, y + s * 0.28),
                         (x, y + s), (x - s * 0.28, y + s * 0.28), (x - s, y), (x - s * 0.28, y - s * 0.28)], closed: true),
                 with: .color(c.lit))
    }

    static func medal(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        ctx.fill(g.poly([(26, 4), (42, 4), (56, 38), (40, 38)], closed: true), with: .color(c.ink.opacity(0.55)))
        ctx.fill(g.poly([(74, 4), (58, 4), (44, 38), (60, 38)], closed: true), with: .color(c.ink.opacity(0.8)))
        ctx.fill(g.circle(50, 64, 28), with: .color(c.lit))
        ctx.stroke(g.circle(50, 64, 21), with: .color(Color.white.opacity(0.55)), style: g.stroke(2))
        var star: [(CGFloat, CGFloat)] = []
        for i in 0..<10 {
            let a = -CGFloat.pi / 2 + CGFloat(i) * .pi / 5
            let rr: CGFloat = i % 2 == 0 ? 12 : 5
            star.append((50 + rr * cos(a), 65 + rr * sin(a)))
        }
        ctx.fill(g.poly(star, closed: true), with: .color(Color.white.opacity(0.85)))
    }

    static func cube(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        let top = g.poly([(50, 14), (84, 32), (50, 50), (16, 32)], closed: true)
        let left = g.poly([(16, 32), (50, 50), (50, 88), (16, 70)], closed: true)
        let right = g.poly([(50, 50), (84, 32), (84, 70), (50, 88)], closed: true)
        ctx.fill(top, with: .color(c.lit.opacity(0.95)))
        ctx.fill(left, with: .color(c.lit.opacity(0.55)))
        ctx.fill(right, with: .color(c.lit.opacity(0.3)))
        for f in [top, left, right] { ctx.stroke(f, with: .color(c.ink), style: g.stroke(2.5)) }
        ctx.fill(g.circle(50, 32, 5), with: .color(c.ink))
    }

    static func admin(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk, level: Double) {
        ctx.stroke(g.round(10, 16, 80, 68, 7), with: .color(c.ink), style: g.stroke(3))
        ctx.stroke(g.poly([(10, 29), (90, 29)]), with: .color(c.ink), style: g.stroke(2.5))
        ctx.fill(g.circle(18, 22.5, 2), with: .color(c.ink))
        ctx.fill(g.circle(25, 22.5, 2), with: .color(c.ink))
        let cellW: CGFloat = (60 - 2 * 7) / 8
        for (row, f) in [1.0, 0.7, 0.45].enumerated() {
            let lit = Int((8 * min(level * f * 1.4, 1)).rounded())
            let y = 38 + CGFloat(row) * 14
            for col in 0..<8 {
                let x = 20 + CGFloat(col) * (cellW + 2)
                ctx.fill(g.round(x, y, cellW, 8, 1.6), with: .color(col < lit ? c.lit : c.faint))
            }
        }
    }

    static func plug(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        ctx.stroke(g.round(36, 12, 28, 28, 3), with: .color(c.ink), style: g.stroke(4))
        ctx.fill(Path(g.r(42, 20, 6, 7)), with: .color(c.ink))
        ctx.fill(Path(g.r(52, 20, 6, 7)), with: .color(c.ink))
        ctx.fill(g.round(30, 40, 40, 36, 6), with: .color(c.lit))
        ctx.stroke(g.poly([(50, 76), (50, 94)]), with: .color(c.lit), style: g.stroke(6))
    }

    static func micCamera(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        ctx.fill(g.round(20, 10, 24, 42, 12), with: .color(c.lit))
        ctx.stroke(g.arc(32, 36, 19, 0, .pi), with: .color(c.ink), style: g.stroke(4))
        ctx.stroke(g.poly([(32, 55), (32, 72)]), with: .color(c.ink), style: g.stroke(4))
        ctx.stroke(g.poly([(21, 72), (43, 72)]), with: .color(c.ink), style: g.stroke(4))
        ctx.fill(g.round(54, 52, 30, 24, 5), with: .color(c.lit.opacity(0.85)))
        ctx.fill(g.poly([(84, 58), (96, 51), (96, 77), (84, 70)], closed: true), with: .color(c.lit.opacity(0.85)))
        ctx.fill(g.circle(64, 60, 2.6), with: .color(Color.white.opacity(0.8)))
    }

    static func updates(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk) {
        let a0 = -0.3 * CGFloat.pi, a1 = 1.3 * CGFloat.pi
        ctx.stroke(g.arc(50, 52, 34, a0, a1), with: .color(c.ink), style: g.stroke(5))
        let ax = 50 + 34 * cos(a0), ay = 52 + 34 * sin(a0)
        ctx.stroke(g.poly([(ax - 15, ay - 5), (ax, ay), (ax - 3, ay + 15)]), with: .color(c.ink), style: g.stroke(5))
        ctx.stroke(g.poly([(50, 34), (50, 66)]), with: .color(c.lit), style: g.stroke(7))
        ctx.stroke(g.poly([(38, 55), (50, 67), (62, 55)]), with: .color(c.lit), style: g.stroke(7))
    }

    static func thermometer(_ ctx: inout GraphicsContext, _ g: GlyphPen, _ c: GlyphInk, level: Double) {
        ctx.stroke(g.round(40, 8, 20, 62, 10), with: .color(c.ink), style: g.stroke(4))
        ctx.fill(g.circle(50, 77, 16), with: .color(c.lit))
        let top = 60 - 36 * CGFloat(min(max(level, 0.15), 1))
        ctx.fill(g.round(46.5, top, 7, 72 - top, 3.5), with: .color(c.lit))
        for y in [CGFloat(20), 32, 44] {
            ctx.stroke(g.poly([(66, y), (76, y)]), with: .color(c.ink), style: g.stroke(3))
        }
    }
}
