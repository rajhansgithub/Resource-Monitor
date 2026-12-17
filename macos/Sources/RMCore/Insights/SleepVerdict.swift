import Foundation

/// Sleep Verdict: what happened while the display was off or the Mac slept.
///
/// A "night" starts at the first of display sleep / system sleep and ends when the display is
/// back on. Nights shorter than 10 minutes are dropped.
///
/// Awake share for free: macOS freezes our process while the Mac really sleeps. Samples keep
/// coming (every ~5 s with the displays asleep) only while it is awake with the display off, or
/// during a dark wake (Power Nap, network or maintenance wakes). So normal sample gaps add up to
/// "awake" time, a big gap means "asleep", and a burst after a big gap is one dark wake.
///
/// Battery: the snapshot's percent, plus mAh from the app's reader when the battery reports it,
/// read at the start, at the end and once a minute while a night is awake on battery.
///
/// Bag Guard (off by default): lid closed, on battery, awake, and draining at 8 %/h or more over
/// the last 10 minutes -> put the Mac to sleep once (the app runs it; with the password given,
/// sleep on battery is hibernation, so it stays off).
public final class SleepVerdict {
    static let minNight: Double = 10 * 60
    static let noticeMin: Double = 20 * 60
    /// A late wake reason may attach to the latest night for this long after it ended.
    static let attachWindow: Double = 120
    static let readEvery: Double = 60
    static let maxNights = 14
    static let maxReads = 12
    static let maxProcs = 24
    static let minCulpritCPU: Double = 10
    static let goodRate = 1.5
    static let warnRate = 4.0
    static let guardRate = 8.0
    static let guardWindow: Double = 10 * 60
    static let guardMinSpan: Double = 9 * 60

    /// One battery read.
    public struct BatteryRead: Equatable, Sendable {
        public var present = false
        public var onAC = true
        public var percent: Double?
        /// Remaining charge, mAh (finer than percent), and full charge, when reported.
        public var mah: Double?
        public var maxMah: Double?
        public init(present: Bool = false, onAC: Bool = true, percent: Double? = nil, mah: Double? = nil, maxMah: Double? = nil) {
            self.present = present; self.onAC = onAC; self.percent = percent; self.mah = mah; self.maxMah = maxMah
        }
    }

    /// One recorded night (persisted).
    public struct Night: Codable, Equatable, Sendable {
        public var start: Double
        public var end: Double
        /// Seconds awake.
        public var awake: Double
        public var darkWakes: Int
        /// A battery was present.
        public var battery: Bool
        /// On power at any point of the night.
        public var onAC: Bool
        public var pct0: Double?
        public var pct1: Double?
        public var mah0: Double?
        public var mah1: Double?
        public var mahMax: Double?
        /// Busiest process while awake, and its CPU-seconds.
        public var culprit: String?
        public var culpritCPU: Double
        /// What woke the Mac, in plain words.
        public var wake: String?
        /// Sleep confirmed (a long gap or a system sleep event).
        public var slept: Bool
        /// Bag Guard put the Mac to sleep at this time.
        public var guardAt: Double?

        public init(start: Double, end: Double, awake: Double, darkWakes: Int = 0, battery: Bool, onAC: Bool, pct0: Double? = nil, pct1: Double? = nil,
                    mah0: Double? = nil, mah1: Double? = nil, mahMax: Double? = nil, culprit: String? = nil, culpritCPU: Double = 0,
                    wake: String? = nil, slept: Bool = true, guardAt: Double? = nil) {
            self.start = start; self.end = end; self.awake = awake; self.darkWakes = darkWakes; self.battery = battery; self.onAC = onAC
            self.pct0 = pct0; self.pct1 = pct1; self.mah0 = mah0; self.mah1 = mah1; self.mahMax = mahMax
            self.culprit = culprit; self.culpritCPU = culpritCPU; self.wake = wake; self.slept = slept; self.guardAt = guardAt
        }

