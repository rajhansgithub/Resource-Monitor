import Foundation

// Achievements core: catalog, scoring, state, `apply`, `merge`, `normalize`.
//
// A faithful port of the Windows app's src/achievements/core.rs: the same badge ids, thresholds, XP numbers, tiers,
// Emulsion gate, ranks and aging curves, so a medal means the same on both platforms. Pure and deterministic: no
// clock, no files, no AppKit. The observer feeds `AchievementEvent`s (with their own timestamps); `apply` returns
// the next state plus the unlocks to show. See docs/ACHIEVEMENTS.md for the rules.
//
// Mac wording: the Windows lines that name the taskbar or Windows say menu bar / macOS here (see `Achievements.badges`).

public enum AchievementCategory: Sendable, Equatable {
    case ladder, start, mastery, accident, secret
}

/// One badge. Ladders have 7 `tiers` thresholds (in `unit`s) and no `xp`; everything else is a single with `xp`
/// and no tiers.
public struct AchievementBadge: Sendable, Equatable {
    public let id: String
    public let name: String
    /// One sentence: what it is for.
    public let line: String
    public let category: AchievementCategory
    /// XP of a single (0 for ladders: they pay `ladderXP` per tier).
    public let xp: UInt32
    /// Bronze..Emulsion thresholds in `unit` (all 0 for singles).
    public let tiers: [UInt64]
    /// Ladders only: "hours", "GB", "alerts", ...
    public let unit: String
    /// Set (rack) this ladder belongs to.
    public let set: String?
    /// Ladders only: counter name (see `AchievementState.counter`) and raw units per `unit`.
    let counter: String
    let per: UInt64

    public var isLadder: Bool { category == .ladder }

    static func ladder(_ id: String, _ name: String, _ line: String, _ unit: String, _ counter: String, _ per: UInt64,
                       _ tiers: [UInt64], _ set: String?) -> AchievementBadge {
        AchievementBadge(id: id, name: name, line: line, category: .ladder, xp: 0, tiers: tiers, unit: unit, set: set,
                         counter: counter, per: per)
    }

    static func single(_ id: String, _ name: String, _ line: String, _ category: AchievementCategory, _ xp: UInt32) -> AchievementBadge {
        AchievementBadge(id: id, name: name, line: line, category: category, xp: xp, tiers: [0, 0, 0, 0, 0, 0, 0], unit: "",
                         set: nil, counter: "", per: 1)
    }
}

/// A set plate (1U rack): four ladders, one record tier (the weakest piece).
public struct AchievementSet: Sendable, Equatable {
    public let id: String
    public let name: String
    public let members: [String]
}

public enum AchievementRank: Int, Sendable, Comparable, CaseIterable {
    case bronze, silver, gold, platinum, diamond, ruby, emulsion
    public var name: String { Achievements.tierNames[rawValue] }
    /// Tier 1...7 of this rank.
    public var tier: UInt8 { UInt8(rawValue + 1) }
    public static func < (a: AchievementRank, b: AchievementRank) -> Bool { a.rawValue < b.rawValue }
}

/// Namespace for the rules (constants, catalog, scoring, `apply`, `merge`, `normalize`).
public enum Achievements {
    public static let stateVersion: UInt32 = 1
    /// Flat XP (hours, handled alerts, ended tasks, clean day) stops at this per day.
    public static let flatCap: UInt32 = 40
    /// Active minutes that make a "day of real use".
    public static let dayMinutes: UInt32 = 30
    /// An alert counts as "handled" when it clears within this window.
    public static let alertWindowMs: UInt64 = 30 * 60_000
    /// Marathon: 24 h of continuous active watching.
    public static let marathonMinutes: UInt64 = 24 * 60
    /// Largest gap between two active minutes that still counts as continuous.
    public static let marathonGapMinutes: UInt64 = 5
    /// Gone Dark: consecutive active minutes with no network traffic.
    public static let goneDarkMinutes: UInt32 = 10
    /// Night Owl: active minutes between 02:00 and 03:59 (cumulative).
    public static let nightOwlMinutes: UInt64 = 15
    /// Cool Customer: days of real use in a row without an alert.
    public static let coolDays: UInt32 = 7

    public static let GB: UInt64 = 1_000_000_000
    public static let TB: UInt64 = 1_000 * GB

    public static let ladderXP: [UInt32] = [25, 50, 100, 250, 500, 1000, 2000]
    public static let recordXP: [UInt32] = [100, 200, 400, 800, 1500, 3000, 6000]
    public static let tierNames = ["Bronze", "Silver", "Gold", "Platinum", "Diamond", "Ruby", "Emulsion"]

    static let maxLevel: UInt32 = 999

    // Emulsion gate (FREE mode).
    public static let gateLevel: UInt32 = 30
    public static let gateDays: UInt64 = 180
    public static let gateMonths: UInt64 = 6
    public static let gateRubyLadders: UInt64 = 3
    public static let gateActiveHours: UInt64 = 2000
    public static let gateTrafficGB: UInt64 = 5000 // 5 TB

    // MARK: catalog

