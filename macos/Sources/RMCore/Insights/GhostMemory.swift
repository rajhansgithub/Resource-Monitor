import Foundation

/// Ghost Memory: "Memory is full. Nothing is using it."
///
/// Once a minute (by the sample clock, never per sample) we take wired memory minus the GPU memory
/// apps are using (on Macs where the GPU shares system memory): what macOS and its drivers hold
/// that no app owns. A driver or kernel extension that leaks grows it day after day. We keep hourly
/// points for the current boot (for the slope) and one row per local day (for the 30-day chart).
/// macOS would name the culprit only with admin tools (zprint), so we never try.
public final class GhostMemory {
    static let sampleEvery: Double = 60
    /// One trend point per hour of the current boot.
    static let pointEvery: Double = 3600
    static let pointsCap = 240
    static let daysKeep = 30
    static let rowSaveEvery: Double = 3600
    static let todayCap = 1440
    /// Leak: grows at least this fast (GB a day) ...
    static let leakPerDay = 0.3
    /// ... over at least this many days of uptime.
    static let leakMinDays = 3.0
    /// Above this share of memory it is a problem on its own.
    static let largeShare = 0.35
    static let learnMinDays = 1.0
    /// The slope is fitted over this many most recent days of the boot only.
    static let fitWindowDays = 7.0
    static let gbBytes = 1_073_741_824.0

    /// Where memory goes. The parts always add up to `total`.
    public struct Breakdown: Equatable, Sendable {
        public var apps: UInt64
        public var compressed: UInt64
        public var gpu: UInt64
        public var kernel: UInt64
        public var cached: UInt64
        public var free: UInt64
        public var total: UInt64 { apps + compressed + gpu + kernel + cached + free }
    }

    /// Split memory into parts that add up to the total. Kernel & drivers = wired minus the GPU
    /// memory in use (Apple silicon), each part clamped to what is left.
    public static func breakdown(total: UInt64, app: UInt64, wired: UInt64, compressed: UInt64, cached: UInt64, gpuShared: UInt64?) -> Breakdown {
        var rest = total
        func take(_ want: UInt64) -> UInt64 { let v = min(want, rest); rest -= v; return v }
        let gpu = take(min(gpuShared ?? 0, wired))
        let kernel = take(wired - min(gpuShared ?? 0, wired))
        let comp = take(compressed)
        let apps = take(app)
        let cache = take(cached)
        return Breakdown(apps: apps, compressed: comp, gpu: gpu, kernel: kernel, cached: cache, free: rest)
    }

    /// Boot id: boot time in unix minutes. Uptime counts sleep, so it stays put across sleep.
    public static func bootId(now: Double, uptime: Double) -> Int64 { Int64(((now - uptime) / 60).rounded()) }

    static func sameBoot(_ a: Int64, _ b: Int64) -> Bool { abs(a - b) <= 2 }

    /// Hourly points of the current boot: (uptime hours, GB).
    public struct Trend: Codable, Equatable, Sendable {
        public var boot: Int64 = 0
        public var lastUptime: Double = 0
        public var pts: [[Double]] = []
        var lastPoint: Double = 0

        /// Feed one reading. Returns true when a new boot was detected (points reset).
        public mutating func observe(now: Double, uptime: Double, gb: Double) -> Bool {
            let id = GhostMemory.bootId(now: now, uptime: uptime)
            let newBoot = uptime < lastUptime || !GhostMemory.sameBoot(id, boot)
            if newBoot {
                boot = id
                pts.removeAll()
                lastPoint = 0
            }
            lastUptime = uptime
            if pts.isEmpty || now - lastPoint >= GhostMemory.pointEvery || now < lastPoint {
                lastPoint = now
                pts.append([uptime / 3600, gb])
                if pts.count > GhostMemory.pointsCap {
                    pts = pts.enumerated().filter { $0.offset % 2 == 0 }.map(\.element)
                }
            }
            return newBoot
        }

        /// The points of the last `fitWindowDays` of uptime.
        public var recent: [(Double, Double)] {
            guard let last = pts.last else { return [] }
            let from = last[0] - GhostMemory.fitWindowDays * 24
            return pts.filter { $0[0] >= from }.map { ($0[0], $0[1]) }
        }
    }

    /// Days covered by (uptime hours, GB) points.
    public static func spanDays(_ pts: [(Double, Double)]) -> Double {
        guard let a = pts.first, let b = pts.last else { return 0 }
        return max(b.0 - a.0, 0) / 24
    }

