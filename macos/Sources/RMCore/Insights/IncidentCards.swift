import Foundation

/// Incident Cards: spikes the user may have missed, written down with their cause.
/// "CPU held at 97% for 3 min. Safari 38%, disk 100%."
///
/// Per sample we only run a few threshold checks on the tick just pushed to the ring (`Hold.step`
/// per condition, O(1)). While any condition is pending or active, `wantsProcs` asks the app for
/// process lists so the ring holds a culprit. When every condition has ended (plus a short
/// linger), the overlapping conditions become one card; only then are peaks and culprits read
/// from the ring. Diagnostic reports (crashes, hangs, panics, macOS closing apps for memory)
/// become cards at once, fused with what the ring saw at that moment.
public final class IncidentCards {
    // Thresholds (seconds / percent).
    static let cpuHigh: UInt8 = 85, cpuNeed: UInt32 = 30
    static let diskHigh: UInt8 = 95, diskNeed: UInt32 = 20
    static let ramHigh: UInt8 = 95, ramNeed: UInt32 = 10, ramRise: UInt8 = 20, ramRiseWindow: UInt32 = 60
    static let fanRise = 1.4, fanFloor = 1500.0, fanNeed: UInt32 = 60, fanWindow = 300, fanMinSamples = 60, fanBaseEvery: UInt32 = 30
    static let hotNeed: UInt32 = 20
    /// A condition may drop out this long without ending (one noisy sample).
    static let grace: UInt32 = 3
    /// After the last condition ends, wait (and keep sampling processes) before writing the card.
    static let linger: UInt32 = 5
    static let cooldown: UInt32 = 10 * 60
    static let awayToastMin: UInt32 = 120
    static let toastsPerDay = 3
    static let keep: Double = 7 * 86_400
    static let maxCards = 60

    /// What a card is about. The first five are load conditions from the ring (a bit in
    /// `Card.mask`); the rest come from diagnostic reports.
    public enum Kind: Int, Codable, CaseIterable, Sendable {
        case cpu = 0, disk, memory, fan, hot
        case crash, hang, panic, jetsam, cpuReport, wakeReport, writeReport

        static let load: [Kind] = [.cpu, .disk, .memory, .fan, .hot]
        /// Which load kind leads a merged card.
        static let priority: [Kind] = [.hot, .cpu, .disk, .memory, .fan]
        var bit: UInt8 { 1 << UInt8(rawValue) }
        var isLoad: Bool { rawValue < 5 }

        /// Short chart-marker label.
        public var short: String {
            switch self {
            case .cpu: return "CPU"
            case .disk: return "Disk"
            case .memory: return "Memory"
            case .fan: return "Fan"
            case .hot: return "Hot"
            case .crash: return "Crash"
            case .hang: return "Hang"
            case .panic: return "Restart"
            case .jetsam: return "Memory"
            case .cpuReport: return "CPU"
            case .wakeReport: return "Wakes"
            case .writeReport: return "Writes"
            }
        }

        public var glyph: InsightGlyph {
            switch self {
            case .cpu, .cpuReport: return .cpu
            case .disk, .writeReport: return .disk
            case .memory, .jetsam: return .memory
            case .fan: return .fan
            case .hot: return .heat
            case .crash: return .crash
            case .hang: return .hang
            case .panic: return .panic
            case .wakeReport: return .wake
            }
        }
    }

    /// One finished incident.
    public struct Card: Codable, Equatable, Sendable {
        /// Start, unix seconds.
        public var t: Double
        public var dur: Double
        public var kind: Kind
        /// All load kinds that were part of it.
        public var mask: UInt8
        /// A crash / panic (vs. plain load).
        public var bad: Bool
        public var away: Bool
        /// Main sentence without a final period: "CPU held at 97% for 3 min".
        public var what: String
        /// Facts as chips: "Safari 38%", "Disk 100%".
        public var chips: [String]
        /// Peaks and culprits.
        public var detail: String

        /// "CPU held at 97% for 3 min. Safari 38%, disk 100%."
        public var sentence: String {
            chips.isEmpty ? "\(what)." : "\(what). \(chips.joined(separator: ", "))."
        }
    }

