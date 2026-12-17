import Foundation

/// Straight-alpha sRGB colour, independent of AppKit so the logic stays testable.
public struct RGBA: Hashable, Codable, Sendable {
    public var r: UInt8, g: UInt8, b: UInt8, a: UInt8
    public init(_ r: UInt8, _ g: UInt8, _ b: UInt8, _ a: UInt8 = 255) {
        self.r = r; self.g = g; self.b = b; self.a = a
    }
    public init(hex: UInt32, alpha: UInt8 = 255) {
        self.init(UInt8((hex >> 16) & 0xFF), UInt8((hex >> 8) & 0xFF), UInt8(hex & 0xFF), alpha)
    }
    public var hex: UInt32 { UInt32(r) << 16 | UInt32(g) << 8 | UInt32(b) }
    public var hexString: String { String(format: "#%06X", hex) }
    public init?(hexString s: String) {
        var t = s.trimmingCharacters(in: .whitespaces)
        if t.hasPrefix("#") { t.removeFirst() }
        guard t.count == 6, let v = UInt32(t, radix: 16) else { return nil }
        self.init(hex: v)
    }

    public func with(alpha: UInt8) -> RGBA { RGBA(r, g, b, alpha) }

    /// Linear mix toward `o` by t (0...1).
    public func mix(_ o: RGBA, _ t: Double) -> RGBA {
        let t = min(max(t, 0), 1)
        func f(_ a: UInt8, _ b: UInt8) -> UInt8 { UInt8((Double(a) + (Double(b) - Double(a)) * t).rounded()) }
        return RGBA(f(r, o.r), f(g, o.g), f(b, o.b), f(a, o.a))
    }

    /// WCAG relative luminance.
    public var luminance: Double {
        func ch(_ v: UInt8) -> Double {
            let c = Double(v) / 255
            return c <= 0.03928 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
    }

    public static func contrast(_ a: RGBA, _ b: RGBA) -> Double {
        let (x, y) = (a.luminance, b.luminance)
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    public static let warn = RGBA(255, 183, 77)
    public static let crit = RGBA(255, 82, 82)
    static let muted = RGBA(140, 140, 140)
}

/// The usage colour ramp of the Windows app: muted when idle, full colour as load rises,
/// amber at `warn`, red at `crit`.
public enum Heat {
    public static func mark(_ base: RGBA, pct: Double, warn: Double, crit: Double) -> RGBA {
        let lo = max(warn - 25, 1)
        if pct <= lo { return base.mix(RGBA.muted, 0.45 * (1 - pct / lo)) }
        if pct <= warn { return base.mix(.warn, (pct - lo) / max(warn - lo, 1)) }
        if pct <= crit { return RGBA.warn.mix(.crit, (pct - warn) / max(crit - warn, 1)) }
        return .crit
    }

    /// Text stays its normal colour until busy, then warms through `warnInk` and `critInk`.
    public static func ink(_ base: RGBA, pct: Double, warn: Double, crit: Double, warnInk: RGBA, critInk: RGBA) -> RGBA {
        let lo = max(warn - 25, 1)
        if pct <= lo { return base }
        if pct <= warn { return base.mix(warnInk, (pct - lo) / max(warn - lo, 1)) }
        if pct <= crit { return warnInk.mix(critInk, (pct - warn) / max(crit - warn, 1)) }
        return critInk
    }

    /// 0 normal, 1 warn, 2 critical.
    public static func level(_ pct: Double, warn: Double, crit: Double) -> Int {
        pct >= crit ? 2 : (pct >= warn ? 1 : 0)
    }
}