        public var total: Double { max(end - start, 0) }

        /// 0...100.
        public var awakePct: Double { total > 0 ? min(max(awake / total * 100, 0), 100) : 0 }

        /// Battery percent lost; nil on power, without a battery or without both reads.
        public var lost: Double? {
            guard battery, !onAC else { return nil }
            if let a = mah0, let b = mah1, let m = mahMax, m > 0 { return max((a - b) / m * 100, 0) }
            guard let a = pct0, let b = pct1 else { return nil }
            return max(a - b, 0)
        }

        /// Percent per hour of the night.
        public var perHour: Double? {
            let h = total / 3600
            guard h > 0, let l = lost else { return nil }
            return l / h
        }
    }

    /// The night in progress (not persisted).
    struct Session {
        var start: Double
        var lastTick: Double
        var ticked = false
        var interval: Double = 5
        var awake: Double = 0
        var slept = false
        var darkWakes = 0
        var onAC: Bool
        var bat0: BatteryRead
        var maxMah: Double?
        var lastRead: Double
        /// (time, mAh or percent) once a minute while awake on battery, oldest first.
        var reads: [(Double, Double)] = []
        var cpu: [(String, Double)] = []
        var wake: String?
        var guardTried = false
        var guardAt: Double?

        init(start: Double, bat0: BatteryRead) {
            self.start = start
            lastTick = start
            onAC = bat0.onAC || !bat0.present
            self.bat0 = bat0
            maxMah = bat0.maxMah
            lastRead = start
            reads.reserveCapacity(SleepVerdict.maxReads)
            cpu.reserveCapacity(SleepVerdict.maxProcs)
            if !onAC, let v = bat0.mah ?? bat0.percent { reads.append((start, v)) }
        }

        /// Account one gap between samples. Returns the awake seconds it added.
        mutating func addGap(_ gap: Double) -> Double {
            let (a, asleep) = SleepVerdict.splitGap(gap, interval: interval)
            awake += a
            if asleep { slept = true; darkWakes += 1 }
            return a
        }

        mutating func addCPU(_ name: String, _ secs: Double) {
            guard secs > 0, !SleepVerdict.ignored(name) else { return }
            if let i = cpu.firstIndex(where: { $0.0 == name }) {
                cpu[i].1 += secs
            } else if cpu.count < SleepVerdict.maxProcs {
                cpu.append((name, secs))
            }
        }

        func culprit() -> (String, Double)? {
            guard let top = cpu.max(by: { $0.1 < $1.1 }), top.1 >= SleepVerdict.minCulpritCPU else { return nil }
            return top
        }

        mutating func push(_ t: Double, _ v: Double) {
            if reads.count >= SleepVerdict.maxReads { reads.removeFirst() }
            reads.append((t, v))
        }
    }

    /// Bag Guard (Settings): put the Mac to sleep when it drains awake in a bag. Off by default.
    public var bagGuard = false
    public private(set) var nights: [Night] = []
    var cur: Session?
    private var displayOn = true
    /// The end of the night is known; it is written on the next sample (fresh battery reading).
    private var pendingEnd: Double?
    private var lastSample: InsightSample?
    /// A battery is present, from the latest sample (nil before the first one).
    private var battery: Bool?
    private var lastNow: Double = 0
    /// The latest night still owes its single notice.
    private var noticePending = false
    private var attachUntil: Double = 0
    private var awakeNoticeDay = Int.min
    private let cores: Double
    public private(set) var dirty = false

    /// Battery reader (the app adds mAh); default: the sample's percent.
    public var reader: (InsightSample?) -> BatteryRead = SleepVerdict.percentRead
    /// Lid closed, read by the app at most once a minute while a night is awake on battery.
    public var lidClosed: () -> Bool = { false }
    /// Puts the Mac to sleep; returns true when it started. Never called in tests.
    public var sleepNow: () -> Bool = { false }