    /// Something macOS reported (from the DiagnosticReports folders).
    public struct Report: Equatable, Sendable {
        public var kind: Kind
        public var app: String
        public var t: Double
        public init(kind: Kind, app: String, t: Double) { self.kind = kind; self.app = app; self.t = t }
    }

    /// A threshold that must hold for a while. Times are unix seconds.
    struct Hold {
        var since: UInt32?
        var lastTrue: UInt32 = 0
        var active = false

        enum Step: Equatable { case none, began(UInt32), ended(UInt32, UInt32) }

        /// Feed one sample. `instant` makes the condition active at once.
        mutating func step(_ t: UInt32, _ cond: Bool, need: UInt32, instant: Bool) -> Step {
            if cond {
                if since == nil { since = t }
                let s = since!
                lastTrue = t
                if !active && (instant || t &- s &+ 1 >= need) {
                    active = true
                    return .began(s)
                }
                return .none
            } else if since != nil && t > lastTrue &+ IncidentCards.grace {
                return end()
            }
            return .none
        }

        /// Stop now (condition gone, or the Mac slept).
        mutating func end() -> Step {
            let h = self
            self = Hold()
            if let s = h.since, h.active { return .ended(s, h.lastTrue) }
            return .none
        }

        var busy: Bool { since != nil }
    }

    /// An incident being collected (one or more overlapping conditions).
    struct Draft {
        var start: UInt32 = 0
        var end: UInt32 = 0
        var mask: UInt8 = 0
        /// Per load kind: (start, end); (0, 0) = not part of it.
        var spans = [(UInt32, UInt32)](repeating: (0, 0), count: 5)

        mutating func add(_ k: Kind, _ s: UInt32, _ now: UInt32) {
            if mask == 0 { start = s }
            mask |= k.bit
            start = min(start, s)
            end = max(end, now)
            let sp = spans[k.rawValue]
            spans[k.rawValue] = sp == (0, 0) ? (s, now) : (min(sp.0, s), max(sp.1, now))
        }

        mutating func touch(_ k: Kind, _ now: UInt32) {
            guard has(k) else { return }
            spans[k.rawValue].1 = max(spans[k.rawValue].1, now)
            end = max(end, now)
        }

        func has(_ k: Kind) -> Bool { mask & k.bit != 0 }
    }

    /// What the ring saw over a draft's span.
    struct Facts {
        var cpu: UInt8 = 0
        var ram: UInt8 = 0
        var disk: UInt8?
        var temp: UInt8?
        var fan: UInt16?
        var pressure: UInt8 = 0
        var thermal: UInt8 = 0
        var away = false
        var top: [(String, Double)] = []
        var io: String?
    }

    public private(set) var cards: [Card] = []
    private var holds = [Hold](repeating: Hold(), count: 5)
    private var draft: Draft?
    /// End (unix s) of the last card per kind, for the cooldown.
    private var lastEnd = [UInt32?](repeating: nil, count: Kind.allCases.count)
    /// Report cooldown keys (crash per app) -> time.
    private var reportCool: [(String, Double)] = []
    /// (t, ram %) increasing minima over the last minute, for the rise check.
    private var ramMin: [(UInt32, UInt8)] = []
    private var fanBase: Double?
    private var fanBaseAt: UInt32 = 0
    private var pending: [InsightNotice] = []
    private var toastDay = 0
    private var toastCount = 0
    /// Per-minute CPU peak for the last hour (chart): (minute number, value).
    private var minutes = [(UInt32, UInt8)](repeating: (.max, 0), count: 60)
    /// Context markers (sleep, wake, unplugged), newest last, last 24 h.
    public private(set) var context: [(t: Double, label: String)] = []
    private var lastOnBattery: Bool?
    public private(set) var dirty = false

    public init() {
        ramMin.reserveCapacity(130)
    }

    /// Per sample, right after `ring.push`. A handful of comparisons; ring aggregation only when
    /// a card is written.
    public func onSample(_ s: InsightSample, ring: InsightRing) -> [InsightNotice] {
        guard let t = ring.last else { return [] }
        let now = t.t
        chartPoint(t)
        let onBattery = t.has(InsightRing.Flag.onBattery)
        if let was = lastOnBattery, was != onBattery {
            addContext(t.time, onBattery ? "Unplugged" : "Plugged in")
        }
        lastOnBattery = s.battery == nil ? nil : onBattery
        if t.has(InsightRing.Flag.gap) {
            // The Mac slept: conditions end at their last true sample.
            for k in Kind.load { apply(k, holds[k.rawValue].end(), now) }
            ramMin.removeAll(keepingCapacity: true)
        } else {
            checkLoad(t, now, ring)
        }
        maybeFinalize(now, ring)
        return flushNotices(s.time)
    }

