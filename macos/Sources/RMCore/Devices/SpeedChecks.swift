import Foundation

// "Is my hardware running at full speed?" in plain words. The Full speed page turns facts the
// device readers found into one verdict per part. Pure: facts in, checks out, unit-tested.
//
// A missing fact is never a problem: a part the Mac does not report on is `.unknown`, not `.slow`.

/// How a part is doing, worst first (the page lists slowed parts first).
public enum CheckState: Int, Sendable, Comparable, CaseIterable {
    /// Running below what it can do, and it is worth fixing.
    case slow = 0
    /// The Mac does not report enough to tell.
    case unknown = 1
    /// Fine, with something worth knowing (below the port's best, but the other end decides).
    case info = 2
    /// Full speed.
    case fine = 3

    public static func < (a: CheckState, b: CheckState) -> Bool { a.rawValue < b.rawValue }

    /// Short word for the badge.
    public var word: String {
        switch self {
        case .slow: return "Held back"
        case .unknown: return "Unknown"
        case .info: return "OK"
        case .fine: return "Full speed"
        }
    }
}

public enum CheckKind: String, Sendable, CaseIterable {
    case display, usb, ethernet, wifi, lowPower, charger, battery, thermal, memory, disk
}

/// Where the fix lives in System Settings.
public enum SettingsPane: String, Sendable {
    case displays, battery, network, wifi, storage

    /// x-apple.systempreferences URL (macOS 13+ System Settings).
    public var url: String {
        switch self {
        case .displays: return "x-apple.systempreferences:com.apple.Displays-Settings.extension"
        case .battery: return "x-apple.systempreferences:com.apple.Battery-Settings.extension"
        case .network: return "x-apple.systempreferences:com.apple.Network-Settings.extension"
        case .wifi: return "x-apple.systempreferences:com.apple.wifi-settings-extension"
        case .storage: return "x-apple.systempreferences:com.apple.settings.Storage"
        }
    }

    public var label: String {
        switch self {
        case .displays: return "Open Displays"
        case .battery: return "Open Battery"
        case .network: return "Open Network"
        case .wifi: return "Open Wi-Fi"
        case .storage: return "Open Storage"
        }
    }
}

/// One part and its verdict.
public struct SpeedCheck: Identifiable, Sendable, Equatable {
    public var id: String
    public var kind: CheckKind
    /// The part: "Built-in Display", "USB drive", "Wi-Fi".
    public var title: String
    public var state: CheckState
    /// One line: "Runs at 60 Hz, can do 120 Hz".
    public var headline: String
    /// Now / best as shown under the meter ("60 Hz" / "120 Hz").
    public var now: String?
    public var best: String?
    /// now / best for the meter, 0...1.
    public var fraction: Double?
    /// "Does it matter?" in one short line.
    public var matters: String
    /// What to do, when there is something to do.
    public var fix: String?
    public var settings: SettingsPane?

    public init(id: String, kind: CheckKind, title: String, state: CheckState, headline: String,
                now: String? = nil, best: String? = nil, fraction: Double? = nil,
                matters: String, fix: String? = nil, settings: SettingsPane? = nil) {
        self.id = id; self.kind = kind; self.title = title; self.state = state; self.headline = headline
        self.now = now; self.best = best; self.fraction = fraction.map { min(max($0, 0), 1) }
        self.matters = matters; self.fix = fix; self.settings = settings
    }
}

/// Everything the checks look at. Every field may be missing.
public struct SpeedFacts: Sendable, Equatable {
    public struct Display: Sendable, Equatable {
        public var id: String
        public var name: String
        public var builtIn: Bool
        /// Refresh now (fixed rate, or the top of a variable range).
        public var currentHz: Double?
        /// Highest refresh any mode offers at the current resolution.
        public var bestHz: Double?
        /// Highest refresh at any resolution (a lower resolution may go faster).
        public var bestAnyHz: Double?
        /// What the screen says it can do (EDID), above what the connection offers when a cable or port limits it.
        public var panelMaxHz: Double?
        /// ProMotion / adaptive sync is active.
        public var variable: Bool
        public init(id: String, name: String, builtIn: Bool, currentHz: Double?, bestHz: Double?, bestAnyHz: Double? = nil, panelMaxHz: Double? = nil, variable: Bool = false) {
            self.id = id; self.name = name; self.builtIn = builtIn; self.currentHz = currentHz; self.bestHz = bestHz
            self.bestAnyHz = bestAnyHz; self.panelMaxHz = panelMaxHz; self.variable = variable
        }
    }