    public init(cores: Int = ProcessInfo.processInfo.activeProcessorCount) {
        self.cores = Double(max(cores, 1))
    }

    public static func percentRead(_ s: InsightSample?) -> BatteryRead {
        guard let s, let b = s.battery else { return BatteryRead() }
        return BatteryRead(present: true, onAC: s.onAC, percent: Double(b))
    }

    /// Split a sample gap into awake seconds and whether the Mac slept in it. A gap up to 3
    /// intervals is awake; a longer one counts one interval awake and the rest asleep.
    public static func splitGap(_ gap: Double, interval: Double) -> (Double, Bool) {
        let iv = max(interval, 1)
        return gap <= 3 * iv ? (max(gap, 0), false) : (iv, true)
    }

    /// Our own process and kernel_task never count as culprits.
    static let ignoredNames = ["ResourceMonitor", "kernel_task", "idle"]
    static func ignored(_ name: String) -> Bool {
        ignoredNames.contains { $0.caseInsensitiveCompare(name) == .orderedSame }
    }

    public var wantsProcs: Bool { cur != nil && !displayOn }

    public func onSample(_ s: InsightSample) -> [InsightNotice] {
        let now = s.time
        lastNow = now
        battery = s.battery != nil
        if !s.displayOn { displayOn = false }
        if let end = pendingEnd {
            // The first sample after the display came back: close the night with its battery.
            pendingEnd = nil
            finish(end, s)
        } else if cur != nil {
            sessionTick(s)
        }
        lastSample = s
        var out: [InsightNotice] = []
        if noticePending && now >= attachUntil {
            noticePending = false
            if let n = nights.last {
                // Without a drain figure the notice only says the Mac stayed awake: once a day.
                let noDrain = n.perHour == nil
                let day = InsightTime.day(now)
                if let note = Self.notice(n), !noDrain || awakeNoticeDay != day {
                    if noDrain { awakeNoticeDay = day }
                    out.append(note)
                }
            }
        }
        return out
    }

    private func sessionTick(_ s: InsightSample) {
        guard var ss = cur else { return }
        cur = nil  // so the session's arrays are mutated in place, not copied
        let now = s.time
        let wall = max(now - ss.lastTick, 0)
        let gap = ss.ticked ? max(wall, s.elapsed) : wall
        ss.interval = max(s.interval, 1)
        ss.ticked = true
        ss.lastTick = now
        let awake = ss.addGap(gap)
        if s.battery != nil && s.onAC { ss.onAC = true }
        if awake == gap && !s.displayOn && s.procsSampled {
            for i in 0..<3 {
                let p = s.top(i)
                if !p.name.isEmpty { ss.addCPU(p.name, p.cpu / 100 * cores * awake) }
            }
        }
        if ss.bat0.present && now - ss.lastRead >= Self.readEvery {
            ss.lastRead = now
            let r = reader(s)
            if r.onAC { ss.onAC = true }
            if ss.maxMah == nil { ss.maxMah = r.maxMah }
            if ss.onAC {
                ss.reads.removeAll()
            } else if let v = (ss.bat0.mah != nil ? r.mah : nil) ?? r.percent {
                ss.push(now, v)
            }
            let scale = ss.bat0.mah != nil ? ss.maxMah : 100
            if !ss.guardTried, Self.bagGuardDue(enabled: bagGuard, lidClosed: bagGuard && lidClosed(), onAC: ss.onAC, tried: ss.guardTried, full: scale, reads: ss.reads) {
                ss.guardTried = true
                if sleepNow() { ss.guardAt = now }
            }
        }
        cur = ss
    }