    private func checkLoad(_ t: InsightRing.Tick, _ now: UInt32, _ ring: InsightRing) {
        let rise = ramRose(now, t.ram)
        let memHigh = t.ram >= Self.ramHigh || t.pressure >= 1
        let fanUp = fanIsUp(t, now, ring)
        stepHold(.cpu, now, t.cpu >= Self.cpuHigh, Self.cpuNeed, false)
        stepHold(.disk, now, t.disk != InsightRing.none8 && t.disk >= Self.diskHigh, Self.diskNeed, false)
        stepHold(.memory, now, memHigh || rise, Self.ramNeed, rise)
        stepHold(.fan, now, fanUp, Self.fanNeed, false)
        stepHold(.hot, now, t.thermal >= 2, Self.hotNeed, false)
    }

    @inline(__always)
    private func stepHold(_ k: Kind, _ now: UInt32, _ cond: Bool, _ need: UInt32, _ instant: Bool) {
        let st = holds[k.rawValue].step(now, cond, need: need, instant: instant)
        apply(k, st, now)
    }

    private func apply(_ k: Kind, _ st: Hold.Step, _ now: UInt32) {
        switch st {
        case .began(let since):
            if draft == nil { draft = Draft() }
            draft!.add(k, since, now)
        case .ended(_, let last):
            draft?.touch(k, last)
        case .none:
            let h = holds[k.rawValue]
            if h.active { draft?.touch(k, h.lastTrue) }
        }
    }

    /// Memory rose by `ramRise` points within the last minute (monotonic min queue).
    private func ramRose(_ now: UInt32, _ ram: UInt8) -> Bool {
        while let l = ramMin.last, l.1 >= ram { ramMin.removeLast() }
        if ramMin.count >= 128 { ramMin.removeFirst() }
        ramMin.append((now, ram))
        while let f = ramMin.first, now &- f.0 > Self.ramRiseWindow, now >= f.0 { ramMin.removeFirst() }
        guard let f = ramMin.first else { return false }
        return ram >= f.1 && ram - f.1 >= Self.ramRise
    }

    /// Fan at least 40% over its 5 min median. The median is refreshed every 30 s, and not while
    /// the fan condition is running (so a long spin-up does not become the new normal).
    private func fanIsUp(_ t: InsightRing.Tick, _ now: UInt32, _ ring: InsightRing) -> Bool {
        guard t.fanRPM != InsightRing.none16 else { return false }
        if !holds[Kind.fan.rawValue].busy && (fanBase == nil || now &- fanBaseAt >= Self.fanBaseEvery) {
            fanBaseAt = now
            fanBase = Self.fanMedian(ring)
        }
        guard let b = fanBase else { return false }
        return Double(t.fanRPM) >= max(b, Self.fanFloor) * Self.fanRise
    }

    static func fanMedian(_ ring: InsightRing) -> Double? {
        let v = ring.series(.fan, last: fanWindow).filter { !$0.isNaN }.sorted()
        return v.count < fanMinSamples ? nil : v[v.count / 2]
    }

    private func maybeFinalize(_ now: UInt32, _ ring: InsightRing) {
        guard let d = draft else { return }
        if holds.contains(where: \.busy) || now &- d.end < Self.linger { return }
        draft = nil
        let fresh = Kind.load.filter { k in
            d.has(k) && (lastEnd[k.rawValue].map { d.start &- $0 >= Self.cooldown || d.start < $0 } ?? true)
        }
        for k in Kind.load where d.has(k) { lastEnd[k.rawValue] = d.end }
        guard let primary = Kind.priority.first(where: { fresh.contains($0) }) else { return }
        let f = Self.facts(ring, from: d.start, to: d.end)
        let (what, chips, detail) = Self.cardText(primary, d, f, context: contextNear(Double(d.start)))
        let sp = d.spans[primary.rawValue]
        let card = Card(t: Double(d.start), dur: Double(sp.1 &- sp.0 &+ 1), kind: primary, mask: d.mask, bad: false,
                        away: f.away, what: what, chips: chips, detail: detail)
        if card.away && card.dur >= Double(Self.awayToastMin) {
            queue(InsightNotice(key: "incidents", title: "While you were away", text: card.sentence))
        }
        add(card)
    }

