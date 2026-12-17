import Foundation

/// How network speeds are written. Same keys as the Windows app's `speed_unit`.
public enum SpeedUnit: String, CaseIterable, Codable, Sendable {
    case autoBytes = "auto"
    case autoBits = "autobits"
    case kBs = "KB/s"
    case mBs = "MB/s"
    case kbps = "Kbps"
    case mbps = "Mbps"

    public var label: String {
        switch self {
        case .autoBytes: return "Auto (B/s, KB/s, MB/s)"
        case .autoBits: return "Auto (bps, Kbps, Mbps)"
        case .kBs: return "KB/s"
        case .mBs: return "MB/s"
        case .kbps: return "Kbps"
        case .mbps: return "Mbps"
        }
    }

    public init?(key: String) {
        guard let u = SpeedUnit.allCases.first(where: { $0.rawValue.caseInsensitiveCompare(key) == .orderedSame }) else { return nil }
        self = u
    }
}

/// Number formatting shared by every surface. Three significant digits so widths stay
/// steady: 1.23 / 12.3 / 123. Fixed POSIX formatting (no locale surprises in the menu bar).
public enum Fmt {
    @inline(__always)
    static func fixed(_ v: Double, _ digits: Int) -> String {
        String(format: "%.\(digits)f", locale: nil, v)
    }

    /// 3 significant digits: 1.23 / 12.3 / 123.
    public static func sig3(_ v: Double) -> String {
        if v < 9.995 { return fixed(v, 2) }
        if v < 99.95 { return fixed(v, 1) }
        return fixed(v, 0)
    }

    public static func speed(_ bytesPerSec: Double, _ unit: SpeedUnit) -> String {
        let b = max(0, bytesPerSec)
        switch unit {
        case .kBs: return "\(sig3(b / 1024)) KB/s"
        case .mBs: return "\(sig3(b / 1_048_576)) MB/s"
        case .kbps: return "\(sig3(b * 8 / 1e3)) Kbps"
        case .mbps: return "\(sig3(b * 8 / 1e6)) Mbps"
        case .autoBytes:
            if b < 999.5 { return "\(fixed(b, 0)) B/s" }
            if b < 999.5 * 1024 { return "\(sig3(b / 1024)) KB/s" }
            if b < 999.5 * 1_048_576 { return "\(sig3(b / 1_048_576)) MB/s" }
            return "\(sig3(b / 1_073_741_824)) GB/s"
        case .autoBits:
            let bits = b * 8
            if bits < 999.5 { return "\(fixed(bits, 0)) bps" }
            if bits < 999.5e3 { return "\(sig3(bits / 1e3)) Kbps" }
            if bits < 999.5e6 { return "\(sig3(bits / 1e6)) Mbps" }
            return "\(sig3(bits / 1e9)) Gbps"
        }
    }

    /// Disk rates: always bytes.
    public static func rate(_ bytesPerSec: Double) -> String { speed(bytesPerSec, .autoBytes) }

    public static func bytes(_ n: UInt64) -> String {
        let units = ["B", "KB", "MB", "GB", "TB", "PB"]
        var v = Double(n)
        var i = 0
        while v >= 999.5 && i < units.count - 1 {
            v /= 1024
            i += 1
        }
        return i == 0 ? "\(n) B" : "\(sig3(v)) \(units[i])"
    }

    public static func duration(_ secs: UInt64) -> String {
        let d = secs / 86400, h = (secs / 3600) % 24, m = (secs / 60) % 60
        if d > 0 { return "\(d)d \(h)h" }
        if h > 0 { return "\(h)h \(m)m" }
        return "\(m)m"
    }

    /// "30 seconds", "a minute", "5 minutes", "an hour", "2 hours".
    public static func spoken(seconds s: Int) -> String {
        if s < 60 { return s == 1 ? "a second" : "\(s) seconds" }
        if s < 3600 { let m = s / 60; return m == 1 ? "a minute" : "\(m) minutes" }
        let h = s / 3600
        return h == 1 ? "an hour" : "\(h) hours"
    }

    public static func percent(_ v: Double) -> String { "\(fixed(min(max(v, 0), 999), 0))%" }

    public static func temperature(_ c: Double) -> String { "\(fixed(c, 0))°C" }
}