    /// Bag Guard decision. `reads` are (time, charge), oldest first, taken once a minute while awake
    /// on battery; `full` is the charge at 100 %. Fires when the drain over the last 10 minutes is at
    /// least 8 %/h.
    public static func bagGuardDue(enabled: Bool, lidClosed: Bool, onAC: Bool, tried: Bool, full: Double?, reads: [(Double, Double)]) -> Bool {
        guard enabled, lidClosed, !onAC, !tried, let full, full > 0, let last = reads.last else { return false }
        guard let first = reads.first(where: { last.0 - $0.0 <= guardWindow + 60 }) else { return false }
        let span = last.0 - first.0
        guard span >= guardMinSpan else { return false }
        let lost = (first.1 - last.1) / full * 100
        return lost / (span / 3600) >= guardRate
    }

    // MARK: events

    /// The display went to sleep (or the Mac is about to sleep).
    public func begin(_ t: Double, systemSleep: Bool = false) {
        lastNow = max(lastNow, t)
        displayOn = false
        if cur == nil {
            cur = Session(start: t, bat0: reader(lastSample))
        }
        if systemSleep { cur?.slept = true }
    }

    /// The display is back on (or the Mac woke with the display on).
    public func end(_ t: Double) {
        displayOn = true
        guard cur != nil else { return }
        pendingEnd = t
    }

    /// A wake reason the app read after waking.
    public func wakeReason(_ reason: String, at t: Double) {
        guard !reason.isEmpty else { return }
        if cur != nil {
            cur?.wake = reason
            return
        }
        guard t <= attachUntil, var n = nights.last, n.wake != reason else { return }
        n.wake = reason
        nights[nights.count - 1] = n
        dirty = true
    }

    /// Close the night in progress with a fresh battery reading; store it if long enough.
    private func finish(_ end: Double, _ s: InsightSample) {
        guard var ss = cur else { return }
        cur = nil
        // The last gap ends with the real wake, not a dark one.
        let dark = ss.darkWakes
        _ = ss.addGap(max(end - ss.lastTick, 0))
        if ss.darkWakes > dark { ss.darkWakes -= 1 }
        let total = end - ss.start
        guard total >= Self.minNight else { return }
        let b1 = ss.bat0.present ? reader(s) : BatteryRead()
        let mahOK = ss.bat0.mah != nil && b1.mah != nil
        let pctOK = ss.bat0.percent != nil && b1.percent != nil
        let c = ss.culprit()
        let n = Night(start: ss.start, end: end, awake: min(ss.awake, total), darkWakes: ss.darkWakes,
                      battery: ss.bat0.present || b1.present, onAC: ss.onAC || (b1.present && b1.onAC),
                      pct0: pctOK ? ss.bat0.percent : nil, pct1: pctOK ? b1.percent : nil,
                      mah0: mahOK ? ss.bat0.mah : nil, mah1: mahOK ? b1.mah : nil, mahMax: mahOK ? (b1.maxMah ?? ss.maxMah) : nil,
                      culprit: c?.0, culpritCPU: ((c?.1 ?? 0) * 10).rounded() / 10, wake: ss.wake, slept: ss.slept, guardAt: ss.guardAt)
        add(n, now: end)
    }

    /// Store a finished night (also used by tests and the demo).
    public func add(_ n: Night, now: Double) {
        noticePending = Self.notice(n) != nil
        attachUntil = now + Self.attachWindow
        nights.append(n)
        if nights.count > Self.maxNights { nights.removeFirst(nights.count - Self.maxNights) }
        dirty = true
    }

    /// Insights was switched off: the night in progress can no longer be measured.
    public func abandon() {
        cur = nil
        pendingEnd = nil
        noticePending = false
    }

    /// This Mac has a battery (latest sample, else the latest night).
    public var hasBattery: Bool { battery ?? nights.last?.battery ?? false }

    // MARK: text

