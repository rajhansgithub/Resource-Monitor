import XCTest
@testable import RMCore

// Port of the Windows app's achievement tests (src/achievements/core.rs, store.rs, observer.rs): the same rules must
// give the same numbers on both platforms.

private typealias A = Achievements
private typealias S = AchievementState
private let dayMs: UInt64 = 86_400_000
private let GB = Achievements.GB
private let TB = Achievements.TB

/// 2026-01-05 (a Monday), 00:00 "local" = UTC in tests.
private func baseDay() -> Int64 { A.daysFromCivil(2026, 1, 5) }

/// Minute `i` (0-based) counted from midnight of day `baseDay() + dayOff`.
private func minute(_ dayOff: Int64, _ i: UInt64) -> AchievementMinute {
    let day = baseDay() + dayOff
    let ms = UInt64(day) * dayMs + i * 60_000
    var m = AchievementMinute()
    m.nowMs = ms
    m.local = .fromUnixMs(ms, tzOffsetMin: 0)
    return m
}

/// Feed `n` consecutive minutes starting at minute `from` of day `dayOff`.
private func feed(_ s0: S, _ dayOff: Int64, _ from: UInt64, _ n: UInt64, _ tweak: (inout AchievementMinute) -> Void = { _ in }) -> (S, [AchievementUnlock]) {
    var s = s0
    var all: [AchievementUnlock] = []
    for i in from..<(from + n) {
        var m = minute(dayOff, i)
        tweak(&m)
        let (ns, un) = A.apply(s, .activeMinute(m))
        s = ns
        all += un
    }
    return (s, all)
}

private func minutes(_ s: S, _ dayOff: Int64, _ from: UInt64, _ n: UInt64) -> (S, [AchievementUnlock]) {
    feed(s, dayOff, from, n)
}

private func hasBadge(_ un: [AchievementUnlock], _ id: String) -> Bool {
    un.contains { if case .badge(let i, _, _, _, _) = $0 { return i == id }; return false }
}

private func xpForLevels(_ upto: UInt32) -> UInt64 {
    (1..<upto).reduce(0) { $0 + A.xpToNext($1) }
}

private func update(_ s: S, _ t: UInt64, _ ctx: AchievementContext = AchievementContext()) -> (S, [AchievementUnlock]) {
    A.apply(s, .updateInstalled(nowMs: t), ctx)
}

final class AchievementCoreTests: XCTestCase {
    func testCatalogIsConsistent() {
        XCTAssertEqual(Set(A.badges.map(\.id)).count, A.badges.count, "unique ids")
        XCTAssertEqual(A.badges.count, 32)
        XCTAssertEqual(A.ladders.count, 13)
        for b in A.badges {
            if b.isLadder {
                XCTAssertTrue(zip(b.tiers, b.tiers.dropFirst()).allSatisfy { $0 < $1 } && b.tiers[0] > 0, b.id)
                XCTAssertEqual(b.xp, 0)
            } else {
                XCTAssertEqual(b.tiers, [0, 0, 0, 0, 0, 0, 0])
                XCTAssertTrue(b.xp > 0 && b.set == nil, b.id)
            }
            XCTAssertFalse(b.line.isEmpty || b.name.isEmpty)
        }
        var inSets = 0
        for set in A.sets {
            for m in set.members {
                let b = A.badge(m)!
                XCTAssertTrue(b.isLadder)
                XCTAssertEqual(b.set, set.id)
                inSets += 1
            }
        }
        XCTAssertEqual(inSets, 12)
        XCTAssertEqual(A.ladders.filter { $0.set == nil }.count, 1) // stillhere
        // Mac wording: no taskbar, no Windows
        for b in A.badges {
            XCTAssertFalse(b.line.lowercased().contains("taskbar") || b.line.contains("Windows") || b.line.contains("End task"), b.id)
        }
    }

    func testCurveTitlesRanks() {
        XCTAssertEqual(A.xpToNext(1), 100)
        XCTAssertEqual(A.xpToNext(2), 155)
        XCTAssertEqual(A.xpToNext(10), 771)
        XCTAssertEqual(A.levelOf(0), 1)
        XCTAssertEqual(A.levelOf(99), 1)
        XCTAssertEqual(A.levelOf(100), 2)
        XCTAssertEqual(A.levelOf(254), 2)
        XCTAssertEqual(A.levelOf(255), 3)
        XCTAssertEqual(A.levelOf(xpForLevels(30)), 30)
        XCTAssertEqual(A.levelOf(xpForLevels(30) - 1), 29)
        let p = A.levelProgress(130)
        XCTAssertEqual(p.level, 2)
        XCTAssertEqual(p.into, 30)
        XCTAssertEqual(p.need, 155)
        let titles: [(UInt32, String)] = [(1, "Rookie"), (2, "Rookie"), (3, "Tinkerer"), (5, "Tinkerer"), (6, "Builder"), (7, "Builder"),
                                          (8, "Tuner"), (11, "Tuner"), (12, "Overclocker"), (15, "Overclocker"), (16, "Engineer"),
                                          (19, "Engineer"), (20, "Architect"), (80, "Architect")]
        for (l, t) in titles { XCTAssertEqual(A.titleOf(l), t, "level \(l)") }
        let ranks: [(UInt32, AchievementRank)] = [(1, .bronze), (4, .bronze), (5, .silver), (9, .silver), (10, .gold), (14, .gold),
                                                  (15, .platinum), (19, .platinum), (20, .diamond), (29, .diamond), (30, .ruby), (39, .ruby)]
        for (l, r) in ranks {
            XCTAssertEqual(A.rankOf(l, gateOpen: false), r)
            XCTAssertEqual(A.rankOf(l, gateOpen: true), r)
        }
        XCTAssertEqual(A.rankOf(40, gateOpen: false), .ruby)
        XCTAssertEqual(A.rankOf(99, gateOpen: false), .ruby)
        XCTAssertEqual(A.rankOf(40, gateOpen: true), .emulsion)
        XCTAssertEqual(A.rankOf(39, gateOpen: true), .ruby)
        XCTAssertEqual(AchievementRank.emulsion.name, "Emulsion")
    }

    func testEveryLadderThreshold() {
        for b in A.ladders {
            for (i, t) in b.tiers.enumerated() {
                let want = UInt8(i + 1)
                XCTAssertEqual(A.tierFor(b, count: t - 1, gateOpen: true), want - 1, "\(b.id) below tier \(want)")
                XCTAssertEqual(A.tierFor(b, count: t, gateOpen: true), want, "\(b.id) at tier \(want)")
                XCTAssertEqual(A.tierFor(b, count: t, gateOpen: false), min(want, 6), "\(b.id) ungated tier \(want)")
            }
            XCTAssertEqual(A.tierFor(b, count: .max, gateOpen: false), 6)
            XCTAssertEqual(A.tierFor(b, count: .max, gateOpen: true), 7)
            XCTAssertEqual(A.tierFor(b, count: 0, gateOpen: true), 0)
        }
        XCTAssertEqual(A.badge("watch")!.tiers, [5, 50, 250, 1000, 2500, 6000, 12000])
        XCTAssertEqual(A.badge("stillhere")!.tiers, [2, 6, 12, 24, 36, 60, 120])
        XCTAssertEqual(A.badge("ritual")!.tiers, [2, 8, 26, 52, 104, 208, 416])
        XCTAssertEqual(A.tierFor(A.badge("marathon")!, count: 99999, gateOpen: true), 0)
    }