    /// Least-squares slope of GB over uptime hours, as GB a day. nil with fewer than three points or
    /// under an hour of spread.
    public static func slopePerDay(_ pts: [(Double, Double)]) -> Double? {
        guard pts.count >= 3 else { return nil }
        let n = Double(pts.count)
        let mx = pts.reduce(0) { $0 + $1.0 } / n, my = pts.reduce(0) { $0 + $1.1 } / n
        var sxy = 0.0, sxx = 0.0
        for (x, y) in pts { sxy += (x - mx) * (y - my); sxx += (x - mx) * (x - mx) }
        let spread = (pts.map(\.0).max() ?? 0) - (pts.map(\.0).min() ?? 0)
        guard sxx > 0, spread >= 1 else { return nil }
        return sxy / sxx * 24
    }

    public enum Verdict: Equatable, Sendable {
        case learning
        case steady(gb: Double)
        /// Growing, but not for long enough to call it a leak.
        case growing(perDay: Double)
        case leak(perDay: Double, days: Double)
        case large(gb: Double, share: Double)
    }

    public static func verdict(gb: Double, totalGB: Double, slope: Double?, spanDays: Double) -> Verdict {
        if totalGB > 0 && gb / totalGB > largeShare { return .large(gb: gb, share: gb / totalGB) }
        guard let perDay = slope, spanDays >= learnMinDays else { return .learning }
        if perDay >= leakPerDay { return spanDays >= leakMinDays ? .leak(perDay: perDay, days: spanDays) : .growing(perDay: perDay) }
        return .steady(gb: gb)
    }

    public static func headline(_ v: Verdict) -> (InsightTone, String) {
        switch v {
        case .learning: return (.learning, "Watching. Needs a day of uptime to judge the trend.")
        case .steady(let g): return (.good, String(format: "No ghosts. Kernel and driver memory is steady at %.1f GB.", g))
        case .growing(let d): return (.info, String(format: "Kernel and driver memory is growing, +%.1f GB a day. Watching.", d))
        case .leak(let d, let days):
            return (.warn, String(format: "Kernel and driver memory +%.1f GB a day for %ld days. Something is leaking. A restart frees it.", d, max(Int(days.rounded()), 1)))
        case .large(let g, let share):
            return (.bad, String(format: "Kernel and driver memory is %.1f GB, %ld%% of memory. Something may be leaking. A restart frees it.", g, Int((share * 100).rounded())))
        }
    }

    /// One local day of readings.
    public struct DayRow: Codable, Equatable, Sendable {
        public var day: Int
        public var maxGB: Double
        public var medGB: Double
        public var uptimeH: Double
        public var boot: Int64
        public init(day: Int, maxGB: Double, medGB: Double, uptimeH: Double, boot: Int64) {
            self.day = day; self.maxGB = maxGB; self.medGB = medGB; self.uptimeH = uptimeH; self.boot = boot
        }
    }

    private var lastRead: Double = -.infinity
    private var latest: InsightSample?
    public private(set) var trend = Trend()
    public private(set) var rows: [DayRow] = []
    private var today: [Double] = []
    private var todayDay = Int.min
    private var lastRowSave: Double = 0
    private var notifiedBoot: Int64 = 0
    public private(set) var dirty = false

    public init() {}

    /// Per sample: returns at once except once a minute.
    public func onSample(_ s: InsightSample) -> [InsightNotice] {
        guard s.time - lastRead >= Self.sampleEvery || s.time < lastRead, s.memTotal > 0 else { return [] }
        lastRead = s.time
        latest = s
        let b = Self.breakdown(total: s.memTotal, app: s.memApp, wired: s.wired, compressed: s.compressed, cached: s.cached, gpuShared: s.gpuShared)
        record(now: s.time, uptime: s.uptime, gb: Double(b.kernel) / Self.gbBytes)
        // Alert once per boot when it turns into a leak.
        let r = trend.recent
        let v = Self.verdict(gb: Double(b.kernel) / Self.gbBytes, totalGB: Double(s.memTotal) / Self.gbBytes, slope: Self.slopePerDay(r), spanDays: Self.spanDays(r))
        switch v {
        case .leak, .large:
            if notifiedBoot != trend.boot {
                notifiedBoot = trend.boot
                return [InsightNotice(key: "ghost", title: "Memory is going missing", text: Self.headline(v).1)]
            }
        default: break
        }
        return []
    }

