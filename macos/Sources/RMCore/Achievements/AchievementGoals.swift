import Foundation

// Goals and the Server Room's words: the next tier of a ladder, rack certificates, the units of the room, the tray's
// "NOW / NEXT" line, wear words. Port of the goal part of core.rs and the text of room.rs / ui.rs. Pure.

/// The next tier of one ladder: how far along it is and what it pays.
public struct AchievementGoal: Equatable, Sendable {
    public let id: String
    public let name: String
    /// Tier this goal reaches (1 = Bronze .. 7 = Emulsion).
    public let tier: UInt8
    /// Count now, the previous threshold and the goal's threshold (in the badge's unit, fractional).
    public let have: Double
    public let from: UInt64
    public let to: UInt64
    public let unit: String
    /// XP the tier pays.
    public let xp: UInt32

    /// 0...1 along the way from the previous tier.
    public var frac: Float {
        let span = Double(max(to > from ? to - from : 0, 1))
        return Float(min(max((have - Double(from)) / span, 0), 1))
    }

    /// How much is still missing, in the badge's unit.
    public var left: Double { max(Double(to) - have, 0) }

    public var tierName: String { Achievements.tierNames[Int(min(max(tier, 1), 7)) - 1] }
}

/// A rack (set): its certified tier and the members that hold back the next certificate.
public struct AchievementRackStatus: Equatable, Sendable {
    public let cert: UInt8
    /// Tier the next certificate needs (nil at the top).
    public let next: UInt8?
    /// Members still below `next`.
    public let blockers: [String]
}

extension Achievements {
    /// An amount in a badge's unit, short: "12 GB", "19 h", "1 alert", "3 tasks".
    public static func fmtAmount(_ n: Double, _ unit: String) -> String {
        func whole(_ n: Double) -> String {
            if n > 0 && n < 10 && n - n.rounded(.down) > 0.05 { return String(format: "%.1f", n) }
            return String(UInt64(max(n.rounded(.up), 0)))
        }
        switch unit {
        case "hours": return "\(whole(n)) h"
        case "GB" where n >= 1000: return String(format: "%.1f TB", n / 1000)
        case "GB": return "\(whole(n)) GB"
        default:
            let v = UInt64(max(n.rounded(.up), 0))
            let one = unit.hasSuffix("s") ? String(unit.dropLast()) : unit
            return "\(v) \(v == 1 ? one : unit)"
        }
    }

    /// A ladder's count in its own unit, with the fraction kept (38.6 GB). 0 for singles.
    public static func amountOf(_ s: AchievementState, _ b: AchievementBadge) -> Double {
        guard b.isLadder else { return 0 }
        return Double(s.counter(b.counter)) / Double(max(b.per, 1))
    }

    /// The next tier of ladder `id`, or nil at the top (Ruby is the top until the Emulsion gate opens).
    public static func goalOf(_ s: AchievementState, _ id: String) -> AchievementGoal? {
        guard let b = badge(id), b.isLadder else { return nil }
        let k = min(s.tier(b.id), 7)
        if k >= 7 || (k >= 6 && !s.g) { return nil }
        guard let to = nextThreshold(b, tier: k) else { return nil }
        let from = k == 0 ? 0 : b.tiers[Int(k) - 1]
        return AchievementGoal(id: b.id, name: b.name, tier: k + 1, have: amountOf(s, b), from: from, to: to, unit: b.unit,
                               xp: ladderXP[Int(k)])
    }

    /// The goal closest to done (largest share of its step), ties to the cheaper tier (then the later ladder, as
    /// Rust's `max_by`). nil when every ladder is at its top.
    public static func nextGoal(_ s: AchievementState) -> AchievementGoal? {
        var best: AchievementGoal?
        for b in ladders {
            guard let g = goalOf(s, b.id) else { continue }
            guard let cur = best else { best = g; continue }
            // max_by keeps the last of equal maxima: replace when g >= cur
            if g.frac > cur.frac || (g.frac == cur.frac && g.tier <= cur.tier) { best = g }
        }
        return best
    }

    public static func rackStatus(_ s: AchievementState, _ set: AchievementSet) -> AchievementRackStatus {
        let cert = min(set.members.map { s.tier($0) }.min() ?? 0, 7)
        let top: UInt8 = s.g ? 7 : 6
        if cert >= top { return AchievementRackStatus(cert: cert, next: nil, blockers: []) }
        let next = cert + 1
        return AchievementRackStatus(cert: cert, next: next, blockers: set.members.filter { s.tier($0) < next })
    }