    public static let badges: [AchievementBadge] = [
        // Ladders (13).
        .ladder("watch", "Watchkeeper", "Hours you really watched your Mac with the meters in your menu bar.", "hours", "min", 60,
                [5, 50, 250, 1000, 2500, 6000, 12000], "rack_watch"),
        .ladder("heavy", "Heavy Lifting", "Hours your CPU ran at 80% or more while you were watching.", "hours", "cpu_min", 60,
                [1, 10, 50, 200, 600, 1500, 3000], "rack_watch"),
        .ladder("render", "Render Farm", "Hours your GPU ran at 50% or more while you were watching.", "hours", "gpu_min", 60,
                [1, 10, 50, 200, 600, 1500, 3000], "rack_watch"),
        .ladder("mover", "Data Mover", "Gigabytes read and written on your disks.", "GB", "disk_b", GB,
                [50, 500, 2000, 10000, 40000, 100000, 250000], "rack_watch"),
        .ladder("bandwidth", "Bandwidth", "Gigabytes of network traffic tracked.", "GB", "net_b", GB,
                [10, 100, 500, 2000, 8000, 20000, 50000], "rack_flow"),
        .ladder("down", "Downloader", "Gigabytes downloaded.", "GB", "down_b", GB,
                [10, 100, 400, 1500, 6000, 15000, 40000], "rack_flow"),
        .ladder("up", "Uploader", "Gigabytes uploaded.", "GB", "up_b", GB,
                [1, 10, 50, 250, 1000, 3000, 8000], "rack_flow"),
        .ladder("gameon", "Game On", "Hours of full-screen apps on your screen.", "hours", "game_min", 60,
                [5, 50, 200, 600, 1500, 3500, 7000], "rack_flow"),
        .ladder("responder", "First Responder", "Alerts you handled: fired, then cleared within 30 minutes.", "alerts", "alerts", 1,
                [1, 5, 25, 100, 300, 800, 2000], "rack_care"),
        .ladder("taskmaster", "Task Master", "Apps you quit from the panel or the Monitor page.", "tasks", "tasks", 1,
                [1, 5, 25, 100, 300, 800, 2000], "rack_care"),
        .ladder("regular", "Regular", "Days of real use (30 active minutes or more).", "days", "days", 1,
                [3, 15, 50, 150, 365, 730, 1460], "rack_care"),
        .ladder("ritual", "Weekly Ritual", "Weeks (Mon-Sun) with 3 or more days of real use.", "weeks", "weeks3", 1,
                [2, 8, 26, 52, 104, 208, 416], "rack_care"),
        .ladder("stillhere", "Still Here", "Months with a day of real use.", "months", "months", 1,
                [2, 6, 12, 24, 36, 60, 120], nil),
        // Getting started (25 XP)
        .single("power_on", "Power On", "Watched your first full active hour.", .start, 25),
        .single("second_screen", "Second Screen", "Had the meters in the menu bars of two or more displays for a full active hour.", .start, 25),
        .single("up_to_date", "Up to Date", "An automatic update installed itself.", .start, 25),
        .single("under_cap", "Under the Cap", "Finished a whole billing cycle under your data cap.", .start, 25),
        .single("first_gb", "First Gigabyte", "Tracked your first gigabyte of traffic.", .start, 25),
        // Mastery
        .single("marathon", "Marathon", "Watched for 24 hours of continuous active use.", .mastery, 250),
        .single("cool_week", "Cool Customer", "Seven days of real use in a row with no alert.", .mastery, 250),
        .single("tb_month", "Terabyte Club", "Tracked 1 TB of traffic in one calendar month.", .mastery, 300),
        .single("completionist", "Completionist", "Earned every badge available in this build.", .mastery, 500),
        // Happy accidents (10 XP)
        .single("running_hot", "Running Hot", "Your GPU hit 90 degrees C or more.", .accident, 10),
        .single("red_line", "Red Line", "Memory use reached 98% or more.", .accident, 10),
        .single("full_house", "Full House", "Your startup disk was 98% full.", .accident, 10),
        .single("gone_dark", "Gone Dark", "No network traffic for 10 active minutes.", .accident, 10),
        .single("access_denied", "Access Denied", "macOS refused to quit a process.", .accident, 10),
        .single("fumes", "Running on Fumes", "Battery at 5% or less, unplugged.", .accident, 10),
        // Secrets (50 XP, shown as "?" until earned)
        .single("night_owl", "Night Owl", "Real use between 2 and 4 in the morning.", .secret, 50),
        .single("one_year", "One Year", "365 days since your first day of real use.", .secret, 50),
        .single("spring_clean", "Spring Cleaning", "Your startup disk use dropped 10 points within a day.", .secret, 50),
        .single("five_nines", "Five Nines", "Your Mac ran for 30 days without a restart.", .secret, 50),
    ]

    /// Word for a set record in the UI ("Gold rack").
    public static let recordNoun = "rack"

    public static let sets: [AchievementSet] = [
        AchievementSet(id: "rack_watch", name: "Rack 01 · Watch", members: ["watch", "heavy", "render", "mover"]),
        AchievementSet(id: "rack_flow", name: "Rack 02 · Flow", members: ["bandwidth", "down", "up", "gameon"]),
        AchievementSet(id: "rack_care", name: "Rack 03 · Care", members: ["responder", "taskmaster", "regular", "ritual"]),
    ]

    public static let ladders: [AchievementBadge] = badges.filter(\.isLadder)

    private static let index: [String: Int] = {
        var m: [String: Int] = [:]
        for (i, b) in badges.enumerated() { m[b.id] = i }
        return m
    }()

    public static func badge(_ id: String) -> AchievementBadge? {
        index[id].map { badges[$0] }
    }

    public static func set(_ id: String) -> AchievementSet? {
        sets.first { $0.id == id }
    }

    /// Tier (0...7) a ladder reaches at `count` (in the badge's `unit`). Emulsion (7) only when `gateOpen`;
    /// otherwise the ladder stops at Ruby (6).
    public static func tierFor(_ b: AchievementBadge, count: UInt64, gateOpen: Bool) -> UInt8 {
        guard b.isLadder else { return 0 }
        let cap: UInt8 = gateOpen ? 7 : 6
        let reached = UInt8(b.tiers.filter { count >= $0 }.count)
        return min(reached, cap)
    }

    /// Threshold of the next tier above `tier` (nil at Emulsion).
    public static func nextThreshold(_ b: AchievementBadge, tier: UInt8) -> UInt64? {
        let i = Int(tier)
        guard i < b.tiers.count, b.tiers[i] > 0 else { return nil }
        return b.tiers[i]
    }

    // MARK: scoring (shared by every tool: never tune per tool)

    /// XP needed to go from `level` to `level + 1`.
    public static func xpToNext(_ level: UInt32) -> UInt64 {
        UInt64((60.0 + 40.0 * pow(Double(level), 1.25)).rounded())
    }

    /// Level (starting at 1) for a total XP.
    public static func levelOf(_ totalXP: UInt64) -> UInt32 { levelProgress(totalXP).level }

    /// (level, XP into this level, XP this level needs).
    public static func levelProgress(_ totalXP: UInt64) -> (level: UInt32, into: UInt64, need: UInt64) {
        var level: UInt32 = 1
        var rest = totalXP
        while true {
            let need = xpToNext(level)
            if rest < need || level >= maxLevel { return (level, rest, need) }
            rest -= need
            level += 1
        }
    }

