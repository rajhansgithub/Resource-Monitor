import Foundation

/// The last hour of samples, compact. Fed every sample by `Insights.onSample`.
///
/// One `Tick` is a small plain struct (no references). Process names are interned in a table of
/// at most 255 names, so a tick stores one byte per name and a push allocates nothing (except
/// the first time a new process name shows up). Memory is reserved on the first push only.
public final class InsightRing {
    /// Ticks kept: about one hour at the 1 s interval.
    public static let capacity = 3600
    /// "No value" in the UInt8 / UInt16 fields and "no name" in name slots.
    public static let none8: UInt8 = .max
    public static let none16: UInt16 = .max
    /// No input for longer than this marks a tick as "user away".
    public static let idleSeconds: Double = 60
    /// A gap between samples longer than this is sleep, not a slow sample.
    public static let gapSeconds: Double = 30
    static let maxNames = 255

    /// `Tick.flags` bits.
    public enum Flag {
        /// No keyboard / mouse input for over a minute.
        public static let idle: UInt8 = 1
        public static let display: UInt8 = 2
        /// Process lists with valid rates (sampled this tick and the one before).
        public static let procs: UInt8 = 4
        /// More than 30 s since the previous sample: the Mac slept.
        public static let gap: UInt8 = 8
        public static let onBattery: UInt8 = 16
        public static let lowPower: UInt8 = 32
    }

    /// One compact sample. Percent fields are rounded 0...100; none8 / none16 = no data.
    public struct Tick: Equatable {
        /// Wall clock, unix seconds.
        public var t: UInt32 = 0
        public var ramMB: UInt32 = 0
        /// Disk read + write, KB/s.
        public var diskKBps: UInt32 = 0
        /// Network up + down, KB/s.
        public var netKBps: UInt32 = 0
        /// I/O rate of the busiest disk process, KB/s.
        public var ioKBps: UInt32 = 0
        public var fanRPM: UInt16 = InsightRing.none16
        public var cpu: UInt8 = 0
        public var ram: UInt8 = 0
        public var gpu: UInt8 = InsightRing.none8
        /// CPU temperature, whole deg C.
        public var temp: UInt8 = InsightRing.none8
        /// Disk active time %.
        public var disk: UInt8 = InsightRing.none8
        /// Memory pressure 0...2.
        public var pressure: UInt8 = 0
        /// Thermal state 0...3.
        public var thermal: UInt8 = 0
        public var flags: UInt8 = 0
        /// Top 3 CPU processes: name index and CPU % of the machine.
        public var n0: UInt8 = InsightRing.none8, c0: UInt8 = 0
        public var n1: UInt8 = InsightRing.none8, c1: UInt8 = 0
        public var n2: UInt8 = InsightRing.none8, c2: UInt8 = 0
        /// Busiest disk process name index.
        public var io: UInt8 = InsightRing.none8

        public init() {}

        @inline(__always) public func has(_ f: UInt8) -> Bool { flags & f != 0 }
        public var time: Double { Double(t) }

        @inline(__always)
        public func top(_ i: Int) -> (name: UInt8, cpu: UInt8) {
            switch i {
            case 0: return (n0, c0)
            case 1: return (n1, c1)
            default: return (n2, c2)
            }
        }
    }

    /// A numeric field for `series`.
    public enum Field {
        case cpu, ram, gpu, temp, fan, disk, diskKBps, netKBps, ramMB, pressure, thermal

        public func of(_ t: Tick) -> Double? {
            func p(_ v: UInt8) -> Double? { v == InsightRing.none8 ? nil : Double(v) }
            switch self {
            case .cpu: return Double(t.cpu)
            case .ram: return Double(t.ram)
            case .gpu: return p(t.gpu)
            case .temp: return p(t.temp)
            case .fan: return t.fanRPM == InsightRing.none16 ? nil : Double(t.fanRPM)
            case .disk: return p(t.disk)
            case .diskKBps: return Double(t.diskKBps)
            case .netKBps: return Double(t.netKBps)
            case .ramMB: return Double(t.ramMB)
            case .pressure: return Double(t.pressure)
            case .thermal: return Double(t.thermal)
            }
        }
    }