    /// Trend point and daily row for one reading.
    func record(now: Double, uptime: Double, gb: Double) {
        let newBoot = trend.observe(now: now, uptime: uptime, gb: gb)
        let day = InsightTime.day(now)
        if day != todayDay {
            todayDay = day
            today.removeAll(keepingCapacity: true)
            today.reserveCapacity(Self.todayCap)
            // App restarted during the day: carry the stored median as one sample.
            if let r = rows.first(where: { $0.day == day }) { today.append(r.medGB) }
        }
        if today.count < Self.todayCap { today.append(gb) }
        var save = newBoot || now - lastRowSave >= Self.rowSaveEvery
        let i: Int
        if let j = rows.firstIndex(where: { $0.day == day }) {
            i = j
        } else {
            save = true
            let at = rows.firstIndex { $0.day > day } ?? rows.count
            rows.insert(DayRow(day: day, maxGB: gb, medGB: gb, uptimeH: uptime / 3600, boot: trend.boot), at: at)
            i = at
        }
        rows[i].maxGB = max(rows[i].maxGB, gb)
        rows[i].uptimeH = uptime / 3600
        rows[i].boot = trend.boot
        if save {
            rows[i].medGB = IdleBaseline.median(today) ?? gb
            lastRowSave = now
            dirty = true
        }
        if rows.count > Self.daysKeep { rows.removeFirst(rows.count - Self.daysKeep) }
    }

    public func panel(now: Double) -> InsightPanel {
        guard let s = latest else {
            return InsightPanel(key: "ghost", title: "Ghost Memory", tone: .learning, headline: "Watching. The first reading comes within a minute.", empty: true)
        }
        return Self.panel(sample: s, trend: trend, rows: rows, now: now)
    }

    public static func panel(sample s: InsightSample, trend: Trend, rows: [DayRow], now: Double) -> InsightPanel {
        let b = breakdown(total: s.memTotal, app: s.memApp, wired: s.wired, compressed: s.compressed, cached: s.cached, gpuShared: s.gpuShared)
        let kernelGB = Double(b.kernel) / gbBytes
        let r = trend.recent
        let slope = slopePerDay(r)
        let (tone, headline) = headline(verdict(gb: kernelGB, totalGB: Double(s.memTotal) / gbBytes, slope: slope, spanDays: spanDays(r)))
        var p = InsightPanel(key: "ghost", title: "Ghost Memory", tone: tone, headline: headline)
        p.facts.append(.init("Kernel and drivers", InsightText.gb(Double(b.kernel))))
        if let d = slope, spanDays(r) >= learnMinDays {
            p.facts.append(.init("Trend this boot", String(format: "%@%.2f GB a day", d >= 0 ? "+" : "-", abs(d))))
        } else {
            p.facts.append(.init("Trend this boot", "Needs a day of uptime"))
        }
        if b.gpu > 0 { p.facts.append(.init("GPU memory in use", InsightText.gb(Double(b.gpu)))) }
        p.facts.append(.init("Compressed", InsightText.gb(Double(b.compressed))))
        if s.swapUsed > 0 { p.facts.append(.init("Swap used", InsightText.gb(Double(s.swapUsed)))) }
        p.facts.append(.init("Up for", InsightText.hm(s.uptime).replacingOccurrences(of: "h", with: " h").replacingOccurrences(of: "m", with: " min")))
        p.facts.append(.init("What this is", "Memory macOS and drivers hold that no app owns"))
        var parts: [InsightVisual.SplitPart] = [.init("Apps", Double(b.apps) / gbBytes, .accent), .init("Compressed", Double(b.compressed) / gbBytes, .accentAlt)]
        if s.gpuShared != nil { parts.append(.init("GPU", Double(b.gpu) / gbBytes, .gpu)) }
        parts.append(.init("Kernel and drivers", kernelGB, .warn))
        parts.append(.init("Cached files", Double(b.cached) / gbBytes, .neutral))
        parts.append(.init("Free", Double(b.free) / gbBytes, .track))
        p.visual = .split(parts: parts, unit: "GB")
        if !rows.isEmpty {
            var marks: [InsightChart.Marker] = []
            for i in 1..<max(rows.count, 1) where !sameBoot(rows[i].boot, rows[i - 1].boot) { marks.append(.init(i, "Restart", tone: .info)) }
            p.chart = InsightChart(label: "Kernel and driver memory, peak per day", points: rows.map(\.maxGB), unit: "GB", markers: marks, bars: true,
                                   xLabels: InsightTime.daySpan(rows[0].day, rows[rows.count - 1].day, now: now))
        }
        return p
    }

    // MARK: persistence

    public struct Saved: Codable {
        var rows: [DayRow]
        var trend: Trend
        var notifiedBoot: Int64?
    }

    public func save() -> Saved {
        dirty = false
        return Saved(rows: rows, trend: trend, notifiedBoot: notifiedBoot)
    }

    public func load(_ s: Saved) {
        rows = Array(s.rows.sorted { $0.day < $1.day }.suffix(Self.daysKeep))
        trend = s.trend
        notifiedBoot = s.notifiedBoot ?? 0
    }
}