    public static func titleOf(_ level: UInt32) -> String {
        switch level {
        case 0...2: return "Rookie"
        case 3...5: return "Tinkerer"
        case 6...7: return "Builder"
        case 8...11: return "Tuner"
        case 12...15: return "Overclocker"
        case 16...19: return "Engineer"
        default: return "Architect"
        }
    }

    /// Bronze 1-4, Silver 5-9, Gold 10-14, Platinum 15-19, Diamond 20-29, Ruby 30-39, Emulsion 40+ only when the
    /// gate is open (else Ruby).
    public static func rankOf(_ level: UInt32, gateOpen: Bool) -> AchievementRank {
        switch level {
        case 0...4: return .bronze
        case 5...9: return .silver
        case 10...14: return .gold
        case 15...19: return .platinum
        case 20...29: return .diamond
        case 30...39: return .ruby
        default: return gateOpen ? .emulsion : .ruby
        }
    }

    // MARK: calendar helpers (no time zone logic: the observer supplies local time)

    static func daysFromCivil(_ y0: Int64, _ m: Int64, _ d: Int64) -> Int64 {
        let y = m <= 2 ? y0 - 1 : y0
        let era = floorDiv(y, 400)
        let yoe = y - era * 400
        let doy = (153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
        return era * 146_097 + doe - 719_468
    }

    static func civilFromDays(_ z0: Int64) -> (Int64, Int64, Int64) {
        let z = z0 + 719_468
        let era = floorDiv(z, 146_097)
        let doe = z - era * 146_097
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365
        let y = yoe + era * 400
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
        let mp = (5 * doy + 2) / 153
        let d = doy - (153 * mp + 2) / 5 + 1
        let m = mp < 10 ? mp + 3 : mp - 9
        return (m <= 2 ? y + 1 : y, m, d)
    }

    // MARK: aging

    /// The age clock. Look = the owner's saved tuning (366 days, 2026-11-22), timed so that look arrives at a year:
    /// dust = min(1, 2 * (1 - e^(-days/527))) is full at 365; the cobweb starts at day 20 and is full at 350.
    static let dustAmt: Float = 2.0
    static let dustDays: Float = 527.0
    static let webStart: Float = 20.0
    static let webSpan: Float = 330.0
    /// One rub keeps 70% of the dust (a few rubs to get it spotless).
    static let rubKeep: Float = 0.7
    /// One "day" of wear in real time.
    public static let wearDayMs: UInt64 = 3_600_000
    /// Shine points for one rub, and the bonus when the medal is spotless.
    public static let shineRub: UInt64 = 1
    public static let shineSpotless: UInt64 = 10

    /// Dust on a medal left alone for `days`: min(1, 2(1 - e^(-days/527))), full at a year.
    public static func dustCurve(_ days: Float) -> Float {
        min(dustAmt * (1 - exp(-max(days, 0) / dustDays)), 1)
    }

    /// The cobweb, `days` after it was last cleared: none before day 20, full at day 350.
    public static func webCurve(_ days: Float) -> Float {
        days < webStart ? 0 : pow(min((days - webStart) / webSpan, 1), 0.8)
    }
}

// MARK: - small integer helpers (Rust's saturating / euclidean ops)

@inline(__always) func floorDiv(_ a: Int64, _ b: Int64) -> Int64 {
    let q = a / b
    return (a % b != 0 && ((a < 0) != (b < 0))) ? q - 1 : q
}

@inline(__always) func floorMod(_ a: Int64, _ b: Int64) -> Int64 { a - floorDiv(a, b) * b }

@inline(__always) func satAdd(_ a: UInt64, _ b: UInt64) -> UInt64 {
    let (r, o) = a.addingReportingOverflow(b)
    return o ? UInt64.max : r
}

@inline(__always) func satSub(_ a: UInt64, _ b: UInt64) -> UInt64 { a > b ? a - b : 0 }

@inline(__always) func satSub32(_ a: UInt32, _ b: UInt32) -> UInt32 { a > b ? a - b : 0 }

/// Like Rust's `min` for "0 = unknown" dates: the smaller non-zero one.
@inline(__always) func minNz(_ a: UInt64, _ b: UInt64) -> UInt64 {
    if a == 0 { return b }
    if b == 0 { return a }
    return min(a, b)
}

// MARK: - local time

/// Local wall-clock time of an event (the observer reads it from the system).
public struct AchievementLocalTime: Equatable, Sendable {
    public var year: Int32 = 2026
    public var month: UInt8 = 1
    public var day: UInt8 = 5
    public var hour: UInt8 = 12
    /// 0 = Monday .. 6 = Sunday.
    public var weekday: UInt8 = 0

    public init() {}

    public init(year: Int32, month: UInt8, day: UInt8, hour: UInt8, weekday: UInt8) {
        self.year = year; self.month = month; self.day = day; self.hour = hour; self.weekday = weekday
    }

    /// Days since 1970-01-01 of this local date.
    public var dayNumber: Int64 { Achievements.daysFromCivil(Int64(year), Int64(month), Int64(day)) }

    public var monthKey: UInt32 { UInt32(max(year, 0)) * 100 + UInt32(month) }