    static func facts(_ ring: InsightRing, from: UInt32, to: UInt32) -> Facts {
        var f = Facts()
        var n = 0, idle = 0
        ring.forEach(from: Double(from), to: Double(to)) { t in
            n += 1
            if t.has(InsightRing.Flag.idle) { idle += 1 }
            f.cpu = max(f.cpu, t.cpu)
            f.ram = max(f.ram, t.ram)
            f.pressure = max(f.pressure, t.pressure)
            f.thermal = max(f.thermal, t.thermal)
            if t.disk != InsightRing.none8 { f.disk = max(f.disk ?? 0, t.disk) }
            if t.temp != InsightRing.none8 { f.temp = max(f.temp ?? 0, t.temp) }
            if t.fanRPM != InsightRing.none16 { f.fan = max(f.fan ?? 0, t.fanRPM) }
        }
        f.away = n > 0 && idle * 2 > n
        // Culprits over the incident and the short linger after it.
        f.top = ring.topCPU(from: Double(from), to: Double(to) + Double(linger), k: 3).filter { $0.1 >= 1 }
        f.io = ring.topIO(from: Double(from), to: Double(to) + Double(linger))
        return f
    }

    static let pressureWords = ["normal", "high", "critical"]
    static let thermalWords = ["nominal", "fair", "serious", "critical"]

    /// Card text for a finished draft: (what, chips, detail). Pure: used by tests directly.
    static func cardText(_ primary: Kind, _ d: Draft, _ f: Facts, context: String?) -> (String, [String], String) {
        let sp = d.spans[primary.rawValue]
        let pdur = InsightText.dur(Double(sp.1 &- sp.0 &+ 1))
        let disk = f.disk ?? 0
        let what: String
        switch primary {
        case .cpu: what = "CPU held at \(f.cpu)% for \(pdur)"
        case .disk: what = "Disk busy at \(disk)% for \(pdur)"
        case .memory:
            if f.pressure >= 1 { what = "Memory pressure \(pressureWords[Int(f.pressure)]) for \(pdur)" }
            else if f.ram >= ramHigh { what = "Memory at \(f.ram)% for \(pdur)" }
            else { what = "Memory jumped to \(f.ram)%" }
        case .fan: what = f.fan.map { "Fans up to \($0) rpm for \(pdur)" } ?? "Fans up for \(pdur)"
        default: what = "Running hot for \(pdur). macOS slowed the Mac down"
        }
        // Other conditions in the same card, as short facts.
        var fx: [String] = []
        for k in Kind.priority where k != primary && d.has(k) {
            switch k {
            case .cpu: fx.append("CPU \(f.cpu)%")
            case .disk: fx.append("Disk \(disk)%")
            case .memory: fx.append(f.pressure >= 1 ? "Memory pressure \(pressureWords[Int(f.pressure)])" : "Memory \(f.ram)%")
            case .hot: fx.append("Hot")
            default: fx.append("Fans up")
            }
        }
        let diskBusy = d.has(.disk)
        let cpuName = f.top.first.flatMap { $0.1 >= 5 ? $0 : nil }
        let ioName = diskBusy ? f.io : nil
        var chips: [String] = []
        if primary == .disk {
            if let io = ioName { chips.append(io) } else if let c = cpuName { chips.append("\(c.0) \(Int(c.1.rounded()))% CPU") }
            chips += fx
        } else {
            if let c = cpuName { chips.append("\(c.0) \(Int(c.1.rounded()))%") }
            chips += fx
            if let io = ioName, io != cpuName?.0 { chips.append(io) }
        }
        if let c = context { chips.append(c) }
        if f.away { chips.append("While you were away") }

        var peaks = ["CPU \(f.cpu)%", "memory \(f.ram)%"]
        if let v = f.disk { peaks.append("disk \(v)%") }
        if let v = f.temp { peaks.append("CPU \(v) °C") }
        if let v = f.fan { peaks.append("fans \(v) rpm") }
        if f.thermal > 0 { peaks.append("thermal \(thermalWords[Int(f.thermal)])") }
        var detail = "Peaks: \(peaks.joined(separator: ", "))."
        if !f.top.isEmpty {
            detail += " Top CPU: " + f.top.map { "\($0.0) \(Int($0.1.rounded()))%" }.joined(separator: ", ") + "."
        }
        if let io = f.io { detail += " Top disk: \(io)." }
        return (what, chips, InsightText.clip(detail, 240))
    }