    func testLadderApplyReachesEachTierViaCounters() {
        for b in A.ladders where !["regular", "ritual", "stillhere"].contains(b.id) {
            for (i, th) in b.tiers.enumerated() {
                var s = S()
                s.c[b.counter] = th * b.per - 1
                let (s1, un) = update(s, 5)
                XCTAssertEqual(s1.tier(b.id), UInt8(i), "\(b.id) just below tier \(i + 1)")
                XCTAssertFalse(un.contains { if case .badge(let id, _, let to, _, _) = $0 { return id == b.id && to > UInt8(i) }; return false })
                var s2 = s1
                s2.g = true
                s2.c[b.counter] = th * b.per
                let (s3, un2) = update(s2, 6)
                XCTAssertEqual(s3.tier(b.id), UInt8(i + 1), "\(b.id) at tier \(i + 1)")
                XCTAssertTrue(un2.contains { if case .badge(let id, let from, let to, _, _) = $0 { return id == b.id && from == UInt8(i) && to == UInt8(i + 1) }; return false })
            }
        }
    }

    func testTierSkipPaysEveryTierPassed() {
        var s = S()
        s.c["min"] = 1000 * 60 - 1
        let (s1, un) = A.apply(s, .activeMinute(minute(0, 0)))
        let up = un.compactMap { u -> (UInt8, UInt8, UInt32, Bool)? in
            if case .badge("watch", let f, let t, let xp, let q) = u { return (f, t, xp, q) }
            return nil
        }.first
        XCTAssertEqual(up?.0, 0)
        XCTAssertEqual(up?.1, 4)
        XCTAssertEqual(up?.2, 425) // 25 + 50 + 100 + 250
        XCTAssertEqual(up?.3, false)
        XCTAssertEqual(s1.tier("watch"), 4)
        XCTAssertEqual(s1.kd["watch"]?.count, 4)
        XCTAssertTrue(s1.kd["watch"]!.allSatisfy { $0 > 0 })
        let (_, un2) = A.apply(s1, .activeMinute(minute(0, 1)))
        XCTAssertFalse(hasBadge(un2, "watch"))
    }

    func testTotalXPAddsEverything() {
        var s = S()
        s.lx = 10
        s.f = 7
        s.k["watch"] = 3
        s.ps["rack_watch"] = 2
        s.u["power_on"] = 1
        s.u["watch"] = 1
        let ladder: UInt64 = 25 + 50 + 100
        let record: UInt64 = 100 + 200
        let flat: UInt64 = 10 + 7
        XCTAssertEqual(A.totalXP(s), flat + ladder + record + 25)
    }

    func testRecordsFollowTheWeakestPiece() {
        var s = S()
        for id in ["watch", "heavy", "render"] { s.k[id] = 3 }
        s.k["mover"] = 2
        let (s1, un) = update(s, 9)
        XCTAssertTrue(un.contains(.record(set: "rack_watch", from: 0, to: 2, xp: 300)))
        XCTAssertEqual(s1.ps["rack_watch"], 2)
        var s2 = s1
        s2.k["mover"] = 5
        let (s3, un2) = update(s2, 10)
        XCTAssertTrue(un2.contains(.record(set: "rack_watch", from: 2, to: 3, xp: 400)))
        XCTAssertEqual(s3.ps["rack_watch"], 3)
        var bad = s3
        bad.ps["rack_watch"] = 6
        XCTAssertEqual(A.normalize(bad).ps["rack_watch"], 3)
        var s4 = S()
        for id in ["bandwidth", "down", "up", "gameon"] { s4.k[id] = 3 }
        let (_, un4) = update(s4, 1)
        XCTAssertTrue(un4.contains(.record(set: "rack_flow", from: 0, to: 3, xp: 700)))
    }

    func testUnavailableBadgesWait() {
        let ctx = AchievementContext(unavailable: ["up_to_date", "mover"])
        var s = S()
        s.c["disk_b"] = 100 * GB
        for id in ["watch", "heavy", "render"] { s.k[id] = 1 }
        let (s1, un) = update(s, 5, ctx)
        XCTAssertTrue(un.isEmpty)
        XCTAssertTrue(!s1.earned("up_to_date") && s1.tier("mover") == 0 && s1.ps["rack_watch"] == nil)
    }

    func testFlatXPCapPerDay() {
        let (s, _) = minutes(S(), 0, 0, 24 * 60)
        XCTAssertEqual(s.f, 40)
        XCTAssertEqual(s.d.flat, 40)
        let (s2, _) = minutes(s, 1, 0, 60)
        XCTAssertEqual(s2.d.flat, 7)
        XCTAssertEqual(s2.f, 47)
        var t = minutes(S(), 0, 0, 1).0
        for i in 0..<60 as Range<UInt64> {
            t = A.apply(t, .taskEnded(ok: true, nowMs: 100_000_000 + i)).0
        }
        XCTAssertEqual(t.f, 40)
        XCTAssertEqual(t.c["tasks"], 60)
    }

    func testFlatSources() {
        XCTAssertEqual(minutes(S(), 0, 0, 60).0.f, 7)
        var (s, _) = minutes(S(), 0, 0, 1)
        s = A.apply(s, .alertFired(kind: 1, nowMs: minute(0, 1).nowMs)).0
        s = minutes(s, 0, 1, 59).0
        XCTAssertEqual(s.f, 2)
        let (s2, _) = A.apply(S(), .taskEnded(ok: true, nowMs: 9))
        XCTAssertEqual(s2.f, 0)
        XCTAssertEqual(s2.c["tasks"], 1)
    }

    func testOnlyRealMinutesCount() {
        var m = minute(0, 0)
        m.widgetTaskbars = 0
        let (s0, un0) = A.apply(S(), .activeMinute(m))
        XCTAssertEqual(s0, S())
        XCTAssertTrue(un0.isEmpty)
        let (s, _) = minutes(S(), 0, 10, 1)
        let (s2, un) = A.apply(s, .activeMinute(minute(0, 10)))
        XCTAssertEqual(s2, s)
        XCTAssertTrue(un.isEmpty)
        XCTAssertEqual(A.apply(s, .activeMinute(minute(0, 3))).0, s)
        XCTAssertEqual(s.c["min"], 1)
        let (t, _) = minutes(S(), 1, 0, 1)
        var old = minute(0, 0)
        old.nowMs += 10 * dayMs // later timestamp, earlier local day
        XCTAssertEqual(A.apply(t, .activeMinute(old)).0, t)
    }

    func testDayOfRealUseNeeds30Minutes() {
        let (s, _) = minutes(S(), 0, 0, 29)
        XCTAssertEqual(s.counter("days"), 0)
        let (s2, _) = minutes(s, 0, 29, 1)
        XCTAssertEqual(s2.counter("days"), 1)
        let (s3, _) = minutes(s2, 0, 30, 100)
        XCTAssertEqual(s3.counter("days"), 1, "once a day")
        XCTAssertEqual(Int64(s3.first), baseDay())
    }

    func testLoyaltyDaysWeeksMonths() {
        var s = S()
        for d in 0..<4 as Range<Int64> { s = minutes(s, d, 0, 30).0 }
        for d in 7..<9 as Range<Int64> { s = minutes(s, d, 0, 30).0 }
        let feb2 = A.daysFromCivil(2026, 2, 2) - baseDay()
        for d in feb2..<(feb2 + 3) { s = minutes(s, d, 0, 30).0 }
        XCTAssertEqual(s.counter("days"), 9)
        XCTAssertEqual(s.counter("weeks3"), 2)
        XCTAssertEqual(s.counter("months"), 2)
        XCTAssertEqual(s.days[202601], AchievementMonth(6, 1))
        XCTAssertEqual(s.days[202602], AchievementMonth(3, 1))
        XCTAssertEqual(A.countOf(s, A.badge("regular")!), 9)
        XCTAssertEqual(s.tier("regular"), 1)
        XCTAssertEqual(s.tier("stillhere"), 1)
        XCTAssertEqual(s.tier("ritual"), 1)
    }

    func testWeekSpanningMonthBoundaryCountsInTheMonthOfTheThirdDay() {
        let dec29 = A.daysFromCivil(2025, 12, 29) - baseDay()
        var s = S()
        for d in [dec29, dec29 + 1, dec29 + 3] { s = minutes(s, d, 0, 30).0 }
        XCTAssertEqual(s.days[202512], AchievementMonth(2, 0))
        XCTAssertEqual(s.days[202601], AchievementMonth(1, 1))
    }

