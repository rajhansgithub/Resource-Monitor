import Foundation

/// Before / After: what idle looks like on this Mac, per day, and what changed it.
///
/// * Idle samples: no input for 5 min, display on, booted for 10 min, sample on time.
/// * Per local day a fingerprint is built from fixed histograms (no per-sample allocation):
///   median idle CPU, memory, process count, background disk and network, idle minutes and the
///   top idle processes (from short process-list windows asked for while idle).
/// * Change markers: macOS version / build, app updates in /Applications and new background
///   items (LaunchAgents / LaunchDaemons). The app reads those once a day off the main thread and
///   hands them to `probe`.
/// * `diff(at:)` compares the median of daily medians before and after a marker and reports only
///   changes big enough to matter.
public final class IdleBaseline {
    static let idleInput: Double = 5 * 60
    static let minUptime: Double = 10 * 60
    static let lateSlack: Double = 2
    /// A day needs this much idle time to count.
    static let usableMinutes = 20.0
    /// Days needed on each side of a marker before comparing.
    static let needDays = 3
    static let windowDays = 14
    static let maxRows = 60
    static let maxMarkers = 60
    static let topKeep = 5
    /// Process-list window while idle: samples per window (the first has no CPU %) and spacing.
    static let procWindow = 11
    static let procEvery: Double = 10 * 60
    static let partialSaveSeconds: Double = 30 * 60
    static let mb = 1_048_576.0
    static let gb = 1_073_741_824.0

    /// True when this sample is an idle sample.
    public static func isIdle(inputIdle: Double, displayOn: Bool, uptime: Double, elapsed: Double, interval: Double) -> Bool {
        inputIdle >= idleInput && displayOn && uptime >= minUptime && elapsed > 0 && elapsed <= interval + lateSlack
    }

    /// Counting histogram with a fixed number of buckets; the median is a bucket index.
    struct Hist {
        var c: ContiguousArray<UInt32>
        var n: UInt32 = 0
        init(_ size: Int) { c = ContiguousArray(repeating: 0, count: size) }
        mutating func add(_ i: Int) {
            let j = min(max(i, 0), c.count - 1)
            c[j] &+= 1
            n &+= 1
        }
        mutating func clear() {
            for i in c.indices { c[i] = 0 }
            n = 0
        }
        func median() -> Int? {
            guard n > 0 else { return nil }
            let half = (UInt64(n) + 1) / 2
            var acc: UInt64 = 0
            for (i, v) in c.enumerated() {
                acc += UInt64(v)
                if acc >= half { return i }
            }
            return c.count - 1
        }
    }

    static func cpuBucket(_ p: Double) -> Int { Int(min(max(p, 0), 100) * 2) }
    static func cpuValue(_ i: Int) -> Double { (Double(i) + 0.5) * 0.5 }
    static func logBucket(_ x: Double) -> Int { x >= 1 ? Int(log2(x) * 4) + 1 : 0 }
    static func logValue(_ i: Int) -> Double { i == 0 ? 0 : pow(2, (Double(i) - 0.5) / 4) }
    static let ramBuckets = 1024
    static let ramStepMin: UInt64 = 64 << 20
    /// Memory bucket width: 64 MB, or wider so 1024 buckets cover all of memory.
    static func ramStep(_ total: UInt64) -> UInt64 {
        let need = (total + UInt64(ramBuckets) - 1) / UInt64(ramBuckets)
        return max((need + ramStepMin - 1) / ramStepMin, 1) * ramStepMin
    }

    /// One idle process total.
    struct Slot { var name = ""; var sum = 0.0 }

    /// Today's idle fingerprint being built. Constant size; reset (not reallocated) each day.
    struct Accum {
        var day = 0
        var secs = 0.0
        var ramStep = IdleBaseline.ramStepMin
        var cpu = Hist(200)
        var ram = Hist(IdleBaseline.ramBuckets)
        var procs = Hist(1024)
        var disk = Hist(160)
        var net = Hist(160)
        var procTicks = 0
        var top = [Slot](repeating: Slot(), count: 16)

        mutating func reset(_ d: Int) {
            day = d; secs = 0; ramStep = IdleBaseline.ramStepMin
            cpu.clear(); ram.clear(); procs.clear(); disk.clear(); net.clear()
            procTicks = 0
            for i in top.indices { top[i].name = ""; top[i].sum = 0 }
        }