    // MARK: reports and context

    /// A diagnostic report arrived (or was found at start, `fresh` false): a card at once, fused
    /// with what the ring saw then.
    public func onReport(_ r: Report, ring: InsightRing, now: Double, fresh: Bool) {
        guard !r.kind.isLoad, now - r.t <= Self.keep else { return }
        if cards.contains(where: { $0.kind == r.kind && abs($0.t - r.t) < 1 }) { return }
        let key = ([.crash, .hang, .cpuReport, .wakeReport, .writeReport] as [Kind]).contains(r.kind) ? "\(r.kind.rawValue):\(r.app)" : "\(r.kind.rawValue)"
        if let i = reportCool.firstIndex(where: { $0.0 == key }) {
            if r.t - reportCool[i].1 < Double(Self.cooldown) && r.t >= reportCool[i].1 { return }
            reportCool[i].1 = r.t
        } else {
            if reportCool.count >= 32 { reportCool.removeFirst() }
            reportCool.append((key, r.t))
        }
        let app = r.app.isEmpty ? "An app" : InsightText.clip(r.app, 40)
        let what: String
        switch r.kind {
        case .crash: what = "\(app) quit unexpectedly"
        case .hang: what = "\(app) stopped responding"
        case .panic: what = "Your Mac restarted because of a problem"
        case .jetsam: what = "macOS closed apps to free memory"
        case .cpuReport: what = "\(app) used a lot of CPU in the background"
        case .wakeReport: what = "\(app) woke the Mac too often"
        default: what = "\(app) wrote a lot to disk"
        }
        var chips: [String] = []
        var detail = ""
        if let t = ring.at(r.t, within: 5) {
            chips = ["CPU \(t.cpu)%", "Memory \(t.ram)%"]
            if t.pressure >= 1 { chips.append("Memory pressure \(Self.pressureWords[Int(t.pressure)])") }
            if t.disk != InsightRing.none8 && t.disk >= 50 { chips.append("Disk \(t.disk)%") }
            if let c = ring.topCPU(from: r.t - 30, to: r.t + 5, k: 1).first, c.1 >= 5, c.0 != r.app {
                chips.append("\(c.0) \(Int(c.1.rounded()))% CPU")
            }
            detail = "At that moment: " + chips.joined(separator: ", ") + "."
        }
        if let c = contextNear(r.t) { chips.append(c) }
        let bad = ([.crash, .panic, .jetsam] as [Kind]).contains(r.kind)
        let card = Card(t: r.t, dur: 0, kind: r.kind, mask: 0, bad: bad, away: false, what: what, chips: chips, detail: detail)
        lastEnd[r.kind.rawValue] = UInt32(clamping: Int64(r.t))
        add(card)
        if fresh && (r.kind == .panic || r.kind == .jetsam) && cards.contains(where: { $0.kind == r.kind && $0.t == r.t }) {
            queue(InsightNotice(key: "incidents", title: what, text: card.chips.isEmpty ? "Open Incident Cards for details." : card.sentence))
        }
    }

    /// Sleep, wake, display and power markers: shown on the chart and named on nearby cards.
    public func addContext(_ t: Double, _ label: String) {
        if context.count >= 64 { context.removeFirst() }
        context.append((t, label))
    }

    /// "just after waking" when a card starts within 2 minutes after a wake.
    func contextNear(_ t: Double) -> String? {
        guard let c = context.last(where: { $0.t <= t + 1 && t - $0.t <= 120 }) else { return nil }
        switch c.label {
        case "Wake": return "Just after waking"
        case "Unplugged": return "Just after unplugging"
        case "Plugged in": return "Just after plugging in"
        default: return nil
        }
    }

