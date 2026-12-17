import Foundation

/// Words and numbers for the device pages. Pure, unit-tested, no locale surprises.
public enum DevFmt {
    @inline(__always)
    static func fixed(_ v: Double, _ digits: Int) -> String {
        String(format: "%.\(digits)f", locale: nil, v)
    }

    /// One decimal when it matters, none when it is whole: 2.5 -> "2.5", 10.0 -> "10", 0.25 -> "0.25".
    static func trim(_ v: Double) -> String {
        if v >= 100 { return fixed(v, 0) }
        let r1 = (v * 10).rounded() / 10
        if abs(r1 - r1.rounded()) < 0.001 { return fixed(r1, 0) }
        if v >= 1 { return fixed(r1, 1) }
        return fixed(v, 2)
    }

    /// Refresh rate, rounded the way System Settings names it: 59.94 -> "60 Hz", 47.95 -> "48 Hz".
    public static func hz(_ v: Double) -> String { "\(fixed(v.rounded(), 0)) Hz" }

    /// Link speed in bits per second: "480 Mb/s", "1 Gb/s", "2.5 Gb/s", "866 Mb/s".
    public static func bitrate(_ bps: UInt64) -> String {
        let v = Double(bps)
        if v >= 1e9 { return "\(trim(v / 1e9)) Gb/s" }
        if v >= 1e6 { return "\(trim(v / 1e6)) Mb/s" }
        if v >= 1e3 { return "\(trim(v / 1e3)) Kb/s" }
        return "\(bps) b/s"
    }

    /// Wi-Fi transmit rate (Mbit/s from CoreWLAN): 1200.9 -> "1.2 Gb/s", 866 -> "866 Mb/s".
    public static func mbps(_ v: Double) -> String { bitrate(UInt64(max(v, 0) * 1e6)) }

    /// USB generation from the link speed: "USB 1", "USB 2", "USB 3 (5 Gb/s)", "USB 3 (10 Gb/s)", "USB4".
    public static func usbName(linkBps: UInt64) -> String {
        switch linkBps {
        case 0..<13_000_000: return "USB 1"
        case 13_000_000..<1_000_000_000: return "USB 2"
        case 1_000_000_000..<30_000_000_000: return "USB 3 (\(bitrate(linkBps)))"
        default: return "USB4"
        }
    }

    /// Drive and volume sizes in decimal units, the way Finder and the box show them:
    /// 500_277_790_720 -> "500 GB", 2_000_398_934_016 -> "2 TB", 994_662_584_320 -> "995 GB".
    public static func capacity(_ bytes: UInt64) -> String {
        decimal(Double(bytes))
    }

    /// Decimal byte counts: 18_400_000_000_000 -> "18.4 TB", 512_000 -> "512 KB".
    public static func decimal(_ bytes: Double) -> String {
        let units = ["B", "KB", "MB", "GB", "TB", "PB", "EB"]
        var v = max(bytes, 0)
        var i = 0
        while v >= 999.5 && i < units.count - 1 {
            v /= 1000
            i += 1
        }
        if i == 0 { return "\(fixed(v, 0)) B" }
        if v >= 100 { return "\(fixed(v, 0)) \(units[i])" }
        let r1 = (v * 10).rounded() / 10
        if abs(r1 - r1.rounded()) < 0.001 { return "\(fixed(r1, 0)) \(units[i])" }
        return "\(fixed(r1, 1)) \(units[i])"
    }

    /// "4.2 W", "12 W", "0.35 W".
    public static func watts(_ w: Double) -> String {
        let a = abs(w)
        if a >= 10 { return "\(fixed(a, 0)) W" }
        if a >= 1 { return "\(fixed(a, 1)) W" }
        return "\(fixed(a, 2)) W"
    }

    /// "45 min", "1 h 5 min", "3 h".
    public static func minutes(_ m: Int) -> String {
        let m = max(m, 0)
        if m < 60 { return "\(m) min" }
        let h = m / 60, r = m % 60
        return r == 0 ? "\(h) h" : "\(h) h \(r) min"
    }

    /// Signal and noise levels: "−58 dBm" (true minus sign).
    public static func dBm(_ v: Int) -> String {
        v < 0 ? "\u{2212}\(-v) dBm" : "\(v) dBm"
    }

    /// Grouped whole numbers: 1840 -> "1,840".
    public static func count(_ v: Double) -> String {
        let n = Int64(max(v, 0).rounded())
        let digits = String(n)
        var out = ""
        for (i, ch) in digits.enumerated() {
            if i > 0 && (digits.count - i) % 3 == 0 { out.append(",") }
            out.append(ch)
        }
        return out
    }

    /// Screen diagonal in inches from its size in millimetres, nil when the display does not say.
    public static func diagonalInches(widthMM: Double, heightMM: Double) -> Double? {
        guard widthMM > 20, heightMM > 20 else { return nil }
        return (widthMM * widthMM + heightMM * heightMM).squareRoot() / 25.4
    }

    /// "14.2-inch".
    public static func inches(_ v: Double) -> String { "\(fixed(v, 1))-inch" }
}

