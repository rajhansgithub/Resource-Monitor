import Foundation

// Insights: five "why" features on top of the samples the app already takes.
//
//   * Incident Cards  (IncidentCards)  — spikes you missed, written down with their cause.
//   * Sleep Verdict   (SleepVerdict)   — on wake: battery lost, share awake, what woke it.
//   * Held Back       (HeldBack)       — is the Mac slowed down right now, and why.
//   * Before / After  (IdleBaseline)   — daily idle fingerprint, diffed across updates.
//   * Ghost Memory    (GhostMemory)    — wired memory no app owns, trended over days.
//
// Rules: pure logic here (no AppKit, no sensors). The app turns each Snapshot into an
// `InsightSample` and feeds `Insights.onSample`; system events come in through `onEvent`.
// Nothing on the per-sample path allocates, formats text or touches the disk.

/// How a panel or item is coloured.
public enum InsightTone: String, Codable, Sendable, CaseIterable {
    case good, info, warn, bad
    /// Still collecting data (Before / After needs days).
    case learning
    /// This Mac does not report what the feature needs.
    case unavailable

    public var label: String {
        switch self {
        case .good: return "All good"
        case .info: return "Note"
        case .warn: return "Worth a look"
        case .bad: return "Problem"
        case .learning: return "Learning"
        case .unavailable: return "Not available"
        }
    }

    /// Worse of two tones (for a page that sums up several items).
    public func worse(_ o: InsightTone) -> InsightTone {
        let rank: [InsightTone: Int] = [.unavailable: 0, .learning: 1, .good: 2, .info: 3, .warn: 4, .bad: 5]
        return (rank[o] ?? 0) > (rank[self] ?? 0) ? o : self
    }
}

/// What an item is about, for its icon.
public enum InsightGlyph: String, Codable, Sendable {
    case cpu, memory, disk, network, heat, fan, crash, hang, panic, battery, sleep, wake, power, update, app, startup, limit, ghost, info
}

/// One row in a page's list (an incident card, a night, a limit episode, a change).
public struct InsightItem: Equatable, Sendable, Identifiable {
    public var id: String { "\(t)-\(title)" }
    /// Unix seconds; 0 = no time shown.
    public var t: Double
    public var tone: InsightTone
    public var glyph: InsightGlyph
    public var title: String
    public var detail: String
    /// Short facts shown as chips ("Safari 38%", "Disk 100%").
    public var chips: [String]

    public init(t: Double, tone: InsightTone, glyph: InsightGlyph, title: String, detail: String = "", chips: [String] = []) {
        self.t = t; self.tone = tone; self.glyph = glyph; self.title = title; self.detail = detail; self.chips = chips
    }
}

/// A small chart on a page.
public struct InsightChart: Equatable, Sendable {
    public var label: String
    /// Oldest first; NaN = gap.
    public var points: [Double]
    /// Y axis top (0 = from the data).
    public var max: Double
    /// Unit for the value labels ("%", "GB", "%/h").
    public var unit: String
    /// Vertical markers: (index into points, short label).
    public var markers: [Marker]
    /// One bar per point (per night / per day). False = a time series line.
    public var bars: Bool
    /// Fixed x axis length (points fill the newest slots). 0 = points.count.
    public var slots: Int
    /// Left / middle / right labels under the x axis.
    public var xLabels: [String]
    /// Per-bar tones (bars only); empty = the accent colour.
    public var tones: [InsightTone]
    /// A state strip under the line (Held Back): one tone per slot, nil = no data.
    public var strip: [InsightTone?]
    /// A second, dashed line on the same axis (Held Back: the CPU speed limit). Empty = none.
    public var line2: [Double] = []

    public struct Marker: Equatable, Sendable {
        public var index: Int
        public var label: String
        public var tone: InsightTone
        public init(_ index: Int, _ label: String, tone: InsightTone = .warn) { self.index = index; self.label = label; self.tone = tone }
    }

