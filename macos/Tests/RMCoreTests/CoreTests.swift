import XCTest
@testable import RMCore

final class FormatTests: XCTestCase {
    func testFormatsMatchWindowsApp() {
        XCTAssertEqual(Fmt.speed(0, .autoBytes), "0 B/s")
        XCTAssertEqual(Fmt.speed(1536, .autoBytes), "1.50 KB/s")
        XCTAssertEqual(Fmt.speed(125_000, .autoBits), "1.00 Mbps")
        XCTAssertEqual(Fmt.bytes(999), "999 B")
        XCTAssertEqual(Fmt.bytes(1023), "1.00 KB")
        XCTAssertEqual(Fmt.bytes(1024 * 1024 * 150), "150 MB")
        XCTAssertEqual(Fmt.bytes(1024 * 1024 * 1000), "0.98 GB")
        XCTAssertEqual(Fmt.duration(90061), "1d 1h")
        XCTAssertEqual(Fmt.spoken(seconds: 60), "a minute")
        XCTAssertEqual(Fmt.spoken(seconds: 300), "5 minutes")
    }
}

final class DayTests: XCTestCase {
    func testDates() {
        XCTAssertEqual(Day.prev(Day.key(2024, 3, 1)), Day.key(2024, 2, 29))
        XCTAssertEqual(Day.prev(Day.key(2026, 1, 1)), Day.key(2025, 12, 31))
        XCTAssertEqual(Day.cycleStart(reset: 15, now: Day.key(2026, 1, 3)), Day.key(2025, 12, 15))
        XCTAssertEqual(Day.parse("2026-02-21"), 20260221)
        XCTAssertNil(Day.parse("DailyStats"))
    }

    func testUsageRoundTrip() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("usage-\(UUID()).csv")
        let a = UsageStore(url: url)
        a.add(sent: 10, recv: 20, day: Day.key(2026, 12, 1))
        a.add(sent: 1, recv: 2, day: Day.key(2026, 12, 1))
        a.add(sent: 5, recv: 5, day: Day.key(2026, 11, 30))
        XCTAssertTrue(a.save())
        let b = UsageStore(url: url)
        XCTAssertEqual(b.get(Day.key(2026, 12, 1)), Usage(sent: 11, recv: 22))
        XCTAssertEqual(b.month(2026, 11).total, 10)
        XCTAssertEqual(b.all().total, 43)
        let cyc = b.cycle(capGB: 1, resetDay: 1, today: Day.key(2026, 12, 5))
        XCTAssertEqual(cyc?.used, 33)
        try? FileManager.default.removeItem(at: url)
    }

    func testReadsWindowsCSV() {
        let s = UsageStore(url: nil)
        s.parse("\u{FEFF}2026-02-21,100,200\n2026-02-22,1,2\ngarbage\n")
        XCTAssertEqual(s.all(), Usage(sent: 101, recv: 202))
    }
}

final class HistoryTests: XCTestCase {
    func testRing() {
        var r = Ring(capacity: 3)
        XCTAssertNil(r.last)
        [1, 2, 3, 4].forEach { r.push(Float($0)) }
        XCTAssertEqual(r.tail(10), [2, 3, 4])
        XCTAssertEqual(r.tail(2), [3, 4])
        XCTAssertEqual(r.last, 4)
        XCTAssertEqual(r.max(last: 3), 4)
    }

    func testSeriesCoarse() {
        var s = Series()
        for i in 0..<25 { s.push(Float(i)) }
        XCTAssertEqual(s.points(.minute).count, 25)
        XCTAssertEqual(s.points(.hour), [4.5, 14.5])
    }
}

final class HeatTests: XCTestCase {
    func testRamp() {
        let base = RGBA(79, 195, 247)
        XCTAssertEqual(Heat.mark(base, pct: 95, warn: 75, crit: 90), RGBA.crit)
        XCTAssertEqual(Heat.mark(base, pct: 50, warn: 75, crit: 90), base)
        XCTAssertEqual(Heat.level(80, warn: 75, crit: 90), 1)
        XCTAssertGreaterThan(RGBA.contrast(.init(0, 0, 0), .init(255, 255, 255)), 20)
    }
}