    public struct USBDrive: Sendable, Equatable {
        public var id: String
        public var name: String
        /// bcdUSB from the device descriptor: 0x0200 USB 2, 0x0210 USB 2.1 (what a USB 3 device reports when
        /// it fell back to a USB 2 link), 0x0300+ USB 3.
        public var bcdUSB: Int?
        /// Link speed now, bits per second.
        public var linkBps: UInt64?
        public init(id: String, name: String, bcdUSB: Int?, linkBps: UInt64?) {
            self.id = id; self.name = name; self.bcdUSB = bcdUSB; self.linkBps = linkBps
        }
    }

    public struct Ethernet: Sendable, Equatable {
        public var id: String
        public var name: String
        public var linkBps: UInt64?
        /// Fastest speed the port lists.
        public var maxBps: UInt64?
        public init(id: String, name: String, linkBps: UInt64?, maxBps: UInt64?) {
            self.id = id; self.name = name; self.linkBps = linkBps; self.maxBps = maxBps
        }
    }

    public struct WiFi: Sendable, Equatable {
        public var bandGHz: Int?
        public var rssi: Int?
        public var txRateMbps: Double?
        public init(bandGHz: Int?, rssi: Int?, txRateMbps: Double?) {
            self.bandGHz = bandGHz; self.rssi = rssi; self.txRateMbps = txRateMbps
        }
    }

    public struct Volume: Sendable, Equatable {
        public var id: String
        public var name: String
        public var total: UInt64
        public var available: UInt64
        public var boot: Bool
        public init(id: String, name: String, total: UInt64, available: UInt64, boot: Bool) {
            self.id = id; self.name = name; self.total = total; self.available = available; self.boot = boot
        }
    }

    public var displays: [Display] = []
    public var usbDrives: [USBDrive] = []
    public var ethernet: [Ethernet] = []
    /// nil = no Wi-Fi, or not connected.
    public var wifi: WiFi?
    public var lowPowerMode: Bool?
    /// true plugged in, false on battery, nil unknown.
    public var onAC: Bool?
    public var hasBattery = false
    public var adapterWatts: Int?
    /// Charger Apple ships with this Mac (ChargerGuide).
    public var typicalWatts: Int?
    /// Watts into the battery (negative = draining).
    public var batteryWatts: Double?
    public var batteryCharging = false
    public var batteryPercent: Int?
    /// Max capacity as % of design.
    public var batteryHealth: Double?
    /// "Normal" / "Service recommended".
    public var batteryCondition: String?
    /// ProcessInfo.thermalState 0...3.
    public var thermalState: Int?
    /// 0 normal, 1 warning, 2 critical.
    public var memoryPressure: Int?
    /// Swap growth over the last few minutes, bytes (nil = not watched long enough).
    public var swapGrowth: Int64?
    public var volumes: [Volume] = []

    public init() {}
}

public enum SpeedChecks {
    /// Every verdict, slowed parts first, then in page order.
    public static func run(_ f: SpeedFacts) -> [SpeedCheck] {
        var out: [SpeedCheck] = []
        out += f.displays.map(display)
        out += f.usbDrives.map(usb)
        out += f.ethernet.map(ethernet)
        if let w = f.wifi { out.append(wifi(w)) }
        out.append(lowPower(f.lowPowerMode, onAC: f.onAC))
        if f.hasBattery {
            out.append(charger(f))
            out.append(battery(health: f.batteryHealth, condition: f.batteryCondition))
        }
        out.append(thermal(f.thermalState))
        out.append(memory(pressure: f.memoryPressure, swapGrowth: f.swapGrowth))
        out += f.volumes.map(disk)
        let order = Dictionary(uniqueKeysWithValues: CheckKind.allCases.enumerated().map { ($1, $0) })
        return out.enumerated().sorted { a, b in
            if a.element.state != b.element.state { return a.element.state < b.element.state }
            let ka = order[a.element.kind] ?? 0, kb = order[b.element.kind] ?? 0
            if ka != kb { return ka < kb }
            return a.offset < b.offset
        }.map(\.element)
    }

    /// One line for the page header.
    public static func summary(_ checks: [SpeedCheck]) -> String {
        let slow = checks.filter { $0.state == .slow }.count
        if checks.isEmpty { return "Checking…" }
        if slow > 0 { return slow == 1 ? "1 thing holds this Mac back" : "\(slow) things hold this Mac back" }
        if checks.allSatisfy({ $0.state == .unknown }) { return "Not enough to tell yet" }
        return "Everything runs at full speed"
    }

    // MARK: displays