    /// One line for a tip: "Level 3 · 37 / 218 XP · Next: Data Mover, 12 GB to Bronze".
    public static func tipLine(_ s: AchievementState) -> String {
        let (lv, into, need) = levelProgress(totalXP(s))
        var t = "Level \(lv) \u{00B7} \(into) / \(need) XP"
        if let g = nextGoal(s) {
            t += " \u{00B7} Next: \(g.name), \(fmtAmount(g.left, g.unit)) to \(g.tierName)"
        }
        return t
    }
}

// MARK: - looks (shared by the page, the renderer and the tests)

public enum AchievementLook {
    /// Tier colours (Bronze .. Emulsion), as in the Windows medal case.
    public static let tierHex: [UInt32] = [0xc07f45, 0xc9cfd8, 0xeac35e, 0xa9e4e1, 0xcbe7ff, 0xff4757, 0xb49cff]

    /// FNV-1a.
    public static func hash32(_ s: String) -> UInt32 {
        var h: UInt32 = 2_166_136_261
        for b in s.utf8 {
            h ^= UInt32(b)
            h = h &* 16_777_619
        }
        return h
    }

    /// This medal's own seed for its cobweb and dust (0..1): FNV-1a of the id, then a murmur3 finish so ids one letter
    /// apart still get very different webs.
    public static func webSeed(_ id: String) -> Float {
        var h = hash32(id)
        h ^= h >> 16
        h = h &* 0x85eb_ca6b
        h ^= h >> 13
        h = h &* 0xc2b2_ae35
        h ^= h >> 16
        return Float(Double(h) / 4_294_967_296.0)
    }

    /// Dust or cobweb amount for a live coin, in steps of 1/1024, so the age layer is drawn again only when it changes.
    public static func liveWear(_ x: Float) -> Float {
        (min(max(x, 0), 1) * 1024).rounded() / 1024
    }

    /// The shader's per-medal time offset.
    public static func seedOf(_ id: String, tier: UInt8) -> Float {
        let h = hash32(id)
        return tier == 7 ? Float(h % 5) * 7.3 : Float(h % 7) * 5.1
    }

    /// Singles wear a fixed metal.
    public static func singleTier(_ c: AchievementCategory) -> UInt8 {
        switch c {
        case .start: return 1
        case .accident: return 2
        case .secret: return 3
        default: return 4
        }
    }

    /// The tier a badge shows (0 = not earned).
    public static func badgeTier(_ s: AchievementState, _ b: AchievementBadge) -> UInt8 {
        if b.isLadder { return min(s.tier(b.id), 7) }
        return s.earned(b.id) ? singleTier(b.category) : 0
    }

    public static func categoryName(_ c: AchievementCategory) -> String {
        switch c {
        case .start: return "Getting started"
        case .mastery: return "Mastery"
        case .accident: return "Happy accidents"
        case .secret: return "Secrets"
        case .ladder: return "Ladders"
        }
    }

    /// Reference still-frame times (reduced motion and list tiles): gem 9 s, bubble 14 s.
    public static func stillTime(tier: UInt8) -> Float { tier >= 7 ? 14 : 9 }

    public static func wearWords(_ w: AchievementWear) -> String {
        if w.clean { return "Spotless. It shines like the day you earned it." }
        let dust = w.dust < 0.08 ? "" : w.dust < 0.3 ? "a little dust" : w.dust < 0.6 ? "dusty" : "thick with dust"
        let web = w.web < 0.02 ? "" : w.web < 0.35 ? "a cobweb starting" : w.web < 0.75 ? "cobwebs" : "thick with cobwebs"
        let scr = w.scratch < 0.04 ? "" : w.scratch < 0.15 ? "a few hairline scratches" : w.scratch < 0.35 ? "scratched" : "well worn"
        let days = Int(max(w.days, 0).rounded(.down))
        let when: String
        if w.polishes > 0 {
            when = days == 0 ? "Polished today" : days == 1 ? "Polished 1 day ago" : "Polished \(days) days ago"
        } else {
            when = "On the shelf \(days) days"
        }
        let parts = [dust, web, scr].filter { !$0.isEmpty }
        return "\(when) \u{b7} \(parts.isEmpty ? "nearly clean" : parts.joined(separator: ", "))"
    }

