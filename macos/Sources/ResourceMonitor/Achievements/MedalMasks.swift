import AppKit
import CoreText
import RMCore

/// The text engraved on the coin, as 1024 x 1024 alpha masks (row 0 = top): the tier round the front (paint-filled
/// in the shader) and the name, tier and date on the reverse. Port of `ring_mask` / `back_mask` in
/// src/achievements/ui.rs: text is drawn three times as big as it lands into a strip, then sampled along the arc.
enum MedalMasks {
    static let n = 1024
    /// Text drawn this many times as big as it lands, then sampled: smooth edges on the curve.
    private static let tss: Float = 3

    /// The engraving face: DIN Alternate Bold where the Mac has it, else the bold system font.
    private static func font(_ px: CGFloat) -> CTFont {
        if let f = NSFont(name: "DINAlternate-Bold", size: px) { return f as CTFont }
        return NSFont.systemFont(ofSize: px, weight: .bold) as CTFont
    }

    /// One strip of white text: (width, height, coverage), 4 px margin all round, row 0 = top.
    private struct Strip {
        let w: Int
        let h: Int
        let a: [UInt8]
        func at(_ x0: Float, _ y0: Float) -> Float {
            let x = x0 - 0.5, y = y0 - 0.5
            let fx0 = x.rounded(.down), fy0 = y.rounded(.down)
            let fx = x - fx0, fy = y - fy0
            let xi = Int(fx0), yi = Int(fy0)
            func g(_ xx: Int, _ yy: Int) -> Float {
                (xx < 0 || yy < 0 || xx >= w || yy >= h) ? 0 : Float(a[yy * w + xx])
            }
            return (g(xi, yi) * (1 - fx) * (1 - fy) + g(xi + 1, yi) * fx * (1 - fy) + g(xi, yi + 1) * (1 - fx) * fy
                + g(xi + 1, yi + 1) * fx * fy) / 255
        }
    }

    private static func strip(_ s: String, px: Int) -> Strip? {
        let f = font(CGFloat(max(px, 6)))
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: s, attributes: [
            NSAttributedString.Key(kCTFontAttributeName as String): f,
            NSAttributedString.Key(kCTForegroundColorFromContextAttributeName as String): true,
        ]))
        var asc: CGFloat = 0, desc: CGFloat = 0, lead: CGFloat = 0
        let tw = CTLineGetTypographicBounds(line, &asc, &desc, &lead)
        let w = Int(ceil(tw)) + 8, h = Int(ceil(asc + desc)) + 8
        guard w > 8, h > 8 else { return nil }
        var px = [UInt8](repeating: 0, count: w * h)
        let ok: Bool = px.withUnsafeMutableBytes { buf in
            guard let ctx = CGContext(data: buf.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w,
                                      space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return false }
            ctx.setFillColor(gray: 1, alpha: 1)
            ctx.setShouldAntialias(true)
            ctx.setAllowsFontSmoothing(false)
            // CG's origin is the bottom left; memory row 0 is the top. Baseline: 4 px margin + ascent from the top.
            ctx.textPosition = CGPoint(x: 4, y: CGFloat(h) - 4 - asc)
            CTLineDraw(line, ctx)
            return true
        }
        return ok ? Strip(w: w, h: h, a: px) : nil
    }

    /// Text along a circle: `rad` in half-sizes (1 = the edge), `px` the font size in mask pixels. Upright towards
    /// the centre along the top, or along the bottom (`bottom`), left to right, centred.
    private static func arc(_ m: inout [UInt8], _ text: String, rad: Float, px: Float, bottom: Bool) {
        guard let st = strip(text, px: Int((px * tss).rounded())) else { return }
        let half = Float(n) / 2
        let tw = (Float(st.w) - 8) / tss
        let r0 = rad * half
        let span = tw / r0
        let hh = Float(st.h) / tss / 2 + 1
        let a0 = bottom ? Float.pi / 2 + span / 2 : -Float.pi / 2 - span / 2
        let mid = Float(st.h) / 2
        let c = cos(min(span / 2, 1.5))
        let (ya, yb) = bottom ? (Int(half + r0 * c - hh) - 2, n) : (0, Int(half - r0 * c + hh) + 2)
        for y in max(ya, 0)..<min(yb, n) {
            let dy = Float(y) + 0.5 - half
            for x in 0..<n {
                let dx = Float(x) + 0.5 - half
                let rho = (dx * dx + dy * dy).squareRoot()
                if abs(rho - r0) > hh { continue }
                let th = atan2(dy, dx)
                let sa = bottom ? (a0 - th) * r0 : (th - a0) * r0
                let v = bottom ? rho - r0 : r0 - rho
                if sa < -2 || sa > tw + 2 { continue }
                let cv = st.at(4 + sa * tss, mid + v * tss)
                let i = y * n + x
                m[i] = max(m[i], UInt8(min(cv * 255 + 0.5, 255)))
            }
        }
    }

    /// One line centred at (n / 2, `cy`), shrunk to fit `maxW`.
    private static func line(_ m: inout [UInt8], _ text: String, cy: Float, px: Float, maxW: Float) {
        guard var st = strip(text, px: Int((px * tss).rounded())) else { return }
        let tw = (Float(st.w) - 8) / tss
        if tw > maxW && tw > 0, let s2 = strip(text, px: Int((px * tss * maxW / tw).rounded(.down))) { st = s2 }
        let w = Float(st.w) / tss, h = Float(st.h) / tss
        let l = Float(n) / 2 - w / 2, t = cy - h / 2
        for y in max(Int(t.rounded(.down)), 0)..<min(Int((t + h).rounded(.up)), n) {
            for x in max(Int(l.rounded(.down)), 0)..<min(Int((l + w).rounded(.up)), n) {
                let cv = st.at((Float(x) + 0.5 - l) * tss, (Float(y) + 0.5 - t) * tss)
                let i = y * n + x
                m[i] = max(m[i], UInt8(min(cv * 255 + 0.5, 255)))
            }
        }
    }

    /// The front's ring text for a tier, along the bottom at r = .775.
    static func ring(tier: UInt8) -> [UInt8] {
        var m = [UInt8](repeating: 0, count: n * n)
        let name = Achievements.tierNames[Int(min(max(tier, 1), 7)) - 1].uppercased()
        arc(&m, "RESOURCE MONITOR  \u{B7}  \(name) MEDAL", rad: 0.775, px: 32, bottom: true)
        return m
    }

    /// The reverse: the medal's name and tier with the date, the maker round the rim, a ring line.
    static func back(title: String, sub: String) -> [UInt8] {
        var m = [UInt8](repeating: 0, count: n * n)
        line(&m, title, cy: 470, px: title.count > 14 ? 96 : 116, maxW: 600)
        line(&m, sub.uppercased(), cy: 596, px: 60, maxW: 560)
        arc(&m, "RESOURCE MONITOR  \u{B7}  ACHIEVEMENT MEDAL", rad: 0.82, px: 50, bottom: false)
        arc(&m, "EMULSION LABS", rad: 0.82, px: 48, bottom: true)
        let half = Float(n) / 2
        for y in 0..<n {
            let dy = Float(y) + 0.5 - half
            for x in 0..<n {
                let dx = Float(x) + 0.5 - half
                let c = min(max(3.5 - abs((dx * dx + dy * dy).squareRoot() - 330), 0), 1)
                if c > 0 { m[y * n + x] = max(m[y * n + x], UInt8(c * 255)) }
            }
        }
        return m
    }
}