    /// Tone and one-line verdict for a night.
    public static func verdict(_ n: Night) -> (InsightTone, String) {
        let total = n.total
        let awake = Int(n.awakePct.rounded())
        switch n.perHour {
        case nil:
            let place = n.onAC && n.battery ? " on power" : ""
            if awake > 50 {
                var t = "Stayed awake \(awake)% of \(InsightText.hm(total))\(place)."
                if let c = n.culprit { t += " \(c) was busy." }
                return (.warn, t)
            }
            return (.info, "Slept \(InsightText.hm(total))\(place). Awake \(awake)% of the time.")
        case let rate?:
            let lost = Int((n.lost ?? 0).rounded())
            if rate <= goodRate { return (.good, "Slept \(InsightText.hm(total)). Lost \(lost)%. Good.") }
            let tone: InsightTone = rate <= warnRate ? .warn : .bad
            var t = "Lost \(lost)% in \(total >= 7200 ? "\(Int((total / 3600).rounded()))h" : InsightText.hm(total))."
            if awake > 30 {
                if let c = n.culprit { t += " Awake \(awake)% of the time. \(c) was busy." } else { t += " It stayed awake \(awake)% of the time." }
            } else {
                t += " It was asleep most of the time."
            }
            return (tone, t)
        }
    }

    /// The notification for a night, if it deserves one.
    public static func notice(_ n: Night) -> InsightNotice? {
        guard n.total >= noticeMin else { return nil }
        if n.perHour == nil && n.awakePct <= 50 { return nil }
        let (tone, text) = verdict(n)
        return InsightNotice(key: "sleep", title: tone == .bad ? "Battery drained while asleep" : "Sleep verdict", text: text)
    }

    /// "40 s" / "4 min" of CPU.
    static func cpuText(_ s: Double) -> String { s < 90 ? "\(Int(s.rounded())) s" : "\(Int((s / 60).rounded())) min" }

    public func panel(now: Double, battery: Bool? = nil) -> InsightPanel {
        let bat = battery ?? hasBattery
        guard let n = nights.last else {
            return InsightPanel(key: "sleep", title: "Sleep Verdict", tone: .learning,
                                headline: bat ? "No sleep recorded yet. Close the lid or let the display sleep."
                                    : "No sleep recorded yet. Put the Mac to sleep to record one.",
                                itemsTitle: "Recent nights", empty: true)
        }
        let (tone, headline) = Self.verdict(n)
        var p = InsightPanel(key: "sleep", title: "Sleep Verdict", tone: tone, headline: headline, itemsTitle: "Recent nights")
        p.visual = .night(.init(total: n.total, awake: n.awake, lost: n.lost, perHour: n.perHour, darkWakes: n.darkWakes, tone: tone))
        p.facts = Self.facts(n)
        p.chart = Self.chart(nights)
        p.items = nights.reversed().map { n in
            let (tone, title) = Self.verdict(n)
            var detail = "\(InsightTime.clock(n.start)) to \(InsightTime.clock(n.end))"
            if let w = n.wake { detail += " · woke by \(w)" }
            if let g = n.guardAt { detail += " · Bag Guard put it to sleep at \(InsightTime.clock(g))" }
            var chips: [String] = []
            if let l = n.lost { chips.append("-\(Int(l.rounded()))%") }
            chips.append("awake \(Int(n.awakePct.rounded()))%")
            if n.darkWakes > 0 { chips.append("\(InsightText.plural(n.darkWakes, "dark wake"))") }
            return InsightItem(t: n.end, tone: tone, glyph: .sleep, title: title, detail: detail, chips: chips)
        }
        return p
    }