    static let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]

    /// "5 Dec 2026" ("earlier" for 0).
    public static func date(_ ms: UInt64, tzOffsetMin: Int32) -> String {
        if ms == 0 { return "earlier" }
        let t = AchievementLocalTime.fromUnixMs(ms, tzOffsetMin: tzOffsetMin)
        return "\(t.day) \(months[Int(min(max(t.month, 1), 12)) - 1]) \(t.year)"
    }

    /// "12,345".
    public static func grouped(_ n: UInt64) -> String {
        let s = String(n)
        var o = ""
        for (i, c) in s.enumerated() {
            if i > 0 && (s.count - i) % 3 == 0 { o += "," }
            o.append(c)
        }
        return o
    }

    /// The day the medal on show was struck: its tier's date for ladders, the first-earned date otherwise.
    public static func struckDay(_ s: AchievementState, _ b: AchievementBadge, tier: UInt8) -> UInt64 {
        let first = s.u[b.id] ?? 0
        guard b.isLadder, tier > 0, let v = s.kd[b.id], Int(tier) - 1 < v.count, v[Int(tier) - 1] > 0 else { return first }
        return v[Int(tier) - 1]
    }

    /// Words engraved on the reverse: the name, then "GOLD · 5 DEC 2026".
    public static func backLines(_ s: AchievementState, _ b: AchievementBadge, tier: UInt8, tzOffsetMin: Int32) -> (title: String, sub: String) {
        let t = Achievements.tierNames[Int(min(max(tier, 1), 7)) - 1]
        return (b.name, "\(t) \u{b7} \(date(struckDay(s, b, tier: tier), tzOffsetMin: tzOffsetMin))".uppercased())
    }
}

// MARK: - the Server Room

/// What a 1U unit of the room stands for.
public enum AchievementUnit: Equatable, Sendable {
    case ladder(String)
    case singles(AchievementCategory)
    /// A blank 1U filler panel (racks with fewer units).
    case blank
}

/// One unit as the room shows it.
public struct AchievementUnitInfo: Equatable, Sendable {
    public let unit: AchievementUnit
    public let title: String
    public let sub: String
    /// LEDs lit, of how many; and the tier colour index (1...7) of each LED.
    public let lit: Int
    public let of: Int
    public let ledTiers: [UInt8]
    /// Progress to the next tier, and that tier.
    public let bar: (Float, UInt8)?
    public let live: Bool

    public static func == (a: AchievementUnitInfo, b: AchievementUnitInfo) -> Bool {
        a.unit == b.unit && a.title == b.title && a.sub == b.sub && a.lit == b.lit && a.of == b.of && a.ledTiers == b.ledTiers
            && a.bar?.0 == b.bar?.0 && a.bar?.1 == b.bar?.1 && a.live == b.live
    }
}

/// One rack as the room shows it.
public struct AchievementRackInfo: Equatable, Sendable {
    public let tape: String
    public let stamp: String
    /// Tier colour of the stamp (0 = dim).
    public let stampTier: UInt8
    public let hint: String?
    public let units: [AchievementUnit]
}

public enum AchievementRoom {
    public static let rackUnits = 5

    /// The units in page order: rack by rack, top to bottom (Rack 04 · Records: Still Here and one unit per category).
    public static func plan() -> [AchievementUnit] {
        var v: [AchievementUnit] = []
        for set in Achievements.sets {
            v += set.members.map { .ladder($0) }
            v += [AchievementUnit](repeating: .blank, count: rackUnits - set.members.count)
        }
        v.append(.ladder("stillhere"))
        v += [AchievementCategory.start, .mastery, .accident, .secret].map { .singles($0) }
        return v
    }

    /// Index of the unit for badge `id` (ladder or single).
    public static func indexOf(_ id: String) -> Int? {
        guard let b = Achievements.badge(id) else { return nil }
        return plan().firstIndex { u in
            switch u {
            case .ladder(let x): return x == id
            case .singles(let c): return c == b.category && !b.isLadder
            case .blank: return false
            }
        }
    }

    public static func racks(_ s: AchievementState) -> [AchievementRackInfo] {
        let p = plan()
        var out: [AchievementRackInfo] = []
        for k in 0..<(Achievements.sets.count + 1) {
            let units = Array(p[k * rackUnits..<(k + 1) * rackUnits])
            if k < Achievements.sets.count {
                let set = Achievements.sets[k]
                let st = Achievements.rackStatus(s, set)
                let name = { (t: UInt8) in Achievements.tierNames[Int(t) - 1] }
                let stamp = st.cert > 0 ? "\(name(st.cert).uppercased()) CERT" : "\(4 - st.blockers.count)/4 \(name(st.next ?? 1).uppercased())"
                var hint: String?
                if let nx = st.next {
                    if st.blockers.count == 1 {
                        hint = "\(Achievements.badge(st.blockers[0])?.name ?? st.blockers[0]) holds the \(name(nx)) cert"
                    } else if st.blockers.count == 2 {
                        hint = "2 units from \(name(nx)) cert"
                    }
                }
                out.append(AchievementRackInfo(tape: set.name, stamp: stamp, stampTier: st.cert, hint: hint, units: units))
            } else {
                let singles = Achievements.badges.filter { !$0.isLadder }
                let got = singles.filter { s.earned($0.id) }.count
                out.append(AchievementRackInfo(tape: "Rack 04 \u{00B7} Records", stamp: "\(got)/\(singles.count)", stampTier: 0, hint: nil, units: units))
            }
        }
        return out
    }

