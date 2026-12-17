import Foundation

// What the add-on panels show (Devices › Add-ons), and the pure judgments behind them: USB link speed
// against what a device can do, microphone and camera use over time, AirPods and Beats battery
// advertisements, and the updates Software Update found. The readers (RMSensors/Devices/Module*.swift)
// hand over raw values; the app maps them through here. Unit-tested (ModulesTests).

// MARK: - USB

public enum USBKind: String, Sendable, Equatable {
    case storage, camera, audio, input, network, hub, wireless, phone, other

    public var word: String {
        switch self {
        case .storage: return "Storage"
        case .camera: return "Camera"
        case .audio: return "Audio"
        case .input: return "Input"
        case .network: return "Network"
        case .hub: return "Hub"
        case .wireless: return "Wireless"
        case .phone: return "Phone"
        case .other: return "Device"
        }
    }
}

public enum USBVerdict: Sendable, Equatable {
    /// At the best speed the device can do.
    case full
    /// A fast device on a slow link.
    case slow
    /// The Mac does not say enough to tell.
    case unknown
}

/// One USB device for the USB panel.
public struct ModuleUSBDevice: Identifiable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var vendor: String?
    public var kind: USBKind
    /// bcdUSB of the device descriptor (0x0200, 0x0210, 0x0320).
    public var bcdUSB: Int?
    /// Link speed now, bits per second.
    public var linkBps: UInt64?
    /// Hubs between it and the Mac (0: straight into the Mac).
    public var depth: Int
    /// The hub it hangs off.
    public var hub: String?

    public init(id: String, name: String, vendor: String? = nil, kind: USBKind, bcdUSB: Int?, linkBps: UInt64?, depth: Int = 0, hub: String? = nil) {
        self.id = id; self.name = name; self.vendor = vendor; self.kind = kind; self.bcdUSB = bcdUSB
        self.linkBps = linkBps; self.depth = depth; self.hub = hub
    }

    /// What the device can do, never below what it runs at.
    public var canBps: UInt64? {
        guard let c = ModuleUSB.supportedBps(bcdUSB: bcdUSB) else { return linkBps }
        return Swift.max(c, linkBps ?? 0)
    }

    public var verdict: USBVerdict { ModuleUSB.verdict(bcdUSB: bcdUSB, linkBps: linkBps, kind: kind) }
}

public enum ModuleUSB {
    /// Link speed from what the registry offers: `UsbLinkSpeed` (bits per second), else "Device Speed"
    /// (0 low, 1 full, 2 high, 3 super, 4 super+, 5 super+ 2x2), else "USBSpeed" (IOUSBHost's own
    /// numbering: 1 full, 2 low, 3 high, 4 super, 5 super+, 6 super+ 2x2).
    public static func linkBps(linkSpeed: UInt64?, deviceSpeed: Int?, hostSpeed: Int?) -> UInt64? {
        if let l = linkSpeed, l > 0 { return l }
        if let d = deviceSpeed {
            switch d {
            case 0: return 1_500_000
            case 1: return 12_000_000
            case 2: return 480_000_000
            case 3: return 5_000_000_000
            case 4: return 10_000_000_000
            case 5: return 20_000_000_000
            default: break
            }
        }
        if let h = hostSpeed {
            switch h {
            case 1: return 12_000_000
            case 2: return 1_500_000
            case 3: return 480_000_000
            case 4: return 5_000_000_000
            case 5: return 10_000_000_000
            case 6: return 20_000_000_000
            default: break
            }
        }
        return nil
    }

    /// The least a device can do from its bcdUSB: USB 3 (0x0300 and up) at least 5 Gb/s, USB 2 480 Mb/s,
    /// USB 1 12 Mb/s. A USB 3.1 / 3.2 device may do more; the descriptor alone does not say.
    public static func supportedBps(bcdUSB: Int?) -> UInt64? {
        guard let b = bcdUSB, b > 0 else { return nil }
        if b >= 0x0300 { return 5_000_000_000 }
        if b >= 0x0200 { return 480_000_000 }
        return 12_000_000
    }

