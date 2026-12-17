import Foundation

/// A mid-game state for screenshots and the demo mode (`RESMON_ACHIEVEMENTS_DEMO=1`): level 27 (Diamond rank), the
/// Emulsion gate open, an Emulsion, a Ruby and a Diamond medal, medals of every age (fresh, dusty, cobwebbed) and a
/// few singles. Dates are relative to `nowMs`, so the dust looks the same whenever it is shown.
public enum AchievementDemo {
    public static func state(nowMs: UInt64) -> AchievementState {
        let h: UInt64 = Achievements.wearDayMs // one real hour = one day on the shelf
        func ago(_ hours: Double) -> UInt64 { nowMs - UInt64(hours * Double(h)) }
        var s = AchievementState()
        s.g = true
        s.lx = 16_000
        s.f = 3_400
        // (ladder, tier, counter value, hours since the tier on show was struck)
        let ladders: [(String, UInt8, UInt64, Double)] = [
            ("watch", 7, 12_400 * 60, 30),                          // Emulsion: never ages
            ("heavy", 6, 1_900 * 60, 90),                           // Ruby, dusty, a cobweb starting
            ("render", 5, 980 * 60, 170),                           // Diamond, dusty with cobwebs
            ("mover", 4, 23_000 * Achievements.GB, 2),             // Platinum, fresh
            ("bandwidth", 3, 1_340 * Achievements.GB, 60),          // Gold, a little dust
            ("down", 3, 1_020 * Achievements.GB, 40),
            ("up", 2, 38 * Achievements.GB, 30),
            ("gameon", 1, 31 * 60, 230),                            // Bronze, forgotten on the shelf
            ("responder", 2, 11, 26),
            ("taskmaster", 1, 3, 8),
            ("regular", 4, 0, 75),
            ("ritual", 3, 0, 110),
            ("stillhere", 3, 0, 45),
        ]
        for (id, tier, count, age) in ladders {
            guard let b = Achievements.badge(id) else { continue }
            if count > 0 { s.c[b.counter] = count }
            s.k[id] = tier
            let struck = ago(age)
            // earlier tiers a few days apart before the one on show
            s.kd[id] = (0..<Int(tier)).map { i in struck - UInt64(Int(tier) - 1 - i) * 9 * 86_400_000 }
            s.u[id] = s.kd[id]!.first!
        }
        // 14 months of real use: 212 days, 31 weeks with 3+ days (Regular Platinum, Ritual Gold, Still Here Gold)
        let local = AchievementLocalTime.fromUnixMs(nowMs, tzOffsetMin: 0)
        var y = Int(local.year), m = Int(local.month)
        var daysLeft = 212, weeksLeft = 31
        for i in 0..<14 {
            let d = i == 13 ? daysLeft : 15
            let w = i == 13 ? weeksLeft : 2
            s.days[UInt32(y * 100 + m)] = AchievementMonth(UInt32(d), UInt32(w))
            daysLeft -= d
            weeksLeft -= w
            m -= 1
            if m == 0 { m = 12; y -= 1 }
        }
        s.first = UInt32(max(local.dayNumber - 420, 1))
        s.c["alerts"] = 11
        s.c["tasks"] = 3
        s.c["net_b"] = 1_340 * Achievements.GB
        s.c["dual_min"] = 90
        s.c["owl_min"] = 20
        // singles: (id, hours ago)
        let singles: [(String, Double)] = [
            ("power_on", 140), ("second_screen", 100), ("up_to_date", 12), ("first_gb", 190), ("marathon", 96),
            ("cool_week", 70), ("tb_month", 40), ("red_line", 50), ("gone_dark", 20), ("night_owl", 130), ("one_year", 5),
        ]
        for (id, age) in singles { s.u[id] = ago(age) }
        for set in Achievements.sets {
            let weakest = set.members.map { s.tier($0) }.min() ?? 0
            if weakest > 0 { s.ps[set.id] = weakest }
        }
        s.sh = 37
        return Achievements.normalize(s)
    }
}
