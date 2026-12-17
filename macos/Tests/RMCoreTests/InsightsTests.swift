import XCTest
@testable import RMCore

private let T0 = 1_800_000_000.0
private let GB: UInt64 = 1 << 30

/// Drives a ring + Incident Cards with synthetic samples, one per second.
private final class IncidentSim {
    let ring = InsightRing()
    let inc = IncidentCards()
    var t = T0
    var notices: [InsightNotice] = []

    struct S {
        var cpu = 10.0
        var ram = 40.0
        var disk: Double? = 5
        var pressure = 0
        var thermal = 0
        var fan: Double?
        var procs: [(String, Double)] = []
        var io: String?
        var idle = 0.0
        var elapsed = 1.0
    }

    func tick(_ s: S) {
        var x = InsightSample()
        x.time = t
        x.elapsed = s.elapsed
        x.interval = 1
        x.cpu = s.cpu
        x.memPercent = s.ram
        x.memTotal = 16 * GB
        x.memUsed = UInt64(s.ram / 100 * Double(16 * GB))
        x.diskActive = s.disk
        x.pressure = s.pressure
        x.thermalState = s.thermal
        x.fanRPM = s.fan
        x.inputIdle = s.idle
        x.procsSampled = !s.procs.isEmpty || s.io != nil
        if s.procs.count > 0 { x.top0 = InsightProc(name: s.procs[0].0, cpu: s.procs[0].1) }
        if s.procs.count > 1 { x.top1 = InsightProc(name: s.procs[1].0, cpu: s.procs[1].1) }
        if let io = s.io { x.io = InsightProc(name: io, cpu: 0, ioBps: 50_000_000) }
        ring.push(x)
        notices += inc.onSample(x, ring: ring)
        t += 1
    }

    func run(_ n: Int, _ s: S) { for _ in 0..<n { tick(s) } }
    func calm(_ n: Int) { run(n, S()) }
}

final class InsightRingTests: XCTestCase {
    func testWrapsAndKeepsOrder() {
        let r = InsightRing()
        for i in 0..<(InsightRing.capacity + 10) {
            var t = InsightRing.Tick()
            t.t = UInt32(i)
            t.cpu = UInt8(i % 100)
            r.pushTick(t)
        }
        XCTAssertEqual(r.count, InsightRing.capacity)
        XCTAssertEqual(r.last?.t, UInt32(InsightRing.capacity + 9))
        XCTAssertEqual(r[0].t, 10)
        XCTAssertEqual(r.prev?.t, UInt32(InsightRing.capacity + 8))
        let s = r.series(.cpu, last: 2)
        XCTAssertEqual(s, [Double((InsightRing.capacity + 8) % 100), Double((InsightRing.capacity + 9) % 100)])
        XCTAssertEqual(r.at(Double(InsightRing.capacity + 3) + 0.4, within: 1)?.t, UInt32(InsightRing.capacity + 3))
        XCTAssertNil(r.at(1, within: 1))
        var n = 0
        r.forEach(from: Double(InsightRing.capacity + 5), to: .infinity) { _ in n += 1 }
        XCTAssertEqual(n, 5)
    }

    func testMissingValuesAreNaN() {
        let r = InsightRing()
        r.pushTick(InsightRing.Tick())
        XCTAssertTrue(r.series(.gpu, last: 1)[0].isNaN)
        XCTAssertNil(InsightRing.Field.fan.of(InsightRing.Tick()))
    }

    func testCulpritAverageSkipsFirstProcessSample() {
        let sim = IncidentSim()
        sim.tick(.init(cpu: 90, procs: [("mds_stores", 99)]))  // first process sample: no rates yet
        for _ in 0..<4 { sim.tick(.init(cpu: 90, procs: [("mds_stores", 40), ("Safari", 10)])) }
        sim.tick(.init(cpu: 90, procs: [("Safari", 50)]))
        let top = sim.ring.topCPU(from: T0, to: T0 + 5, k: 2)
        XCTAssertEqual(top.first?.0, "mds_stores")
        XCTAssertEqual(top.first?.1 ?? 0, 32, accuracy: 0.01)  // 40 * 4 / 5
        XCTAssertEqual(top.last?.0, "Safari")
        XCTAssertEqual(top.last?.1 ?? 0, 18, accuracy: 0.01)  // (10 * 4 + 50) / 5
        XCTAssertTrue(sim.ring.topCPU(from: 0, to: T0 - 1, k: 3).isEmpty)
    }