    /// Slow: a USB 3 device on a USB 2 (or slower) link, or a drive that reports 0x0210 (what a USB 3
    /// device says when it fell back to USB 2) at 480 Mb/s or less. Hubs are judged by their devices.
    public static func verdict(bcdUSB: Int?, linkBps: UInt64?, kind: USBKind) -> USBVerdict {
        guard let link = linkBps, link > 0, let bcd = bcdUSB, bcd > 0 else { return .unknown }
        if kind == .hub { return .full }
        if bcd >= 0x0300 && link < 5_000_000_000 { return .slow }
        if kind == .storage && bcd == 0x0210 && link <= 480_000_000 { return .slow }
        return .full
    }

    /// A USB 3.1 / 3.2 device on a 5 Gb/s link may do 10 Gb/s on a faster port (worth a note, not a flag).
    public static func mayBeFaster(bcdUSB: Int?, linkBps: UInt64?) -> Bool {
        guard let b = bcdUSB, let l = linkBps else { return false }
        return b >= 0x0310 && l >= 5_000_000_000 && l < 10_000_000_000
    }

    /// What a device is, from its interface classes (and its own class when it has one) and its name.
    public static func kind(classes: [Int], name: String) -> USBKind {
        let n = name.lowercased()
        if n.contains("iphone") || n.contains("ipad") { return .phone }
        let c = Set(classes)
        if c.contains(9) { return .hub }
        if c.contains(8) { return .storage }
        if c.contains(14) { return .camera }
        if c.contains(1) { return .audio }
        if c.contains(2) || c.contains(10) { return .network }
        if c.contains(224) { return .wireless }
        if c.contains(3) { return .input }
        if c.contains(6) { return .phone }
        if n.contains("hub") { return .hub }
        return .other
    }

    /// Gauge for a link speed: log scale from 1.5 Mb/s to 20 Gb/s.
    public static func fraction(_ bps: UInt64?) -> Double {
        guard let b = bps, b > 0 else { return 0 }
        let v = log10(Double(b) / 1_500_000) / log10(20_000_000_000.0 / 1_500_000)
        return Swift.min(Swift.max(v, 0.04), 1)
    }

    /// Slow devices first, then by name.
    public static func sorted(_ list: [ModuleUSBDevice]) -> [ModuleUSBDevice] {
        list.sorted { a, b in
            let sa = a.verdict == .slow, sb = b.verdict == .slow
            if sa != sb { return sa }
            return a.name.localizedStandardCompare(b.name) == .orderedAscending
        }
    }
}

// MARK: - microphone and camera

public enum AVKind: String, Sendable, Equatable {
    case microphone, camera
    public var word: String { self == .microphone ? "Microphone" : "Camera" }
}

/// A microphone or camera as read now.
public struct AVDevice: Identifiable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var kind: AVKind
    public var running: Bool
    /// Apps running input on it (microphone, macOS 14.2+), by name.
    public var apps: [String]

    public init(id: String, name: String, kind: AVKind, running: Bool, apps: [String] = []) {
        self.id = id; self.name = name; self.kind = kind; self.running = running; self.apps = apps
    }
}

/// One stretch of a device in use.
public struct AVUse: Identifiable, Equatable, Sendable {
    public var device: String
    public var name: String
    public var kind: AVKind
    public var apps: [String]
    public var start: Date
    public var stop: Date?
    /// Already running when first seen: the start is when the app noticed.
    public var approximate: Bool
    public var id: String { "\(device)-\(start.timeIntervalSince1970)" }
    public var now: Bool { stop == nil }

    public init(device: String, name: String, kind: AVKind, apps: [String] = [], start: Date, stop: Date? = nil, approximate: Bool = false) {
        self.device = device; self.name = name; self.kind = kind; self.apps = apps; self.start = start; self.stop = stop
        self.approximate = approximate
    }
}