        mutating func add(_ s: InsightSample, countProcs: Bool, procCPU: Bool) {
            if cpu.n == 0 && s.memTotal > 0 { ramStep = IdleBaseline.ramStep(s.memTotal) }
            secs += s.elapsed
            cpu.add(IdleBaseline.cpuBucket(s.cpu))
            ram.add(Int(s.memUsed / ramStep))
            disk.add(IdleBaseline.logBucket(s.diskBps))
            net.add(IdleBaseline.logBucket(s.netBps))
            if countProcs && s.processCount > 0 { procs.add(s.processCount) }
            if procCPU {
                procTicks += 1
                for i in 0..<3 { let p = s.top(i); addProc(p.name, p.cpu) }
            }
        }

        mutating func addProc(_ name: String, _ cpu: Double) {
            guard !name.isEmpty, cpu > 0, !SleepVerdict.ignored(name) else { return }
            if let i = top.firstIndex(where: { $0.name == name }) { top[i].sum += cpu; return }
            var j = 0
            for i in top.indices {
                let ki = top[i].name.isEmpty ? -1 : top[i].sum
                let kj = top[j].name.isEmpty ? -1 : top[j].sum
                if ki < kj { j = i }
            }
            top[j].name = name
            top[j].sum = cpu
        }

        /// The day's fingerprint so far (nil before the first idle sample).
        func row() -> DayRow? {
            guard let c = cpu.median() else { return nil }
            var t: [DayRow.Top] = []
            if procTicks > 0 {
                t = top.filter { !$0.name.isEmpty }.map { DayRow.Top(n: $0.name, v: $0.sum / Double(procTicks)) }
                t.sort { $0.v > $1.v }
                t = Array(t.prefix(IdleBaseline.topKeep))
            }
            return DayRow(day: day, mins: secs / 60, cpu: IdleBaseline.cpuValue(c),
                          ram: ram.median().map { UInt64($0) * ramStep + ramStep / 2 } ?? 0,
                          procs: procs.median() ?? 0,
                          disk: disk.median().map(IdleBaseline.logValue) ?? 0,
                          net: net.median().map(IdleBaseline.logValue) ?? 0, top: t)
        }
    }

    /// One day's idle fingerprint.
    public struct DayRow: Codable, Equatable, Sendable {
        public struct Top: Codable, Equatable, Sendable { public var n: String; public var v: Double }
        public var day: Int
        public var mins: Double
        /// Median idle CPU %.
        public var cpu: Double
        /// Median idle memory used, bytes.
        public var ram: UInt64
        /// Median process count (0 = never sampled).
        public var procs: Int
        /// Median background disk read+write, bytes/s.
        public var disk: Double
        /// Median network up+down, bytes/s.
        public var net: Double
        public var top: [Top]

        public init(day: Int, mins: Double, cpu: Double, ram: UInt64, procs: Int, disk: Double, net: Double, top: [Top] = []) {
            self.day = day; self.mins = mins; self.cpu = cpu; self.ram = ram; self.procs = procs; self.disk = disk; self.net = net; self.top = top
        }

        public var usable: Bool { mins >= IdleBaseline.usableMinutes }

        /// Combine two partial rows of the same day (before and after a restart), weighted by minutes.
        func merge(_ o: DayRow) -> DayRow {
            let a = max(mins, 0), b = max(o.mins, 0), t = max(a + b, 1e-9)
            func w(_ x: Double, _ y: Double) -> Double { (x * a + y * b) / t }
            let p = procs == 0 ? o.procs : (o.procs == 0 ? procs : Int(w(Double(procs), Double(o.procs)).rounded()))
            var tops: [Top] = top.map { Top(n: $0.n, v: $0.v * a / t) }
            for x in o.top {
                if let i = tops.firstIndex(where: { $0.n == x.n }) { tops[i].v += x.v * b / t } else { tops.append(Top(n: x.n, v: x.v * b / t)) }
            }
            tops.sort { $0.v > $1.v }
            return DayRow(day: day, mins: mins + o.mins, cpu: w(cpu, o.cpu), ram: UInt64(w(Double(ram), Double(o.ram))), procs: p,
                          disk: w(disk, o.disk), net: w(net, o.net), top: Array(tops.prefix(IdleBaseline.topKeep)))
        }
    }