    private var buf = ContiguousArray<Tick>()
    /// Next write position once the buffer is full.
    private var head = 0
    private var names: [String] = []
    private var lastUsed: [UInt32] = []
    private var index: [String: UInt8] = [:]
    /// Process lists were sampled on the previous push (rates are valid from the 2nd).
    private var prevProcs = false

    public init() {}

    @inline(__always)
    static func pct(_ v: Double) -> UInt8 {
        guard v.isFinite else { return 0 }
        return UInt8(min(max(v.rounded(), 0), 100))
    }

    @inline(__always)
    static func kb(_ bps: Double) -> UInt32 {
        guard bps.isFinite, bps > 0 else { return 0 }
        return UInt32(min(bps / 1024, Double(UInt32.max)))
    }

    /// Record one sample. O(1); allocates only on the first push and for unseen names.
    public func push(_ s: InsightSample) {
        var t = Tick()
        t.t = UInt32(clamping: Int64(max(s.time, 0)))
        t.ramMB = UInt32(clamping: s.memUsed / 1_048_576)
        t.diskKBps = Self.kb(s.diskBps)
        t.netKBps = Self.kb(s.netBps)
        if let f = s.fanRPM, f.isFinite, f >= 0 { t.fanRPM = UInt16(min(f, Double(Self.none16 - 1))) }
        t.cpu = Self.pct(s.cpu)
        t.ram = Self.pct(s.memPercent)
        if let g = s.gpu { t.gpu = Self.pct(g) }
        if let c = s.cpuTemp, c.isFinite { t.temp = UInt8(min(max(c.rounded(), 0), 254)) }
        if let d = s.diskActive { t.disk = Self.pct(d) }
        t.pressure = UInt8(min(max(s.pressure, 0), 2))
        t.thermal = UInt8(min(max(s.thermalState, 0), 3))
        if s.inputIdle > Self.idleSeconds { t.flags |= Flag.idle }
        if s.displayOn { t.flags |= Flag.display }
        if s.battery != nil && !s.onAC { t.flags |= Flag.onBattery }
        if s.lowPower { t.flags |= Flag.lowPower }
        let wallGap = last.map { Double(t.t) - $0.time } ?? 0
        if s.elapsed > Self.gapSeconds || wallGap > Self.gapSeconds { t.flags |= Flag.gap }
        if s.procsSampled && prevProcs {
            t.flags |= Flag.procs
            for i in 0..<3 {
                let p = s.top(i)
                guard !p.name.isEmpty else { continue }
                var v = Self.pct(p.cpu)
                if v == 0 && p.cpu > 0 { v = 1 }
                let n = intern(p.name, t.t)
                switch i {
                case 0: t.n0 = n; t.c0 = v
                case 1: t.n1 = n; t.c1 = v
                default: t.n2 = n; t.c2 = v
                }
            }
            if !s.io.name.isEmpty {
                t.io = intern(s.io.name, t.t)
                t.ioKBps = Self.kb(s.io.ioBps)
            }
        }
        prevProcs = s.procsSampled
        pushTick(t)
    }

    /// Append a ready-made tick (also used by tests).
    public func pushTick(_ t: Tick) {
        if buf.capacity < Self.capacity { buf.reserveCapacity(Self.capacity) }
        if buf.count < Self.capacity {
            buf.append(t)
        } else {
            buf[head] = t
            head = (head + 1) % Self.capacity
        }
    }

    public var count: Int { buf.count }
    public var isEmpty: Bool { buf.isEmpty }

    /// Tick at position `i`, oldest first.
    @inline(__always)
    public subscript(i: Int) -> Tick {
        buf.count < Self.capacity ? buf[i] : buf[(head + i) % Self.capacity]
    }