    private func add(_ card: Card) {
        let cutoff = card.t - Self.keep
        cards.removeAll { $0.t < cutoff }
        let at = cards.firstIndex { $0.t > card.t } ?? cards.count
        cards.insert(card, at: at)
        if cards.count > Self.maxCards { cards.removeFirst(cards.count - Self.maxCards) }
        dirty = true
    }

    private func queue(_ n: InsightNotice) {
        if pending.count < 5 { pending.append(n) }
    }

    /// Queued notices, at most `toastsPerDay` per local day.
    private func flushNotices(_ now: Double) -> [InsightNotice] {
        guard !pending.isEmpty else { return [] }
        let day = InsightTime.day(now)
        if day != toastDay { toastDay = day; toastCount = 0 }
        let room = max(Self.toastsPerDay - toastCount, 0)
        let out = Array(pending.prefix(room))
        pending.removeAll()
        toastCount += out.count
        if !out.isEmpty { dirty = true }
        return out
    }

    private func chartPoint(_ t: InsightRing.Tick) {
        let m = t.t / 60
        let i = Int(m % 60)
        if minutes[i].0 != m { minutes[i] = (m, 0) }
        minutes[i].1 = max(minutes[i].1, t.cpu)
    }

    /// True while any condition is pending or active (or a card is about to be written), so the
    /// app samples the processes that will be named as the culprit.
    public var wantsProcs: Bool { draft != nil || holds.contains(where: \.busy) }

    // MARK: persistence

    public struct Saved: Codable {
        var cards: [Card]
        var toastDay: Int
        var toastCount: Int
    }

    public func save() -> Saved {
        dirty = false
        return Saved(cards: cards, toastDay: toastDay, toastCount: toastCount)
    }

    public func load(_ s: Saved, now: Double) {
        cards = Array(s.cards.filter { $0.t + Self.keep >= now && !$0.what.isEmpty }.sorted { $0.t < $1.t }.suffix(Self.maxCards))
        for c in cards {
            let end = UInt32(clamping: Int64(c.t + c.dur))
            lastEnd[c.kind.rawValue] = max(lastEnd[c.kind.rawValue] ?? 0, end)
        }
        toastDay = s.toastDay
        toastCount = min(max(s.toastCount, 0), 100)
    }

    // MARK: panel

    public func panel(now: Double) -> InsightPanel {
        let recent = cards.filter { $0.t + 86_400 >= now }
        let today = InsightTime.day(now)
        let nToday = recent.filter { InsightTime.day($0.t) == today }.count
        var p = InsightPanel(key: "incidents", title: "Incident Cards", tone: .good, headline: "", itemsTitle: "Recent incidents")
        if let last = recent.last {
            let lead = nToday > 0 ? "\(InsightText.plural(nToday, "incident")) today" : "\(InsightText.plural(recent.count, "incident")) in the last 24 hours"
            p.tone = recent.contains(where: \.bad) ? .bad : .warn
            p.headline = "\(lead). Last at \(InsightTime.clock(last.t)): \(last.what)."
        } else if cards.isEmpty {
            p.headline = "Quiet. Nothing odd so far."
            p.empty = true
        } else {
            p.headline = "Quiet. Nothing odd in the last 24 hours."
        }
        p.facts.append(.init("Last 24 hours", "\(recent.count)"))
        p.facts.append(.init("Last 7 days", "\(cards.count)"))
        let causes = Dictionary(grouping: cards.compactMap { c -> String? in
            guard let chip = c.chips.first, chip.hasSuffix("%"), !["CPU ", "Memory ", "Disk "].contains(where: { chip.hasPrefix($0) }) else { return nil }
            return chip.split(separator: " ").dropLast().joined(separator: " ")
        }, by: { $0 }).max { $0.value.count < $1.value.count }
        if let c = causes, c.value.count >= 2 { p.facts.append(.init("Most often", "\(c.key), \(c.value.count) times")) }
        p.facts.append(.init("Watching", "CPU, memory, disk, heat, fans, crash reports"))
        p.chart = chart(now: now)
        p.items = cards.reversed().map { c in
            InsightItem(t: c.t, tone: c.bad ? .bad : (c.kind.isLoad ? .warn : .info), glyph: c.kind.glyph,
                        title: c.what, detail: c.detail, chips: c.chips)
        }
        return p
    }