    /// What kind of change a marker records.
    public enum MarkerKind: String, Codable, Sendable {
        case macos, apps, startup
        var noun: String {
            switch self {
            case .macos: return "macOS update"
            case .apps: return "app updates"
            case .startup: return "new background item"
            }
        }
        public var short: String {
            switch self {
            case .macos: return "macOS"
            case .apps: return "Apps"
            case .startup: return "Startup"
            }
        }
        public var glyph: InsightGlyph {
            switch self {
            case .macos: return .update
            case .apps: return .app
            case .startup: return .startup
            }
        }
    }

    /// Something changed on this Mac on `day`.
    public struct Marker: Codable, Equatable, Sendable {
        public var day: Int
        public var kind: MarkerKind
        public var label: String
        public init(day: Int, kind: MarkerKind, label: String) { self.day = day; self.kind = kind; self.label = label }
    }

    public enum Measure: Equatable, Sendable { case ram, cpu, disk, procs }

    /// One meaningful before/after change (medians of daily medians).
    public struct Change: Equatable, Sendable {
        public var metric: Measure
        public var before: Double
        public var after: Double
    }

    public struct Diff: Equatable, Sendable {
        public var changes: [Change]
        /// Idle processes after the marker that never showed up before it.
        public var newProcs: [String]
        public var isEmpty: Bool { changes.isEmpty && newProcs.isEmpty }
        public var worse: Bool { !newProcs.isEmpty || changes.contains { $0.after > $0.before } }
    }

    /// Last seen state of the Mac, to spot changes between daily probes.
    public struct Seen: Codable, Equatable, Sendable {
        public var build: String?
        public var version: String?
        /// Bundle id -> version.
        public var apps: [String: String]?
        public var startup: [String]?
        public init() {}
    }

    // MARK: state

    public private(set) var rows: [DayRow] = []
    public private(set) var markers: [Marker] = []
    public private(set) var seen = Seen()
    private var acc = Accum()
    private var procLeft = 0
    private var lastWindow: Double = -.infinity
    private var lastPartialSave = 0.0
    private var procsBefore = false
    private var dayStart = 0.0, dayEnd = 0.0
    public private(set) var dirty = false

    public init() {}

    /// The app should collect process lists this sample (an idle window is open).
    public var wantsProcs: Bool { procLeft > 0 }

    public func onSample(_ s: InsightSample) {
        // The local day, recomputed only when the sample leaves the cached one (no time zone
        // lookup per sample).
        if s.time < dayStart || s.time >= dayEnd {
            let day = InsightTime.day(s.time)
            dayStart = InsightTime.start(ofDay: day)
            dayEnd = InsightTime.start(ofDay: day + 1)
            if acc.day != day {
                closeDay()
                acc.reset(day)
            }
        }
        let idle = Self.isIdle(inputIdle: s.inputIdle, displayOn: s.displayOn, uptime: s.uptime, elapsed: s.elapsed, interval: s.interval)
        guard idle else {
            procLeft = 0
            procsBefore = false
            return
        }
        if procLeft == 0 && s.time - lastWindow >= Self.procEvery {
            lastWindow = s.time
            procLeft = Self.procWindow
        }
        acc.add(s, countProcs: s.procsSampled, procCPU: s.procsSampled && procsBefore)
        procsBefore = s.procsSampled
        if procLeft > 0 { procLeft -= 1 }
        if acc.secs - lastPartialSave >= Self.partialSaveSeconds {
            lastPartialSave = acc.secs
            dirty = true
        }
    }

    /// Move the finished day into `rows` (merged with an earlier part of the same day).
    private func closeDay() {
        guard let r = acc.row() else { return }
        put(r)
        lastPartialSave = 0
        dirty = true
    }

    private func put(_ r: DayRow) {
        if let i = rows.firstIndex(where: { $0.day == r.day }) {
            rows[i] = rows[i].merge(r)
        } else {
            rows.append(r)
            rows.sort { $0.day < $1.day }
            if rows.count > Self.maxRows { rows.removeFirst(rows.count - Self.maxRows) }
        }
    }

    /// Rows including today's partial one.
    public var allRows: [DayRow] {
        guard let r = acc.row() else { return rows }
        var out = rows
        if let i = out.firstIndex(where: { $0.day == r.day }) { out[i] = out[i].merge(r) } else { out.append(r) }
        return out
    }