    public init(label: String, points: [Double], max: Double = 0, unit: String = "", markers: [Marker] = [], bars: Bool = false,
                slots: Int = 0, xLabels: [String] = ["", "", ""], tones: [InsightTone] = [], strip: [InsightTone?] = []) {
        self.label = label; self.points = points; self.max = max; self.unit = unit; self.markers = markers; self.bars = bars
        self.slots = slots; self.xLabels = xLabels; self.tones = tones; self.strip = strip
    }

    /// Top of the Y axis: the chart's max, else a round number above the data.
    public var axisMax: Double {
        if max > 0 { return max }
        let hi = points.filter(\.isFinite).max() ?? 0
        if hi <= 0 { return 1 }
        let mag = pow(10, floor(log10(hi)))
        for m in [1.0, 2.0, 2.5, 5.0, 10.0] where hi <= m * mag + 1e-9 { return m * mag }
        return 10 * mag
    }
}

/// Role of one part of a split bar (the view maps it to colours).
public enum InsightRole: String, Codable, Sendable {
    case accent, accentAlt, gpu, warn, neutral, track
}

/// A picture shown at the top of a page.
public enum InsightVisual: Equatable, Sendable {
    /// One bar split into parts that add up to a whole, with a legend.
    case split(parts: [SplitPart], unit: String)
    /// Held Back: CPU use, the ceiling when the Mac reports one, thermal pressure 0...3,
    /// Low Power Mode, power source (nil = no battery) and the reason ("" = none).
    case gauge(Gauge)
    /// Sleep Verdict: the latest night as asleep / awake share and the battery it cost.
    case night(NightPicture)
    /// Before / After: today (or after a change) against the baseline, metric by metric.
    case compare([CompareRow])

    public struct SplitPart: Equatable, Sendable {
        public var label: String
        public var value: Double
        public var role: InsightRole
        public init(_ label: String, _ value: Double, _ role: InsightRole) { self.label = label; self.value = value; self.role = role }
    }

    public struct Gauge: Equatable, Sendable {
        public var ceiling: Double?
        public var used: Double
        public var pressure: Int
        public var lowPower: Bool
        public var onBattery: Bool?
        public var reason: String
        public init(ceiling: Double?, used: Double, pressure: Int, lowPower: Bool, onBattery: Bool?, reason: String) {
            self.ceiling = ceiling; self.used = used; self.pressure = pressure; self.lowPower = lowPower; self.onBattery = onBattery; self.reason = reason
        }
    }

    public struct NightPicture: Equatable, Sendable {
        /// Seconds.
        public var total: Double
        public var awake: Double
        /// Battery percent lost (nil: no battery or on power).
        public var lost: Double?
        public var perHour: Double?
        public var darkWakes: Int
        public var tone: InsightTone
        public init(total: Double, awake: Double, lost: Double?, perHour: Double?, darkWakes: Int, tone: InsightTone) {
            self.total = total; self.awake = awake; self.lost = lost; self.perHour = perHour; self.darkWakes = darkWakes; self.tone = tone
        }
    }

    public struct CompareRow: Equatable, Sendable {
        public var label: String
        public var before: String
        public var after: String
        /// -1 better, 0 same, +1 worse.
        public var trend: Int
        public init(_ label: String, before: String, after: String, trend: Int) { self.label = label; self.before = before; self.after = after; self.trend = trend }
    }
}

/// Everything an Insights page draws for one feature.
public struct InsightPanel: Equatable, Sendable {
    /// "incidents" | "sleep" | "heldback" | "baseline" | "ghost".
    public var key: String
    public var title: String
    public var tone: InsightTone
    /// One sentence verdict.
    public var headline: String
    /// Short label / value facts.
    public var facts: [Fact]
    public var visual: InsightVisual?
    public var chart: InsightChart?
    /// Newest first.
    public var items: [InsightItem]
    /// Heading over the items ("Recent incidents").
    public var itemsTitle: String
    /// The page has no data yet: show the empty state instead of a verdict.
    public var empty: Bool

    public struct Fact: Equatable, Sendable {
        public var label: String
        public var value: String
        public init(_ label: String, _ value: String) { self.label = label; self.value = value }
    }