    func testHappyAccidentsAndStartBadges() {
        func one(_ id: String, _ tweak: (inout AchievementMinute) -> Void) {
            var m = minute(0, 0)
            tweak(&m)
            let (s, un) = A.apply(S(), .activeMinute(m))
            XCTAssertTrue(hasBadge(un, id), id)
            XCTAssertTrue(s.earned(id), id)
        }
        one("running_hot") { $0.gpuTemp = 90 }
        one("red_line") { $0.ramPct = 98 }
        one("full_house") { $0.diskUsedPct = 98 }
        one("fumes") { $0.battery = AchievementBattery(percent: 5, plugged: false) }
        one("five_nines") { $0.uptimeS = 30 * 86_400 }
        var m = minute(0, 0)
        m.gpuTemp = 89.9
        m.ramPct = 97
        m.battery = AchievementBattery(percent: 5, plugged: true)
        m.diskUsedPct = 60
        XCTAssertTrue(A.apply(S(), .activeMinute(m)).1.isEmpty)
        let (s, un) = A.apply(S(), .taskEnded(ok: false, nowMs: 5))
        XCTAssertTrue(hasBadge(un, "access_denied"))
        XCTAssertNil(s.c["tasks"])
        XCTAssertTrue(hasBadge(update(S(), 5).1, "up_to_date"))
        XCTAssertTrue(A.apply(S(), .cycleClosed(underCap: false, nowMs: 5)).1.isEmpty)
        XCTAssertTrue(hasBadge(A.apply(S(), .cycleClosed(underCap: true, nowMs: 5)).1, "under_cap"))
    }

    func testPowerOnSecondScreenFirstGB() {
        let (s, un) = minutes(S(), 0, 0, 59)
        XCTAssertFalse(hasBadge(un, "power_on"))
        XCTAssertTrue(hasBadge(minutes(s, 0, 59, 1).1, "power_on"))
        let (d, dun) = feed(S(), 0, 0, 59) { $0.widgetTaskbars = 2 }
        XCTAssertFalse(hasBadge(dun, "second_screen"))
        XCTAssertTrue(hasBadge(feed(d, 0, 59, 1) { $0.widgetTaskbars = 2 }.1, "second_screen"))
        XCTAssertFalse(hasBadge(minutes(S(), 0, 0, 120).1, "second_screen"))
        XCTAssertTrue(hasBadge(feed(S(), 0, 0, 1) { $0.netBytes = GB }.1, "first_gb"))
    }

    func testGoneDarkNeedsTenQuietActiveMinutesInARow() {
        let (s, un) = feed(S(), 0, 0, 9) { $0.netBytes = 0 }
        XCTAssertFalse(hasBadge(un, "gone_dark"))
        XCTAssertTrue(hasBadge(feed(s, 0, 9, 1) { $0.netBytes = 0 }.1, "gone_dark"))
        var t = feed(S(), 0, 0, 9) { $0.netBytes = 0 }.0
        t = minutes(t, 0, 9, 1).0
        XCTAssertFalse(hasBadge(feed(t, 0, 10, 9) { $0.netBytes = 0 }.1, "gone_dark"))
    }

    func testMarathonNeedsAContinuousDay() {
        let (s, un) = minutes(S(), 0, 0, 24 * 60)
        XCTAssertFalse(hasBadge(un, "marathon"), "1440 minutes is 1439 minutes of span")
        XCTAssertTrue(hasBadge(minutes(s, 1, 0, 1).1, "marathon"))
        let (t, _) = minutes(S(), 0, 0, 600)
        XCTAssertFalse(hasBadge(minutes(t, 0, 610, 1000).1, "marathon"))
    }

    func testCoolCustomerCountsOnlyDaysOfRealUseWithoutAlert() {
        var s = S()
        var got = false
        for d in 0..<8 as Range<Int64> {
            let off = d + (d >= 3 ? 2 : 0)
            let (n, un) = minutes(s, off, 0, 30)
            s = n
            got = got || hasBadge(un, "cool_week")
        }
        XCTAssertTrue(got)
        XCTAssertTrue(s.earned("cool_week"))
        var t = S()
        var got2 = false
        for d in 0..<9 as Range<Int64> {
            t = minutes(t, d, 0, 30).0
            if d == 3 { t = A.apply(t, .alertFired(kind: 0, nowMs: minute(d, 31).nowMs)).0 }
            got2 = got2 || t.earned("cool_week")
        }
        XCTAssertFalse(got2)
        XCTAssertEqual(t.cw, 4)
    }

    func testAlertsAreHandledWithinThirtyMinutes() {
        var (s, _) = minutes(S(), 0, 0, 1)
        let t0: UInt64 = 5_000_000_000
        s = A.apply(s, .alertFired(kind: 2, nowMs: t0)).0
        let (s1, un) = A.apply(s, .alertCleared(kind: 2, nowMs: t0 + 29 * 60_000))
        XCTAssertEqual(s1.c["alerts"], 1)
        XCTAssertTrue(hasBadge(un, "responder"))
        XCTAssertEqual(A.apply(s1, .alertCleared(kind: 2, nowMs: t0 + 30 * 60_000)).0.c["alerts"], 1)
        var s2 = A.apply(s1, .alertFired(kind: 2, nowMs: t0 + 100 * 60_000)).0
        s2 = A.apply(s2, .alertCleared(kind: 2, nowMs: t0 + 140 * 60_000)).0
        XCTAssertEqual(s2.c["alerts"], 1)
        XCTAssertTrue(s2.al.isEmpty)
        s2 = A.apply(s2, .alertCleared(kind: 7, nowMs: t0)).0
        XCTAssertEqual(s2.c["alerts"], 1)
        s2 = A.apply(s2, .alertFired(kind: 3, nowMs: t0)).0
        s2 = A.apply(s2, .alertFired(kind: 3, nowMs: t0 + 3_600_000)).0
        s2 = A.apply(s2, .alertCleared(kind: 3, nowMs: t0 + 3_600_000 + 60_000)).0
        XCTAssertEqual(s2.c["alerts"], 2)
    }

    func testTerabyteClubResetsEachMonth() {
        let big = TB / 2
        let (s, _) = feed(S(), 0, 0, 1) { $0.netBytes = big }
        XCTAssertTrue(hasBadge(feed(s, 0, 1, 1) { $0.netBytes = big }.1, "tb_month"))
        let feb = A.daysFromCivil(2026, 2, 3) - baseDay()
        let (t, _) = feed(S(), 0, 0, 1) { $0.netBytes = big }
        let (t2, un) = feed(t, feb, 0, 1) { $0.netBytes = big }
        XCTAssertFalse(hasBadge(un, "tb_month"))
        XCTAssertEqual(t2.tm, AchievementTraffic(202602, big))
    }

    func testSecrets() {
        let (s, un) = minutes(S(), 0, 2 * 60, 14)
        XCTAssertFalse(hasBadge(un, "night_owl"))
        XCTAssertTrue(hasBadge(minutes(s, 0, 2 * 60 + 14, 1).1, "night_owl"))
        XCTAssertFalse(hasBadge(minutes(S(), 0, 4 * 60, 60).1, "night_owl"))
        let (y, _) = minutes(S(), 0, 0, 30)
        let (y2, un2) = minutes(y, 364, 0, 1)
        XCTAssertFalse(hasBadge(un2, "one_year"))
        XCTAssertTrue(hasBadge(minutes(y2, 365, 0, 1).1, "one_year"))
        var c = feed(S(), 0, 0, 1) { $0.diskUsedPct = 80 }.0
        let r1 = feed(c, 0, 1, 1) { $0.diskUsedPct = 70.5 }
        XCTAssertFalse(hasBadge(r1.1, "spring_clean"))
        c = r1.0
        XCTAssertTrue(hasBadge(feed(c, 0, 2, 1) { $0.diskUsedPct = 70 }.1, "spring_clean"))
        let c2 = feed(S(), 0, 0, 1) { $0.diskUsedPct = 80 }.0
        XCTAssertFalse(hasBadge(feed(c2, 1, 0, 1) { $0.diskUsedPct = 60 }.1, "spring_clean"))
    }