    public static func display(_ d: SpeedFacts.Display) -> SpeedCheck {
        var c = SpeedCheck(id: "display-\(d.id)", kind: .display, title: d.name, state: .unknown,
                           headline: "Refresh rate not reported", matters: "Higher refresh makes scrolling and motion smoother.")
        guard let now = d.currentHz, now > 0 else { return c }
        c.now = DevFmt.hz(now)
        let best = max(d.bestHz ?? now, now)
        c.best = DevFmt.hz(best)
        c.fraction = now / best
        if best > now + 1.5 {
            c.state = .slow
            c.headline = "Runs at \(DevFmt.hz(now)), can do \(DevFmt.hz(best))"
            c.matters = "Scrolling and video look smoother at \(DevFmt.hz(best))."
            c.fix = "Displays settings › Refresh rate › \(DevFmt.hz(best))"
            c.settings = .displays
            return c
        }
        if let panel = d.panelMaxHz, !d.builtIn, panel > best + 5 {
            c.state = .info
            c.best = DevFmt.hz(panel)
            c.fraction = now / panel
            c.headline = "Screen can do \(DevFmt.hz(panel)), the link carries \(DevFmt.hz(best))"
            c.matters = "A cable or port limit. Smoother motion needs a faster link."
            c.fix = "Try a USB-C or DisplayPort cable, or another port"
            return c
        }
        c.state = .fine
        c.headline = d.variable ? "ProMotion, up to \(DevFmt.hz(best))" : "Full \(DevFmt.hz(now))"
        if let any = d.bestAnyHz, any > best + 1.5 {
            c.matters = "Up to \(DevFmt.hz(any)) at a lower resolution."
        } else {
            c.matters = "Already at its best rate."
        }
        return c
    }

    // MARK: USB drives

    public static func usb(_ u: SpeedFacts.USBDrive) -> SpeedCheck {
        var c = SpeedCheck(id: "usb-\(u.id)", kind: .usb, title: u.name, state: .unknown,
                           headline: "Link speed not reported", matters: "A USB 3 drive on a USB 2 link copies up to 10× slower.")
        guard let link = u.linkBps, link > 0 else { return c }
        c.now = DevFmt.bitrate(link)
        if link >= 5_000_000_000 {
            c.state = .fine
            c.headline = DevFmt.usbName(linkBps: link)
            c.best = c.now
            c.fraction = 1
            c.matters = "Copies run at the drive's full speed."
            return c
        }
        guard let bcd = u.bcdUSB, bcd > 0 else { return c }
        if bcd >= 0x0300 || (bcd == 0x0210 && link <= 480_000_000) {
            c.state = .slow
            c.best = "5 Gb/s"
            c.fraction = Double(link) / 5_000_000_000
            c.headline = bcd >= 0x0300 ? "USB 3 drive on a USB 2 link" : "Runs at USB 2 speed"
            c.matters = "Copies run up to 10× slower than over USB 3."
            c.fix = "Plug straight into the Mac with a USB 3 or USB-C cable, not a hub"
            return c
        }
        c.state = .fine
        c.best = c.now
        c.fraction = 1
        c.headline = "USB 2 drive at its full speed"
        c.matters = "The drive itself tops out at USB 2."
        return c
    }

    // MARK: Ethernet

    public static func ethernet(_ e: SpeedFacts.Ethernet) -> SpeedCheck {
        var c = SpeedCheck(id: "eth-\(e.id)", kind: .ethernet, title: e.name, state: .unknown,
                           headline: "Link speed not reported", matters: "The link speed caps downloads and copies over the network.")
        guard let link = e.linkBps, link > 0 else { return c }
        c.now = DevFmt.bitrate(link)
        guard let max = e.maxBps, max > 0 else {
            c.state = .fine
            c.headline = "Linked at \(DevFmt.bitrate(link))"
            c.matters = "The port does not list its top speed."
            return c
        }
        c.best = DevFmt.bitrate(max)
        c.fraction = Double(link) / Double(max)
        if max >= 1_000_000_000 && link <= 100_000_000 {
            c.state = .slow
            c.headline = "Linked at \(DevFmt.bitrate(link)), port does \(DevFmt.bitrate(max))"
            c.matters = "Downloads stop near \(link <= 10_000_000 ? "1" : "12") MB/s."
            c.fix = "Swap the cable: a worn one often drops to 100 Mb/s"
            c.settings = .network
        } else if link + 1_000_000 < max {
            c.state = .info
            c.headline = "\(DevFmt.bitrate(link)), port does \(DevFmt.bitrate(max))"
            c.matters = "The router or switch sets this. Only faster plans notice."
        } else {
            c.state = .fine
            c.headline = "Full \(DevFmt.bitrate(link))"
            c.matters = "Linked at the port's best speed."
        }
        return c
    }