    public static func unitInfo(_ s: AchievementState, _ u: AchievementUnit) -> AchievementUnitInfo {
        switch u {
        case .blank:
            return AchievementUnitInfo(unit: u, title: "", sub: "", lit: 0, of: 0, ledTiers: [], bar: nil, live: false)
        case .ladder(let id):
            let b = Achievements.badge(id)!
            let k = min(s.tier(id), 7)
            let g = Achievements.goalOf(s, id)
            let state = k > 0 ? Achievements.tierNames[Int(k) - 1] : "offline"
            let sub = g.map { "\(state) \u{00B7} \(Achievements.fmtAmount($0.left, $0.unit)) to \($0.tierName)" } ?? "\(state) \u{00B7} top tier"
            return AchievementUnitInfo(unit: u, title: b.name, sub: sub, lit: Int(k), of: 7, ledTiers: (1...7).map { UInt8($0) },
                                       bar: g.map { ($0.frac, $0.tier) }, live: k > 0)
        case .singles(let cat):
            let all = Achievements.badges.filter { $0.category == cat }
            let got = all.filter { s.earned($0.id) }.count
            let next = all.first { !s.earned($0.id) }
            let sub: String
            if cat == .secret { sub = "\(got) of \(all.count) \u{00B7} hidden" }
            else if let n = next { sub = "\(got) of \(all.count) \u{00B7} next: \(n.name)" }
            else { sub = "all \(all.count) earned" }
            let t = AchievementLook.singleTier(cat)
            return AchievementUnitInfo(unit: u, title: AchievementLook.categoryName(cat), sub: sub, lit: got, of: min(all.count, 7),
                                       ledTiers: [UInt8](repeating: t, count: 7), bar: nil, live: got > 0)
        }
    }

    /// The medals that can be shown large, in page order: ladders with a tier, then the earned singles.
    public static func earnedOrder(_ s: AchievementState) -> [String] {
        var v: [String] = []
        for u in plan() {
            switch u {
            case .ladder(let id) where s.tier(id) > 0: v.append(id)
            case .singles(let cat): v += Achievements.badges.filter { $0.category == cat && !$0.isLadder && s.earned($0.id) }.map(\.id)
            default: break
            }
        }
        return v
    }

    /// "NOW 38 GB · NEXT Silver at 500 GB · 462 GB to go · +50 XP" (ladders; nil for singles).
    public static func nowNext(_ s: AchievementState, _ b: AchievementBadge) -> String? {
        guard b.isLadder else { return nil }
        var kv = "NOW \(Achievements.fmtAmount(Achievements.amountOf(s, b), b.unit))"
        if let g = Achievements.goalOf(s, b.id) {
            kv += "   \u{00B7}   NEXT \(g.tierName) at \(Achievements.fmtAmount(Double(g.to), g.unit))   \u{00B7}   \(Achievements.fmtAmount(g.left, g.unit)) to go   \u{00B7}   +\(g.xp) XP"
        } else {
            kv += "   \u{00B7}   top tier reached"
        }
        return kv
    }

    /// "Data Mover · Gold" / "Data Mover · not started".
    public static func title(_ s: AchievementState, _ b: AchievementBadge) -> String {
        let k = AchievementLook.badgeTier(s, b)
        if k > 0 { return "\(b.name) \u{00B7} \(Achievements.tierNames[Int(k) - 1])" }
        return b.isLadder ? "\(b.name) \u{00B7} not started" : b.name
    }

    /// Header counts: "12 of 32 badges · 1 of 3 racks certified".
    public static func headerCounts(_ s: AchievementState) -> String {
        let earned = Achievements.badges.filter { $0.isLadder ? s.tier($0.id) > 0 : s.earned($0.id) }.count
        let certs = Achievements.sets.filter { Achievements.rackStatus(s, $0).cert > 0 }.count
        return "\(earned) of \(Achievements.badges.count) badges \u{00B7} \(certs) of \(Achievements.sets.count) racks certified"
    }
}