    /// Build from unix milliseconds plus a UTC offset in minutes.
    public static func fromUnixMs(_ ms: UInt64, tzOffsetMin: Int32) -> AchievementLocalTime {
        let local = Int64(clamping: ms) / 1000 + Int64(tzOffsetMin) * 60
        let days = floorDiv(local, 86_400)
        let (y, m, d) = Achievements.civilFromDays(days)
        return AchievementLocalTime(year: Int32(clamping: y), month: UInt8(clamping: m), day: UInt8(clamping: d),
                                    hour: UInt8(clamping: floorMod(local, 86_400) / 3600), weekday: UInt8(clamping: floorMod(days + 3, 7)))
    }
}

// MARK: - state

/// Everything scoped to the current local day.
public struct AchievementDay: Equatable, Sendable {
    /// Day number (days since 1970-01-01) of the last active minute; 0 = none yet.
    public var k: UInt32 = 0
    /// Flat XP granted today (cap `flatCap`).
    public var flat: UInt32 = 0
    /// Active minutes today.
    public var m: UInt32 = 0
    /// An alert fired today.
    public var a = false
    /// Highest startup-disk use today, in tenths of a percent (Spring Cleaning).
    public var dm: UInt32 = 0
    public init(k: UInt32 = 0, flat: UInt32 = 0, m: UInt32 = 0, a: Bool = false, dm: UInt32 = 0) {
        self.k = k; self.flat = flat; self.m = m; self.a = a; self.dm = dm
    }
}

/// Current uninterrupted run of active minutes (Marathon, Gone Dark). Ordered field by field (l, s, i).
public struct AchievementRun: Equatable, Comparable, Sendable {
    /// Last active minute seen (unix minutes). Also the replay guard.
    public var l: UInt64 = 0
    /// First minute of the current continuous run.
    public var s: UInt64 = 0
    /// Consecutive active minutes with no network traffic.
    public var i: UInt32 = 0
    public init(l: UInt64 = 0, s: UInt64 = 0, i: UInt32 = 0) { self.l = l; self.s = s; self.i = i }
    public static func < (a: AchievementRun, b: AchievementRun) -> Bool {
        (a.l, a.s, a.i) < (b.l, b.s, b.i)
    }
}

/// Days of real use in one month and weeks (Mon-Sun) with 3+ days that reached 3 in it.
public struct AchievementMonth: Equatable, Sendable {
    public var days: UInt32 = 0
    public var weeks: UInt32 = 0
    public init(_ days: UInt32 = 0, _ weeks: UInt32 = 0) { self.days = days; self.weeks = weeks }
}

/// The current week: day number of its Monday and a bitmask of the days of real use in it.
public struct AchievementWeek: Equatable, Comparable, Sendable {
    public var monday: UInt32 = 0
    public var mask: UInt8 = 0
    public init(_ monday: UInt32 = 0, _ mask: UInt8 = 0) { self.monday = monday; self.mask = mask }
    public static func < (a: AchievementWeek, b: AchievementWeek) -> Bool { (a.monday, a.mask) < (b.monday, b.mask) }
}

/// Traffic this calendar month (Terabyte Club): month key and bytes.
public struct AchievementTraffic: Equatable, Comparable, Sendable {
    public var month: UInt32 = 0
    public var bytes: UInt64 = 0
    public init(_ month: UInt32 = 0, _ bytes: UInt64 = 0) { self.month = month; self.bytes = bytes }
    public static func < (a: AchievementTraffic, b: AchievementTraffic) -> Bool { (a.month, a.bytes) < (b.month, b.bytes) }
}

/// Aging of one medal: key "badgeId:tier" -> [startMs, dustLeft, webClearedMs]. The dust clock runs from `start`
/// (when that tier was earned, or the last spotless polish); a rub only scales it (`left`). The cobweb regrows from
/// `web` (the last rub).
public struct AchievementAge: Equatable, Sendable {
    public var start: UInt64
    /// 0...1: how much of the dust curve is still on it.
    public var left: Float
    public var web: UInt64
    public init(start: UInt64, left: Float, web: UInt64) { self.start = start; self.left = left; self.web = web }
}

/// How worn a medal looks now. Medals age with real time, 1 real hour = 1 day on the shelf: dust settles over months
/// (a grey layer over the whole medal at a year), cobwebs start after 20 days and keep growing for most of a year.
/// Polishing: every rub clears the webs and takes 30% of the dust. `scratch` stays 0 (scratches were dropped).
public struct AchievementWear: Equatable, Sendable {
    public var dust: Float = 0
    public var scratch: Float = 0
    public var web: Float = 0
    /// Days (real hours) since the last rub, or since it was struck if never polished.
    public var days: Float = 0
    /// 0...100.
    public var condition: UInt8 = 0
    public var clean = false
    public var polishes: UInt32 = 0
    public init() {}
    static let spotless: AchievementWear = { var w = AchievementWear(); w.condition = 100; w.clean = true; return w }()
}

/// The saved achievements. `toJSON` / `fromJSON` keep the Windows app's achievements.json shape.
public struct AchievementState: Equatable, Sendable {
    public var v: UInt32 = Achievements.stateVersion
    /// Unlocked badges: id -> first earned (unix ms).
    public var u: [String: UInt64] = [:]
    /// Ladder tier 1...7.
    public var k: [String: UInt8] = [:]
    /// Ladder: time each tier was earned (index 0 = Bronze).
    public var kd: [String: [UInt64]] = [:]
    /// Set id -> highest certified record tier.
    public var ps: [String: UInt8] = [:]
    /// Kept XP (migrations).
    public var lx: UInt64 = 0
    /// Counters (only real, checked work). See `counter`.
    public var c: [String: UInt64] = [:]
    /// Flat XP total.
    public var f: UInt64 = 0
    public var d = AchievementDay()
    /// Month key (year*100+month) -> days of real use, weeks with 3+ days.
    public var days: [UInt32: AchievementMonth] = [:]
    /// Day number of the first day of real use (0 = none).
    public var first: UInt32 = 0
    /// Current week ("w").
    public var week = AchievementWeek()
    public var r = AchievementRun()
    /// Days of real use in a row without an alert (Cool Customer).
    public var cw: UInt32 = 0
    /// Traffic this calendar month ("tm", Terabyte Club).
    public var tm = AchievementTraffic()
    /// Alerts fired and not yet cleared: kind -> fired at (unix ms).
    public var al: [UInt8: UInt64] = [:]
    /// Emulsion gate is open (FREE mode). Never closes again.
    public var g = false
    /// Aging per medal: "badgeId:tier" -> its clocks (see `AchievementAge`).
    public var ag: [String: AchievementAge] = [:]
    /// Shine points from polishing.
    public var sh: UInt64 = 0

    public init() {}

    public func tier(_ id: String) -> UInt8 { k[id] ?? 0 }
    public func earned(_ id: String) -> Bool { u[id] != nil }

    /// Counter value in raw units (minutes, bytes, counts). `days`, `weeks3` and `months` come from the `days` map.
    public func counter(_ name: String) -> UInt64 {
        switch name {
        case "days": return days.values.reduce(0) { $0 + UInt64($1.days) }
        case "weeks3": return days.values.reduce(0) { $0 + UInt64($1.weeks) }
        case "months": return UInt64(days.values.filter { $0.days > 0 }.count)
        default: return c[name] ?? 0
        }
    }