    // MARK: Wi-Fi

    public static func wifi(_ w: SpeedFacts.WiFi) -> SpeedCheck {
        var c = SpeedCheck(id: "wifi", kind: .wifi, title: "Wi-Fi", state: .unknown,
                           headline: "Signal not reported", matters: "Band and signal set how fast Wi-Fi can go.")
        c.now = w.txRateMbps.flatMap { $0 > 0 ? DevFmt.mbps($0) : nil }
        if let r = w.rssi, r < 0 { c.fraction = Double(WiFiWords.bars(rssi: r)) / 4 }
        let band = w.bandGHz.map(WiFiWords.bandName)
        if w.bandGHz == 2 {
            c.state = .slow
            c.headline = "On 2.4 GHz" + (w.rssi.map { ", \(WiFiWords.quality(rssi: $0).lowercased()) signal" } ?? "")
            c.matters = "5 GHz is several times faster near the router."
            c.fix = "Join the router's 5 GHz network, or move closer"
            c.settings = .wifi
            return c
        }
        guard let r = w.rssi, r < 0 else {
            if let b = band {
                c.state = .fine
                c.headline = "On \(b)"
                c.matters = "Signal strength not reported."
            }
            return c
        }
        let word = WiFiWords.quality(rssi: r)
        if r < -75 {
            c.state = .slow
            c.headline = "\(word) signal (\(DevFmt.dBm(r)))"
            c.matters = "Speed drops and calls stutter."
            c.fix = "Move closer to the router, or add a mesh point"
            c.settings = .wifi
        } else if r < -67 {
            c.state = .info
            c.headline = "\(word) signal" + (band.map { " on \($0)" } ?? "")
            c.matters = "Fine for most things; closer is faster."
        } else {
            c.state = .fine
            c.headline = "\(word) signal" + (band.map { " on \($0)" } ?? "")
            c.matters = "Wi-Fi is not what limits you here."
        }
        return c
    }

    // MARK: power

    public static func lowPower(_ on: Bool?, onAC: Bool?) -> SpeedCheck {
        var c = SpeedCheck(id: "lowpower", kind: .lowPower, title: "Low Power Mode", state: .unknown,
                           headline: "Not reported", matters: "Low Power Mode slows the chip and screen to save energy.")
        guard let on = on else { return c }
        if !on {
            c.state = .fine
            c.headline = "Off"
            c.matters = "The chip runs at full speed."
        } else if onAC == true {
            c.state = .slow
            c.headline = "On while plugged in"
            c.matters = "Apps and screen refresh are held back to save power you don't need."
            c.fix = "Battery settings › Low Power Mode › Only on Battery"
            c.settings = .battery
        } else {
            c.state = .info
            c.headline = "On, saving battery"
            c.matters = "Heavy work runs slower until you turn it off."
            c.settings = .battery
        }
        return c
    }

    public static func charger(_ f: SpeedFacts) -> SpeedCheck {
        var c = SpeedCheck(id: "charger", kind: .charger, title: "Charger", state: .unknown,
                           headline: "Not plugged in", matters: "A weak charger charges slowly and can't keep up under load.")
        guard f.onAC == true else { return c }
        c.now = f.adapterWatts.map { "\($0) W" }
        c.best = f.typicalWatts.map { "\($0) W" }
        if let w = f.adapterWatts, let t = f.typicalWatts, t > 0 { c.fraction = Double(w) / Double(t) }
        let draining = (f.batteryWatts ?? 0) < -1.5 && !f.batteryCharging && (f.batteryPercent ?? 0) < 95
        if draining {
            c.state = .slow
            c.headline = "Battery drains while plugged in"
            c.matters = "The charger can't keep up with this Mac under load."
            c.fix = f.typicalWatts.map { "Use a \($0) W USB-C charger and cable" } ?? "Use a stronger USB-C charger"
            return c
        }
        guard let w = f.adapterWatts, w > 0 else {
            c.headline = "Charger power not reported"
            return c
        }
        if let t = f.typicalWatts, Double(w) < Double(t) * ChargerGuide.weakShare {
            c.state = .slow
            c.headline = "\(w) W charger, this Mac comes with \(t) W"
            c.matters = "Charges slowly and may drain under heavy load."
            c.fix = "Use a \(t) W USB-C charger and cable"
            return c
        }
        c.state = .fine
        c.headline = "\(w) W charger"
        c.matters = f.typicalWatts == nil ? "Charging normally." : "Strong enough for this Mac."
        return c
    }

