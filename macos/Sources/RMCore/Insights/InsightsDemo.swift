import Foundation

/// `RESMON_INSIGHTS_DEMO=1` (a laptop) or `=desktop` (no battery): every Insights page filled with
/// plausible data, so the pages can be checked (and `--render` snapshots show them filled) before
/// real data exists. Built by running synthetic samples and events through the real features.
public enum InsightsDemo {
    public static func make(now: Double = Date().timeIntervalSince1970, laptop: Bool) -> Insights {
        let ins = Insights(url: nil, now: now)
        let today = InsightTime.day(now)
        // Deterministic wiggle so charts look like real samples.
        func noise(_ i: Int) -> Double { Double((i * 7919) % 97) / 97 - 0.5 }
        let gb = 1_073_741_824.0

        // Older incidents (before the ring's hour).
        func card(_ ago: Double, _ kind: IncidentCards.Kind, _ what: String, _ chips: [String], bad: Bool = false, dur: Double = 0) -> IncidentCards.Card {
            .init(t: now - ago, dur: dur, kind: kind, mask: kind.isLoad ? kind.bit : 0, bad: bad, away: false, what: what, chips: chips,
                  detail: kind.isLoad ? "Peaks: CPU 64%, memory 91%." : "")
        }
        var older = [
            card(30 * 3600, .memory, "Memory pressure high for 6 min", ["Google Chrome 31%", "Memory 91%"], dur: 360),
            card(26 * 3600, .crash, "Final Cut Pro quit unexpectedly", ["CPU 58%", "memory 84%"], bad: true),
        ]
        if laptop { older.append(card(5 * 3600, .fan, "Fans up to 5400 rpm for 4 min", ["Xcode 62%", "CPU 88%"], dur: 240)) }
        ins.incidents.load(.init(cards: older, toastDay: today, toastCount: 0), now: now)

        // Held Back history.
        ins.held.load(.init(episodes: laptop ? [
            .init(start: now - 29 * 3600, dur: 12 * 60, minCeiling: nil, thermal: 2, reason: HeldBack.Reason.hot(2).text),
            .init(start: now - 5 * 3600, dur: 40 * 60, minCeiling: nil, thermal: 0, reason: HeldBack.Reason.lowPower.text),
        ] : [
            .init(start: now - 27 * 3600, dur: 6 * 60, minCeiling: nil, thermal: 2, reason: HeldBack.Reason.hot(2).text),
        ]), now: now)

        // Ghost: five days of uptime, flat at first, then growing about half a GB a day.
        let uptime0 = 5 * 86_400.0 + 3 * 3600
        let boot = now - uptime0
        var trend = GhostMemory.Trend()
        trend.boot = GhostMemory.bootId(now: now, uptime: uptime0)
        for h in stride(from: 0.0, through: uptime0 / 3600 - 1, by: 1) {
            let grow = max(h - 24, 0) / 24 * 0.52
            trend.pts.append([h, 1.4 + grow + 0.03 * noise(Int(h))])
        }
        trend.lastUptime = uptime0 - 3600
        trend.lastPoint = now - 3600
        var grows: [GhostMemory.DayRow] = []
        for d in (today - 13)...(today - 1) {
            let restart = d >= today - 5
            let v = restart ? 1.4 + Double(max(d - (today - 4), 0)) * 0.52 : 1.3 + Double(d - (today - 13)) * 0.04
            grows.append(.init(day: d, maxGB: v + 0.1, medGB: v, uptimeH: 20, boot: restart ? trend.boot : trend.boot - 9 * 1440))
        }
        ins.ghost.load(.init(rows: grows, trend: trend, notifiedBoot: trend.boot))

        // The last hour, through the real pipeline: a Spotlight burst, Photos on the disk, memory
        // pressure while away, and (laptop) the Mac running hot at the end.
        let interval = 2.0
        let start = now - 3540
        var t = start
        var i = 0
        ins.incidents.addContext(start + 120, "Wake")
        while t <= now {
            let m = (t - start) / 60
            var s = InsightSample()
            s.time = t
            s.elapsed = interval
            s.interval = interval
            s.cpu = 9 + 6 * noise(i)
            s.memTotal = 16 << 30
            s.memApp = UInt64(6.1 * gb)
            s.wired = UInt64(4.4 * gb)
            s.compressed = UInt64(0.9 * gb)
            s.cached = UInt64(2.6 * gb)
            s.gpuShared = UInt64(0.8 * gb)
            s.memUsed = s.memApp + s.wired + s.compressed
            s.memPercent = Double(s.memUsed) / Double(s.memTotal) * 100
            s.diskActive = 3 + 2 * noise(i + 3)
            s.diskBps = 200_000
            s.netBps = 40_000
            s.battery = laptop ? 74 - Int(m / 12) : nil
            s.onAC = !laptop
            s.uptime = t - boot
            s.procsSampled = true
            s.processCount = 540
            s.top0 = InsightProc(name: "Safari", cpu: 3)
            s.top1 = InsightProc(name: "WindowServer", cpu: 2)
            s.inputIdle = 5
            if (12..<16.2).contains(m) {
                s.cpu = 95 + 3 * noise(i)
                s.top0 = InsightProc(name: "mds_stores", cpu: 41)
                s.top1 = InsightProc(name: "Spotlight", cpu: 12)
            }
            if (33..<35.5).contains(m) {
                s.diskActive = 100
                s.diskBps = 160_000_000
                s.cpu = 28 + 4 * noise(i)
                s.top0 = InsightProc(name: "photoanalysisd", cpu: 18)
                s.io = InsightProc(name: "Photos", cpu: 0, ioBps: 150_000_000)
            }
            if (44..<48).contains(m) {
                s.pressure = 1
                s.memPercent = 93
                s.swapUsed = UInt64(2.2 * gb)
                s.top0 = InsightProc(name: "Google Chrome Helper", cpu: 22)
                s.inputIdle = 600
            }
            if laptop && m >= 52 {
                s.thermalState = 2
                s.cpu = 82 + 6 * noise(i)
                s.top0 = InsightProc(name: "Xcode", cpu: 64)
            } else if !laptop && m >= 55 {
                s.thermalState = 1
            }
            _ = ins.onSample(s)
            if i == Int(41 * 60 / interval) {
                ins.incidents.onReport(.init(kind: .crash, app: "Xcode", t: t), ring: ins.ring, now: now, fresh: false)
            }
            t += interval
            i += 1
        }

        // Nights, newest last.
        let mornings = (0..<(laptop ? 14 : 7)).map { k in InsightTime.start(ofDay: today - (laptop ? 13 : 6) + k) + 7 * 3600 + 10 * 60 }
        let drains = [0.4, 0.3, 1.2, 0.5, 0.6, 2.4, 0.4, 0.5, 0.3, 0.4, 1.1, 0.5, 0.4, 2.6]
        let awake = [3.0, 2, 4, 2, 61, 3, 4]
        for (k, end) in mornings.enumerated() {
            let total = (7.5 + 0.6 * noise(k)) * 3600
            if laptop {
                let rate = drains[k]
                let lost = rate * total / 3600
                let last = k == mornings.count - 1
                ins.sleep.add(.init(start: end - total, end: end, awake: total * (last ? 0.34 : 0.03), darkWakes: last ? 9 : 2,
                                    battery: true, onAC: false, pct0: 92, pct1: 92 - lost,
                                    culprit: last ? "Microsoft Teams" : nil, culpritCPU: last ? 720 : 0,
                                    wake: last ? "opening the lid" : (k % 2 == 0 ? "the power button" : "opening the lid")), now: end)
            } else {
                let last = k == mornings.count - 1
                ins.sleep.add(.init(start: end - total, end: end, awake: total * awake[k] / 100, darkWakes: last ? 3 : 1, battery: false, onAC: true,
                                    culprit: awake[k] > 50 ? "backupd" : nil, culpritCPU: awake[k] > 50 ? 400 : 0,
                                    wake: last ? "the keyboard" : "the trackpad or mouse"), now: end)
            }
        }

        // Before / After: 30 days, a macOS update 9 days ago that added memory and processes.
        var rows: [IdleBaseline.DayRow] = []
        for d in (today - 29)...today {
            let after = d > today - 9
            let k = d - today + 29
            rows.append(.init(day: d, mins: d == today ? 37 : 60 + Double(k % 5) * 12, cpu: (after ? 2.2 : 1.8) + 0.3 * noise(k),
                              ram: UInt64(((after ? 5.6 : 5.1) + 0.08 * noise(k + 5)) * gb), procs: (after ? 534 : 512) + Int(4 * noise(k + 9)),
                              disk: 60_000 + 20_000 * noise(k), net: 12_000,
                              top: after ? [.init(n: "mediaanalysisd", v: 1.2), .init(n: "WindowServer", v: 0.8)] : [.init(n: "WindowServer", v: 0.8)]))
        }
        ins.baseline.set(rows: rows, markers: [
            .init(day: today - 24, kind: .apps, label: "Updated Safari, Slack"),
            .init(day: today - 9, kind: .macos, label: "macOS 15.2 (24C101)"),
        ])
        ins.demo = laptop ? .laptop : .desktop
        return ins
    }
}