/// Uses of the microphones and cameras, built from what the readers see over time: a device that starts
/// running opens a use, one that stops (or goes away) closes it. Newest last; the oldest closed ones drop.
public struct AVLog: Equatable, Sendable {
    public private(set) var uses: [AVUse] = []
    private var fed = false
    public static let keep = 24

    public init() {}

    public init(uses: [AVUse]) {
        self.uses = uses
        fed = true
    }

    public mutating func feed(_ devices: [AVDevice], now: Date) {
        let running = Dictionary(devices.filter(\.running).map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        for i in uses.indices where uses[i].stop == nil {
            if let d = running[uses[i].device] {
                for a in d.apps where !uses[i].apps.contains(a) { uses[i].apps.append(a) }
            } else {
                uses[i].stop = now
            }
        }
        let open = Set(uses.filter(\.now).map(\.device))
        for d in devices where d.running && !open.contains(d.id) {
            uses.append(AVUse(device: d.id, name: d.name, kind: d.kind, apps: d.apps, start: now, approximate: !fed))
        }
        fed = true
        if uses.count > AVLog.keep {
            var drop = uses.count - AVLog.keep
            uses.removeAll { u in
                guard drop > 0, !u.now else { return false }
                drop -= 1
                return true
            }
        }
    }

    /// In use now, of one kind.
    public func open(_ kind: AVKind) -> [AVUse] { uses.filter { $0.now && $0.kind == kind } }

    /// The last finished use of one kind.
    public func last(_ kind: AVKind) -> AVUse? {
        uses.filter { !$0.now && $0.kind == kind }.max { ($0.stop ?? $0.start) < ($1.stop ?? $1.start) }
    }

    /// Newest first: in use now, then by when they stopped.
    public func recent(_ limit: Int = 6) -> [AVUse] {
        let sorted = uses.sorted { a, b in
            if a.now != b.now { return a.now }
            return (a.stop ?? a.start) > (b.stop ?? b.start)
        }
        return Array(sorted.prefix(limit))
    }

    /// "Zoom", "Zoom and Teams", "Zoom and 2 more".
    public static func names(_ apps: [String]) -> String {
        var seen: [String] = []
        for a in apps where !seen.contains(a) { seen.append(a) }
        switch seen.count {
        case 0: return ""
        case 1: return seen[0]
        case 2: return "\(seen[0]) and \(seen[1])"
        default: return "\(seen[0]) and \(seen.count - 1) more"
        }
    }

    /// "45 s", "12 min", "3 h", "2 d".
    public static func span(_ seconds: TimeInterval) -> String {
        let s = Int(Swift.max(seconds, 0))
        if s < 60 { return "\(s) s" }
        if s < 3600 { return "\(s / 60) min" }
        if s < 48 * 3600 { return "\(s / 3600) h" }
        return "\(s / 86400) d"
    }

    /// "12:04" (minutes:seconds) under an hour, "1 h 05" after.
    public static func clock(_ seconds: TimeInterval) -> String {
        let s = Int(Swift.max(seconds, 0))
        if s < 3600 { return String(format: "%d:%02d", s / 60, s % 60) }
        return String(format: "%d h %02d", s / 3600, (s % 3600) / 60)
    }
}

// MARK: - earbuds

/// AirPods or Beats levels, from macOS (connected) or a Bluetooth LE advertisement (nearby).
public struct PodsReading: Identifiable, Equatable, Sendable {
    public enum Source: String, Sendable, Equatable { case connected, nearby }

    public var id: String
    public var name: String
    public var left: Int?
    public var right: Int?
    public var caseLevel: Int?
    /// One battery (AirPods Max, over-ear Beats).
    public var single: Int?
    public var chargingLeft = false
    public var chargingRight = false
    public var chargingCase = false
    public var source: Source
    public var rssi: Int?

    public init(id: String, name: String, left: Int? = nil, right: Int? = nil, caseLevel: Int? = nil, single: Int? = nil,
                source: Source, rssi: Int? = nil) {
        self.id = id; self.name = name; self.left = left; self.right = right; self.caseLevel = caseLevel; self.single = single
        self.source = source; self.rssi = rssi
    }

