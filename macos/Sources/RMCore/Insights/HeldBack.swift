import Foundation

/// Held Back: "Is my Mac slowed down?" The current state and the most likely reason.
///
/// Inputs, all already in the sample: ProcessInfo.thermalState (macOS slows the Mac when it is
/// serious or critical), Low Power Mode, the CPU speed limit when the Mac reports one (Intel), and
/// whether it runs on battery. The decision logic (`reason`, `Debounce`, `Episodes`) is plain data,
/// unit-tested.
public final class HeldBack {
    /// A ceiling below this counts as "capped".
    static let capBelow = 95.0
    /// Held for this long before it counts.
    static let hold: Double = 10
    /// One chart slot per 10 s, one hour kept.
    static let slotSeconds: Double = 10
    static let slots = 360
    static let keep: Double = 7 * 86_400
    static let maxEpisodes = 50
    static let stripTones: [InsightTone?] = [nil, .good, .info, .warn, .bad]

    /// Why the Mac is held back, most specific first.
    public enum Reason: Equatable, Sendable {
        case none
        /// Thermal state serious (2) or critical (3).
        case hot(Int)
        case lowPower
        /// A speed limit with nothing else to explain it; `onBattery` when it runs on battery.
        case limited(onBattery: Bool)

        public var text: String {
            switch self {
            case .none: return "Nothing"
            case .hot(let s): return s >= 3 ? "Very hot (thermal pressure critical)" : "Hot (thermal pressure serious)"
            case .lowPower: return "Low Power Mode is on"
            case .limited(let b): return b ? "Speed limited on battery" : "Speed limited by macOS"
            }
        }
    }

    /// What `reason` looks at.
    public struct Inputs: Equatable, Sendable {
        public var thermal: Int
        public var lowPower: Bool
        public var limit: Double?
        public var onBattery: Bool
        public init(thermal: Int, lowPower: Bool, limit: Double?, onBattery: Bool) {
            self.thermal = thermal; self.lowPower = lowPower; self.limit = limit; self.onBattery = onBattery
        }
    }

    public static func reason(_ i: Inputs) -> Reason {
        if i.thermal >= 2 { return .hot(i.thermal) }
        if i.lowPower { return .lowPower }
        if let l = i.limit, l < capBelow { return i.thermal >= 1 ? .hot(2) : .limited(onBattery: i.onBattery) }
        return .none
    }

    /// Below the bar for `hold` seconds -> held back since then.
    public struct Debounce: Sendable {
        var since: Double?
        public init() {}
        public mutating func step(_ now: Double, held: Bool) -> Double? {
            guard held else { since = nil; return nil }
            if since == nil { since = now }
            return now - since! >= HeldBack.hold ? since : nil
        }
    }

    /// One stretch of being held back.
    public struct Episode: Codable, Equatable, Sendable {
        public var start: Double
        public var dur: Double
        /// Lowest speed limit seen (Intel); nil when the Mac reports none.
        public var minCeiling: Double?
        /// Worst thermal state seen.
        public var thermal: Int
        public var reason: String
    }

    /// Open episode plus the closed ones (oldest first).
    public struct Episodes: Sendable {
        public var open: Episode?
        public var done: [Episode] = []

        /// Advance with this sample's debounced state. Returns true when an episode closed.
        public mutating func step(_ now: Double, heldSince: Double?, ceiling: Double?, thermal: Int, reason: Reason) -> Bool {
            if let since = heldSince {
                if var e = open {
                    e.dur = now - e.start
                    if let c = ceiling, c < HeldBack.capBelow { e.minCeiling = min(e.minCeiling ?? c, c) }
                    if thermal > e.thermal {
                        e.thermal = thermal
                        e.reason = reason.text
                    }
                    open = e
                } else {
                    open = Episode(start: since, dur: now - since, minCeiling: ceiling.flatMap { $0 < HeldBack.capBelow ? $0 : nil },
                                   thermal: thermal, reason: reason.text)
                }
                return false
            }
            guard let e = open else { return false }
            open = nil
            done.append(e)
            done.removeAll { $0.start + $0.dur < now - HeldBack.keep }
            if done.count > HeldBack.maxEpisodes { done.removeFirst(done.count - HeldBack.maxEpisodes) }
            return true
        }
    }

    // Latest state.
    private var sampled = false
    private var thermal = 0
    private var lowPower = false
    private var limit: Double?
    private var battery = false
    private var onBattery = false
    private var cpu = 0.0
    private var debounce = Debounce()
    private var heldSince: Double?
    public private(set) var episodes = Episodes()
    public private(set) var dirty = false

    // Chart: one slot per 10 s, ring of `slots`.
    private var slotIndex: Int64 = -1
    private var cpuPeak = ContiguousArray<Double>(repeating: .nan, count: HeldBack.slots)
    private var limitMin = ContiguousArray<Double>(repeating: .nan, count: HeldBack.slots)
    /// 0 no data, 1 full power, 2 warm, 3 held back, 4 hot.
    private var state = ContiguousArray<UInt8>(repeating: 0, count: HeldBack.slots)
    private var slotIds = ContiguousArray<Int64>(repeating: -1, count: HeldBack.slots)

    public init() {}