    func testCompletionistIsEveryEarnableBadgeExceptItself() {
        var s = S()
        for b in A.badges where b.id != "completionist" { s.u[b.id] = 1 }
        s.u["fumes"] = nil
        let (s1, un) = update(s, 7)
        XCTAssertFalse(hasBadge(un, "completionist"))
        var s2 = s1
        s2.u["fumes"] = 1
        let (s3, un3) = update(s2, 8)
        XCTAssertTrue(hasBadge(un3, "completionist"))
        XCTAssertEqual(s3.u["completionist"], 8)
        XCTAssertTrue(hasBadge(update(s, 7, AchievementContext(unavailable: ["fumes"])).1, "completionist"))
    }

    func testLevelUpUnlockCarriesRankAndTitle() {
        var s = S()
        s.lx = xpForLevels(5) - 1
        let (s1, un) = update(s, 5)
        XCTAssertTrue(un.contains(.level(from: 4, to: 5, rank: .silver, title: nil)))
        XCTAssertEqual(A.level(s1), 5)
        var t = S()
        t.lx = xpForLevels(6) - 1
        XCTAssertTrue(update(t, 5).1.contains(.level(from: 5, to: 6, rank: nil, title: "Builder")))
    }

    /// A state that satisfies every gate condition.
    private func gateState() -> S {
        var s = S()
        let ladders = 3 * UInt64(A.ladderXP.prefix(6).reduce(0, +))
        s.lx = xpForLevels(30) - ladders
        s.c["min"] = 2000 * 60
        s.c["net_b"] = 5 * TB
        for (i, id) in ["watch", "heavy", "render"].enumerated() {
            s.k[id] = 6
            s.u[id] = 1 + UInt64(i)
        }
        for m in 0..<6 as Range<UInt32> { s.days[202601 + m] = AchievementMonth(30, 3) }
        return s
    }

    func testGateNeedsEveryCondition() {
        let p = A.gateProgress(gateState())
        XCTAssertTrue(p.allMet)
        XCTAssertEqual(p.level.1, 30)
        let cases: [(String, (inout S) -> Void)] = [
            ("level", { $0.lx -= 5000 }),
            ("days", { $0.days[202601] = AchievementMonth(29, 3) }),
            ("months", { s in
                let v = s.days.removeValue(forKey: 202606)!
                s.days[202605] = AchievementMonth(30 + v.days, 3)
            }),
            ("ruby", { $0.k["render"] = 5 }),
            ("hours", { $0.c["min"] = 2000 * 60 - 1 }),
            ("traffic", { $0.c["net_b"] = 5 * TB - 1 }),
        ]
        for (name, f) in cases {
            var s = gateState()
            f(&s)
            XCTAssertFalse(A.gateProgress(s).allMet, "\(name) missing must keep the gate shut")
            let (s2, un) = update(s, 5)
            XCTAssertFalse(s2.g, name)
            XCTAssertFalse(un.contains(.gate), name)
            var s3 = s2
            s3.lx += 10_000_000
            XCTAssertEqual(A.rank(s3), .ruby)
        }
    }

    func testGateOpeningIsOneMomentThenQuietClimb() {
        var s = gateState()
        s.c["min"] = 12_000 * 60
        s.c["cpu_min"] = 1600 * 60
        let (s2, un) = update(s, 5)
        XCTAssertTrue(s2.g)
        XCTAssertEqual(un.filter { $0 == .gate }.count, 1)
        XCTAssertEqual(s2.tier("watch"), 7)
        XCTAssertEqual(s2.tier("heavy"), 6)
        let ci = un.firstIndex { if case .badge("watch", _, _, _, _) = $0 { return true }; return false }!
        XCTAssertEqual(un[ci], .badge(id: "watch", from: 6, to: 7, xp: 2000, quiet: true))
        XCTAssertTrue(un.firstIndex(of: .gate)! < ci)
        XCTAssertFalse(update(s2, 6).1.contains(.gate))
        XCTAssertTrue(A.level(s2) >= 30 && A.rank(s2) >= .ruby)
    }

    func testEmulsionRecordNeedsAllFourPieces() {
        var s = gateState()
        s.g = true
        for id in ["watch", "heavy", "render", "mover"] {
            let b = A.badge(id)!
            s.c[b.counter] = b.tiers[6] * b.per
        }
        s.c["min"] = 12_000 * 60
        let (s1, un) = update(s, 5)
        XCTAssertEqual(s1.ps["rack_watch"], 7)
        XCTAssertTrue(un.contains(.record(set: "rack_watch", from: 0, to: 7, xp: A.recordXP.reduce(0, +))))
    }

    private func sampleState() -> S {
        var s = minutes(S(), 0, 0, 90).0
        s = A.apply(s, .alertFired(kind: 1, nowMs: 99_999_999)).0
        s = update(s, 123).0
        return s
    }

    func testJSONRoundTrip() {
        let s = sampleState()
        let text = s.toJSON()
        let back = S.fromJSON(text)!
        XCTAssertEqual(back, s)
        XCTAssertEqual(back.toJSON(), text)
        let g = update(gateState(), 5).0
        XCTAssertEqual(S.fromJSON(g.toJSON()), g)
        XCTAssertEqual(S.fromJSON("{}"), S())
        XCTAssertNil(S.fromJSON("[1]"))
        XCTAssertNil(S.fromJSON("not json"))
        XCTAssertEqual(S.fromJSON("{\"v\":1,\"zzz\":5,\"lx\":42}")?.lx, 42)
    }

    func testJSONShapeMatchesWindows() {
        var s = S()
        s.u["power_on"] = 100
        s.al[10] = 5
        s.al[2] = 6
        s.days[202601] = AchievementMonth(3, 1)
        XCTAssertEqual(s.toJSON(), "{\"ag\":{},\"al\":{\"10\":5,\"2\":6},\"c\":{},\"cw\":0,\"d\":{\"a\":0,\"dm\":0,\"flat\":0,\"k\":0,\"m\":0},"
            + "\"days\":{\"202601\":[3,1]},\"f\":0,\"first\":0,\"g\":0,\"k\":{},\"kd\":{},\"lx\":0,\"ps\":{},\"r\":[0,0,0],\"sh\":0,"
            + "\"tm\":[0,0],\"u\":{\"power_on\":100},\"v\":1,\"w\":[0,0]}")
    }