    /// The lowest bud (or the one battery).
    public var lowest: Int? {
        let v = [left, right, single].compactMap { $0 }
        return v.min()
    }

    public var hasLevels: Bool { left != nil || right != nil || caseLevel != nil || single != nil }
}

/// Apple's "proximity pairing" Bluetooth LE advertisement, sent by AirPods and Beats: model, left / right /
/// case battery in tens of percent, and charging bits. Layout as CoreBluetooth hands it over (company ID
/// 0x004C first): 4C 00 | 07 (type) | 19 (length) | 01 | model (2) | status | buds | charge+case | lid ...
public enum ProximityPairing {
    public struct Advert: Equatable, Sendable {
        public var model: UInt16
        public var left: Int?
        public var right: Int?
        public var caseLevel: Int?
        public var chargingLeft: Bool
        public var chargingRight: Bool
        public var chargingCase: Bool
        public var name: String { ProximityPairing.modelName(model) }
        public var single: Bool { ProximityPairing.singleBattery.contains(model) }
    }

    /// Models with one battery (over-ear).
    static let singleBattery: Set<UInt16> = [0x0A20, 0x1F20, 0x0620, 0x0920, 0x0C20, 0x1720]

    public static func modelName(_ m: UInt16) -> String {
        switch m {
        case 0x0220: return "AirPods"
        case 0x0F20: return "AirPods (2nd generation)"
        case 0x1320: return "AirPods (3rd generation)"
        case 0x0E20: return "AirPods Pro"
        case 0x1420: return "AirPods Pro 2"
        case 0x2420: return "AirPods Pro 2 (USB-C)"
        case 0x0A20: return "AirPods Max"
        case 0x1F20: return "AirPods Max (USB-C)"
        case 0x0320: return "Powerbeats3"
        case 0x0B20: return "Powerbeats Pro"
        case 0x0C20: return "Beats Solo Pro"
        case 0x1120: return "Beats Studio Buds"
        case 0x1620: return "Beats Studio Buds +"
        case 0x1020: return "Beats Flex"
        case 0x0520: return "BeatsX"
        case 0x0620: return "Beats Solo3"
        case 0x0920: return "Beats Studio3"
        case 0x1720: return "Beats Studio Pro"
        case 0x1220: return "Beats Fit Pro"
        default: return "AirPods or Beats"
        }
    }

    /// A nibble 0...10 is tens of percent; 15 (and anything else) means not reported.
    static func level(_ nibble: UInt8) -> Int? {
        nibble <= 10 ? Int(nibble) * 10 : nil
    }

    public static func parse(_ b: [UInt8]) -> Advert? {
        guard b.count >= 11, b[0] == 0x4C, b[1] == 0x00, b[2] == 0x07, b[3] >= 9 else { return nil }
        let model = UInt16(b[5]) << 8 | UInt16(b[6])
        // Which bud is "first" flips with the one that sends (status bit 5).
        let flip = (b[7] >> 4) & 0x02 == 0
        let hi = b[8] >> 4, lo = b[8] & 0x0F
        let charge = b[9] >> 4
        var a = Advert(model: model,
                       left: level(flip ? hi : lo), right: level(flip ? lo : hi), caseLevel: level(b[9] & 0x0F),
                       chargingLeft: charge & (flip ? 0x02 : 0x01) != 0,
                       chargingRight: charge & (flip ? 0x01 : 0x02) != 0,
                       chargingCase: charge & 0x04 != 0)
        if a.left == nil && a.right == nil && a.caseLevel == nil { return nil }
        if a.single {
            a.left = a.left ?? a.right
            a.right = nil
            a.caseLevel = nil
            a.chargingRight = false
            a.chargingCase = false
        }
        return a
    }

    /// A nearby reading from an advertisement.
    public static func reading(id: String, _ a: Advert, rssi: Int?) -> PodsReading {
        var r = PodsReading(id: id, name: a.name, source: .nearby, rssi: rssi)
        if a.single {
            r.single = a.left
            r.chargingLeft = a.chargingLeft
        } else {
            r.left = a.left
            r.right = a.right
            r.caseLevel = a.caseLevel
            r.chargingLeft = a.chargingLeft
            r.chargingRight = a.chargingRight
            r.chargingCase = a.chargingCase
        }
        return r
    }