    public init(key: String, title: String, tone: InsightTone, headline: String, facts: [Fact] = [], visual: InsightVisual? = nil,
                chart: InsightChart? = nil, items: [InsightItem] = [], itemsTitle: String = "", empty: Bool = false) {
        self.key = key; self.title = title; self.tone = tone; self.headline = headline; self.facts = facts; self.visual = visual
        self.chart = chart; self.items = items; self.itemsTitle = itemsTitle; self.empty = empty
    }
}

/// A notification to show (subject to the user's Insights notifications setting).
public struct InsightNotice: Equatable, Sendable {
    /// Page key of the feature that produced it, so a click can open that page.
    public var key: String
    public var title: String
    public var text: String
    public init(key: String, title: String, text: String) { self.key = key; self.title = title; self.text = text }
}

/// One process in a sample's top list. Empty name = no process.
public struct InsightProc: Equatable, Sendable {
    public var name: String
    /// Percent of the whole machine (all cores = 100).
    public var cpu: Double
    public var ioBps: Double
    public init(name: String = "", cpu: Double = 0, ioBps: Double = 0) { self.name = name; self.cpu = cpu; self.ioBps = ioBps }
    public static let none = InsightProc()
}

/// Per-sample input, built by the app from a Snapshot plus what it knows (screens asleep,
/// Low Power Mode, input idle). Plain values only, so building one does not allocate.
public struct InsightSample: Sendable {
    /// Wall clock, unix seconds.
    public var time: Double = 0
    /// Seconds since the previous sample (0 for the first).
    public var elapsed: Double = 0
    /// Sample interval in effect, seconds.
    public var interval: Double = 1
    public var cpu: Double = 0
    public var memPercent: Double = 0
    public var memTotal: UInt64 = 0
    public var memUsed: UInt64 = 0
    public var memApp: UInt64 = 0
    public var wired: UInt64 = 0
    public var compressed: UInt64 = 0
    public var cached: UInt64 = 0
    public var swapUsed: UInt64 = 0
    /// GPU memory in use when the GPU shares system memory (Apple silicon), else nil.
    public var gpuShared: UInt64?
    /// 0 normal, 1 warning, 2 critical.
    public var pressure: Int = 0
    public var diskBps: Double = 0
    public var diskActive: Double?
    public var netBps: Double = 0
    public var gpu: Double?
    public var cpuTemp: Double?
    public var fanRPM: Double?
    /// ProcessInfo.thermalState 0...3.
    public var thermalState: Int = 0
    /// CPU speed limit 0...100 when the Mac reports one (Intel).
    public var speedLimit: Double?
    public var lowPower: Bool = false
    /// Battery percent; nil = no battery.
    public var battery: Int?
    public var onAC: Bool = true
    /// Top process lists are valid this sample (and `processCount`).
    public var procsSampled: Bool = false
    public var processCount: Int = 0
    public var top0 = InsightProc.none
    public var top1 = InsightProc.none
    public var top2 = InsightProc.none
    /// Busiest disk process.
    public var io = InsightProc.none
    public var displayOn: Bool = true
    /// Seconds since the last keyboard / mouse input.
    public var inputIdle: Double = 0
    /// Seconds since boot.
    public var uptime: Double = 0

    public init() {}

    @inline(__always)
    public func top(_ i: Int) -> InsightProc {
        switch i {
        case 0: return top0
        case 1: return top1
        default: return top2
        }
    }
}

/// Local-time helpers shared by the features: day numbers, clock text.
public enum InsightTime {
    /// Local calendar day number (days since 1970-01-01 in local time).
    public static func day(_ t: Double) -> Int {
        let off = Double(TimeZone.current.secondsFromGMT(for: Date(timeIntervalSince1970: t)))
        return Int(floor((t + off) / 86_400))
    }

    /// Unix seconds of local midnight starting `day`.
    public static func start(ofDay day: Int) -> Double {
        let guess = Double(day) * 86_400
        let off = Double(TimeZone.current.secondsFromGMT(for: Date(timeIntervalSince1970: guess)))
        return guess - off
    }

    private static let clockFmt: DateFormatter = {
        let f = DateFormatter()
        f.dateStyle = .none
        f.timeStyle = .short
        return f
    }()