    func testJSONParser() {
        let j = AchievementJSON.parse(#"{"b":[1,2.5,true,null],"a":{"x":"h\"i\né"}}"#)!
        let s = j.text
        XCTAssertEqual(s, "{\"a\":{\"x\":\"h\\\"i\\n\u{e9}\"},\"b\":[1,2.5,true,null]}")
        XCTAssertEqual(AchievementJSON.parse(s), j)
        for bad in ["{", "{} x", "", "[1,]"] { XCTAssertNil(AchievementJSON.parse(bad), bad) }
        let big = AchievementJSON.parse("{\"n\":5000000000000}")!
        XCTAssertEqual(big["n"]?.u64, 5_000_000_000_000)
        XCTAssertEqual(big.text, "{\"n\":5000000000000}")
    }

    func testHeavyRealisticStateStaysUnder4KB() {
        var s = S()
        let t0: UInt64 = 1_700_000_000_000
        for b in A.badges {
            s.u[b.id] = t0 + 123_456_789
            if b.isLadder {
                s.k[b.id] = 6
                s.kd[b.id] = (0..<6).map { t0 + UInt64($0) * 86_400_000 * 90 }
            }
        }
        for set in A.sets { s.ps[set.id] = 6 }
        for name in ["min", "cpu_min", "gpu_min", "game_min", "dual_min", "owl_min", "disk_b", "net_b", "down_b", "up_b", "alerts", "tasks"] {
            s.c[name] = 123_456_789_012
        }
        for m in 0..<36 as Range<UInt32> { s.days[202301 + (m / 12) * 100 + m % 12] = AchievementMonth(27, 4) }
        s.lx = 12345
        s.f = 54321
        s.d = AchievementDay(k: 20_000, flat: 40, m: 600, a: true, dm: 987)
        s.first = 19_000
        s.week = AchievementWeek(20_000, 0x7f)
        s.r = AchievementRun(l: 29_000_000, s: 28_000_000, i: 4)
        s.cw = 5
        s.tm = AchievementTraffic(202611, 987_654_321_000)
        s.al[1] = t0
        s.al[2] = t0
        s.g = true
        let len = A.normalize(s).toJSON().utf8.count
        XCTAssertLessThan(len, 4096, "state is \(len) bytes")
    }

    func testMergeIsUnionMaxAndOrderIndependent() {
        let a = sampleState()
        var b = S()
        b.lx = 500
        b.f = 3
        b.u["power_on"] = 50
        b.u["first_gb"] = 77
        b.k["watch"] = 3
        b.kd["watch"] = [10, 20, 30]
        b.c["min"] = 99_999
        b.days[202601] = AchievementMonth(50, 0)
        b.days[209901] = AchievementMonth(1, 1)
        b.first = 5
        b.al[9] = 1
        var a2 = a
        a2.k["watch"] = 1
        a2.kd["watch"] = [15]
        a2.u["power_on"] = 900
        let ab = A.merge(a2, b)
        XCTAssertEqual(ab, A.merge(b, a2))
        XCTAssertEqual(A.merge(ab, a2), ab, "idempotent")
        XCTAssertEqual(A.merge(ab, b), ab)
        XCTAssertEqual(ab.u["power_on"], 50)
        XCTAssertEqual(ab.u["first_gb"], 77)
        XCTAssertEqual(ab.tier("watch"), 3)
        XCTAssertEqual(ab.kd["watch"], [10, 20, 30])
        XCTAssertEqual(ab.c["min"], max(a2.c["min"]!, 99_999))
        XCTAssertEqual(ab.lx, 500)
        XCTAssertEqual(ab.f, max(a2.f, 3))
        XCTAssertEqual(ab.days[202601]!.days, max(a2.days[202601]!.days, 50))
        XCTAssertNotNil(ab.days[209901])
        XCTAssertEqual(ab.first, 5)
        XCTAssertTrue(ab.al[9] != nil && ab.al[1] != nil)
        XCTAssertEqual(ab.d, a2.d)
        XCTAssertGreaterThanOrEqual(A.totalXP(ab), max(A.totalXP(a2), A.totalXP(b)))
    }

    func testMergeDayAndWeekPickTheLaterOne() {
        var a = S()
        a.d = AchievementDay(k: 10, flat: 40, m: 99, a: true, dm: 5)
        a.week = AchievementWeek(7, 0b11)
        a.r = AchievementRun(l: 100, s: 10, i: 3)
        a.tm = AchievementTraffic(202601, 5)
        var b = S()
        b.d = AchievementDay(k: 11, flat: 2, m: 1, a: false, dm: 0)
        b.week = AchievementWeek(7, 0b100)
        b.r = AchievementRun(l: 90, s: 80, i: 9)
        b.tm = AchievementTraffic(202602, 1)
        let ab = A.merge(a, b)
        XCTAssertEqual(ab, A.merge(b, a))
        XCTAssertEqual(ab.d.k, 11)
        XCTAssertEqual(ab.d.flat, 2)
        XCTAssertEqual(ab.week, AchievementWeek(7, 0b111))
        XCTAssertEqual(ab.r.l, 100)
        XCTAssertEqual(ab.tm, AchievementTraffic(202602, 1))
    }

    func testNormalizeRepairs() {
        var s = S()
        s.k["watch"] = 9
        s.k["marathon"] = 3
        s.k["heavy"] = 0
        s.kd["watch"] = [5]
        s.kd["ghost"] = [1]
        s.d.flat = 99
        let n = A.normalize(s)
        XCTAssertEqual(n.k.count, 1)
        XCTAssertEqual(n.tier("watch"), 7)
        XCTAssertEqual(n.kd["watch"]?.count, 7)
        XCTAssertEqual(n.kd["watch"]?[0], 5)
        XCTAssertNil(n.kd["ghost"])
        XCTAssertEqual(n.u["watch"], 5, "first earned falls back to the earliest tier date")
        XCTAssertEqual(n.d.flat, A.flatCap)
    }

    func testLocalTimeHelpers() {
        let l = AchievementLocalTime.fromUnixMs(0, tzOffsetMin: 0)
        XCTAssertEqual(l, AchievementLocalTime(year: 1970, month: 1, day: 1, hour: 0, weekday: 3))
        let l2 = AchievementLocalTime.fromUnixMs(UInt64(baseDay()) * dayMs + 5 * 3_600_000, tzOffsetMin: 60)
        XCTAssertEqual(l2, AchievementLocalTime(year: 2026, month: 1, day: 5, hour: 6, weekday: 0))
        XCTAssertEqual(l2.dayNumber, baseDay())
        XCTAssertEqual(l2.monthKey, 202601)
        XCTAssertEqual(A.daysFromCivil(2000, 2, 29), 11_016)
    }

    func testFullFlowIsDeterministic() {
        let a = minutes(S(), 0, 0, 200)
        let b = minutes(S(), 0, 0, 200)
        XCTAssertEqual(a.0, b.0)
        XCTAssertEqual(a.1, b.1)
    }

    // MARK: medal care

    private func earnedGold(_ at: UInt64) -> S {
        var s = S()
        s.u["watch"] = at
        s.k["watch"] = 3
        s.kd["watch"] = [at, at, at]
        return A.normalize(s)
    }

    func testMedalsAgeWithRealHours() {
        let at: UInt64 = 1_800_000_000_000
        let h = A.wearDayMs
        let s = earnedGold(at)
        let w0 = s.wear("watch", nowMs: at)
        XCTAssertTrue(w0.clean && w0.condition == 100)
        for (d, want) in [(10.0, 0.0377), (30, 0.1107), (90, 0.3141), (180, 0.5781), (270, 0.8019), (365, 0.9994)] as [(Float, Float)] {
            XCTAssertEqual(A.dustCurve(d), want, accuracy: 0.002, "day \(d)")
            let w = s.wear("watch", nowMs: at + UInt64(d) * h)
            XCTAssertEqual(w.dust, want, accuracy: 0.002)
            XCTAssertEqual(w.scratch, 0)
        }
        XCTAssertEqual(s.wear("watch", nowMs: at + 19 * h).web, 0)
        XCTAssertGreaterThan(s.wear("watch", nowMs: at + 30 * h).web, 0)
        XCTAssertLessThan(s.wear("watch", nowMs: at + 349 * h).web, 1)
        XCTAssertEqual(s.wear("watch", nowMs: at + 350 * h).web, 1)
        XCTAssertLessThan(s.wear("watch", nowMs: at + 30 * h).condition, s.wear("watch", nowMs: at + 5 * h).condition)
        XCTAssertTrue(s.wear("nope", nowMs: at + 99 * h).clean)
        var e = s
        e.k["watch"] = 7
        e.kd["watch"]! += [at, at, at, at]
        XCTAssertTrue(e.wear("watch", nowMs: at + 300 * h).clean, "the bubble never ages")
    }

    func testPolishingTakesRubsAndPaysShine() {
        let at: UInt64 = 1_800_000_000_000
        let h = A.wearDayMs
        var s = earnedGold(at)
        let now = at + 60 * h
        let before = s.wear("watch", nowMs: now)
        let (w1, g1) = s.polish("watch", nowMs: now)
        XCTAssertEqual(g1, A.shineRub)
        XCTAssertEqual(w1.web, 0, "the first rub clears the cobweb")
        XCTAssertEqual(w1.dust, before.dust * 0.7, accuracy: 1e-4)
        let later = s.wear("watch", nowMs: now + 25 * h)
        XCTAssertEqual(later.dust, 0.7 * A.dustCurve(85), accuracy: 1e-3)
        XCTAssertEqual(later.web, A.webCurve(25), accuracy: 1e-4)
        XCTAssertGreaterThan(later.web, 0)
        var rubs = 1
        var last = w1
        var s2 = s
        while !last.clean && rubs < 40 {
            last = s2.polish("watch", nowMs: now).wear
            rubs += 1
        }
        XCTAssertTrue(last.clean && (4...20).contains(rubs), "\(rubs) rubs")
        XCTAssertEqual(s2.polish("watch", nowMs: now).gain, 0, "no shine for an already spotless medal")
        XCTAssertEqual(s2.sh, UInt64(rubs) * A.shineRub + A.shineSpotless)
        XCTAssertEqual(s2.wear("watch", nowMs: now + 60 * h).dust, A.dustCurve(60), accuracy: 1e-4)
        var up = s2
        up.k["watch"] = 4
        up.kd["watch"]!.append(now + 30 * h)
        let upn = A.normalize(up)
        XCTAssertTrue(upn.wear("watch", nowMs: now + 30 * h).clean)
        XCTAssertTrue(upn.ag.isEmpty)
    }

    func testAgingRoundTripsAndMerges() {
        let at: UInt64 = 1_800_000_000_000
        let h = A.wearDayMs
        var a = earnedGold(at)
        a.polish("watch", nowMs: at + 40 * h)
        let back = S.fromJSON(a.toJSON())!
        XCTAssertEqual(Array(back.ag.keys), ["watch:3"])
        XCTAssertEqual(back.ag["watch:3"]!.left, 0.7, accuracy: 1e-3)
        XCTAssertEqual(back.ag["watch:3"]!.web, at + 40 * h)
        XCTAssertEqual(back.sh, a.sh)
        var b = a
        b.polish("watch", nowMs: at + 50 * h)
        let m = A.merge(a, b)
        XCTAssertEqual(m.ag["watch:3"]!.left, 0.49, accuracy: 1e-3)
        XCTAssertEqual(A.merge(b, a), m)
        var c = earnedGold(at)
        c.ag["watch:3"] = AchievementAge(start: at + 70 * h, left: 1, web: at + 70 * h)
        XCTAssertEqual(A.merge(b, c).ag["watch:3"]?.start, at + 70 * h)
        XCTAssertEqual(A.merge(c, b), A.merge(b, c))
        var stray = S()
        stray.ag["ghost:1"] = AchievementAge(start: 1, left: 5, web: 1)
        XCTAssertTrue(A.normalize(stray).ag.isEmpty, "aging only for earned badges")
    }

    func testNextGoalIsTheClosestAndRacksNameTheirBlockers() {
        var s = S()
        s.c["disk_b"] = 38 * GB
        s.c["net_b"] = 64 * GB
        s.k["bandwidth"] = 1
        s.c["min"] = 31 * 60
        s.k["watch"] = 1
        let g = A.nextGoal(s)!
        XCTAssertEqual(g.id, "mover")
        XCTAssertEqual(g.tier, 1)
        XCTAssertEqual(g.from, 0)
        XCTAssertEqual(g.to, 50)
        XCTAssertEqual(g.frac, 0.76, accuracy: 1e-3)
        XCTAssertEqual(A.fmtAmount(g.left, g.unit), "12 GB")
        XCTAssertEqual(g.xp, A.ladderXP[0])
        let bw = A.goalOf(s, "bandwidth")!
        XCTAssertEqual(bw.tier, 2)
        XCTAssertEqual(bw.from, 10)
        XCTAssertEqual(bw.to, 100)
        XCTAssertNil(A.goalOf(s, "power_on"))
        for m in ["bandwidth", "down", "up"] { s.k[m] = 1 }
        let r = A.rackStatus(s, A.set("rack_flow")!)
        XCTAssertEqual(r, AchievementRackStatus(cert: 0, next: 1, blockers: ["gameon"]))
        s.k["gameon"] = 2
        let r2 = A.rackStatus(s, A.set("rack_flow")!)
        XCTAssertEqual(r2.cert, 1)
        XCTAssertEqual(r2.next, 2)
        XCTAssertEqual(r2.blockers.count, 3)
        s.k["up"] = 6
        XCTAssertNil(A.goalOf(s, "up"))
        s.g = true
        XCTAssertEqual(A.goalOf(s, "up")?.tier, 7)
        XCTAssertTrue(A.tipLine(s).hasPrefix("Level "))
        XCTAssertEqual(A.fmtAmount(1, "alerts"), "1 alert")
        XCTAssertEqual(A.fmtAmount(0.4, "hours"), "0.4 h")
        XCTAssertEqual(A.fmtAmount(2500, "GB"), "2.5 TB")
        XCTAssertEqual(A.fmtAmount(3, "tasks"), "3 tasks")
    }
}

final class AchievementStoreTests: XCTestCase {
    private func tempDir(_ name: String) -> URL {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("resmon-ach-\(name)-\(UUID().uuidString)")
        try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        return d
    }