    mutating func bump(_ name: String, _ n: UInt64) {
        c[name] = satAdd(c[name] ?? 0, n)
    }

    mutating func addFlat(_ n: UInt32) {
        if d.k == 0 { return } // no day known yet: nothing to cap against
        let g = min(n, Achievements.flatCap > d.flat ? Achievements.flatCap - d.flat : 0)
        d.flat += g
        f = satAdd(f, UInt64(g))
    }

    /// When the medal on show was struck: the date of the current ladder tier, else the first-earned date.
    func struckMs(_ id: String) -> UInt64 {
        if let t = kd[id]?.last, t > 0 { return t }
        return u[id] ?? 0
    }

    /// The aging key of the medal on show: "badgeId:tier".
    func ageKey(_ id: String) -> String { "\(id):\(tier(id))" }

    /// The clocks of the medal on show: (start, dust left, web cleared). A new tier is a new medal: it starts clean.
    func ageOf(_ id: String) -> (start: UInt64, left: Float, web: UInt64) {
        let struck = struckMs(id)
        if let a = ag[ageKey(id)], a.start >= struck { return (a.start, a.left, max(a.web, a.start)) }
        return (struck, 1, struck)
    }

    /// How worn the medal `id` looks at `nowMs` (see `AchievementWear`). The Emulsion bubble never ages.
    public func wear(_ id: String, nowMs: UInt64) -> AchievementWear {
        if !earned(id) || tier(id) >= 7 { return .spotless }
        let (start, left, webc) = ageOf(id)
        let day = { (t: UInt64) -> Float in Float(satSub(nowMs, t)) / Float(Achievements.wearDayMs) }
        var w = AchievementWear()
        w.dust = left * Achievements.dustCurve(day(start))
        w.web = Achievements.webCurve(day(webc))
        w.days = day(webc)
        w.condition = UInt8(min(max((100 * (1 - (0.7 * w.dust + 0.3 * w.web))).rounded(), 0), 100))
        w.clean = w.dust < 0.02 && w.web < 0.01
        w.polishes = webc > start ? 1 : 0
        return w
    }

    /// One rub of the polishing cloth. Returns the new look and the shine points it earned (0 when already spotless).
    /// A rub clears the cobweb (it regrows from now) and keeps 70% of the dust. Spotless: the clocks start again, + bonus.
    @discardableResult
    public mutating func polish(_ id: String, nowMs: UInt64) -> (wear: AchievementWear, gain: UInt64) {
        let w = wear(id, nowMs: nowMs)
        if !earned(id) || w.clean { return (w, 0) }
        let (start, left0, _) = ageOf(id)
        let left = left0 * Achievements.rubKeep
        let spotless = left < 0.05 || w.dust * Achievements.rubKeep < 0.02
        let a = spotless ? AchievementAge(start: nowMs, left: 1, web: nowMs) : AchievementAge(start: start, left: left, web: nowMs)
        ag[ageKey(id)] = a
        let gain = Achievements.shineRub + (spotless ? Achievements.shineSpotless : 0)
        sh = satAdd(sh, gain)
        return (wear(id, nowMs: nowMs), gain)
    }
}

extension Achievements {
    /// A ladder's count in its own unit (hours, GB, ...). 0 for singles.
    public static func countOf(_ s: AchievementState, _ b: AchievementBadge) -> UInt64 {
        guard b.isLadder else { return 0 }
        return s.counter(b.counter) / max(b.per, 1)
    }

    /// Total XP: kept + flat + ladder tiers + records + singles.
    public static func totalXP(_ s: AchievementState) -> UInt64 {
        var t = satAdd(s.lx, s.f)
        for (id, tier) in s.k where badge(id)?.isLadder == true {
            for x in ladderXP.prefix(Int(min(tier, 7))) { t = satAdd(t, UInt64(x)) }
        }
        for (id, tier) in s.ps where set(id) != nil {
            for x in recordXP.prefix(Int(min(tier, 7))) { t = satAdd(t, UInt64(x)) }
        }
        for id in s.u.keys {
            if let b = badge(id), !b.isLadder { t = satAdd(t, UInt64(b.xp)) }
        }
        return t
    }

    public static func level(_ s: AchievementState) -> UInt32 { levelOf(totalXP(s)) }

    public static func rank(_ s: AchievementState) -> AchievementRank { rankOf(level(s), gateOpen: s.g) }
}

// MARK: - Emulsion gate (FREE mode)

/// (have, need) for each gate condition.
public struct AchievementGate: Equatable, Sendable {
    public var level: (UInt64, UInt64)
    public var days: (UInt64, UInt64)
    public var months: (UInt64, UInt64)
    public var rubyLadders: (UInt64, UInt64)
    public var activeHours: (UInt64, UInt64)
    public var trafficGB: (UInt64, UInt64)
    /// Already open (sticky).
    public var open: Bool

    public var conditions: [(have: UInt64, need: UInt64)] { [level, days, months, rubyLadders, activeHours, trafficGB].map { ($0.0, $0.1) } }
    /// Labels for `conditions`, in order.
    public static let labels = ["Level", "Days of real use", "Months", "Ladders at Ruby", "Active hours", "Traffic (GB)"]
    /// Every condition holds right now.
    public var allMet: Bool { conditions.allSatisfy { $0.have >= $0.need } }

