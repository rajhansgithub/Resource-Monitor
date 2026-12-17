import Foundation

/// Fixed-capacity ring of samples (oldest dropped). No allocation after init.
public struct Ring: Sendable {
    private var buf: [Float]
    private var head = 0
    public private(set) var count = 0
    public var capacity: Int { buf.count }

    public init(capacity: Int) {
        buf = [Float](repeating: 0, count: Swift.max(1, capacity))
    }

    public mutating func push(_ v: Float) {
        buf[head] = v
        head = (head + 1) % buf.count
        count = min(count + 1, buf.count)
    }

    public var last: Float? { count == 0 ? nil : buf[(head - 1 + buf.count) % buf.count] }

    /// The newest `n` samples, oldest first (fewer when not filled yet).
    public func tail(_ n: Int) -> [Float] {
        let k = min(n, count)
        var out = [Float]()
        out.reserveCapacity(k)
        var i = (head - k + buf.count) % buf.count
        for _ in 0..<k {
            out.append(buf[i])
            i = (i + 1) % buf.count
        }
        return out
    }

    /// Call `body` on the newest `n` samples, oldest first, without allocating.
    public func forEach(last n: Int, _ body: (Float) -> Void) {
        let k = min(n, count)
        var i = (head - k + buf.count) % buf.count
        for _ in 0..<k {
            body(buf[i])
            i = (i + 1) % buf.count
        }
    }

    public func max(last n: Int) -> Float {
        var m: Float = 0
        forEach(last: n) { m = Swift.max(m, $0) }
        return m
    }
}

/// Chart windows of the drop-down panel and the Monitor page.
public enum Span: Int, CaseIterable, Sendable, Codable {
    case minute = 60
    case fiveMinutes = 300
    case hour = 3600

    public var label: String {
        switch self {
        case .minute: return "1 min"
        case .fiveMinutes: return "5 min"
        case .hour: return "1 hour"
        }
    }
}

/// One series kept at two resolutions: per sample for the last 5 minutes and per
/// 10 seconds (mean) for the last hour, so the hour chart costs 360 points, not 3600.
public struct Series: Sendable {
    public private(set) var fine: Ring
    public private(set) var coarse: Ring
    private var acc: Float = 0
    private var accN = 0
    public static let coarseStep = 10

    public init() {
        fine = Ring(capacity: Span.fiveMinutes.rawValue)
        coarse = Ring(capacity: Span.hour.rawValue / Series.coarseStep)
    }

    public mutating func push(_ v: Float) {
        fine.push(v)
        acc += v
        accN += 1
        if accN == Series.coarseStep {
            coarse.push(acc / Float(accN))
            acc = 0
            accN = 0
        }
    }

    public var last: Float? { fine.last }

    /// Points for a chart of `span` (assumes ~1 sample per second).
    public func points(_ span: Span) -> [Float] {
        span == .hour ? coarse.tail(coarse.capacity) : fine.tail(span.rawValue)
    }
}

/// Every series the app charts.
public enum SeriesKey: Int, CaseIterable, Sendable {
    case cpu, ram, gpu, vram, diskRead, diskWrite, diskActive, up, down, cpuTemp, gpuTemp, battery
}

public struct History: Sendable {
    public private(set) var series: [Series]

    public init() {
        series = Array(repeating: Series(), count: SeriesKey.allCases.count)
    }

    public mutating func push(_ key: SeriesKey, _ v: Double) {
        series[key.rawValue].push(Float(v))
    }

    public subscript(_ key: SeriesKey) -> Series { series[key.rawValue] }
}