    private func earned(_ id: String, _ at: UInt64) -> AchievementState {
        var s = AchievementState()
        s.u[id] = at
        return s
    }

    func testSaveMergesWithDisk() throws {
        let d = tempDir("save")
        let url = d.appendingPathComponent(AchievementStore.fileName)
        let s = earned("power_on", 100)
        XCTAssertEqual(try AchievementStore.save(s, to: url), s)
        XCTAssertEqual(AchievementStore.load(url), s)
        // another copy (an older backup restored, another app instance) wrote something else
        var other = earned("first_gb", 50)
        other.u["power_on"] = 40
        try other.toJSON().write(to: url, atomically: true, encoding: .utf8)
        let loaded = AchievementStore.load(url)
        XCTAssertEqual(loaded.u["power_on"], 40)
        XCTAssertTrue(loaded.earned("first_gb"))
        // saving never loses what is on disk
        let merged = try AchievementStore.save(earned("up_to_date", 7), to: url)
        XCTAssertTrue(merged.earned("first_gb") && merged.earned("up_to_date") && merged.earned("power_on"))
        XCTAssertEqual(AchievementStore.load(url), merged)
        try? FileManager.default.removeItem(at: d)
    }

    func testMissingOrCorruptFiles() throws {
        let d = tempDir("corrupt")
        let url = d.appendingPathComponent(AchievementStore.fileName)
        XCTAssertEqual(AchievementStore.load(url), AchievementState())
        try "{ not json".write(to: url, atomically: true, encoding: .utf8)
        XCTAssertEqual(AchievementStore.load(url), AchievementState())
        XCTAssertTrue(FileManager.default.fileExists(atPath: d.appendingPathComponent("achievements.bad.json").path))
        XCTAssertTrue(try AchievementStore.save(earned("first_gb", 3), to: url).earned("first_gb"))
        XCTAssertTrue(AchievementStore.load(url).earned("first_gb"))
        try? FileManager.default.removeItem(at: d)
    }

    func testSameContentIgnoresKeyOrderAndSpacing() {
        let s = earned("power_on", 100)
        let shuffled = "{ \"u\" : { \"power_on\" : 100 } , \"v\":1 }"
        XCTAssertEqual(AchievementStore.canonical(shuffled), s.toJSON())
        XCTAssertTrue(AchievementStore.sameContent(s, AchievementState.fromJSON(shuffled)!))
        XCTAssertFalse(AchievementStore.sameContent(s, AchievementState()))
    }