    public static func == (a: AchievementGate, b: AchievementGate) -> Bool {
        a.open == b.open && zip(a.conditions, b.conditions).allSatisfy { $0.have == $1.have && $0.need == $1.need }
    }
}

extension Achievements {
    public static func gateProgress(_ s: AchievementState) -> AchievementGate {
        let ruby = UInt64(ladders.filter { s.tier($0.id) >= 6 }.count)
        return AchievementGate(level: (UInt64(level(s)), UInt64(gateLevel)), days: (s.counter("days"), gateDays),
                               months: (s.counter("months"), gateMonths), rubyLadders: (ruby, gateRubyLadders),
                               activeHours: (s.counter("min") / 60, gateActiveHours), trafficGB: (s.counter("net_b") / GB, gateTrafficGB),
                               open: s.g)
    }
}

// MARK: - events, context, unlocks

public struct AchievementBattery: Equatable, Sendable {
    public var percent: UInt8
    public var plugged: Bool
    public init(percent: UInt8, plugged: Bool) { self.percent = percent; self.plugged = plugged }
}

/// One sample minute in which the user was really there: the meters are in the menu bar of at least one display AND
/// there was input in the last 5 minutes. The observer sends it only for such minutes; `widgetTaskbars == 0` is ignored
/// anyway. Byte fields are the bytes moved during that minute.
public struct AchievementMinute: Sendable {
    /// Menu bars showing the meters (>= 1 for a real minute). Windows: taskbars showing the widget.
    public var widgetTaskbars: UInt8 = 1
    public var cpu: Float = 0
    public var gpu: Float?
    public var fullscreen = false
    /// All network bytes (down + up). Zero feeds Gone Dark.
    public var netBytes: UInt64 = 1
    public var downBytes: UInt64 = 0
    public var upBytes: UInt64 = 0
    /// Disk bytes read + written.
    public var diskBytes: UInt64 = 0
    public var gpuTemp: Float?
    public var ramPct: Float = 0
    /// Startup disk used, percent.
    public var diskUsedPct: Float?
    public var battery: AchievementBattery?
    public var uptimeS: UInt64 = 0
    public var local = AchievementLocalTime()
    public var nowMs: UInt64 = 0
    public init() {}
}

public enum AchievementEvent: Sendable {
    /// A real minute (see `AchievementMinute`). Fed once per minute. A minute at or before the last counted minute, or
    /// from an earlier day, is ignored (replays, restored logs and clock changes count nothing).
    case activeMinute(AchievementMinute)
    /// An alert of `kind` (observer-defined, e.g. 0 = CPU) started.
    case alertFired(kind: UInt8, nowMs: UInt64)
    /// The alert of `kind` ended. Counts as handled when it was fired < 30 min ago.
    case alertCleared(kind: UInt8, nowMs: UInt64)
    /// Quit from the panel or the Monitor page. `ok == false` means macOS refused (Access Denied).
    case taskEnded(ok: Bool, nowMs: UInt64)
    /// An automatic update installed.
    case updateInstalled(nowMs: UInt64)
    /// A billing cycle closed; `underCap` when usage stayed below the data cap.
    case cycleClosed(underCap: Bool, nowMs: UInt64)

    public var nowMs: UInt64 {
        switch self {
        case .activeMinute(let m): return m.nowMs
        case .alertFired(_, let t), .alertCleared(_, let t), .taskEnded(_, let t), .updateInstalled(let t), .cycleClosed(_, let t): return t
        }
    }
}

/// Build options. `unavailable` = badge ids that cannot be earned on this Mac ("Coming soon"): they never unlock, are
/// skipped by Completionist, and a set containing one never gets a record.
public struct AchievementContext: Sendable {
    public var unavailable: [String] = []
    public init(unavailable: [String] = []) { self.unavailable = unavailable }
    public func available(_ id: String) -> Bool { !unavailable.contains(id) }
}

public enum AchievementUnlock: Equatable, Sendable {
    /// A badge unlocked or climbed. Singles: from == to == 0. Ladders: from -> to (tier skips possible; xp sums every
    /// tier passed). quiet: Emulsion climb right after the gate opened (no moment of its own).
    case badge(id: String, from: UInt8, to: UInt8, xp: UInt32, quiet: Bool)
    /// A certified record rose to `to` (sum of record XP of tiers passed).
    case record(set: String, from: UInt8, to: UInt8, xp: UInt32)
    /// Level up. rank = the new rank when it changed; title = the new title when it changed.
    case level(from: UInt32, to: UInt32, rank: AchievementRank?, title: String?)
    /// The Emulsion gate just opened (its own moment).
    case gate
}

// MARK: - apply

extension Achievements {
    /// Feed one event. Returns the next state and the unlocks it caused, in order: badges, gate, records, level.
    /// Ignored events return `prev` unchanged.
    public static func apply(_ prev: AchievementState, _ ev: AchievementEvent, _ ctx: AchievementContext = AchievementContext()) -> (AchievementState, [AchievementUnlock]) {
        var s = prev
        var out: [AchievementUnlock] = []
        var hits: [String] = []
        let now = ev.nowMs
        let xpBefore = totalXP(s)

        switch ev {
        case .activeMinute(let m):
            if !onMinute(&s, m, &hits) { return (prev, out) }
        case .alertFired(let kind, let nowMs):
            if s.d.k != 0 { s.d.a = true }
            let fresh = s.al[kind].map { satSub(nowMs, $0) > alertWindowMs } ?? true
            if fresh { s.al[kind] = nowMs }
            s.al = s.al.filter { satSub(nowMs, $0.value) <= 24 * 3_600_000 }
        case .alertCleared(let kind, let nowMs):
            if let t = s.al.removeValue(forKey: kind), satSub(nowMs, t) <= alertWindowMs {
                s.bump("alerts", 1)
                s.addFlat(1)
            }
        case .taskEnded(let ok, _):
            if ok {
                s.bump("tasks", 1)
                s.addFlat(1)
            } else {
                hits.append("access_denied")
            }
        case .updateInstalled:
            hits.append("up_to_date")
        case .cycleClosed(let underCap, _):
            if underCap { hits.append("under_cap") }
        }

        deriveHits(s, &hits)
        for id in hits { grantSingle(&s, id, now, ctx, &out) }
        syncLadders(&s, now, ctx, quiet: false, &out)
        syncCompletionist(&s, now, ctx, &out)

        // Gate: checked after real events only (this function), never by a timer.
        if !s.g && gateProgress(s).allMet {
            s.g = true
            out.append(.gate)
            syncLadders(&s, now, ctx, quiet: true, &out) // quiet climb
        }
        syncRecords(&s, ctx, &out)

        let xpAfter = totalXP(s)
        let l0 = levelOf(xpBefore), l1 = levelOf(xpAfter)
        if l1 > l0 {
            let r0 = rankOf(l0, gateOpen: prev.g), r1 = rankOf(l1, gateOpen: s.g)
            let t0 = titleOf(l0), t1 = titleOf(l1)
            out.append(.level(from: l0, to: l1, rank: r1 != r0 ? r1 : nil, title: t1 != t0 ? t1 : nil))
        }
        return (normalize(s), out)
    }

