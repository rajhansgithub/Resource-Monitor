import AppKit
import RMCore

extension RGBA {
    var cg: CGColor { CGColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: CGFloat(a) / 255) }
    var ns: NSColor { NSColor(srgbRed: CGFloat(r) / 255, green: CGFloat(g) / 255, blue: CGFloat(b) / 255, alpha: CGFloat(a) / 255) }
    func cg(alpha: CGFloat) -> CGColor { cg.copy(alpha: alpha) ?? cg }

    init(_ c: NSColor) {
        let s = c.usingColorSpace(.sRGB) ?? NSColor(srgbRed: 0.5, green: 0.5, blue: 0.5, alpha: 1)
        self.init(UInt8((s.redComponent * 255).rounded()), UInt8((s.greenComponent * 255).rounded()),
                  UInt8((s.blueComponent * 255).rounded()), UInt8((s.alphaComponent * 255).rounded()))
    }
}

/// Fonts of the Default look: San Francisco for words, SF Mono for numbers.
enum Fonts {
    static func ui(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSFont { .systemFont(ofSize: size, weight: weight) }
    static func mono(_ size: CGFloat, _ weight: NSFont.Weight = .medium) -> NSFont { .monospacedSystemFont(ofSize: size, weight: weight) }
    /// Proportional SF with tabular digits: numbers that line up without looking like code.
    static func digits(_ size: CGFloat, _ weight: NSFont.Weight = .regular) -> NSFont {
        let f = NSFont.systemFont(ofSize: size, weight: weight)
        let d = f.fontDescriptor.addingAttributes([
            .featureSettings: [[NSFontDescriptor.FeatureKey.typeIdentifier: kNumberSpacingType,
                                NSFontDescriptor.FeatureKey.selectorIdentifier: kMonospacedNumbersSelector]],
        ])
        return NSFont(descriptor: d, size: size) ?? f
    }
}

/// Small text cache: the menu bar redraws every second with the same few strings;
/// keep their laid-out lines instead of building attributed strings each time.
final class TextCache {
    private struct Key: Hashable { let s: String; let font: NSFont; let color: RGBA }
    private var lines: [Key: CTLine] = [:]

    func line(_ s: String, _ font: NSFont, _ color: RGBA) -> CTLine {
        let k = Key(s: s, font: font, color: color)
        if let l = lines[k] { return l }
        if lines.count > 512 { lines.removeAll(keepingCapacity: true) }
        let a = NSAttributedString(string: s, attributes: [.font: font, .foregroundColor: color.ns])
        let l = CTLineCreateWithAttributedString(a)
        lines[k] = l
        return l
    }

    func width(_ s: String, _ font: NSFont) -> CGFloat {
        CGFloat(CTLineGetTypographicBounds(line(s, font, RGBA(0, 0, 0)), nil, nil, nil))
    }
}

/// CoreGraphics helpers. Every view in the menu bar and panel draws with these into a
/// flipped context (y down), so layout code reads top to bottom.
struct Painter {
    let g: CGContext
    let text: TextCache

    func fill(_ r: CGRect, _ c: RGBA, radius: CGFloat = 0) {
        g.setFillColor(c.cg)
        if radius > 0 {
            g.addPath(CGPath(roundedRect: r, cornerWidth: radius, cornerHeight: radius, transform: nil))
            g.fillPath()
        } else {
            g.fill(r)
        }
    }

    func stroke(_ r: CGRect, _ c: RGBA, radius: CGFloat = 0, width: CGFloat = 1) {
        g.setStrokeColor(c.cg)
        g.setLineWidth(width)
        g.addPath(CGPath(roundedRect: r.insetBy(dx: width / 2, dy: width / 2), cornerWidth: radius, cornerHeight: radius, transform: nil))
        g.strokePath()
    }

    /// Draws `s` with its baseline at `y`; returns the width.
    @discardableResult
    func text(_ s: String, _ font: NSFont, _ c: RGBA, x: CGFloat, baseline y: CGFloat) -> CGFloat {
        let l = text.line(s, font, c)
        g.saveGState()
        g.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        g.textPosition = CGPoint(x: x, y: y)
        CTLineDraw(l, g)
        g.restoreGState()
        return CGFloat(CTLineGetTypographicBounds(l, nil, nil, nil))
    }

    func textRight(_ s: String, _ font: NSFont, _ c: RGBA, right: CGFloat, baseline y: CGFloat) {
        text(s, font, c, x: right - width(s, font), baseline: y)
    }

    func textCenter(_ s: String, _ font: NSFont, _ c: RGBA, cx: CGFloat, baseline y: CGFloat) {
        text(s, font, c, x: cx - width(s, font) / 2, baseline: y)
    }

    func width(_ s: String, _ font: NSFont) -> CGFloat { text.width(s, font) }

    /// Ring gauge: track, then the value arc from 12 o'clock, round caps.
    func ring(center: CGPoint, radius: CGFloat, thickness: CGFloat, fraction: Double, color: RGBA, track: RGBA) {
        g.setLineWidth(thickness)
        g.setLineCap(.round)
        g.setStrokeColor(track.cg)
        g.addArc(center: center, radius: radius, startAngle: 0, endAngle: .pi * 2, clockwise: false)
        g.strokePath()
        let f = min(max(fraction, 0), 1)
        guard f > 0.002 else { return }
        g.setStrokeColor(color.cg)
        let start = -CGFloat.pi / 2
        g.addArc(center: center, radius: radius, startAngle: start, endAngle: start + .pi * 2 * CGFloat(f), clockwise: false)
        g.strokePath()
    }

    /// Line chart of `values` (oldest first) filling `r`; `max` = top of the scale.
    func spark(_ values: [Float], in r: CGRect, max: Float, color: RGBA, width: CGFloat = 1.5, fill: RGBA? = nil, slots: Int? = nil) {
        guard values.count > 1, max > 0 else { return }
        let n = slots ?? values.count
        let step = r.width / CGFloat(Swift.max(n - 1, 1))
        let x0 = r.maxX - step * CGFloat(values.count - 1)
        let path = CGMutablePath()
        for (i, v) in values.enumerated() {
            let p = CGPoint(x: x0 + step * CGFloat(i), y: r.maxY - CGFloat(Swift.min(v / max, 1)) * r.height)
            i == 0 ? path.move(to: p) : path.addLine(to: p)
        }
        if let fill {
            let area = path.mutableCopy()!
            area.addLine(to: CGPoint(x: r.maxX, y: r.maxY))
            area.addLine(to: CGPoint(x: x0, y: r.maxY))
            area.closeSubpath()
            g.addPath(area)
            g.setFillColor(fill.cg)
            g.fillPath()
        }
        g.addPath(path)
        g.setStrokeColor(color.cg)
        g.setLineWidth(width)
        g.setLineJoin(.round)
        g.setLineCap(.round)
        g.strokePath()
    }
}