    /// What the app read about the Mac (once a day). The first probe only records; later ones turn
    /// differences into markers. Pure apart from the state it updates.
    public func probe(build: String?, version: String?, apps: [String: String]?, appNames: [String: String] = [:], startup: [String]?, now: Double) {
        let day = InsightTime.day(now)
        var changed = false
        if let b = build {
            if let old = seen.build, old != b {
                add(Marker(day: day, kind: .macos, label: "macOS \(version ?? "") (\(b))".replacingOccurrences(of: "macOS  (", with: "macOS (")))
            }
            if seen.build != b { seen.build = b; seen.version = version; changed = true }
        }
        if let a = apps {
            if let old = seen.apps {
                let updated = a.keys.filter { k in old[k].map { $0 != a[k] } ?? false }.sorted()
                if !updated.isEmpty {
                    let names = updated.map { appNames[$0] ?? $0 }
                    let label = names.count <= 3 ? "Updated \(names.joined(separator: ", "))"
                        : "Updated \(names.prefix(2).joined(separator: ", ")) and \(names.count - 2) more apps"
                    add(Marker(day: day, kind: .apps, label: label))
                }
            }
            if seen.apps != a { seen.apps = a; changed = true }
        }
        if let st = startup {
            if let old = seen.startup {
                let new = st.filter { !old.contains($0) }
                if !new.isEmpty {
                    let label = new.count == 1 ? "New background item: \(new[0])" : "\(new.count) new background items: \(new.prefix(2).joined(separator: ", "))"
                    add(Marker(day: day, kind: .startup, label: InsightText.clip(label, 80)))
                }
            }
            if seen.startup != st { seen.startup = st; changed = true }
        }
        if changed { dirty = true }
    }

    public func add(_ m: Marker) {
        // One marker per kind and day: a second update the same day replaces the label.
        if let i = markers.firstIndex(where: { $0.day == m.day && $0.kind == m.kind }) {
            markers[i] = m
        } else {
            markers.append(m)
            markers.sort { $0.day < $1.day }
            if markers.count > Self.maxMarkers { markers.removeFirst(markers.count - Self.maxMarkers) }
        }
        dirty = true
    }

    // MARK: diff (pure)

    /// Median (mean of the middle two for an even count).
    public static func median(_ v: [Double]) -> Double? {
        guard !v.isEmpty else { return nil }
        let s = v.sorted(), n = s.count
        return n % 2 == 1 ? s[n / 2] : (s[n / 2 - 1] + s[n / 2]) / 2
    }

    /// Usable days within 14 days before and after a marker day (the day itself is mixed).
    public static func window(_ rows: [DayRow], _ day: Int) -> ([DayRow], [DayRow]) {
        (rows.filter { $0.usable && $0.day < day && $0.day + windowDays >= day },
         rows.filter { $0.usable && $0.day > day && $0.day <= day + windowDays })
    }

    /// Compare idle before vs after `day`. nil = not enough usable days on one side.
    public static func diff(_ rows: [DayRow], at day: Int) -> Diff? {
        let (b, a) = window(rows, day)
        guard b.count >= needDays, a.count >= needDays else { return nil }
        func both(_ f: (DayRow) -> Double?) -> (Double, Double)? {
            let x = b.compactMap(f), y = a.compactMap(f)
            guard x.count >= needDays, y.count >= needDays, let mx = median(x), let my = median(y) else { return nil }
            return (mx, my)
        }
        var ch: [Change] = []
        if case let (x, y)? = both({ $0.ram > 0 ? Double($0.ram) : nil }), abs(y - x) >= 300 * mb { ch.append(Change(metric: .ram, before: x, after: y)) }
        if case let (x, y)? = both({ $0.cpu }), abs(y - x) >= 1.5 && abs(y - x) >= 0.5 * x { ch.append(Change(metric: .cpu, before: x, after: y)) }
        if case let (x, y)? = both({ $0.disk }), max(x, y) - min(x, y) >= 200 * 1024 && max(x, y) >= 2 * min(x, y) {
            ch.append(Change(metric: .disk, before: x, after: y))
        }
        if case let (x, y)? = both({ $0.procs > 0 ? Double($0.procs) : nil }), abs(y - x) >= 15 { ch.append(Change(metric: .procs, before: x, after: y)) }
        var newProcs: [String] = []
        for r in a {
            for t in r.top where t.v >= 0.5 {
                let seenBefore = b.contains { $0.top.contains { $0.n.caseInsensitiveCompare(t.n) == .orderedSame } }
                if !seenBefore && !newProcs.contains(where: { $0.caseInsensitiveCompare(t.n) == .orderedSame }) { newProcs.append(t.n) }
            }
        }
        return Diff(changes: ch, newProcs: Array(newProcs.prefix(3)))
    }