    private static let dayFmt: DateFormatter = {
        let f = DateFormatter()
        f.setLocalizedDateFormatFromTemplate("d MMM")
        return f
    }()

    private static let weekdayFmt: DateFormatter = {
        let f = DateFormatter()
        f.setLocalizedDateFormatFromTemplate("EEE d MMM")
        return f
    }()

    /// "14:02" / "2:02 PM" in the user's format.
    public static func clock(_ t: Double) -> String { clockFmt.string(from: Date(timeIntervalSince1970: t)) }

    /// "12 Nov" for a day number.
    public static func dayLabel(_ day: Int) -> String { dayFmt.string(from: Date(timeIntervalSince1970: start(ofDay: day) + 43_200)) }

    /// "Tue 12 Nov".
    public static func weekdayLabel(_ day: Int) -> String { weekdayFmt.string(from: Date(timeIntervalSince1970: start(ofDay: day) + 43_200)) }

    /// When an item happened, as shown on its card: clock today, "Yesterday 23:10", else the date.
    public static func when(_ t: Double, now: Double) -> String {
        guard t > 0 else { return "" }
        let d = day(t), today = day(now)
        if d == today { return clock(t) }
        if d == today - 1 { return "Yesterday \(clock(t))" }
        return "\(dayLabel(d)), \(clock(t))"
    }

    /// Labels under a per-day chart from day `first` to `last`.
    public static func daySpan(_ first: Int, _ last: Int, now: Double) -> [String] {
        let end = last == day(now) ? "Today" : dayLabel(last)
        return [first == last ? "" : dayLabel(first), "", end]
    }

    public static let lastHour = ["-60 min", "-30 min", "Now"]
}

/// Plain-word durations shared by the features.
public enum InsightText {
    /// "45 s", "3 min", "2 h", "1.5 h".
    public static func dur(_ s: Double) -> String {
        let s = max(s, 0)
        if s < 60 { return "\(max(Int(s.rounded()), 1)) s" }
        if s < 90 * 60 { return "\(max(Int((s / 60).rounded()), 1)) min" }
        let half = Int((s / 1800).rounded())
        return half % 2 == 0 ? "\(half / 2) h" : "\(half / 2).5 h"
    }

    /// "7h 42m", "45m", "3h".
    public static func hm(_ s: Double) -> String {
        let m = Int((max(s, 0) / 60).rounded())
        switch (m / 60, m % 60) {
        case (0, let mm): return "\(mm)m"
        case (let h, 0): return "\(h)h"
        case (let h, let mm): return "\(h)h \(mm)m"
        }
    }

    public static func plural(_ n: Int, _ word: String) -> String { n == 1 ? "1 \(word)" : "\(n) \(word)s" }

    /// "2%", "0.8%".
    public static func pct(_ v: Double) -> String {
        if v < 9.95 && abs(v - v.rounded()) >= 0.05 { return String(format: "%.1f%%", v) }
        return "\(Int(v.rounded()))%"
    }

    public static func gb(_ bytes: Double) -> String { String(format: "%.1f GB", bytes / 1_073_741_824) }

    /// "+1.1 GB", "-450 MB".
    public static func gbDelta(_ d: Double) -> String {
        let sign = d < 0 ? "-" : "+"
        let a = abs(d)
        if a >= 1_073_741_824 { return "\(sign)\(String(format: "%.1f", a / 1_073_741_824)) GB" }
        return "\(sign)\(Int((a / 1_048_576 / 10).rounded() * 10)) MB"
    }

    /// "40 KB/s", "1.2 MB/s".
    public static func rate(_ bps: Double) -> String {
        if bps >= 1_048_576 { return String(format: "%.1f MB/s", bps / 1_048_576) }
        return "\(Int((bps / 1024).rounded())) KB/s"
    }

    public static func upperFirst(_ s: String) -> String { s.prefix(1).uppercased() + s.dropFirst() }

    public static func clip(_ s: String, _ n: Int) -> String { s.count <= n ? s : String(s.prefix(n - 1)) + "…" }
}