/// Per-sample cost of the whole Insights pipeline on synthetic samples (a busy hour with process
/// lists every sample, so the culprit paths run too). For `--render` / CI logs.
public enum InsightsBench {
    /// (average ns, max ns) per `onSample` over `samples` samples, after a warm-up hour.
    public static func run(samples: Int = 7200) -> (avg: Double, max: UInt64) {
        let ins = Insights(url: nil)
        let names = ["Safari", "WindowServer", "mds_stores", "Xcode", "Google Chrome Helper", "kernel_task", "Finder", "Mail"]
        var s = InsightSample()
        s.interval = 1
        s.elapsed = 1
        s.memTotal = 16 << 30
        s.memUsed = 11 << 30
        s.memApp = 6 << 30
        s.wired = 4 << 30
        s.compressed = 1 << 30
        s.memPercent = 68
        s.battery = 80
        s.onAC = false
        s.uptime = 86_400
        s.procsSampled = true
        s.processCount = 520
        let t0 = Date().timeIntervalSince1970
        var total: UInt64 = 0, worst: UInt64 = 0
        for i in 0..<(samples + 3600) {
            s.time = t0 + Double(i)
            s.cpu = Double((i * 37) % 100)
            s.diskActive = Double((i * 13) % 100)
            s.top0 = InsightProc(name: names[i % names.count], cpu: s.cpu / 2)
            s.top1 = InsightProc(name: names[(i + 3) % names.count], cpu: 5)
            s.top2 = InsightProc(name: names[(i + 5) % names.count], cpu: 1)
            s.thermalState = (i / 600) % 3
            s.inputIdle = Double(i % 900)
            let a = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            _ = ins.onSample(s)
            let ns = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - a
            if i >= 3600 {
                total += ns
                worst = max(worst, ns)
            }
        }
        return (Double(total) / Double(max(samples, 1)), worst)
    }
}