    static func facts(_ n: Night) -> [InsightPanel.Fact] {
        var f: [InsightPanel.Fact] = []
        f.append(.init("Asleep", "\(InsightText.hm(max(n.total - n.awake, 0))) of \(InsightText.hm(n.total))"))
        f.append(.init("Awake", "\(Int(n.awakePct.rounded()))% of the time"))
        f.append(.init("Woke in the dark", n.darkWakes == 0 ? "Never" : InsightText.plural(n.darkWakes, "time")))
        if n.battery {
            if let l = n.lost, let r = n.perHour {
                f.append(.init("Battery", "-\(Int(l.rounded()))%, \(String(format: "%.1f", r))%/h"))
            } else if n.onAC {
                f.append(.init("Battery", "On power"))
            }
        }
        if let w = n.wake { f.append(.init("Woke by", w)) }
        if let c = n.culprit { f.append(.init("Busiest while awake", "\(c), \(cpuText(n.culpritCPU)) of CPU")) }
        if let g = n.guardAt { f.append(.init("Bag Guard", "Put it to sleep at \(InsightTime.clock(g))")) }
        return f
    }

    /// One bar per night, coloured by its verdict: battery drain per hour when any night has one,
    /// else (a desktop, or always on power) the share of time awake.
    public static func chart(_ nights: [Night]) -> InsightChart? {
        let drain = nights.filter { $0.perHour != nil }
        let perH = !drain.isEmpty
        let used = perH ? drain : nights
        guard !used.isEmpty else { return nil }
        let newest = used.last?.start == nights.last?.start ? "Last night" : "Newest"
        return InsightChart(label: perH ? "Drain per hour, last 14 nights" : "Time awake per night",
                            points: used.map { perH ? ($0.perHour ?? 0) : $0.awakePct },
                            max: perH ? 0 : 100, unit: perH ? "%/h" : "%", bars: true,
                            xLabels: [used.count > 1 ? "Older" : "", "", newest], tones: used.map { verdict($0).0 })
    }

    // MARK: persistence

    public struct Saved: Codable { var nights: [Night] }

    public func save() -> Saved {
        dirty = false
        return Saved(nights: nights)
    }

    public func load(_ s: Saved) {
        nights = Array(s.nights.sorted { $0.start < $1.start }.suffix(Self.maxNights))
    }
}

/// Plain words for the wake reason macOS records ("EC.LidOpen (User)", "XHC1", "RTC (Alarm)").
public enum WakeReason {
    public static func clean(_ raw: String) -> String? {
        let t = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let l = t.lowercased()
        if l.isEmpty || l.contains("unknown") { return nil }
        func has(_ ks: [String]) -> Bool { ks.contains { l.contains($0) } }
        if has(["lidopen", "lid open", " lid", "lid "]) || l == "lid" { return "opening the lid" }
        if has(["powerbutton", "power button", "pwrbtn"]) { return "the power button" }
        if has(["acattach", "ac attach", "charger", "adapter"]) { return "plugging in power" }
        if has(["keyboard", "kbd"]) { return "the keyboard" }
        if has(["trackpad", "mouse", "mtp"]) { return "the trackpad or mouse" }
        if has(["usb", "xhc", "ehc"]) { return "a USB device" }
        if has(["wifi", "wlan", "arpt", "wake on lan", "network", "en0", "ethernet", "bluetooth", "wifibt"]) { return "the network" }
        if has(["rtc", "alarm", "maintenance", "scheduled", "pmset"]) { return "a scheduled wake" }
        if has(["user"]) { return "you" }
        return InsightText.clip(t, 40)
    }
}

/// `pmset -g custom` output, for Bag Guard's deep sleep on battery: one setting's value in one
/// power source's section ("Battery Power", "AC Power").
public enum PMSet {
    public static func value(_ key: String, section: String, in text: String) -> Int? {
        var inSection = false
        for raw in text.split(whereSeparator: \.isNewline) {
            let line = String(raw)
            guard let first = line.first else { continue }
            if !first.isWhitespace {
                inSection = line.trimmingCharacters(in: .whitespaces) == section + ":"
                continue
            }
            guard inSection else { continue }
            let parts = line.split(whereSeparator: \.isWhitespace)
            guard parts.count >= 2, let v = Int(parts[parts.count - 1]) else { continue }
            if parts.dropLast().joined(separator: " ") == key { return v }
        }
        return nil
    }
}