    /// Returns false when the minute counts nothing.
    static func onMinute(_ s: inout AchievementState, _ m: AchievementMinute, _ hits: inout [String]) -> Bool {
        if m.widgetTaskbars == 0 { return false } // not a real minute
        let dayI = m.local.dayNumber
        if dayI <= 0 || dayI > Int64(UInt32.max) { return false }
        let day = UInt32(dayI)
        let minuteNo = m.nowMs / 60_000
        if minuteNo == 0 || minuteNo <= s.r.l || day < s.d.k { return false } // replay, duplicate or clock went back
        if day > s.d.k {
            closeDay(&s)
            s.d = AchievementDay(k: day)
        }

        // Run (Marathon, Gone Dark)
        if s.r.l == 0 || minuteNo - s.r.l > marathonGapMinutes { s.r.s = minuteNo }
        s.r.l = minuteNo
        if m.netBytes == 0 { s.r.i &+= 1 } else { s.r.i = 0 }

        // Counters
        let before = s.counter("min")
        s.bump("min", 1)
        if (before + 1) / 60 > before / 60 { s.addFlat(2) } // a finished active hour
        if m.cpu >= 80 { s.bump("cpu_min", 1) }
        if let g = m.gpu, g >= 50 { s.bump("gpu_min", 1) }
        if m.fullscreen { s.bump("game_min", 1) }
        if m.widgetTaskbars >= 2 { s.bump("dual_min", 1) }
        if m.local.hour == 2 || m.local.hour == 3 { s.bump("owl_min", 1) }
        s.bump("net_b", m.netBytes)
        s.bump("down_b", m.downBytes)
        s.bump("up_b", m.upBytes)
        s.bump("disk_b", m.diskBytes)

        let mk = m.local.monthKey
        if s.tm.month != mk { s.tm = AchievementTraffic(mk, 0) }
        s.tm.bytes = satAdd(s.tm.bytes, m.netBytes)

        // Day of real use
        s.d.m &+= 1
        if s.d.m == dayMinutes {
            recordDay(&s, day, m.local)
            if !s.d.a { s.addFlat(5) } // clean day
        }

        // Instant accidents and secrets
        if let t = m.gpuTemp, t >= 90 { hits.append("running_hot") }
        if m.ramPct >= 98 { hits.append("red_line") }
        if let p = m.diskUsedPct, p.isFinite {
            if p >= 98 { hits.append("full_house") }
            let tenths = UInt32(min((max(p, 0) * 10).rounded(), 4_000_000_000))
            s.d.dm = max(s.d.dm, tenths)
            if s.d.dm - tenths >= 100 { hits.append("spring_clean") }
        }
        if let b = m.battery, b.percent <= 5 && !b.plugged { hits.append("fumes") }
        if m.uptimeS >= 30 * 86_400 { hits.append("five_nines") }
        if s.first != 0 && satSub32(day, s.first) >= 365 { hits.append("one_year") }
        return true
    }

    /// A new day began: finish the books of the previous one.
    static func closeDay(_ s: inout AchievementState) {
        if s.d.k != 0 && s.d.m >= dayMinutes {
            if s.d.a { s.cw = 0 } else { s.cw &+= 1 }
        }
    }

    static func recordDay(_ s: inout AchievementState, _ day: UInt32, _ local: AchievementLocalTime) {
        let mk = local.monthKey
        s.days[mk, default: AchievementMonth()].days += 1
        if s.first == 0 || day < s.first { s.first = day }
        let wd = min(local.weekday, 6)
        let monday = satSub32(day, UInt32(wd))
        if s.week.monday != monday { s.week = AchievementWeek(monday, 0) }
        let old = s.week.mask.nonzeroBitCount
        s.week.mask |= UInt8(1) << wd
        if old == 2 && s.week.mask.nonzeroBitCount == 3 {
            s.days[mk, default: AchievementMonth()].weeks += 1
        }
    }

    /// Singles whose condition is a function of the state (idempotent).
    static func deriveHits(_ s: AchievementState, _ hits: inout [String]) {
        if s.counter("min") >= 60 { hits.append("power_on") }
        if s.counter("dual_min") >= 60 { hits.append("second_screen") }
        if s.counter("net_b") >= GB { hits.append("first_gb") }
        if s.tm.bytes >= TB { hits.append("tb_month") }
        if s.cw >= coolDays { hits.append("cool_week") }
        if s.r.l != 0 && satSub(s.r.l, s.r.s) >= marathonMinutes { hits.append("marathon") }
        if s.r.i >= goneDarkMinutes { hits.append("gone_dark") }
        if s.counter("owl_min") >= nightOwlMinutes { hits.append("night_owl") }
    }

    static func grantSingle(_ s: inout AchievementState, _ id: String, _ now: UInt64, _ ctx: AchievementContext, _ out: inout [AchievementUnlock]) {
        guard let b = badge(id), !b.isLadder, ctx.available(id), s.u[id] == nil else { return }
        s.u[id] = max(now, 1)
        out.append(.badge(id: b.id, from: 0, to: 0, xp: b.xp, quiet: false))
    }

    /// Move every ladder to the tier its count reaches (never down).
    static func syncLadders(_ s: inout AchievementState, _ now: UInt64, _ ctx: AchievementContext, quiet: Bool, _ out: inout [AchievementUnlock]) {
        for b in ladders where ctx.available(b.id) {
            let have = s.tier(b.id)
            let want = tierFor(b, count: countOf(s, b), gateOpen: s.g)
            if want <= have { continue }
            s.k[b.id] = want
            var kd = s.kd[b.id] ?? []
            if kd.count < Int(want) { kd += [UInt64](repeating: 0, count: Int(want) - kd.count) }
            for t in Int(have)..<Int(want) { kd[t] = now }
            s.kd[b.id] = kd
            if s.u[b.id] == nil { s.u[b.id] = max(now, 1) }
            let xp = ladderXP[Int(have)..<Int(want)].reduce(0, +)
            out.append(.badge(id: b.id, from: have, to: want, xp: xp, quiet: quiet))
        }
    }