    public static func battery(health: Double?, condition: String?) -> SpeedCheck {
        var c = SpeedCheck(id: "battery", kind: .battery, title: "Battery health", state: .unknown,
                           headline: "Not reported", matters: "A worn battery runs out sooner.")
        if let h = health {
            c.now = "\(Int(h.rounded()))%"
            c.best = "100%"
            c.fraction = h / 100
        }
        if condition == "Service recommended" || (health ?? 100) < 80 {
            c.state = .slow
            c.headline = health.map { "Holds \(Int($0.rounded()))% of its new charge" } ?? "Service recommended"
            c.matters = "Shorter time on battery. Apple suggests service below 80%."
            c.fix = "Battery settings › Battery Health"
            c.settings = .battery
            return c
        }
        guard let h = health else {
            if condition == "Normal" {
                c.state = .fine
                c.headline = "Normal"
                c.matters = "No wear worth worrying about."
            }
            return c
        }
        c.state = .fine
        c.headline = "Holds \(Int(h.rounded()))% of its new charge"
        c.matters = "No wear worth worrying about."
        return c
    }

    // MARK: heat, memory, disk

    public static func thermal(_ state: Int?) -> SpeedCheck {
        var c = SpeedCheck(id: "thermal", kind: .thermal, title: "Heat", state: .unknown,
                           headline: "Not reported", matters: "A hot Mac slows itself down to cool off.")
        guard let s = state else { return c }
        switch s {
        case ...0:
            c.state = .fine
            c.headline = "Cool, no slowdown"
            c.matters = "The chip can run flat out."
        case 1:
            c.state = .info
            c.headline = "Warm, not slowed yet"
            c.matters = "Long heavy work may slow down a little."
        default:
            c.state = .slow
            c.headline = s >= 3 ? "Hot, heavily slowed down" : "Slowed down to cool off"
            c.matters = "Heavy work runs slower until it cools."
            c.fix = "Give it air: hard surface, vents clear; quit busy apps"
        }
        return c
    }

    /// Swap that grew by more than this in the last minutes counts as "growing".
    public static let swapGrowthLimit: Int64 = 100 * 1_048_576

    public static func memory(pressure: Int?, swapGrowth: Int64?) -> SpeedCheck {
        var c = SpeedCheck(id: "memory", kind: .memory, title: "Memory", state: .unknown,
                           headline: "Not reported", matters: "When memory runs short, apps wait while macOS swaps to disk.")
        guard let p = pressure else { return c }
        let growing = (swapGrowth ?? 0) > swapGrowthLimit
        if p >= 2 || (p == 1 && growing) {
            c.state = .slow
            c.headline = p >= 2 ? "Memory is short" : "Memory is tight and swap is growing"
            c.matters = "Apps pause while macOS swaps to disk."
            c.fix = "Quit apps and browser tabs you don't need"
        } else if p == 1 {
            c.state = .info
            c.headline = "Memory is tight"
            c.matters = "Fine for now; more apps will start swapping."
        } else {
            c.state = .fine
            c.headline = growing ? "Plenty free, some swapping" : "Plenty of memory"
            c.matters = "Apps stay in memory."
        }
        return c
    }

    public static func disk(_ v: SpeedFacts.Volume) -> SpeedCheck {
        var c = SpeedCheck(id: "disk-\(v.id)", kind: .disk, title: v.name, state: .unknown,
                           headline: "Free space not reported", matters: "macOS needs free space for updates, swap and caches.")
        guard v.total > 0 else { return c }
        let free = min(v.available, v.total)
        let share = Double(free) / Double(v.total)
        // The meter shows how full the volume is; the headline says what is free.
        c.now = "\(Int(((1 - share) * 100).rounded()))% full"
        c.fraction = 1 - share
        // The startup disk needs room in absolute terms (updates, swap); other volumes only by share.
        let tight = v.boot ? (free < 10_000_000_000 || share < 0.05) : share < 0.05
        if tight {
            c.state = .slow
            c.headline = "Only \(DevFmt.capacity(free)) free"
            c.matters = v.boot ? "A nearly full startup disk slows everything and blocks updates." : "Copies and downloads to it will fail soon."
            c.fix = v.boot ? "Storage settings › Recommendations" : "Move or delete files you don't need"
            c.settings = v.boot ? .storage : nil
        } else if share < 0.15 {
            c.state = .info
            c.headline = "\(DevFmt.capacity(free)) free (\(Int((share * 100).rounded()))%)"
            c.matters = "Getting full. Keep some room for updates and swap."
            c.settings = v.boot ? .storage : nil
        } else {
            c.state = .fine
            c.headline = "\(DevFmt.capacity(free)) free"
            c.matters = "Plenty of room."
        }
        return c
    }
}