    func testUnchangedContentIsNotRewritten() throws {
        let d = tempDir("same")
        let p = d.appendingPathComponent("x.json")
        try AchievementStore.writeIfChanged(p, "abc")
        let t0 = try FileManager.default.attributesOfItem(atPath: p.path)[.modificationDate] as? Date
        Thread.sleep(forTimeInterval: 0.05)
        try AchievementStore.writeIfChanged(p, "abc")
        XCTAssertEqual(try FileManager.default.attributesOfItem(atPath: p.path)[.modificationDate] as? Date, t0)
        try AchievementStore.writeIfChanged(p, "abcd")
        XCTAssertEqual(try String(contentsOf: p, encoding: .utf8), "abcd")
        try? FileManager.default.removeItem(at: d)
    }

    func testPendingQueuePushPop() throws {
        let d = tempDir("pending")
        let p = d.appendingPathComponent(AchievementStore.pendingName)
        XCTAssertTrue(AchievementStore.readPending(p).isEmpty)
        let (_, un) = Achievements.apply(AchievementState(), .updateInstalled(nowMs: 42))
        let moments = un.map { AchievementMoment($0, at: 42) }
        XCTAssertEqual(moments.count, 1)
        XCTAssertEqual(moments[0].key, "badge:up_to_date:0:42")
        try AchievementStore.pushPending(moments, to: p)
        try AchievementStore.pushPending(moments, to: p)
        let extra = AchievementMoment(kind: "level", id: "Silver", from: 4, to: 5, xp: 0, at: 43, quiet: false)
        try AchievementStore.pushPending([extra], to: p)
        XCTAssertEqual(AchievementStore.readPending(p), [moments[0], extra])
        try AchievementStore.popPending(moments[0].key, from: p)
        XCTAssertEqual(AchievementStore.readPending(p), [extra])
        try AchievementStore.popPending("nope", from: p)
        try AchievementStore.popPending(extra.key, from: p)
        XCTAssertTrue(AchievementStore.readPending(p).isEmpty)
        let many = (0..<80).map { AchievementMoment(kind: "badge", id: "x", from: 0, to: 0, xp: 1, at: UInt64($0), quiet: $0 % 2 == 0) }
        try AchievementStore.pushPending(many, to: p)
        let got = AchievementStore.readPending(p)
        XCTAssertEqual(got.count, 50)
        XCTAssertEqual(got.last?.at, 79)
        XCTAssertTrue(got[0].quiet)
        try? FileManager.default.removeItem(at: d)
    }

    func testCycleFile() {
        let d = tempDir("cycle")
        let p = d.appendingPathComponent(AchievementStore.cycleName)
        XCTAssertNil(AchievementStore.readCycle(p))
        AchievementStore.writeCycle((20260115, 15), p)
        XCTAssertEqual(AchievementStore.readCycle(p)?.start, 20260115)
        XCTAssertEqual(AchievementStore.readCycle(p)?.reset, 15)
        try? FileManager.default.removeItem(at: d)
    }
}

final class AchievementObserverTests: XCTestCase {
    private let t0: UInt64 = 1_800_000_000_000 / 60_000 * 60_000 // a minute boundary

    private func sample(_ t: UInt64) -> AchievementSampleInput {
        var s = AchievementSampleInput()
        s.nowMs = t
        s.cpu = 10
        s.netDown = 1000
        s.netUp = 10
        s.menuBars = 1
        s.inputRecent = true
        s.battery = AchievementBattery(percent: 80, plugged: true)
        return s
    }

    func testBucketAccumulatesAndRolls() {
        var cur: AchievementBucket?
        XCTAssertNil(AchievementBucket.roll(&cur, sample(t0 + 1_000)))
        var s = sample(t0 + 31_000)
        s.cpu = 30
        s.gpu = 50
        s.gpuTemp = 70
        s.fullscreen = true
        s.menuBars = 2
        s.ramPct = 60
        XCTAssertNil(AchievementBucket.roll(&cur, s))
        let done = AchievementBucket.roll(&cur, sample(t0 + 61_000))!
        XCTAssertTrue(done.active)
        let m = done.toMinute(tzOffsetMin: 0)
        XCTAssertEqual(m.cpu, 20)
        XCTAssertEqual(m.gpu, 50)
        XCTAssertEqual(m.gpuTemp, 70)
        XCTAssertEqual(m.downBytes, 2000)
        XCTAssertEqual(m.upBytes, 20)
        XCTAssertEqual(m.netBytes, 2020)
        XCTAssertEqual(m.widgetTaskbars, 2)
        XCTAssertTrue(m.fullscreen)
        XCTAssertEqual(m.ramPct, 60)
        XCTAssertEqual(m.nowMs, t0 + 31_000)
        XCTAssertEqual(m.battery, AchievementBattery(percent: 80, plugged: true))
        XCTAssertEqual(cur?.minute, t0 / 60_000 + 1)
    }

    func testActiveNeedsMenuBarAndInput() {
        var s = sample(t0)
        s.menuBars = 0
        XCTAssertFalse(AchievementBucket(s).active)
        var i = sample(t0)
        i.inputRecent = false
        var b = AchievementBucket(i)
        XCTAssertFalse(b.active)
        b.add(sample(t0 + 5_000))
        XCTAssertTrue(b.active, "input in any sample of the minute is enough")
    }

    func testClockGoingBackClosesTheBucket() {
        var cur: AchievementBucket?
        _ = AchievementBucket.roll(&cur, sample(t0 + 120_000))
        let old = AchievementBucket.roll(&cur, sample(t0 + 1_000))!
        XCTAssertEqual(old.minute, t0 / 60_000 + 2)
        XCTAssertEqual(cur?.minute, t0 / 60_000)
    }

    func testCyclesCloseOnlyInOrder() {
        let (a, b) = (Day.key(2026, 1, 15), Day.key(2026, 2, 15))
        let r1 = Achievements.cycleStep(nil, start: a, reset: 15)
        XCTAssertEqual(r1.stored?.start, a)
        XCTAssertNil(r1.closed)
        let r2 = Achievements.cycleStep(r1.stored, start: a, reset: 15)
        XCTAssertEqual(r2.stored?.start, a)
        XCTAssertNil(r2.closed)
        let r3 = Achievements.cycleStep(r1.stored, start: b, reset: 15)
        XCTAssertEqual(r3.stored?.start, b)
        XCTAssertEqual(r3.closed, a)
        XCTAssertNil(Achievements.cycleStep(r1.stored, start: Day.key(2026, 3, 15), reset: 15).closed, "a whole cycle missed")
        XCTAssertNil(Achievements.cycleStep(r1.stored, start: Day.key(2026, 1, 20), reset: 20).closed, "reset day changed")
    }

    func testAvailability() {
        XCTAssertEqual(Achievements.unavailableIds(batterySeen: false, samples: 0, gpuTries: 0, gpuSeen: false, tempSeen: false, capSet: true), [])
        XCTAssertEqual(Achievements.unavailableIds(batterySeen: false, samples: 5, gpuTries: 0, gpuSeen: false, tempSeen: false, capSet: true), ["fumes"])
        XCTAssertEqual(Achievements.unavailableIds(batterySeen: true, samples: 5, gpuTries: 2, gpuSeen: false, tempSeen: false, capSet: true), [])
        XCTAssertEqual(Achievements.unavailableIds(batterySeen: true, samples: 5, gpuTries: 3, gpuSeen: false, tempSeen: true, capSet: false), ["render", "under_cap"])
        XCTAssertEqual(Achievements.unavailableIds(batterySeen: true, samples: 5, gpuTries: 9, gpuSeen: true, tempSeen: true, capSet: true), [])
    }

    func testMinutesReachTheCore() {
        let o = AchievementObserver(state: AchievementState(), storeURL: nil)
        o.tzOverride = 0
        for i in 0..<4 as Range<UInt64> {
            for k in 0..<3 as Range<UInt64> { _ = o.onSample(sample(t0 + i * 60_000 + k * 20_000)) }
        }
        XCTAssertEqual(o.state.counter("min"), 3)
        XCTAssertTrue(o.dirty)
        o.pause()
        XCTAssertNil(o.bucket)
        var idle = sample(t0 + 10 * 60_000)
        idle.inputRecent = false
        _ = o.onSample(idle)
        _ = o.onSample(sample(t0 + 11 * 60_000))
        XCTAssertEqual(o.state.counter("min"), 3)
    }