    /// Records: a set's tier is its weakest piece. Never higher than the badges hold.
    static func syncRecords(_ s: inout AchievementState, _ ctx: AchievementContext, _ out: inout [AchievementUnlock]) {
        for set in sets {
            if set.members.contains(where: { !ctx.available($0) }) { continue } // a Coming-soon piece: the set waits
            let want = set.members.map { s.tier($0) }.min() ?? 0
            let have = s.ps[set.id] ?? 0
            if want > have {
                s.ps[set.id] = want
                let xp = recordXP[Int(have)..<Int(want)].reduce(0, +)
                out.append(.record(set: set.id, from: have, to: want, xp: xp))
            }
        }
    }

    /// Completionist: every earnable badge except itself.
    static func syncCompletionist(_ s: inout AchievementState, _ now: UInt64, _ ctx: AchievementContext, _ out: inout [AchievementUnlock]) {
        let all = badges.filter { $0.id != "completionist" && ctx.available($0.id) }.allSatisfy { s.u[$0.id] != nil }
        if all { grantSingle(&s, "completionist", now, ctx, &out) }
    }

    // MARK: merge / normalize

    static func mergeMax<K: Hashable, V: Comparable>(_ a: [K: V], _ b: [K: V]) -> [K: V] {
        var m = a
        for (k, v) in b { m[k] = m[k].map { max($0, v) } ?? v }
        return m
    }

    /// Union / max of two copies: earliest dates, max tiers, counters and XP, earliest date per tier. Order
    /// independent and idempotent.
    public static func merge(_ a: AchievementState, _ b: AchievementState) -> AchievementState {
        var m = AchievementState()
        m.v = max(a.v, b.v)
        for src in [a, b] {
            for (id, t) in src.u { m.u[id] = m.u[id].map { minNz($0, t) } ?? t }
        }
        m.k = mergeMax(a.k, b.k)
        for src in [a, b] {
            for (id, v) in src.kd {
                var e = m.kd[id] ?? []
                if e.count < v.count { e += [UInt64](repeating: 0, count: v.count - e.count) }
                for (i, t) in v.enumerated() { e[i] = minNz(e[i], t) }
                m.kd[id] = e
            }
        }
        m.ps = mergeMax(a.ps, b.ps)
        m.lx = max(a.lx, b.lx)
        m.c = mergeMax(a.c, b.c)
        m.f = max(a.f, b.f)
        if a.d.k > b.d.k {
            m.d = a.d
        } else if a.d.k < b.d.k {
            m.d = b.d
        } else {
            m.d = AchievementDay(k: a.d.k, flat: max(a.d.flat, b.d.flat), m: max(a.d.m, b.d.m), a: a.d.a || b.d.a, dm: max(a.d.dm, b.d.dm))
        }
        m.days = a.days
        for (k, v) in b.days {
            var e = m.days[k] ?? AchievementMonth()
            e.days = max(e.days, v.days)
            e.weeks = max(e.weeks, v.weeks)
            m.days[k] = e
        }
        m.first = UInt32(minNz(UInt64(a.first), UInt64(b.first)))
        m.week = a.week.monday == b.week.monday ? AchievementWeek(a.week.monday, a.week.mask | b.week.mask) : max(a.week, b.week)
        m.r = max(a.r, b.r)
        m.cw = max(a.cw, b.cw)
        m.tm = max(a.tm, b.tm)
        m.al = mergeMax(a.al, b.al)
        m.g = a.g || b.g
        m.ag = a.ag // aging: the newest start wins, then the least dust
        for (k, v) in b.ag {
            if let x = m.ag[k] {
                let better = v.start > x.start || (v.start == x.start && (v.left < x.left || (v.left == x.left && v.web > x.web)))
                if better { m.ag[k] = v }
            } else {
                m.ag[k] = v
            }
        }
        m.sh = max(a.sh, b.sh)
        return normalize(m)
    }

    /// Repair a state: tiers only on ladders and within 1...7, tier dates and first-earned dates present, records never
    /// above the weakest piece, caps applied.
    public static func normalize(_ s0: AchievementState) -> AchievementState {
        var s = s0
        s.v = max(s.v, stateVersion)
        s.k = s.k.filter { $0.value > 0 && (badge($0.key)?.isLadder ?? true) }
        for (id, t) in s.k { s.k[id] = min(t, 7) }
        s.kd = s.kd.filter { s.k[$0.key] != nil }
        for (id, v) in s.kd {
            let n = Int(s.k[id] ?? 0)
            var w = v
            if w.count > n { w.removeLast(w.count - n) } else if w.count < n { w += [UInt64](repeating: 0, count: n - w.count) }
            s.kd[id] = w
        }
        for id in s.k.keys where s.u[id] == nil {
            s.u[id] = s.kd[id]?.filter { $0 > 0 }.min() ?? 1
        }
        for (id, v) in s.u where v < 1 { s.u[id] = 1 }
        s.ps = s.ps.filter { $0.value > 0 }
        for (id, t0) in s.ps {
            var t = min(t0, 7)
            if let set = set(id) {
                let weakest = set.members.map { s.k[$0] ?? 0 }.min() ?? 0
                t = min(t, weakest)
            }
            s.ps[id] = t
        }
        s.ps = s.ps.filter { $0.value > 0 }
        // keep aging only for the tier on show of an earned medal (passed tiers drop)
        s.ag = s.ag.filter { key, a in
            let (id, tier): (String, String)
            if let i = key.lastIndex(of: ":") {
                (id, tier) = (String(key[..<i]), String(key[key.index(after: i)...]))
            } else {
                (id, tier) = (key, "")
            }
            return s.u[id] != nil && tier == String(s.k[id] ?? 0) && a.left.isFinite
        }
        for (key, a) in s.ag where a.left < 0 || a.left > 1 {
            s.ag[key] = AchievementAge(start: a.start, left: min(max(a.left, 0), 1), web: a.web)
        }
        s.d.flat = min(s.d.flat, flatCap)
        s.week.mask &= 0x7f
        while s.al.count > 16 {
            guard let oldest = s.al.min(by: { ($0.value, $0.key) < ($1.value, $1.key) })?.key else { break }
            s.al.removeValue(forKey: oldest)
        }
        return s
    }
}