/// Plain words for Wi-Fi readings (CoreWLAN raw values, so this stays testable without CoreWLAN).
public enum WiFiWords {
    /// 0...4 bars from the signal strength in dBm (0 = not associated -> 0 bars).
    public static func bars(rssi: Int) -> Int {
        guard rssi < 0 else { return 0 }
        if rssi >= -55 { return 4 }
        if rssi >= -67 { return 3 }
        if rssi >= -75 { return 2 }
        if rssi >= -85 { return 1 }
        return 0
    }

    public static func quality(rssi: Int) -> String {
        switch bars(rssi: rssi) {
        case 4: return "Excellent"
        case 3: return "Good"
        case 2: return "Fair"
        case 1: return "Weak"
        default: return "Very weak"
        }
    }

    /// Band in GHz from CWChannelBand (1 = 2.4, 2 = 5, 3 = 6), else from the channel number.
    public static func bandGHz(bandCode: Int?, channel: Int?) -> Int? {
        switch bandCode {
        case 1: return 2
        case 2: return 5
        case 3: return 6
        default: break
        }
        guard let c = channel, c > 0 else { return nil }
        if c <= 14 { return 2 }
        if c >= 32 && c <= 177 { return 5 }
        return nil
    }

    public static func bandName(_ ghz: Int) -> String { ghz == 2 ? "2.4 GHz" : "\(ghz) GHz" }

    /// CWChannelWidth raw value -> MHz.
    public static func widthMHz(_ raw: Int) -> Int? {
        switch raw {
        case 1: return 20
        case 2: return 40
        case 3: return 80
        case 4: return 160
        case 5: return 320
        default: return nil
        }
    }

    /// CWPHYMode raw value -> "Wi-Fi 6 (802.11ax)".
    public static func phy(_ raw: Int) -> String? {
        switch raw {
        case 1: return "802.11a"
        case 2: return "802.11b"
        case 3: return "802.11g"
        case 4: return "Wi-Fi 4 (802.11n)"
        case 5: return "Wi-Fi 5 (802.11ac)"
        case 6: return "Wi-Fi 6 (802.11ax)"
        case 7: return "Wi-Fi 7 (802.11be)"
        default: return nil
        }
    }

    /// CWSecurity raw value -> "WPA3 Personal".
    public static func security(_ raw: Int) -> String? {
        switch raw {
        case 0: return "None"
        case 1: return "WEP"
        case 2: return "WPA Personal"
        case 3: return "WPA/WPA2 Personal"
        case 4: return "WPA2 Personal"
        case 5: return "Personal"
        case 6: return "Dynamic WEP"
        case 7: return "WPA Enterprise"
        case 8: return "WPA/WPA2 Enterprise"
        case 9: return "WPA2 Enterprise"
        case 10: return "Enterprise"
        case 11: return "WPA3 Personal"
        case 12: return "WPA3 Enterprise"
        case 13: return "WPA2/WPA3 Personal"
        case 14: return "Enhanced Open"
        case 15: return "Enhanced Open (transition)"
        default: return nil
        }
    }
}

/// What charger Apple puts in the box, so "too weak" means something.
public enum ChargerGuide {
    /// Watts of the charger Apple ships with this Mac, from its marketing name ("MacBook Pro (16-inch,
    /// Nov 2023)") or model identifier ("MacBookAir10,1") and the chip name ("Apple M3 Pro").
    /// nil for desktops and models it cannot tell.
    public static func typicalWatts(product: String, chip: String) -> Int? {
        let p = product.lowercased()
        let c = chip.lowercased()
        let bigChip = c.contains(" pro") || c.contains(" max")
        if p.contains("macbook air") || p.hasPrefix("macbookair") {
            return p.contains("15-inch") ? 35 : 30
        }
        if p.contains("macbook pro") || p.hasPrefix("macbookpro") {
            if p.contains("16-inch") { return 140 }
            if p.contains("14-inch") { return bigChip ? 96 : 70 }
            if p.contains("13-inch") { return 61 }
            return nil
        }
        if p.hasPrefix("macbook") { return 30 }
        return nil
    }

    /// Below this share of the usual charger the Mac charges slowly and may drain under load.
    public static let weakShare = 0.6
}

/// Battery condition in the words System Settings uses.
public enum BatteryWords {
    /// "Normal", "Service recommended", or nil when the Mac does not say.
    /// `health`: IOPowerSources "BatteryHealth" ("Good", "Fair", "Poor"); `condition`: "BatteryHealthCondition"
    /// ("Check Battery", "Permanent Battery Failure", ...); `maxCapacity`: % of design.
    public static func condition(health: String?, condition: String?, maxCapacity: Double?) -> String? {
        if let c = condition?.trimmingCharacters(in: .whitespaces), !c.isEmpty { return "Service recommended" }
        if let h = health?.lowercased() {
            if h == "good" { return "Normal" }
            if h == "fair" || h == "poor" || h.contains("check") { return "Service recommended" }
        }
        if let m = maxCapacity { return m >= 80 ? "Normal" : "Service recommended" }
        return nil
    }
}