    public var last: Tick? { buf.isEmpty ? nil : self[buf.count - 1] }
    public var prev: Tick? { buf.count < 2 ? nil : self[buf.count - 2] }

    /// Calls `body` for ticks with from <= t <= to, oldest first. No allocation.
    public func forEach(from: Double, to: Double, _ body: (Tick) -> Void) {
        let lo = floor(from), n = buf.count
        // Binary search the first tick at or after `from` (ticks are in time order).
        var a = 0, b = n
        while a < b {
            let m = (a + b) / 2
            if self[m].time < lo { a = m + 1 } else { b = m }
        }
        var i = a
        while i < n {
            let t = self[i]
            if t.time > to { break }
            body(t)
            i += 1
        }
    }

    /// The tick closest to `t`, if one is within `within` seconds.
    public func at(_ t: Double, within: Double) -> Tick? {
        var best: Tick?
        var bestD = Double.infinity
        forEach(from: t - within, to: t + within) { k in
            let d = abs(k.time - t)
            if d < bestD { bestD = d; best = k }
        }
        return best
    }

    /// Field values of the last `n` ticks, oldest first (NaN where a tick has no data).
    public func series(_ f: Field, last n: Int) -> [Double] {
        let k = min(n, buf.count)
        return (buf.count - k..<buf.count).map { f.of(self[$0]) ?? .nan }
    }

    public func name(_ i: UInt8) -> String? {
        i == Self.none8 || Int(i) >= names.count ? nil : names[Int(i)]
    }

    /// Top CPU processes over a span: (name, average CPU % over the ticks that had process
    /// data), highest first, at most `k`. Not for the per-sample path.
    public func topCPU(from: Double, to: Double, k: Int) -> [(String, Double)] {
        var sum = [UInt32](repeating: 0, count: 256)
        var n: UInt32 = 0
        forEach(from: from, to: to) { t in
            guard t.has(Flag.procs) else { return }
            n += 1
            for j in 0..<3 {
                let (i, v) = t.top(j)
                if i != Self.none8 { sum[Int(i)] &+= UInt32(v) }
            }
        }
        return rank(sum, n, k)
    }

    /// Busiest disk process over a span.
    public func topIO(from: Double, to: Double) -> String? {
        var sum = [UInt32](repeating: 0, count: 256)
        var n: UInt32 = 0
        forEach(from: from, to: to) { t in
            guard t.has(Flag.procs) else { return }
            n += 1
            if t.io != Self.none8 { sum[Int(t.io)] = sum[Int(t.io)] &+ max(t.ioKBps, 1) }
        }
        return rank(sum, n, 1).first?.0
    }

    private func rank(_ sum: [UInt32], _ n: UInt32, _ k: Int) -> [(String, Double)] {
        guard n > 0 else { return [] }
        let order = sum.indices.filter { sum[$0] > 0 }.sorted { sum[$0] > sum[$1] }
        return order.prefix(k).compactMap { i in name(UInt8(i)).map { ($0, Double(sum[i]) / Double(n)) } }
    }

    /// Small name table with least-recently-used reuse.
    func intern(_ name: String, _ now: UInt32) -> UInt8 {
        if name.isEmpty { return Self.none8 }
        if let i = index[name] {
            lastUsed[Int(i)] = now
            return i
        }
        let i: Int
        if names.count < Self.maxNames {
            names.append(name)
            lastUsed.append(now)
            i = names.count - 1
        } else {
            // Reuse the slot seen longest ago (usually older than the whole ring).
            var j = 0
            for k in 1..<lastUsed.count where lastUsed[k] < lastUsed[j] { j = k }
            index.removeValue(forKey: names[j])
            names[j] = name
            lastUsed[j] = now
            i = j
        }
        index[name] = UInt8(i)
        return UInt8(i)
    }
}