    func testCycleDueOncePerMinute() {
        let o = AchievementObserver(state: AchievementState(), storeURL: nil)
        XCTAssertTrue(o.cycleDue(nowMs: t0))
        XCTAssertFalse(o.cycleDue(nowMs: t0 + 30_000))
        XCTAssertTrue(o.cycleDue(nowMs: t0 + 60_000))
        XCTAssertNil(o.cycleSeen(start: 20260115, reset: 15))
        XCTAssertEqual(o.cycleSeen(start: 20260215, reset: 15), 20260115)
    }

    func testObserverSavesUnlocksAtOnce() {
        let d = FileManager.default.temporaryDirectory.appendingPathComponent("resmon-ach-obs-\(UUID().uuidString)")
        let url = d.appendingPathComponent(AchievementStore.fileName)
        let o = AchievementObserver(state: AchievementState(), storeURL: url, pendingURL: d.appendingPathComponent(AchievementStore.pendingName))
        let m = o.event(.updateInstalled(nowMs: 77))
        XCTAssertEqual(m.map(\.key), ["badge:up_to_date:0:77"])
        XCTAssertTrue(AchievementStore.load(url).earned("up_to_date"))
        XCTAssertEqual(AchievementStore.readPending(d.appendingPathComponent(AchievementStore.pendingName)).count, 1)
        XCTAssertFalse(o.dirty)
        try? FileManager.default.removeItem(at: d)
    }

    func testAlertWatchReportsEpisodes() {
        var w = AchievementAlertWatch()
        var r = AlertRules()
        r.seconds = 10
        var i = AlertInput(cpu: 99, ram: 10)
        XCTAssertTrue(w.check(i, rules: r, now: 0).isEmpty)
        XCTAssertEqual(w.check(i, rules: r, now: 10).map(\.kind), [AchievementAlertKind.cpu])
        XCTAssertTrue(w.check(i, rules: r, now: 20).isEmpty, "fires once")
        i.cpu = 92 // inside the hysteresis
        XCTAssertTrue(w.check(i, rules: r, now: 30).isEmpty)
        i.cpu = 80
        let c = w.check(i, rules: r, now: 40)
        XCTAssertEqual(c.count, 1)
        XCTAssertEqual(c.first?.fired, false)
        // battery: low, then plugged in
        var b = AlertInput(cpu: 1, ram: 1)
        b.batteryPercent = 10
        b.batteryOnAC = false
        XCTAssertEqual(w.check(b, rules: r, now: 50).map(\.fired), [true])
        b.batteryOnAC = true
        XCTAssertEqual(w.check(b, rules: r, now: 51).map(\.fired), [false])
        // same starts as AlertEngine
        var e = AlertEngine()
        var w2 = AchievementAlertWatch()
        var d = AlertInput(cpu: 1, ram: 95)
        d.diskUsedPercent = 95
        for t in stride(from: 0.0, through: 120, by: 5) {
            let fired = e.check(d, rules: r, now: t).count
            XCTAssertEqual(w2.check(d, rules: r, now: t).filter(\.fired).count, fired, "t \(t)")
        }
    }
}

final class AchievementLookTests: XCTestCase {
    func testSeedsMatchWindows() {
        XCTAssertEqual(AchievementLook.hash32(""), 2_166_136_261)
        XCTAssertEqual(AchievementLook.hash32("a"), 0xe40c292c)
        XCTAssertEqual(AchievementLook.webSeed("watch"), Float(Double(79_835_757) / 4_294_967_296.0), accuracy: 1e-7)
        XCTAssertEqual(AchievementLook.webSeed("flow"), Float(Double(517_522_467) / 4_294_967_296.0), accuracy: 1e-7)
        XCTAssertNotEqual(AchievementLook.webSeed("up"), AchievementLook.webSeed("upp"))
        XCTAssertEqual(AchievementLook.liveWear(0.5004), 0.5)
        XCTAssertEqual(AchievementLook.liveWear(2), 1)
        XCTAssertEqual(AchievementLook.seedOf("watch", tier: 7), Float(AchievementLook.hash32("watch") % 5) * 7.3)
    }

    func testWearWords() {
        XCTAssertEqual(AchievementLook.wearWords(AchievementWear.spotless), "Spotless. It shines like the day you earned it.")
        var w = AchievementWear()
        w.dust = 0.5
        w.web = 0.5
        w.days = 120.7
        XCTAssertEqual(AchievementLook.wearWords(w), "On the shelf 120 days \u{b7} dusty, cobwebs")
        w.polishes = 1
        w.days = 1.2
        w.dust = 0.01
        w.web = 0.01
        XCTAssertEqual(AchievementLook.wearWords(w), "Polished 1 day ago \u{b7} nearly clean")
    }

    func testIconsParseAndMask() {
        for name in AchievementIcons.names {
            let segs = AchievementIcons.segments(name)
            XCTAssertGreaterThan(segs.count, 1, name)
            for s in segs {
                XCTAssertTrue([s.x, s.y, s.z, s.w].allSatisfy { $0.isFinite && $0 > -1 && $0 < 25 }, name)
            }
        }
        for b in Achievements.badges { XCTAssertNotNil(AchievementIcons.specs[AchievementIcons.iconOf(b.id)], b.id) }
        let m = AchievementIcons.mask("clock", n: 128)
        XCTAssertEqual(m.count, 128 * 128)
        XCTAssertEqual(m[64 * 128 + 32], 0, "inside the dial, away from the hands")
        XCTAssertGreaterThan(m[18 * 128 + 64], 200, "the dial's ring is drawn")
        XCTAssertGreaterThan(m[50 * 128 + 64], 200, "the hand is drawn")
    }

    func testRoomAndDemo() {
        XCTAssertEqual(AchievementRoom.plan().count, 20)
        XCTAssertEqual(AchievementRoom.indexOf("gameon"), 8)
        XCTAssertEqual(AchievementRoom.indexOf("fumes"), 18)
        let now: UInt64 = 1_800_000_000_000
        let s = AchievementDemo.state(nowMs: now)
        XCTAssertEqual(s.tier("watch"), 7)
        XCTAssertEqual(s.tier("heavy"), 6)
        XCTAssertEqual(s.tier("render"), 5)
        XCTAssertEqual(Achievements.level(s), 27)
        XCTAssertEqual(Achievements.rank(s), .diamond)
        // the demo is a fixed point of the rules: an event changes no tier
        let (s2, _) = Achievements.apply(s, .taskEnded(ok: true, nowMs: now))
        XCTAssertEqual(s2.k, s.k)
        XCTAssertEqual(s2.ps, s.ps)
        XCTAssertFalse(s.wear("render", nowMs: now).clean)
        XCTAssertGreaterThan(s.wear("render", nowMs: now).web, 0.5)
        XCTAssertTrue(s.wear("mover", nowMs: now).dust < 0.05)
        let racks = AchievementRoom.racks(s)
        XCTAssertEqual(racks.count, 4)
        XCTAssertEqual(racks[0].stamp, "PLATINUM CERT")
        XCTAssertEqual(racks[1].stamp, "BRONZE CERT")
        XCTAssertEqual(racks[1].hint, "Game On holds the Silver cert")
        XCTAssertEqual(AchievementRoom.unitInfo(s, .ladder("mover")).sub, "Platinum \u{00B7} 17.0 TB to Diamond")
        XCTAssertTrue(AchievementRoom.headerCounts(s).hasPrefix("24 of 32 badges"))
        XCTAssertEqual(AchievementRoom.earnedOrder(s).first, "watch")
        let back = AchievementLook.backLines(s, Achievements.badge("mover")!, tier: 4, tzOffsetMin: 0)
        XCTAssertEqual(back.title, "Data Mover")
        XCTAssertTrue(back.sub.hasPrefix("PLATINUM \u{b7} "))
    }
}