    /// A connected device from the batteries macOS lists (labels "Left", "Right", "Case" or ""), when it is
    /// AirPods or Beats (by name, or because it has buds).
    public static func connected(id: String, name: String, batteries: [(label: String, percent: Int)]) -> PodsReading? {
        let n = name.lowercased()
        let buds = batteries.contains { $0.label == "Left" || $0.label == "Right" }
        guard buds || n.contains("airpods") || n.contains("beats") else { return nil }
        var r = PodsReading(id: id, name: name, source: .connected)
        for b in batteries {
            switch b.label {
            case "Left": r.left = b.percent
            case "Right": r.right = b.percent
            case "Case": r.caseLevel = b.percent
            default: r.single = b.percent
            }
        }
        return r
    }

    /// Connected first, then nearby. A nearby advertisement of the same family as a connected pair with
    /// levels within 10 points is that pair: it adds the case and charging, and is not listed twice.
    /// The rest of nearby, strongest signal first.
    public static func merge(connected: [PodsReading], nearby: [PodsReading]) -> [PodsReading] {
        var out = connected
        var rest: [PodsReading] = []
        for n in nearby {
            let family = n.name.lowercased().replacingOccurrences(of: " (usb-c)", with: "")
            if let i = out.firstIndex(where: { c in
                let cn = c.name.lowercased()
                let sameFamily = cn.contains(family) || family.split(separator: " ").prefix(2).allSatisfy { cn.contains($0) }
                return sameFamily && close(c.left, n.left) && close(c.right, n.right) && close(c.single, n.single)
            }) {
                if out[i].caseLevel == nil { out[i].caseLevel = n.caseLevel }
                out[i].chargingLeft = out[i].chargingLeft || n.chargingLeft
                out[i].chargingRight = out[i].chargingRight || n.chargingRight
                out[i].chargingCase = out[i].chargingCase || n.chargingCase
                if out[i].left == nil { out[i].left = n.left }
                if out[i].right == nil { out[i].right = n.right }
            } else {
                rest.append(n)
            }
        }
        rest.sort { ($0.rssi ?? -200) > ($1.rssi ?? -200) }
        return out + rest
    }

    private static func close(_ a: Int?, _ b: Int?) -> Bool {
        guard let a, let b else { return true }
        return abs(a - b) <= 10
    }
}

// MARK: - updates

/// One update Software Update offers.
public struct UpdateItem: Identifiable, Equatable, Sendable {
    public var title: String
    public var version: String?
    public var bytes: UInt64?
    /// Installs with a restart (from `softwareupdate -l`; a macOS update always does).
    public var restart: Bool?
    public var recommended: Bool?
    public var id: String { "\(title)-\(version ?? "")" }

    public init(title: String, version: String? = nil, bytes: UInt64? = nil, restart: Bool? = nil, recommended: Bool? = nil) {
        self.title = title; self.version = version; self.bytes = bytes; self.restart = restart; self.recommended = recommended
    }

    /// Needs a restart: said so, or a macOS update.
    public var needsRestart: Bool { restart ?? title.lowercased().hasPrefix("macos") }
}

/// What Software Update knows.
public struct UpdatesInfo: Equatable, Sendable {
    /// Waiting updates (nil: macOS has not said).
    public var count: Int?
    public var items: [UpdateItem] = []
    /// macOS's own last check.
    public var lastCheck: Date?
    public var automaticCheck: Bool?
    public var automaticDownload: Bool?
    /// From "Check now" (`softwareupdate -l`) rather than the settings file.
    public var checked: Date?

    public init(count: Int? = nil, items: [UpdateItem] = [], lastCheck: Date? = nil, automaticCheck: Bool? = nil,
                automaticDownload: Bool? = nil, checked: Date? = nil) {
        self.count = count; self.items = items; self.lastCheck = lastCheck; self.automaticCheck = automaticCheck
        self.automaticDownload = automaticDownload; self.checked = checked
    }

