import Foundation

/// A calendar day as yyyymmdd, like the Windows app's usage.csv keys.
public typealias DayKey = Int

public enum Day {
    public static func key(_ y: Int, _ m: Int, _ d: Int) -> DayKey { y * 10000 + m * 100 + d }
    public static func ymd(_ k: DayKey) -> (Int, Int, Int) { (k / 10000, (k / 100) % 100, k % 100) }

    public static func key(for date: Date, calendar: Calendar = .current) -> DayKey {
        let c = calendar.dateComponents([.year, .month, .day], from: date)
        return key(c.year ?? 1970, c.month ?? 1, c.day ?? 1)
    }

    public static func today() -> DayKey { key(for: Date()) }

    public static func daysInMonth(_ y: Int, _ m: Int) -> Int {
        switch m {
        case 1, 3, 5, 7, 8, 10, 12: return 31
        case 4, 6, 9, 11: return 30
        default: return (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 ? 29 : 28
        }
    }

    public static func prev(_ k: DayKey) -> DayKey {
        let (y, m, d) = ymd(k)
        if d > 1 { return key(y, m, d - 1) }
        if m > 1 { return key(y, m - 1, daysInMonth(y, m - 1)) }
        return key(y - 1, 12, 31)
    }

    /// First day of the billing cycle that contains `now`, given the reset day of month.
    public static func cycleStart(reset: Int, now: DayKey) -> DayKey {
        let (y, m, d) = ymd(now)
        if d >= reset { return key(y, m, reset) }
        if m > 1 { return key(y, m - 1, reset) }
        return key(y - 1, 12, reset)
    }

    public static func parse(_ s: Substring) -> DayKey? {
        let p = s.split(separator: "-")
        guard p.count == 3, let y = Int(p[0]), let m = Int(p[1]), let d = Int(p[2]),
              (1...12).contains(m), (1...31).contains(d), y > 1900 else { return nil }
        return key(y, m, d)
    }
}

public struct Usage: Equatable, Sendable {
    public var sent: UInt64 = 0
    public var recv: UInt64 = 0
    public var total: UInt64 { sent &+ recv }
    public init(sent: UInt64 = 0, recv: UInt64 = 0) { self.sent = sent; self.recv = recv }
    mutating func add(_ o: Usage) { sent &+= o.sent; recv &+= o.recv }
}

/// Exact per-day network totals, stored as `YYYY-MM-DD,sent,received` (the Windows
/// app's usage.csv format), saved atomically.
public final class UsageStore {
    public private(set) var days: [DayKey: Usage] = [:]
    private var dirty = false
    public let url: URL?

    public init(url: URL?) {
        self.url = url
        if let url, let txt = try? String(contentsOf: url, encoding: .utf8) {
            parse(txt)
        }
    }

    func parse(_ txt: String) {
        for line in txt.split(whereSeparator: \.isNewline) {
            let f = line.split(separator: ",")
            guard f.count >= 3, let k = Day.parse(f[0].drop(while: { $0 == "\u{FEFF}" }).trimmingCharacters(in: .whitespaces)[...]),
                  let a = UInt64(f[1].trimmingCharacters(in: .whitespaces)),
                  let b = UInt64(f[2].trimmingCharacters(in: .whitespaces)) else { continue }
            days[k] = Usage(sent: a, recv: b)
        }
    }

    public func add(sent: UInt64, recv: UInt64, day: DayKey = Day.today()) {
        guard sent > 0 || recv > 0 else { return }
        days[day, default: Usage()].add(Usage(sent: sent, recv: recv))
        dirty = true
    }

    public func csv() -> String {
        var o = ""
        o.reserveCapacity(days.count * 32)
        for k in days.keys.sorted() {
            let (y, m, d) = Day.ymd(k)
            let u = days[k]!
            o += String(format: "%04d-%02d-%02d,", y, m, d) + "\(u.sent),\(u.recv)\n"
        }
        return o
    }

    @discardableResult
    public func save() -> Bool {
        guard dirty, let url else { return true }
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try csv().write(to: url, atomically: true, encoding: .utf8)
            dirty = false
            return true
        } catch {
            return false
        }
    }

    public func get(_ k: DayKey) -> Usage { days[k] ?? Usage() }

    public func range(_ from: DayKey, _ toIncl: DayKey) -> Usage {
        var u = Usage()
        for (k, v) in days where k >= from && k <= toIncl { u.add(v) }
        return u
    }

    public func month(_ y: Int, _ m: Int) -> Usage { range(Day.key(y, m, 1), Day.key(y, m, 31)) }
    public func year(_ y: Int) -> Usage { range(Day.key(y, 1, 1), Day.key(y, 12, 31)) }
    public func all() -> Usage { range(0, Int.max) }

    /// Used bytes and percent of the monthly cap, nil when no cap is set.
    public func cycle(capGB: Double, resetDay: Int, today: DayKey = Day.today()) -> (used: UInt64, percent: Double)? {
        guard capGB > 0 else { return nil }
        let start = Day.cycleStart(reset: resetDay, now: today)
        let used = range(start, today).total
        return (used, Double(used) / (capGB * 1_073_741_824) * 100)
    }
}