    static func changeText(_ c: Change) -> String {
        switch c.metric {
        case .ram: return "idle memory \(InsightText.gbDelta(c.after - c.before))"
        case .cpu: return "idle CPU \(InsightText.pct(c.before)) to \(InsightText.pct(c.after))"
        case .disk: return "background disk \(InsightText.rate(c.before)) to \(InsightText.rate(c.after))"
        case .procs:
            let d = Int((c.after - c.before).rounded())
            return d > 0 ? "\(d) more processes" : "\(-d) fewer processes"
        }
    }

    /// "Since the 12 Nov macOS update: idle memory +1.1 GB, idle CPU 2% to 6%. New at idle: X."
    public static func headline(_ m: Marker, _ d: Diff) -> String {
        let when = "the \(InsightTime.dayLabel(m.day)) \(m.kind.noun)"
        if d.isEmpty { return InsightText.upperFirst("\(when) changed nothing at idle.") }
        let parts = d.changes.map(changeText)
        let new = d.newProcs.joined(separator: ", ")
        if parts.isEmpty { return "New at idle since \(when): \(new)." }
        var s = "Since \(when): \(parts.joined(separator: ", "))."
        if !new.isEmpty { s += " New at idle: \(new)." }
        return s
    }

    /// The page verdict from plain data. `rows` and `markers` oldest first.
    public static func verdict(_ rows: [DayRow], _ markers: [Marker]) -> (InsightTone, String) {
        let usable = rows.filter(\.usable)
        if usable.count < needDays {
            return (.learning, "Learning what idle looks like. \(usable.count) of \(needDays) days.")
        }
        for m in markers.reversed() {
            if let d = diff(rows, at: m.day) { return (d.isEmpty || !d.worse ? .good : .warn, headline(m, d)) }
        }
        if let m = markers.reversed().first(where: { window(rows, $0.day).0.count >= needDays }) {
            let after = window(rows, m.day).1.count
            if after < needDays && (rows.last.map { $0.day <= m.day + windowDays } ?? true) {
                return (.learning, "Watching the \(InsightTime.dayLabel(m.day)) \(m.kind.noun). \(after) of \(needDays) days after.")
            }
        }
        let recent = Array(usable.suffix(windowDays))
        return (.info, "Idle looks steady. \(steady(recent)).")
    }

    /// "CPU 2%, memory 5.1 GB, 410 processes" (medians).
    static func steady(_ rows: [DayRow]) -> String {
        var s = "CPU \(InsightText.pct(median(rows.map(\.cpu)) ?? 0))"
        if let r = median(rows.filter { $0.ram > 0 }.map { Double($0.ram) }) { s += ", memory \(InsightText.gb(r))" }
        if let p = median(rows.filter { $0.procs > 0 }.map { Double($0.procs) }) { s += ", \(Int(p.rounded())) processes" }
        return s
    }

    /// Item detail for a marker: what the diff found, or why there is none yet.
    static func markerDetail(_ rows: [DayRow], _ m: Marker) -> (InsightTone, String) {
        if let d = diff(rows, at: m.day) {
            if d.isEmpty { return (.good, "Nothing changed at idle.") }
            var parts = d.changes.map(changeText)
            if !d.newProcs.isEmpty { parts.append("new at idle: \(d.newProcs.joined(separator: ", "))") }
            return (d.worse ? .warn : .good, InsightText.upperFirst(parts.joined(separator: ", ")) + ".")
        }
        let (b, a) = window(rows, m.day)
        if b.count < needDays { return (.info, "Not enough idle days before it to compare.") }
        return (.learning, "Watching: \(a.count) of \(needDays) days after.")
    }

    public func panel(now: Double) -> InsightPanel {
        Self.panel(rows: allRows, markers: markers, now: now)
    }