    func testGapFlagAndNameTableReuse() {
        let sim = IncidentSim()
        sim.calm(2)
        sim.t += 300
        sim.tick(.init())
        XCTAssertTrue(sim.ring.last!.has(InsightRing.Flag.gap))
        let r = InsightRing()
        for i in 0..<InsightRing.maxNames { XCTAssertEqual(Int(r.intern("p\(i)", UInt32(i + 10))), i) }
        XCTAssertEqual(r.intern("p0", 1000), 0)
        XCTAssertEqual(r.intern("new", 1001), 1)  // evicts p1, the oldest
        XCTAssertEqual(r.name(1), "new")
        XCTAssertEqual(r.intern("", 5), InsightRing.none8)
    }
}

final class IncidentTests: XCTestCase {
    func testCPUHeldMakesOneCardWithCulprit() {
        let sim = IncidentSim()
        sim.calm(5)
        sim.run(40, .init(cpu: 97, procs: [("mds_stores", 40)]))
        XCTAssertTrue(sim.inc.wantsProcs)
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.count, 1)
        let c = sim.inc.cards[0]
        XCTAssertEqual(c.kind, .cpu)
        XCTAssertEqual(c.what, "CPU held at 97% for 40 s")
        XCTAssertEqual(c.chips.first, "mds_stores 40%")
        XCTAssertEqual(c.sentence, "CPU held at 97% for 40 s. mds_stores 40%.")
        XCTAssertFalse(sim.inc.wantsProcs)
    }

    func testShortSpikeIsIgnored() {
        let sim = IncidentSim()
        sim.run(20, .init(cpu: 97))
        sim.calm(15)
        XCTAssertTrue(sim.inc.cards.isEmpty)
    }

    func testDiskNamesTheProcess() {
        let sim = IncidentSim()
        sim.run(25, .init(cpu: 20, disk: 100, procs: [("photoanalysisd", 8)], io: "Photos"))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.first?.kind, .disk)
        XCTAssertEqual(sim.inc.cards.first?.what, "Disk busy at 100% for 25 s")
        XCTAssertEqual(sim.inc.cards.first?.chips.first, "Photos")
    }

    func testOverlappingConditionsMergeAndCooldown() {
        let sim = IncidentSim()
        sim.run(40, .init(cpu: 96, disk: 100, procs: [("backupd", 30)], io: "backupd"))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.count, 1, "one card for CPU and disk together")
        XCTAssertEqual(sim.inc.cards[0].kind, .cpu)
        XCTAssertTrue(sim.inc.cards[0].chips.contains("Disk 100%"))
        // Two minutes later: same kinds, still cooling down.
        sim.run(40, .init(cpu: 96))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.count, 1)
        sim.t += 11 * 60
        sim.calm(2)
        sim.run(40, .init(cpu: 96))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.count, 2)
    }

    func testMemoryPressureRiseAndHeat() {
        let sim = IncidentSim()
        sim.run(12, .init(ram: 80, pressure: 1))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.last?.what, "Memory pressure high for 12 s")

        let b = IncidentSim()
        b.calm(3)
        b.run(3, .init(ram: 65))
        b.calm(70)
        XCTAssertEqual(b.inc.cards.last?.what, "Memory jumped to 65%", "a fast rise counts at once")

        let h = IncidentSim()
        h.run(25, .init(cpu: 60, thermal: 2, procs: [("Xcode", 55)]))
        h.calm(12)
        XCTAssertEqual(h.inc.cards.last?.kind, .hot)
        XCTAssertTrue(h.inc.cards.last?.what.hasPrefix("Running hot for 25 s") ?? false)
        XCTAssertEqual(h.inc.cards.last?.chips.first, "Xcode 55%")
    }

    func testSleepGapEndsConditions() {
        let sim = IncidentSim()
        sim.run(20, .init(cpu: 97))
        sim.t += 3600
        sim.tick(.init(elapsed: 3600))
        sim.calm(12)
        XCTAssertTrue(sim.inc.cards.isEmpty, "20 s before sleeping is not an incident")
        sim.run(40, .init(cpu: 97))
        sim.t += 3600
        sim.tick(.init(elapsed: 3600))
        sim.calm(12)
        XCTAssertEqual(sim.inc.cards.count, 1)
        XCTAssertEqual(sim.inc.cards[0].dur, 40)
    }

    func testAwayIncidentNotifies() {
        let sim = IncidentSim()
        sim.run(150, .init(cpu: 97, procs: [("backupd", 60)], idle: 600))
        sim.calm(12)
        XCTAssertTrue(sim.inc.cards[0].away)
        XCTAssertEqual(sim.notices.first?.title, "While you were away")
        XCTAssertTrue(sim.notices.first?.text.contains("backupd 60%") ?? false)
    }

    func testReportsBecomeCardsWithCooldownAndToastCap() {
        let sim = IncidentSim()
        sim.calm(30)
        sim.inc.onReport(.init(kind: .crash, app: "Safari", t: T0 + 20), ring: sim.ring, now: sim.t, fresh: true)
        XCTAssertEqual(sim.inc.cards.last?.what, "Safari quit unexpectedly")
        XCTAssertTrue(sim.inc.cards.last?.bad ?? false)
        XCTAssertEqual(sim.inc.cards.last?.chips.first, "CPU 10%")
        sim.inc.onReport(.init(kind: .crash, app: "Safari", t: T0 + 25), ring: sim.ring, now: sim.t, fresh: true)
        XCTAssertEqual(sim.inc.cards.count, 1, "same app within 10 min")
        sim.inc.onReport(.init(kind: .crash, app: "Mail", t: T0 + 26), ring: sim.ring, now: sim.t, fresh: true)
        XCTAssertEqual(sim.inc.cards.count, 2)
        XCTAssertTrue(sim.notices.isEmpty, "crashes do not notify")
        for k in 0..<4 {
            sim.inc.onReport(.init(kind: .panic, app: "", t: T0 - 86_400 + Double(k) * 700), ring: sim.ring, now: sim.t, fresh: true)
        }
        sim.calm(1)
        XCTAssertEqual(sim.notices.count, 3, "at most three notifications a day")
        XCTAssertEqual(sim.notices.first?.title, "Your Mac restarted because of a problem")
        // A replayed report (found again at the next start) is not a new card.
        let n = sim.inc.cards.count
        sim.inc.onReport(.init(kind: .crash, app: "Mail", t: T0 + 26), ring: sim.ring, now: sim.t, fresh: false)
        XCTAssertEqual(sim.inc.cards.count, n)
    }

    func testDiagnosticReportNames() {
        typealias D = DiagnosticReport
        XCTAssertTrue(D.classify(fileName: "Safari-2024-11-12-140212.ips", header: #"{"app_name":"Safari","bug_type":"309"}"#)! == (.crash, "Safari"))
        XCTAssertTrue(D.classify(fileName: "com.apple.WebKit.WebContent-2024-11-12-140212.ips", header: #"{"name":"com.apple.WebKit.WebContent","bug_type":"309"}"#)! == (.crash, "com.apple.WebKit.WebContent"))
        XCTAssertTrue(D.classify(fileName: "JetsamEvent-2024-11-12-140212.ips", header: nil)! == (.jetsam, ""))
        XCTAssertTrue(D.classify(fileName: "panic-full-2024-11-12-140212.0002.panic", header: nil)! == (.panic, ""))
        XCTAssertTrue(D.classify(fileName: "Kernel-2024-11-12-140212.ips", header: #"{"bug_type":"210"}"#)! == (.panic, ""))
        XCTAssertTrue(D.classify(fileName: "Safari_2024-11-12-140212_MyMac.hang", header: nil)! == (.hang, "Safari"))
        XCTAssertTrue(D.classify(fileName: "Dropbox_2024-11-12-140212_MyMac.cpu_resource.diag", header: nil)! == (.cpuReport, "Dropbox"))
        XCTAssertTrue(D.classify(fileName: "Dropbox_2024-11-12-140212_MyMac.wakeups_resource.diag", header: nil)! == (.wakeReport, "Dropbox"))
        XCTAssertNil(D.classify(fileName: "stacks-2024-11-12-140212.ips", header: nil))
        XCTAssertNil(D.classify(fileName: "Mail-2024-11-12-140212.ips", header: #"{"bug_type":"211"}"#))
        XCTAssertNil(D.classify(fileName: "ExcUserFault_Mail-2024-11-12-140212.ips", header: nil))
        XCTAssertEqual(D.appName("Google Chrome Helper (Renderer)-2024-11-12-140212.ips"), "Google Chrome Helper (Renderer)")
    }

    func testSaveLoadAndPanel() throws {
        let sim = IncidentSim()
        sim.calm(70)
        sim.run(40, .init(cpu: 97, procs: [("mds_stores", 40)]))
        sim.calm(12)
        let data = try JSONEncoder().encode(sim.inc.save())
        let other = IncidentCards()
        other.load(try JSONDecoder().decode(IncidentCards.Saved.self, from: data), now: sim.t)
        XCTAssertEqual(other.cards, sim.inc.cards)
        let p = sim.inc.panel(now: sim.t)
        XCTAssertEqual(p.tone, .warn)
        XCTAssertFalse(p.empty)
        XCTAssertTrue(p.headline.hasPrefix("1 incident today. Last at "))
        XCTAssertEqual(p.items.count, 1)
        XCTAssertEqual(p.items[0].glyph, .cpu)
        XCTAssertNotNil(p.chart)
        XCTAssertEqual(p.chart?.slots, 60)
        XCTAssertTrue(IncidentCards().panel(now: T0).empty, "a fresh install shows the empty state")
    }
}

final class SleepVerdictTests: XCTestCase {
    func testPMSetReadsTheBatterySection() {
        let out = """
        System-wide power settings:
        Currently in use:
        Battery Power:
         Sleep On Power Button 1
         standby              1
         hibernatemode        3
         sleep                1
        AC Power:
         hibernatemode        0
         sleep                0
        """
        XCTAssertEqual(PMSet.value("hibernatemode", section: "Battery Power", in: out), 3)
        XCTAssertEqual(PMSet.value("hibernatemode", section: "AC Power", in: out), 0)
        XCTAssertEqual(PMSet.value("Sleep On Power Button", section: "Battery Power", in: out), 1)
        XCTAssertNil(PMSet.value("hibernatemode", section: "UPS Power", in: out))
        XCTAssertNil(PMSet.value("hibernatemode", section: "Battery Power", in: "AC Power:\n hibernatemode 0\n"))
    }

    private func night(_ hours: Double, _ p0: Double, _ p1: Double, awakePct: Double) -> SleepVerdict.Night {
        let total = hours * 3600
        return .init(start: T0, end: T0 + total, awake: total * awakePct / 100, battery: true, onAC: false, pct0: p0, pct1: p1)
    }

    func testSplitGap() {
        XCTAssertTrue(SleepVerdict.splitGap(10, interval: 5) == (10, false))
        XCTAssertTrue(SleepVerdict.splitGap(16, interval: 5) == (5, true))
    }

    func testVerdictTexts() {
        let good = night(7.7, 80, 77, awakePct: 4)
        XCTAssertTrue(SleepVerdict.verdict(good) == (.good, "Slept 7h 42m. Lost 3%. Good."))
        var bad = night(2, 90, 49, awakePct: 71)
        bad.culprit = "Spotlight"
        XCTAssertTrue(SleepVerdict.verdict(bad) == (.bad, "Lost 41% in 2h. Awake 71% of the time. Spotlight was busy."))
        let insomnia = night(5, 90, 72, awakePct: 60)
        XCTAssertTrue(SleepVerdict.verdict(insomnia) == (.warn, "Lost 18% in 5h. It stayed awake 60% of the time."))
        var ac = night(7.7, 80, 100, awakePct: 4)
        ac.onAC = true
        XCTAssertTrue(SleepVerdict.verdict(ac) == (.info, "Slept 7h 42m on power. Awake 4% of the time."))
        var desk = night(7.7, 0, 0, awakePct: 4)
        desk.battery = false
        XCTAssertTrue(SleepVerdict.verdict(desk) == (.info, "Slept 7h 42m. Awake 4% of the time."))
        XCTAssertNil(SleepVerdict.notice(desk), "no notification without drain unless mostly awake")
        XCTAssertEqual(SleepVerdict.notice(bad)?.title, "Battery drained while asleep")
        XCTAssertEqual(SleepVerdict.notice(good)?.title, "Sleep verdict")
        XCTAssertNil(SleepVerdict.notice(night(0.25, 90, 50, awakePct: 90)), "too short")
    }

    func testMahBeatsPercent() {
        var n = night(4, 80, 80, awakePct: 10)
        n.mah0 = 4000; n.mah1 = 3800; n.mahMax = 5000
        XCTAssertEqual(n.lost ?? 0, 4, accuracy: 0.01)
        XCTAssertEqual(n.perHour ?? 0, 1, accuracy: 0.01)
    }

    func testNightFromSamplesCountsAwakeAndDarkWakes() {
        let s = SleepVerdict(cores: 8)
        var t = T0, last = T0
        func sample(display: Bool, battery: Int) {
            var x = InsightSample()
            x.time = t
            x.elapsed = t - last
            x.interval = display ? 1 : 5
            x.displayOn = display
            x.battery = battery
            x.onAC = false
            _ = s.onSample(x)
            last = t
        }
        for _ in 0..<10 { sample(display: true, battery: 80); t += 1 }
        let start = t
        s.begin(start)
        for _ in 0..<120 { t += 5; sample(display: false, battery: 80) }  // awake, display off: 600 s
        t += 7200; sample(display: false, battery: 78)  // slept 2 h, one dark wake
        t += 5; sample(display: false, battery: 78)
        t += 5; sample(display: false, battery: 78)
        t += 10_800
        s.end(t)
        let end = t
        t += 2; sample(display: true, battery: 70)
        XCTAssertEqual(s.nights.count, 1)
        let n = s.nights[0]
        XCTAssertEqual(n.total, end - start)
        XCTAssertEqual(n.awake, 620, accuracy: 0.001)
        XCTAssertEqual(n.darkWakes, 1)
        XCTAssertTrue(n.slept)
        XCTAssertEqual(n.lost ?? 0, 10, accuracy: 0.01)
        let p = s.panel(now: t)
        XCTAssertFalse(p.empty)
        XCTAssertNotNil(p.chart)
        XCTAssertEqual(p.chart?.unit, "%/h")
        XCTAssertTrue(p.facts.contains { $0.label == "Woke in the dark" && $0.value == "1 time" })
    }

    func testShortNightIsDropped() {
        let s = SleepVerdict()
        s.begin(T0)
        s.end(T0 + 300)
        var x = InsightSample()
        x.time = T0 + 301
        _ = s.onSample(x)
        XCTAssertTrue(s.nights.isEmpty)
        XCTAssertTrue(s.panel(now: T0).empty)
        XCTAssertEqual(s.panel(now: T0, battery: false).headline, "No sleep recorded yet. Put the Mac to sleep to record one.")
    }

    func testBagGuard() {
        let reads = (0...10).map { (T0 + Double($0) * 60, 4000 - Double($0) * 8) }  // 80 mAh in 10 min of 5000
        XCTAssertTrue(SleepVerdict.bagGuardDue(enabled: true, lidClosed: true, onAC: false, tried: false, full: 5000, reads: reads))
        XCTAssertFalse(SleepVerdict.bagGuardDue(enabled: false, lidClosed: true, onAC: false, tried: false, full: 5000, reads: reads))
        XCTAssertFalse(SleepVerdict.bagGuardDue(enabled: true, lidClosed: false, onAC: false, tried: false, full: 5000, reads: reads))
        XCTAssertFalse(SleepVerdict.bagGuardDue(enabled: true, lidClosed: true, onAC: true, tried: false, full: 5000, reads: reads))
        XCTAssertFalse(SleepVerdict.bagGuardDue(enabled: true, lidClosed: true, onAC: false, tried: false, full: 5000, reads: Array(reads.prefix(5))), "under 9 minutes")
        let slow = (0...10).map { (T0 + Double($0) * 60, 4000 - Double($0) * 2) }
        XCTAssertFalse(SleepVerdict.bagGuardDue(enabled: true, lidClosed: true, onAC: false, tried: false, full: 5000, reads: slow))
    }

    func testBagGuardFiresOnceDuringAnAwakeNight() {
        let s = SleepVerdict(cores: 8)
        s.bagGuard = true
        var fired = 0
        s.lidClosed = { true }
        s.sleepNow = { fired += 1; return true }
        var charge = 4000.0
        s.reader = { _ in SleepVerdict.BatteryRead(present: true, onAC: false, percent: charge / 50, mah: charge, maxMah: 5000) }
        s.begin(T0)
        var t = T0
        for _ in 0..<(15 * 12) {
            t += 5
            charge -= 1.4  // ~10 %/h
            var x = InsightSample()
            x.time = t; x.elapsed = 5; x.interval = 5; x.displayOn = false; x.battery = 70; x.onAC = false
            _ = s.onSample(x)
        }
        XCTAssertEqual(fired, 1)
    }

    func testWakeReasonWords() {
        XCTAssertEqual(WakeReason.clean("EC.LidOpen (User)"), "opening the lid")
        XCTAssertEqual(WakeReason.clean("XHC1"), "a USB device")
        XCTAssertEqual(WakeReason.clean("RTC (Alarm)"), "a scheduled wake")
        XCTAssertEqual(WakeReason.clean("EC.PowerButton (User)"), "the power button")
        XCTAssertEqual(WakeReason.clean("NUB.SPMISw3IRQ nub-spmi0.0x02 rtc (Maintenance)"), "a scheduled wake")
        XCTAssertNil(WakeReason.clean(" "))
    }
}

final class HeldBackTests: XCTestCase {
    func testReasonPriority() {
        typealias I = HeldBack.Inputs
        XCTAssertEqual(HeldBack.reason(I(thermal: 2, lowPower: true, limit: 50, onBattery: true)), .hot(2))
        XCTAssertEqual(HeldBack.reason(I(thermal: 0, lowPower: true, limit: nil, onBattery: false)), .lowPower)
        XCTAssertEqual(HeldBack.reason(I(thermal: 0, lowPower: false, limit: 60, onBattery: true)), .limited(onBattery: true))
        XCTAssertEqual(HeldBack.reason(I(thermal: 1, lowPower: false, limit: 60, onBattery: false)), .hot(2))
        XCTAssertEqual(HeldBack.reason(I(thermal: 1, lowPower: false, limit: 99, onBattery: false)), HeldBack.Reason.none)
    }

    func testDebounceAndEpisodes() {
        var d = HeldBack.Debounce()
        XCTAssertNil(d.step(0, held: true))
        XCTAssertNil(d.step(9, held: true))
        XCTAssertEqual(d.step(10, held: true), 0)
        XCTAssertNil(d.step(11, held: false))

        let h = HeldBack()
        var s = InsightSample()
        for i in 0..<30 {
            s.time = T0 + Double(i); s.thermalState = 2; s.cpu = 80
            h.onSample(s)
        }
        var p = h.panel(now: s.time)
        XCTAssertEqual(p.tone, .bad)
        XCTAssertEqual(p.headline, "Held back. Your Mac is hot, so macOS is slowing it down.")
        XCTAssertEqual(p.items.count, 1, "the open episode is listed")
        for i in 30..<35 {
            s.time = T0 + Double(i); s.thermalState = 0; s.cpu = 10
            h.onSample(s)
        }
        p = h.panel(now: s.time)
        XCTAssertEqual(p.tone, .good)
        XCTAssertEqual(p.items.count, 1)
        XCTAssertEqual(p.items[0].title, "Held back for 29 s")
        XCTAssertEqual(p.items[0].detail, "Hot (thermal pressure serious)")
        XCTAssertEqual(h.episodes.done.count, 1)
        XCTAssertNotNil(p.chart)
        XCTAssertEqual(p.chart?.strip.count, 360)
        if case .gauge(let g)? = p.visual { XCTAssertNil(g.ceiling); XCTAssertNil(g.onBattery) } else { XCTFail("gauge") }
    }

    func testDescribeTexts() {
        let warm = HeldBack.describe(.init(thermal: 1, lowPower: false, limit: nil, onBattery: false), held: false, battery: false, cpu: 20)
        XCTAssertEqual(warm.0, .info)
        XCTAssertFalse(warm.2.contains { $0.label == "Power" }, "no battery words on a desktop")
        let lpm = HeldBack.describe(.init(thermal: 0, lowPower: true, limit: nil, onBattery: true), held: true, battery: true, cpu: 20)
        XCTAssertEqual(lpm.1, "Low Power Mode is on. The Mac runs slower to save energy.")
        XCTAssertTrue(lpm.2.contains { $0.label == "Power" && $0.value == "On battery" })
        let cap = HeldBack.describe(.init(thermal: 0, lowPower: false, limit: 62, onBattery: false), held: true, battery: false, cpu: 20)
        XCTAssertEqual(cap.1, "Capped at 62%. macOS is limiting CPU speed.")
    }
}

final class IdleBaselineTests: XCTestCase {
    private func row(_ day: Int, cpu: Double = 2, ramGB: Double = 5, procs: Int = 400, top: [String] = []) -> IdleBaseline.DayRow {
        .init(day: day, mins: 60, cpu: cpu, ram: UInt64(ramGB * Double(GB)), procs: procs, disk: 50_000, net: 0, top: top.map { .init(n: $0, v: 1) })
    }

    func testIdleGateAndHistogram() {
        XCTAssertTrue(IdleBaseline.isIdle(inputIdle: 300, displayOn: true, uptime: 600, elapsed: 1, interval: 1))
        XCTAssertFalse(IdleBaseline.isIdle(inputIdle: 299, displayOn: true, uptime: 600, elapsed: 1, interval: 1))
        XCTAssertFalse(IdleBaseline.isIdle(inputIdle: 300, displayOn: false, uptime: 600, elapsed: 1, interval: 1))
        XCTAssertFalse(IdleBaseline.isIdle(inputIdle: 300, displayOn: true, uptime: 599, elapsed: 1, interval: 1))
        XCTAssertFalse(IdleBaseline.isIdle(inputIdle: 300, displayOn: true, uptime: 600, elapsed: 4, interval: 1), "late sample")
        var h = IdleBaseline.Hist(10)
        for i in [1, 2, 3, 9, 2] { h.add(i) }
        XCTAssertEqual(h.median(), 2)
        XCTAssertEqual(IdleBaseline.ramStep(16 * GB), 64 << 20)
    }

    func testDiffFindsMemoryProcessesAndNewIdleProcess() {
        let d0 = 20_000
        var rows = (d0 - 5..<d0).map { row($0, ramGB: 5.0, procs: 400, top: ["WindowServer"]) }
        rows += (d0 + 1...d0 + 5).map { row($0, ramGB: 5.6, procs: 420, top: ["WindowServer", "mediaanalysisd"]) }
        let d = IdleBaseline.diff(rows, at: d0)!
        XCTAssertEqual(d.changes.map(\.metric), [.ram, .procs])
        XCTAssertEqual(d.newProcs, ["mediaanalysisd"])
        XCTAssertTrue(d.worse)
        let m = IdleBaseline.Marker(day: d0, kind: .macos, label: "macOS 15.2 (24C101)")
        let text = IdleBaseline.headline(m, d)
        XCTAssertTrue(text.hasPrefix("Since the "), text)
        XCTAssertTrue(text.contains("macOS update: idle memory +"), text)
        XCTAssertTrue(text.contains("20 more processes. New at idle: mediaanalysisd."), text)
        XCTAssertNil(IdleBaseline.diff(Array(rows.prefix(7)), at: d0), "two days after is not enough")
        let same = (d0 - 5..<d0).map { row($0) } + (d0 + 1...d0 + 5).map { row($0, cpu: 2.4) }
        XCTAssertTrue(IdleBaseline.diff(same, at: d0)!.isEmpty)
        XCTAssertTrue(IdleBaseline.verdict(Array(rows.prefix(2)), [m]) == (.learning, "Learning what idle looks like. 2 of 3 days."))
        XCTAssertEqual(IdleBaseline.verdict(rows, [m]).0, .warn)
    }

    func testProbeMarkers() {
        let b = IdleBaseline()
        let apps = ["com.apple.Safari": "18.1", "com.tinyspeck.slackmacgap": "4.41", "com.apple.dt.Xcode": "16.1"]
        let names = ["com.apple.Safari": "Safari", "com.tinyspeck.slackmacgap": "Slack"]
        b.probe(build: "24B91", version: "15.1", apps: apps, appNames: names, startup: ["com.a.agent"], now: T0)
        XCTAssertTrue(b.markers.isEmpty, "the first look only records")
        var apps2 = apps
        apps2["com.apple.Safari"] = "18.2"
        apps2["com.tinyspeck.slackmacgap"] = "4.42"
        b.probe(build: "24C101", version: "15.2", apps: apps2, appNames: names, startup: ["com.a.agent", "com.b.helper"], now: T0 + 86_400)
        XCTAssertEqual(Set(b.markers.map(\.label)), ["macOS 15.2 (24C101)", "Updated Safari, Slack", "New background item: com.b.helper"])
        XCTAssertEqual(Set(b.markers.map(\.kind)), [.macos, .apps, .startup])
        var many = apps2
        for k in many.keys { many[k] = "99" }
        many["x1"] = "1"; many["x2"] = "1"
        b.probe(build: "24C101", version: "15.2", apps: many, appNames: names, startup: nil, now: T0 + 2 * 86_400)
        b.probe(build: "24C101", version: "15.2", apps: many.mapValues { _ in "100" }, appNames: names, startup: nil, now: T0 + 3 * 86_400)
        XCTAssertTrue(b.markers.last?.label.hasSuffix("and 3 more apps") ?? false, b.markers.last?.label ?? "")
    }

    func testIdleSamplesBuildARowAndMerge() {
        let b = IdleBaseline()
        var s = InsightSample()
        s.inputIdle = 900; s.displayOn = true; s.uptime = 3600; s.elapsed = 1; s.interval = 1
        s.cpu = 2; s.memTotal = 16 * GB; s.memUsed = 5 * GB
        let start = InsightTime.start(ofDay: InsightTime.day(T0)) + 3600
        for i in 0..<1800 {
            s.time = start + Double(i)
            s.procsSampled = b.wantsProcs
            s.processCount = 410
            b.onSample(s)
        }
        let rows = b.allRows
        XCTAssertEqual(rows.count, 1)
        XCTAssertEqual(rows[0].mins, 30, accuracy: 0.1)
        XCTAssertEqual(rows[0].cpu, 2.25, accuracy: 0.01)
        XCTAssertEqual(rows[0].procs, 410)
        XCTAssertTrue(rows[0].usable)
        let a = row(1, cpu: 2), c = row(1, cpu: 4)
        let m = a.merge(c)
        XCTAssertEqual(m.mins, 120)
        XCTAssertEqual(m.cpu, 3, accuracy: 0.001)
    }
}

final class GhostMemoryTests: XCTestCase {
    func testBreakdownAddsUp() {
        let b = GhostMemory.breakdown(total: 16 * GB, app: 6 * GB, wired: 4 * GB, compressed: GB, cached: 2 * GB, gpuShared: GB)
        XCTAssertEqual(b.gpu, GB)
        XCTAssertEqual(b.kernel, 3 * GB)
        XCTAssertEqual(b.free, 3 * GB)
        XCTAssertEqual(b.total, 16 * GB)
        let n = GhostMemory.breakdown(total: 8 * GB, app: 6 * GB, wired: 4 * GB, compressed: GB, cached: 2 * GB, gpuShared: nil)
        XCTAssertEqual(n.kernel, 4 * GB)
        XCTAssertEqual(n.total, 8 * GB, "clamped to what is there")
    }

    func testSlopeAndVerdicts() {
        XCTAssertEqual(GhostMemory.slopePerDay([(0, 1), (24, 1.5), (48, 2)]) ?? 0, 0.5, accuracy: 1e-9)
        XCTAssertNil(GhostMemory.slopePerDay([(0, 1), (24, 2)]))
        XCTAssertNil(GhostMemory.slopePerDay([(0, 1), (0.2, 2), (0.4, 3)]), "under an hour of spread")
        XCTAssertEqual(GhostMemory.verdict(gb: 6, totalGB: 16, slope: nil, spanDays: 0), .large(gb: 6, share: 0.375))
        XCTAssertEqual(GhostMemory.verdict(gb: 2, totalGB: 16, slope: 0.5, spanDays: 4), .leak(perDay: 0.5, days: 4))
        XCTAssertEqual(GhostMemory.verdict(gb: 2, totalGB: 16, slope: 0.5, spanDays: 1.5), .growing(perDay: 0.5))
        XCTAssertEqual(GhostMemory.verdict(gb: 2, totalGB: 16, slope: 0.05, spanDays: 4), .steady(gb: 2))
        XCTAssertEqual(GhostMemory.verdict(gb: 2, totalGB: 16, slope: 0.5, spanDays: 0.5), .learning)
        XCTAssertEqual(GhostMemory.headline(.steady(gb: 2.1)).1, "No ghosts. Kernel and driver memory is steady at 2.1 GB.")
    }

    func testTrendResetsOnNewBootAndSamplesOncePerMinute() {
        var tr = GhostMemory.Trend()
        XCTAssertTrue(tr.observe(now: T0, uptime: 7200, gb: 1))
        XCTAssertFalse(tr.observe(now: T0 + 3600, uptime: 10_800, gb: 1.1))
        XCTAssertEqual(tr.pts.count, 2)
        XCTAssertTrue(tr.observe(now: T0 + 7200, uptime: 60, gb: 1), "uptime went back: restarted")
        XCTAssertEqual(tr.pts.count, 1)

        let g = GhostMemory()
        var s = InsightSample()
        s.memTotal = 16 * GB; s.memApp = 6 * GB; s.wired = 3 * GB; s.compressed = GB; s.cached = GB; s.uptime = 4000
        for i in 0..<120 {
            s.time = T0 + Double(i)
            s.uptime = 4000 + Double(i)
            _ = g.onSample(s)
        }
        XCTAssertEqual(g.trend.pts.count, 1)
        XCTAssertEqual(g.rows.count, 1)
        XCTAssertEqual(g.rows[0].maxGB, 3, accuracy: 0.001)
        let p = g.panel(now: s.time)
        XCTAssertEqual(p.tone, .learning)
        if case .split(let parts, _)? = p.visual {
            XCTAssertEqual(parts.reduce(0) { $0 + $1.value }, 16, accuracy: 0.001)
            XCTAssertFalse(parts.contains { $0.label == "GPU" }, "no GPU part without shared GPU memory")
        } else { XCTFail("split") }
    }
}

final class InsightsTests: XCTestCase {
    func testFileRoundTrip() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("insights-\(UUID()).json")
        let a = Insights(url: url, now: T0)
        var s = InsightSample()
        s.memTotal = 16 * GB
        for i in 0..<60 {
            s.time = T0 + Double(i); s.elapsed = 1; s.cpu = i < 45 ? 97 : 5
            _ = a.onSample(s)
        }
        XCTAssertEqual(a.incidents.cards.count, 1)
        a.flush(sync: true)
        let b = Insights(url: url, now: T0 + 60)
        XCTAssertEqual(b.incidents.cards, a.incidents.cards)
        XCTAssertEqual(b.ghost.rows, a.ghost.rows)
        try? FileManager.default.removeItem(at: url)
    }

    func testDemoFillsEveryPage() {
        let now = Date().timeIntervalSince1970
        let lap = InsightsDemo.make(now: now, laptop: true)
        let pages = lap.panels(now: now)
        XCTAssertEqual(pages.map(\.key), Insights.pageKeys)
        for p in pages {
            XCTAssertFalse(p.empty, p.key)
            XCTAssertNotNil(p.chart, p.key)
            XCTAssertFalse(p.headline.isEmpty, p.key)
        }
        XCTAssertGreaterThanOrEqual(pages[0].items.count, 5)
        XCTAssertEqual(pages[1].chart?.unit, "%/h")
        XCTAssertEqual(pages[2].tone, .bad)
        XCTAssertTrue(pages[3].headline.contains("macOS update"), pages[3].headline)
        XCTAssertEqual(pages[4].tone, .warn)
        let desk = InsightsDemo.make(now: now, laptop: false)
        let sleep = desk.panel("sleep", now: now)
        XCTAssertEqual(sleep.chart?.unit, "%")
        XCTAssertFalse(sleep.facts.contains { $0.label == "Battery" })
        XCTAssertFalse(desk.hasBattery)
        XCTAssertTrue(desk.onSample(InsightSample()).isEmpty, "demo data is not fed")
    }

    func testBenchRuns() {
        let r = InsightsBench.run(samples: 600)
        XCTAssertGreaterThan(r.avg, 0)
    }
}