    public var waiting: Int { Swift.max(count ?? 0, items.count) }
    public var needsRestart: Bool { items.contains { $0.needsRestart } }
}

public enum SoftwareUpdates {
    /// /Library/Preferences/com.apple.SoftwareUpdate.plist: RecommendedUpdates ("Display Name",
    /// "Display Version"), LastRecommendedUpdatesAvailable, LastSuccessfulDate, AutomaticCheckEnabled,
    /// AutomaticDownload.
    public static func parse(plist data: Data) -> UpdatesInfo? {
        guard let root = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any] else { return nil }
        return parse(root)
    }

    public static func parse(_ root: [String: Any]) -> UpdatesInfo {
        var u = UpdatesInfo()
        u.count = (root["LastRecommendedUpdatesAvailable"] as? NSNumber)?.intValue ?? (root["LastUpdatesAvailable"] as? NSNumber)?.intValue
        for r in root["RecommendedUpdates"] as? [[String: Any]] ?? [] {
            let title = (r["Display Name"] as? String) ?? (r["Identifier"] as? String) ?? "Update"
            var item = UpdateItem(title: title, version: r["Display Version"] as? String)
            if (r["MobileSoftwareUpdate"] as? NSNumber)?.boolValue == true { item.restart = true }
            u.items.append(item)
        }
        u.lastCheck = (root["LastSuccessfulDate"] as? Date) ?? (root["LastFullSuccessfulDate"] as? Date)
        u.automaticCheck = (root["AutomaticCheckEnabled"] as? NSNumber)?.boolValue
        u.automaticDownload = (root["AutomaticDownload"] as? NSNumber)?.boolValue
        return u
    }

    /// `softwareupdate -l` output: "* Label: …" then "Title: macOS Sequoia 15.2, Version: 15.2,
    /// Size: 3080640KiB, Recommended: YES, Action: restart,". "No new software available." is an empty list.
    public static func parse(list text: String) -> [UpdateItem] {
        var out: [UpdateItem] = []
        for raw in text.components(separatedBy: .newlines) {
            let line = raw.trimmingCharacters(in: .whitespaces)
            guard line.hasPrefix("Title: ") else { continue }
            var fields: [(String, String)] = []
            for part in line.components(separatedBy: ", ") {
                let p = part.trimmingCharacters(in: CharacterSet(charactersIn: ", "))
                if let r = p.range(of: ": "), ["Title", "Version", "Size", "Recommended", "Action"].contains(String(p[..<r.lowerBound])) {
                    fields.append((String(p[..<r.lowerBound]), String(p[r.upperBound...])))
                } else if !p.isEmpty, let lastIndex = fields.indices.last {
                    // A comma inside a title.
                    fields[lastIndex].1 += ", " + p
                }
            }
            var item = UpdateItem(title: "Update", restart: false)
            for (k, v) in fields {
                switch k {
                case "Title": item.title = v
                case "Version": item.version = v
                case "Size": item.bytes = size(v)
                case "Recommended": item.recommended = v.uppercased().hasPrefix("YES")
                case "Action": item.restart = v.lowercased().contains("restart") || v.lowercased().contains("shut down")
                default: break
                }
            }
            out.append(item)
        }
        return out
    }

    /// "3080640KiB" / "3080640K" / "1.2G" to bytes.
    static func size(_ s: String) -> UInt64? {
        let t = s.trimmingCharacters(in: .whitespaces)
        let digits = t.prefix { $0.isNumber || $0 == "." }
        guard let v = Double(digits) else { return nil }
        let unit = t.dropFirst(digits.count).uppercased()
        let mult: Double
        if unit.hasPrefix("G") { mult = 1_073_741_824 } else if unit.hasPrefix("M") { mult = 1_048_576 } else if unit.hasPrefix("K") { mult = 1024 } else { mult = 1 }
        return UInt64(v * mult)
    }
}