    /// CPU % over the last hour, one slot per minute (peak), with incident and wake markers.
    func chart(now: Double) -> InsightChart? {
        let nowM = UInt32(clamping: Int64(now / 60))
        guard nowM >= 59 else { return nil }
        let first = nowM - 59
        var points: [Double] = []
        var filled = 0
        for m in first...nowM {
            let (id, v) = minutes[Int(m % 60)]
            if id == m { points.append(Double(v)); filled += 1 } else { points.append(.nan) }
        }
        guard filled >= 2 else { return nil }
        var markers: [InsightChart.Marker] = []
        for c in cards {
            let m = UInt32(clamping: Int64(c.t / 60))
            if m >= first && m <= nowM { markers.append(.init(Int(m - first), c.kind.short, tone: c.bad ? .bad : .warn)) }
        }
        for c in context {
            let m = UInt32(clamping: Int64(c.t / 60))
            if m >= first && m <= nowM { markers.append(.init(Int(m - first), c.label, tone: .info)) }
        }
        return InsightChart(label: "CPU, last hour", points: points, max: 100, unit: "%", markers: markers, slots: 60, xLabels: InsightTime.lastHour)
    }
}

/// Which diagnostic reports become cards, from the file name and (for .ips files) the first line.
public enum DiagnosticReport {
    /// nil = not a report we show (analytics, stackshots, user faults).
    public static func classify(fileName: String, header: String?) -> (IncidentCards.Kind, String)? {
        let lower = fileName.lowercased()
        if lower.hasPrefix("excuserfault") || lower.hasPrefix("stacks-") || lower.hasPrefix("analytics") || lower.hasPrefix(".") { return nil }
        let fromName = appName(fileName)
        if lower.contains("cpu_resource") { return (.cpuReport, fromName) }
        if lower.contains("wakeups_resource") { return (.wakeReport, fromName) }
        if lower.contains("diskwrites_resource") { return (.writeReport, fromName) }
        if lower.hasSuffix(".panic") || lower.hasPrefix("kernel-") || lower.hasPrefix("panic-") { return (.panic, "") }
        if lower.hasPrefix("jetsamevent") { return (.jetsam, "") }
        if lower.hasSuffix(".hang") || lower.hasSuffix(".spin") || lower.contains("_hang") { return (.hang, fromName) }
        if lower.hasSuffix(".crash") { return (.crash, fromName) }
        guard lower.hasSuffix(".ips") else { return nil }
        let h = header.map(parseHeader) ?? [:]
        let app = (h["app_name"] ?? h["name"]).map(clean) ?? fromName
        switch h["bug_type"] ?? "" {
        case "309", "109": return (.crash, app)
        case "210", "110": return (.panic, "")
        case "298": return (.jetsam, "")
        case "": return header == nil ? (.crash, app) : nil
        default: return nil
        }
    }

    /// The JSON object on the first line of an .ips file, string values only.
    static func parseHeader(_ line: String) -> [String: String] {
        guard let data = line.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return [:] }
        var out: [String: String] = [:]
        for (k, v) in obj {
            if let s = v as? String { out[k] = s } else if let n = v as? NSNumber { out[k] = n.stringValue }
        }
        return out
    }

    /// "Safari" from "Safari-2024-11-12-140212.ips" or "Safari_2024-11-12-140212_Mac.hang".
    public static func appName(_ fileName: String) -> String {
        let chars = Array(fileName)
        // Find "-YYYY-" / "_YYYY-" (a date) and take what comes before.
        var i = 1
        while i + 5 < chars.count {
            if (chars[i] == "-" || chars[i] == "_" || chars[i] == "."),
               chars[i + 1...i + 4].allSatisfy(\.isNumber), chars[i + 5] == "-" {
                return clean(String(chars[0..<i]))
            }
            i += 1
        }
        return clean(fileName.components(separatedBy: ".").first ?? fileName)
    }

    static func clean(_ s: String) -> String {
        var n = s
        for suffix in [".cpu_resource", ".wakeups_resource", ".diskwrites_resource", ".app"] where n.hasSuffix(suffix) {
            n = String(n.dropLast(suffix.count))
        }
        return n.trimmingCharacters(in: .whitespaces)
    }
}