    public func onSample(_ s: InsightSample) {
        sampled = true
        thermal = s.thermalState
        lowPower = s.lowPower
        limit = s.speedLimit
        battery = s.battery != nil
        onBattery = battery && !s.onAC
        cpu = s.cpu
        let r = Self.reason(inputs)
        heldSince = debounce.step(s.time, held: r != .none)
        if episodes.step(s.time, heldSince: heldSince, ceiling: limit, thermal: thermal, reason: r) { dirty = true }
        // Chart slot.
        let id = Int64(s.time / Self.slotSeconds)
        let i = Int(((id % Int64(Self.slots)) + Int64(Self.slots)) % Int64(Self.slots))
        if slotIds[i] != id {
            slotIds[i] = id
            cpuPeak[i] = 0
            limitMin[i] = .nan
            state[i] = 0
        }
        cpuPeak[i] = max(cpuPeak[i], s.cpu)
        if let l = limit { limitMin[i] = limitMin[i].isNaN ? l : min(limitMin[i], l) }
        let st: UInt8 = thermal >= 2 ? 4 : (r != .none ? 3 : (thermal == 1 ? 2 : 1))
        state[i] = max(state[i], st)
        slotIndex = id
    }

    var inputs: Inputs { Inputs(thermal: thermal, lowPower: lowPower, limit: limit, onBattery: onBattery) }

    /// Tone, headline, facts and gauge for the current state. Plain data, unit-tested.
    public static func describe(_ i: Inputs, held: Bool, battery: Bool, cpu: Double) -> (InsightTone, String, [InsightPanel.Fact], InsightVisual) {
        let r = reason(i)
        let tone: InsightTone
        let headline: String
        switch (held, r) {
        case (true, .hot(let s)):
            tone = .bad
            headline = s >= 3 ? "Held back. Your Mac is very hot, so macOS is slowing it down a lot." : "Held back. Your Mac is hot, so macOS is slowing it down."
        case (true, .lowPower):
            tone = .warn
            headline = "Low Power Mode is on. The Mac runs slower to save energy."
        case (true, .limited(let b)):
            tone = .warn
            headline = "Capped at \(Int((i.limit ?? 100).rounded()))%. " + (b ? "Speed is limited on battery." : "macOS is limiting CPU speed.")
        default:
            if i.thermal == 1 {
                tone = .info
                headline = "Full speed. The Mac is warm, nothing is slowed down yet."
            } else {
                tone = .good
                headline = "Full power. Nothing is holding this Mac back."
            }
        }
        var facts: [InsightPanel.Fact] = [
            .init("Thermal pressure", ["Nominal", "Fair", "Serious", "Critical"][min(max(i.thermal, 0), 3)]),
            .init("Low Power Mode", i.lowPower ? "On" : "Off"),
        ]
        if battery { facts.append(.init("Power", i.onBattery ? "On battery" : "Plugged in")) }
        facts.append(.init("CPU speed limit", i.limit.map { "\(Int($0.rounded()))%" } ?? "Not reported by this Mac"))
        facts.append(.init("CPU in use", "\(Int(cpu.rounded()))%"))
        let gauge = InsightVisual.Gauge(ceiling: i.limit.map { min(max($0, 0), 100) }, used: min(max(cpu, 0), 100), pressure: min(max(i.thermal, 0), 3),
                                        lowPower: i.lowPower, onBattery: battery ? i.onBattery : nil, reason: held ? r.text : "")
        return (tone, headline, facts, .gauge(gauge))
    }

    public func panel(now: Double) -> InsightPanel {
        guard sampled else {
            return InsightPanel(key: "heldback", title: "Held Back", tone: .learning, headline: "Checking for limits.", itemsTitle: "Recent limits", empty: true)
        }
        let (tone, headline, facts, visual) = Self.describe(inputs, held: heldSince != nil, battery: battery, cpu: cpu)
        var p = InsightPanel(key: "heldback", title: "Held Back", tone: tone, headline: headline, facts: facts, visual: visual, itemsTitle: "Recent limits")
        p.chart = chart(now: now)
        let all = (episodes.open.map { [$0] } ?? []) + episodes.done.reversed()
        p.items = all.filter { $0.start + $0.dur >= now - Self.keep }.map(Self.item)
        return p
    }

    static func item(_ e: Episode) -> InsightItem {
        let title = e.minCeiling.map { "Capped at \(Int($0.rounded()))% for \(InsightText.dur(e.dur))" } ?? "Held back for \(InsightText.dur(e.dur))"
        return InsightItem(t: e.start, tone: e.thermal >= 2 ? .bad : .warn, glyph: e.thermal >= 2 ? .heat : .limit, title: title, detail: e.reason)
    }

    /// CPU peak per 10 s over the last hour, the speed limit when known, and the state strip.
    func chart(now: Double) -> InsightChart? {
        let nowId = Int64(now / Self.slotSeconds)
        var pts: [Double] = [], lim: [Double] = [], strip: [InsightTone?] = []
        var filled = 0
        pts.reserveCapacity(Self.slots)
        for id in (nowId - Int64(Self.slots) + 1)...nowId {
            let i = Int(((id % Int64(Self.slots)) + Int64(Self.slots)) % Int64(Self.slots))
            if slotIds[i] == id {
                filled += 1
                pts.append(cpuPeak[i])
                lim.append(limitMin[i])
                strip.append(Self.stripTones[Int(min(state[i], 4))])
            } else {
                pts.append(.nan); lim.append(.nan); strip.append(nil)
            }
        }
        guard filled >= 2 else { return nil }
        var c = InsightChart(label: "CPU use and limits, last hour", points: pts, max: 100, unit: "%", slots: Self.slots, xLabels: InsightTime.lastHour, strip: strip)
        if lim.contains(where: { !$0.isNaN }) { c.line2 = lim }
        return c
    }

    // MARK: persistence

    public struct Saved: Codable { var episodes: [Episode] }

    public func save() -> Saved {
        dirty = false
        return Saved(episodes: episodes.done)
    }

    public func load(_ s: Saved, now: Double) {
        episodes.done = Array(s.episodes.filter { $0.start + $0.dur >= now - Self.keep }.sorted { $0.start < $1.start }.suffix(Self.maxEpisodes))
    }
}