final class AlertTests: XCTestCase {
    func testSustainedCPU() {
        var e = AlertEngine()
        var r = AlertRules(); r.seconds = 10
        var i = AlertInput(cpu: 99, ram: 10)
        XCTAssertTrue(e.check(i, rules: r, now: 0).isEmpty)
        XCTAssertTrue(e.check(i, rules: r, now: 5).isEmpty)
        let fired = e.check(i, rules: r, now: 10)
        XCTAssertEqual(fired.map(\.kind), [.cpu])
        XCTAssertTrue(e.check(i, rules: r, now: 20).isEmpty, "fires once")
        i.cpu = 92 // within 5 points: not re-armed
        _ = e.check(i, rules: r, now: 21)
        i.cpu = 99
        XCTAssertTrue(e.check(i, rules: r, now: 40).isEmpty)
        i.cpu = 10
        _ = e.check(i, rules: r, now: 41)
        i.cpu = 99
        _ = e.check(i, rules: r, now: 42)
        XCTAssertEqual(e.check(i, rules: r, now: 52).count, 1, "re-armed after dropping")
    }

    func testBatteryAndCap() {
        var e = AlertEngine()
        var r = AlertRules(); r.capGB = 10
        var i = AlertInput(cpu: 0, ram: 0)
        i.batteryPercent = 10; i.batteryOnAC = false
        i.cap = (UInt64(9.5 * 1_073_741_824), 95)
        let a = e.check(i, rules: r, now: 0)
        XCTAssertEqual(Set(a.map { "\($0.kind)" }), ["battery", "cap"])
        XCTAssertTrue(e.check(i, rules: r, now: 1).isEmpty)
        i.cap = (UInt64(10.5 * 1_073_741_824), 105)
        XCTAssertEqual(e.check(i, rules: r, now: 2).first?.title, "Monthly data cap reached")
    }
}

final class SettingsTests: XCTestCase {
    func testRoundTrip() {
        let d = UserDefaults(suiteName: "rm-test-\(UUID())")!
        let st = SettingsStore(defaults: d)
        var s = st.load()
        XCTAssertEqual(s.visibleMetrics.first, .cpu)
        s.shown.insert(.battery)
        s.colors[.cpu] = RGBA(hex: 0x112233)
        s.order = [.down, .cpu]
        s.intervalMs = 50
        st.save(s)
        let t = st.load()
        XCTAssertTrue(t.shown.contains(.battery))
        XCTAssertEqual(t.colors[.cpu], RGBA(hex: 0x112233))
        XCTAssertEqual(t.order.prefix(2), [.down, .cpu])
        XCTAssertEqual(t.order.count, Metric.allCases.count)
        XCTAssertEqual(t.intervalMs, 250, "clamped")
    }
}

final class MenuBarColumnTests: XCTestCase {
    func testPartnersShareAColumn() {
        XCTAssertEqual(Metric.stackedColumns([.cpu, .ram, .gpu, .up, .down]), [[.cpu, .ram], [.gpu], [.up, .down]])
        XCTAssertEqual(Metric.stackedColumns([.cpu, .gpu, .ram]), [[.cpu], [.gpu], [.ram]])
        XCTAssertEqual(Metric.stackedColumns([.down, .up, .todayDown]), [[.down, .up], [.todayDown]])
        XCTAssertEqual(Metric.stackedColumns([]), [])
    }

    func testDefaultMenuBarMatchesTheMacLook() {
        XCTAssertEqual(Metric.allCases.filter(\.defaultOn), [.cpu, .ram, .gpu, .up, .down].sorted { a, b in
            Metric.allCases.firstIndex(of: a)! < Metric.allCases.firstIndex(of: b)!
        })
    }
}