    public static func panel(rows: [DayRow], markers: [Marker], now: Double) -> InsightPanel {
        let (tone, headline) = verdict(rows, markers)
        var p = InsightPanel(key: "baseline", title: "Before / After", tone: tone, headline: headline, itemsTitle: "Changes")
        let usable = rows.filter(\.usable)
        p.empty = rows.isEmpty && markers.isEmpty
        let today = InsightTime.day(now)
        if let r = rows.first(where: { $0.day == today }) {
            p.facts.append(.init("Idle today", "\(Int(r.mins.rounded())) min"))
        } else {
            p.facts.append(.init("Idle today", "None yet"))
        }
        p.facts.append(.init("Baseline", InsightText.plural(usable.count, "day")))
        if let m = markers.last { p.facts.append(.init("Last change", "\(m.label), \(InsightTime.dayLabel(m.day))")) }
        p.facts.append(.init("Counts as idle", "No input for 5 min, display on"))

        // Before / after for the newest marker with a diff, else today against the baseline.
        var cmp: [InsightVisual.CompareRow] = []
        let latestDiff = markers.reversed().lazy.compactMap { m in diff(rows, at: m.day).map { (m, $0) } }.first
        var before: [DayRow] = [], after: [DayRow] = []
        if let ld = latestDiff {
            (before, after) = window(rows, ld.0.day)
        } else {
            before = Array(usable.filter { $0.day != today }.suffix(windowDays))
            after = rows.filter { $0.day == today }
        }
        if !before.isEmpty && !after.isEmpty {
            func row(_ label: String, _ f: (DayRow) -> Double?, _ fmt: (Double) -> String, _ same: (Double, Double) -> Bool) {
                guard let x = median(before.compactMap(f)), let y = median(after.compactMap(f)) else { return }
                cmp.append(.init(label, before: fmt(x), after: fmt(y), trend: same(x, y) ? 0 : (y > x ? 1 : -1)))
            }
            row("CPU", { $0.cpu }, InsightText.pct) { abs($1 - $0) < max(1.5, 0.5 * $0) }
            row("Memory", { $0.ram > 0 ? Double($0.ram) : nil }, InsightText.gb) { abs($1 - $0) < 300 * mb }
            row("Processes", { $0.procs > 0 ? Double($0.procs) : nil }, { "\(Int($0.rounded()))" }) { abs($1 - $0) < 15 }
            row("Background disk", { $0.disk }, InsightText.rate) { max($0, $1) - min($0, $1) < 200 * 1024 || max($0, $1) < 2 * min($0, $1) }
            row("Network", { $0.net }, InsightText.rate) { max($0, $1) - min($0, $1) < 200 * 1024 || max($0, $1) < 2 * min($0, $1) }
        }
        if !cmp.isEmpty { p.visual = .compare(cmp) }

        let pts = Array(usable.filter { $0.ram > 0 }.suffix(30))
        if pts.count >= 2 {
            var marks: [InsightChart.Marker] = []
            for m in markers where m.day >= pts[0].day {
                if let i = pts.firstIndex(where: { $0.day >= m.day }), !marks.contains(where: { $0.index == i }) {
                    marks.append(.init(i, m.kind.short, tone: .info))
                }
            }
            p.chart = InsightChart(label: "Idle memory per day", points: pts.map { Double($0.ram) / gb }, unit: "GB", markers: marks, bars: true,
                                   xLabels: InsightTime.daySpan(pts[0].day, pts[pts.count - 1].day, now: now))
        }
        p.items = markers.reversed().map { m in
            let (tone, detail) = markerDetail(rows, m)
            return InsightItem(t: InsightTime.start(ofDay: m.day) + 43_200, tone: tone, glyph: m.kind.glyph, title: m.label, detail: detail)
        }
        return p
    }

    // MARK: persistence

    public struct Saved: Codable {
        var rows: [DayRow]
        var markers: [Marker]
        var seen: Seen
    }

    public func save() -> Saved {
        dirty = false
        return Saved(rows: allRows, markers: markers, seen: seen)
    }

    public func load(_ s: Saved) {
        rows = Array(s.rows.sorted { $0.day < $1.day }.suffix(Self.maxRows))
        markers = Array(s.markers.sorted { $0.day < $1.day }.suffix(Self.maxMarkers))
        seen = s.seen
    }

    /// Demo / tests: replace the data.
    public func set(rows: [DayRow], markers: [Marker]) {
        self.rows = rows
        self.markers = markers
    }
}
