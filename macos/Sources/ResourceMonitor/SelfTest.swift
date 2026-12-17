import Foundation
import RMSensors

/// `ResourceMonitor --self-test`: sample the machine, print every reading in readable form, time the
/// sampler, and return nonzero when something essential is insane. CI runs it on a real Mac (a VM:
/// GPU, thermals and battery may legitimately be nil there).
enum SelfTest {
    // MARK: formatting

    private static func gb(_ b: UInt64) -> String { String(format: "%.2f GB", Double(b) / 1_073_741_824) }
    private static func mb(_ b: UInt64) -> String { String(format: "%.1f MB", Double(b) / 1_048_576) }
    private static func rate(_ bps: Double) -> String {
        if bps >= 1_048_576 { return String(format: "%.2f MB/s", bps / 1_048_576) }
        return String(format: "%.1f KB/s", bps / 1024)
    }
    private static func pct(_ v: Double) -> String { String(format: "%.1f%%", v) }
    private static func deg(_ v: Double?) -> String { v.map { String(format: "%.1f C", $0) } ?? "nil" }
    private static func clock(_ seconds: Double) -> String {
        let s = Int(seconds)
        return "\(s / 86400)d \((s % 86400) / 3600)h \((s % 3600) / 60)m"
    }

    // MARK: load generator

    /// Keeps one core busy until `deadlineNs` so the CPU and process readings have something to show.
    private final class Spinner {
        private(set) var sink: UInt64 = 1
        func run(untilNs deadline: UInt64) {
            var x: UInt64 = 1
            while clock_gettime_nsec_np(CLOCK_UPTIME_RAW) < deadline {
                for _ in 0..<20_000 { x = x &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407 }
                sink = x
            }
        }
    }

    // MARK: benchmark

    private static func bench(_ sampler: SystemSampler, _ options: SampleOptions, samples: Int) -> (wallUs: Double, cpuUs: Double) {
        _ = sampler.sample(options)  // warm-up: caches, first scans
        var wall: UInt64 = 0
        var cpu: UInt64 = 0
        for _ in 0..<samples {
            usleep(20_000)
            let w0 = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            let c0 = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID)
            _ = sampler.sample(options)
            let c1 = clock_gettime_nsec_np(CLOCK_PROCESS_CPUTIME_ID)
            let w1 = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            wall &+= w1 &- w0
            cpu &+= c1 &- c0
        }
        return (Double(wall) / Double(samples) / 1000, Double(cpu) / Double(samples) / 1000)
    }

    // MARK: syscall costs

    /// What the libproc calls behind the process list cost on this machine, per call.
    private static func syscallCosts() {
        let me = ProcessInfo.processInfo.processIdentifier
        func cost(_ label: String, _ iterations: Int, _ body: () -> Void) {
            let t0 = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
            for _ in 0..<iterations { body() }
            let per = Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - t0) / Double(iterations) / 1000
            print("  " + label.padding(toLength: 34, withPad: " ", startingAt: 0) + String(format: "%7.2f", per))
        }
        var v0 = rusage_info_v0()
        var v2 = rusage_info_v2()
        var v4 = rusage_info_v4()
        var task = proc_taskinfo()
        var pids = [Int32](repeating: 0, count: 4096)
        var nameBuf = [CChar](repeating: 0, count: 64)
        let taskSize = Int32(MemoryLayout<proc_taskinfo>.size)
        let pidBytes = Int32(pids.count * MemoryLayout<Int32>.stride)
        print("\nlibproc cost per call (us):")
        cost("proc_pid_rusage V0, own pid", 2000) {
            _ = withUnsafeMutablePointer(to: &v0) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(me, RUSAGE_INFO_V0, $0) } }
        }
        cost("proc_pid_rusage V2, own pid", 2000) {
            _ = withUnsafeMutablePointer(to: &v2) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(me, RUSAGE_INFO_V2, $0) } }
        }
        cost("proc_pid_rusage V4, own pid", 2000) {
            _ = withUnsafeMutablePointer(to: &v4) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(me, RUSAGE_INFO_V4, $0) } }
        }
        cost("proc_pid_rusage V2, pid 1 (refused)", 2000) {
            _ = withUnsafeMutablePointer(to: &v2) { $0.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(1, RUSAGE_INFO_V2, $0) } }
        }
        cost("proc_pidinfo TASKINFO, own pid", 2000) {
            _ = proc_pidinfo(me, PROC_PIDTASKINFO, 0, &task, taskSize)
        }
        cost("proc_name, own pid", 2000) {
            _ = proc_name(me, &nameBuf, 64)
        }
        cost("proc_listallpids", 500) {
            _ = proc_listallpids(&pids, pidBytes)
        }
    }

    // MARK: run

    static func run() -> Int32 {
        var failures: [String] = []
        var warnings: [String] = []
        func check(_ ok: Bool, _ what: @autoclosure () -> String) {
            if !ok { failures.append(what()) }
        }
        func warn(_ ok: Bool, _ what: @autoclosure () -> String) {
            if !ok { warnings.append(what()) }
        }

        let sampler = SystemSampler()
        let m = sampler.machine
        print("== machine")
        print("model        \(m.model)")
        print("cpu          \(m.cpuName)  (apple silicon: \(m.appleSilicon))")
        print("cores        \(m.physicalCores) physical, \(m.logicalCores) logical, \(m.performanceCores) performance, \(m.efficiencyCores) efficiency")
        print("memory       \(gb(m.memoryTotal))")
        print("os           \(m.osVersion)")
        check(m.logicalCores > 0, "machine.logicalCores is 0")
        check(m.physicalCores > 0, "machine.physicalCores is 0")
        check(m.memoryTotal > 0, "machine.memoryTotal is 0")
        check(!m.osVersion.isEmpty, "machine.osVersion is empty")
        warn(!m.model.isEmpty, "machine.model is empty")
        warn(!m.cpuName.isEmpty, "machine.cpuName is empty")

        var options = SampleOptions()
        options.processes = true
        options.allProcesses = true
        options.interfaces = true
        options.thermals = true
        options.topN = 5

        _ = sampler.sample(options)
        // One busy core for a second: CPU, per-core and process readings must see it.
        let spinner = Spinner()
        let deadline = clock_gettime_nsec_np(CLOCK_UPTIME_RAW) + 1_000_000_000
        let worker = Thread { spinner.run(untilNs: deadline) }
        worker.start()
        Thread.sleep(forTimeInterval: 1.0)
        let t0 = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        let snap = sampler.sample(options)
        let firstFullUs = Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW) - t0) / 1000
        while !worker.isFinished { usleep(10_000) }

        print("\n== sample (elapsed \(String(format: "%.3f", snap.elapsed)) s, one full sample took \(String(format: "%.0f", firstFullUs)) us)")
        print("uptime       \(clock(snap.uptime))")

        // CPU
        let c = snap.cpu
        print("\n== cpu")
        print("total        \(pct(c.total))   user \(pct(c.user))   system \(pct(c.system))")
        print("load         \(String(format: "%.2f %.2f %.2f", c.load.0, c.load.1, c.load.2))")
        print("per core     " + c.perCore.map { String(format: "%.0f", $0) }.joined(separator: " "))
        print("perf cores   \(c.performanceCores)")
        check(c.total >= 0 && c.total <= 100, "cpu.total out of range: \(c.total)")
        check(c.user >= 0 && c.user <= 100, "cpu.user out of range: \(c.user)")
        check(c.system >= 0 && c.system <= 100, "cpu.system out of range: \(c.system)")
        check(c.user + c.system <= 100.5, "cpu.user + system > 100")
        check(c.perCore.count == m.logicalCores, "cpu.perCore has \(c.perCore.count) entries, expected \(m.logicalCores)")
        check(c.perCore.allSatisfy { $0 >= 0 && $0 <= 100 }, "a per-core value is out of range")
        check(c.load.0 >= 0 && c.load.1 >= 0 && c.load.2 >= 0, "negative load average")
        warn(c.total > 100.0 / Double(max(m.logicalCores, 1)) * 0.5, "cpu.total \(c.total) did not see the busy core (expected about \(100.0 / Double(max(m.logicalCores, 1))))")
        if m.appleSilicon && m.performanceCores > 0 {
            check(c.performanceCores.count == m.performanceCores, "performanceCores indices: \(c.performanceCores.count) vs \(m.performanceCores)")
            check(c.performanceCores.allSatisfy { $0 >= 0 && $0 < c.perCore.count }, "performance core index out of range")
        }

        // Memory
        let mem = snap.memory
        print("\n== memory")
        print("total        \(gb(mem.total))")
        print("used         \(gb(mem.used)) (\(pct(mem.percent)))   app \(gb(mem.app))   wired \(gb(mem.wired))   compressed \(gb(mem.compressed))")
        print("cached       \(gb(mem.cached))")
        print("swap         \(gb(mem.swapUsed)) of \(gb(mem.swapTotal))")
        print("pressure     \(mem.pressure)  (0 normal, 1 warning, 2 critical)")
        check(mem.total > 0, "memory.total is 0")
        check(mem.total == m.memoryTotal, "memory.total differs from machine.memoryTotal")
        check(mem.used > 0, "memory.used is 0")
        check(mem.used <= mem.total, "memory.used > memory.total")
        check(mem.app + mem.wired + mem.compressed >= mem.used || mem.used == mem.total, "memory.used is not app + wired + compressed")
        check(mem.wired > 0, "memory.wired is 0")
        check(mem.swapUsed <= mem.swapTotal || mem.swapTotal == 0, "swapUsed > swapTotal")
        check(mem.pressure >= 0 && mem.pressure <= 2, "memory.pressure out of range")
        warn(mem.cached > 0, "memory.cached is 0")

        // GPU
        print("\n== gpu")
        if let g = snap.gpu {
            print("name         \(g.name)")
            print("utilization  \(pct(g.utilization))   renderer \(g.renderer.map(pct) ?? "nil")   tiler \(g.tiler.map(pct) ?? "nil")")
            print("memory       used \(g.memoryUsed.map(mb) ?? "nil")   total \(g.memoryTotal.map(mb) ?? "nil")")
            check(g.utilization >= 0 && g.utilization <= 100, "gpu.utilization out of range")
        } else {
            print("nil (no accelerator reporting utilization)")
        }

        // Thermals
        let t = snap.thermals
        print("\n== thermals")
        print("cpu          \(deg(t.cpu))   gpu \(deg(t.gpu))   battery \(deg(t.battery))")
        print("state        \(t.state)  (0 nominal, 1 fair, 2 serious, 3 critical)   cpuSpeedLimit \(t.cpuSpeedLimit.map(pct) ?? "nil")")
        if t.fans.isEmpty { print("fans         none") }
        for f in t.fans {
            print("fan \(f.index)        \(Int(f.rpm)) rpm   min \(f.minRPM.map { String(Int($0)) } ?? "nil")   max \(f.maxRPM.map { String(Int($0)) } ?? "nil")")
        }
        check(t.state >= 0 && t.state <= 3, "thermals.state out of range")
        for v in [t.cpu, t.gpu, t.battery] {
            if let x = v { check(x > 0 && x < 150, "temperature out of range: \(x)") }
        }
        for f in t.fans { check(f.rpm >= 0 && f.rpm < 30_000, "fan rpm out of range: \(f.rpm)") }

        // Disk
        let d = snap.disk
        print("\n== disk")
        print("io           read \(rate(d.readBps))   write \(rate(d.writeBps))   active \(d.active.map(pct) ?? "nil")")
        if let v = snap.bootVolume {
            print("volume       '\(v.name)' at \(v.mountPoint): \(gb(v.available)) free of \(gb(v.total)) (\(pct(v.usedPercent)) used)")
            check(v.total > 0, "bootVolume.total is 0")
            check(v.available <= v.total, "bootVolume.available > total")
        } else {
            print("volume       nil")
        }
        check(d.readBps >= 0 && d.readBps.isFinite, "disk.readBps invalid")
        check(d.writeBps >= 0 && d.writeBps.isFinite, "disk.writeBps invalid")
        if let a = d.active { check(a >= 0 && a <= 100, "disk.active out of range") }
        check(snap.bootVolume != nil, "bootVolume is nil")

        // Network
        let n = snap.net
        print("\n== network")
        print("rate         up \(rate(n.upBps))   down \(rate(n.downBps))   delta sent \(n.sentDelta) B   recv \(n.recvDelta) B")
        for i in snap.interfaces {
            print("interface    \(i.bsdName) '\(i.displayName)' wifi=\(i.isWiFi) up=\(i.isUp) ip=\(i.ipv4 ?? "nil") link=\(i.linkBps.map { "\($0 / 1_000_000) Mbit/s" } ?? "nil")  up \(rate(i.upBps)) down \(rate(i.downBps))")
        }
        check(n.upBps >= 0 && n.upBps.isFinite && n.downBps >= 0 && n.downBps.isFinite, "net rates invalid")
        check(n.sentDelta < 1 << 40 && n.recvDelta < 1 << 40, "net delta absurd (counter wrap?)")
        warn(!snap.interfaces.isEmpty, "no network interface listed")

        // Processes
        print("\n== processes")
        print("count        \(snap.processCount) processes, \(snap.threadCount) threads, \(snap.processes.count) listed")
        func printTop(_ title: String, _ list: [ProcStat]) {
            print(title)
            for p in list {
                let name = p.name.padding(toLength: 28, withPad: " ", startingAt: 0)
                let cpu = String(format: "%5.1f%%", p.cpu)
                print("  \(p.pid)\t\(name) cpu \(cpu)  mem \(mb(p.mem))  io \(rate(p.ioBps))  threads \(p.threads)")
            }
        }
        printTop("top cpu", snap.topCPU)
        printTop("top memory", snap.topMemory)
        printTop("top io", snap.topIO)
        check(snap.processCount > 0, "processCount is 0")
        check(snap.threadCount > 0, "threadCount is 0")
        check(!snap.topMemory.isEmpty, "topMemory is empty")
        check(!snap.topCPU.isEmpty, "topCPU is empty")
        check(snap.topCPU.count <= options.topN && snap.topMemory.count <= options.topN && snap.topIO.count <= options.topN, "a top list is longer than topN")
        check(zip(snap.topCPU, snap.topCPU.dropFirst()).allSatisfy { $0.cpu >= $1.cpu }, "topCPU is not sorted")
        check(zip(snap.topMemory, snap.topMemory.dropFirst()).allSatisfy { $0.mem >= $1.mem }, "topMemory is not sorted")
        check(zip(snap.topIO, snap.topIO.dropFirst()).allSatisfy { $0.ioBps >= $1.ioBps }, "topIO is not sorted")
        check(snap.processes.allSatisfy { $0.cpu >= 0 && $0.cpu <= 100 && !$0.name.isEmpty }, "a process has an invalid cpu or an empty name")
        check(snap.processes.count > 10, "allProcesses lists only \(snap.processes.count) processes")
        check(snap.processes.count <= snap.processCount, "more listed processes than processCount")
        warn(snap.processes.contains { $0.threads > 0 }, "no process reports a thread count")
        warn(snap.processes.contains { $0.path != nil }, "no process reports a path")
        let me = ProcessInfo.processInfo.processIdentifier
        if let mine = snap.processes.first(where: { $0.pid == me }) {
            let expected = 100.0 / Double(max(m.logicalCores, 1))
            print("self         pid \(mine.pid) '\(mine.name)' cpu \(pct(mine.cpu)) (one busy thread should show about \(pct(expected))), mem \(mb(mine.mem))")
            warn(mine.cpu > expected * 0.3 && mine.cpu < expected * 1.8, "own cpu \(mine.cpu)% is far from the expected \(expected)% (mach timebase conversion?)")
            check(mine.mem > 1_000_000, "own memory footprint is implausible: \(mine.mem)")
        } else {
            check(false, "this process (pid \(me)) is missing from the process list")
        }

        // Battery
        print("\n== battery")
        if let b = snap.battery {
            print("charge       \(b.percent)%   charging \(b.charging)   on AC \(b.onAC)   time left \(b.secondsLeft.map { "\($0 / 60) min" } ?? "nil")")
            print("details      cycles \(b.cycleCount.map(String.init) ?? "nil")   health \(b.health.map(pct) ?? "nil")   power \(b.watts.map { String(format: "%.1f W", $0) } ?? "nil")")
            check(b.percent >= 0 && b.percent <= 100, "battery.percent out of range")
            if let h = b.health { check(h > 0 && h <= 100, "battery.health out of range") }
        } else {
            print("nil (no battery)")
        }

        // Sources
        print("\n== sources")
        for line in sampler.diagnostics() { print(line) }

        // Benchmark
        print("\n== benchmark (20 samples each, 20 ms apart)")
        var base = SampleOptions()
        base.thermals = false
        var withInterfaces = base
        withInterfaces.interfaces = true
        var withThermals = base
        withThermals.thermals = true
        var topOnly = base
        topOnly.processes = true
        topOnly.topN = 5
        var everything = topOnly
        everything.allProcesses = true
        everything.interfaces = true
        everything.thermals = true

        let rBase = bench(sampler, base, samples: 20)
        let rIf = bench(sampler, withInterfaces, samples: 20)
        let rTh = bench(sampler, withThermals, samples: 20)
        let rTop = bench(sampler, topOnly, samples: 20)
        let rAll = bench(sampler, everything, samples: 20)
        func line(_ label: String, _ r: (wallUs: Double, cpuUs: Double)) {
            let padded = label.padding(toLength: 34, withPad: " ", startingAt: 0)
            print(padded + String(format: "%8.0f us wall   %8.0f us cpu per sample", r.wallUs, r.cpuUs))
        }
        line("no processes, no thermals", rBase)
        line("+ interface rows", rIf)
        line("+ thermals", rTh)
        line("top-5 processes", rTop)
        line("all processes + everything", rAll)
        check(rBase.wallUs <= 5000, "a sample without processes averages \(Int(rBase.wallUs)) us (limit 5000)")
        warn(rBase.wallUs <= 300, "base sample \(Int(rBase.wallUs)) us is over the 300 us goal")
        warn(rTop.wallUs <= 2000, "sample with top-5 processes \(Int(rTop.wallUs)) us is over the 2000 us goal")

        // Where the time goes (base sample, 20 runs, 20 ms apart).
        print("\nsection costs of a base sample (average us):")
        var sections: [(name: String, microseconds: Double)] = []
        for _ in 0..<20 {
            usleep(20_000)
            let one = sampler.profile(base, samples: 1)
            if sections.isEmpty { sections = one } else {
                for i in 0..<min(sections.count, one.count) { sections[i].microseconds += one[i].microseconds }
            }
        }
        for sec in sections {
            print("  " + sec.name.padding(toLength: 30, withPad: " ", startingAt: 0) + String(format: "%7.1f", sec.microseconds / 20))
        }

        syscallCosts()

        // Device pages: what each reader finds here and what it costs.
        DeviceSelfTest.run { warnings.append($0) }

        // Settings › Modules: the add-on readers, what they find and cost (no prompts, no Bluetooth scan).
        ModuleSelfTest.run { warnings.append($0) }

        // Medals: the Metal shaders compile here and every tier draws; the live medal's frame time.
        MedalSelfTest.run(fail: { failures.append($0) }, warn: { warnings.append($0) })

        print("")
        for w in warnings { print("WARN: \(w)") }
        for f in failures { print("FAIL: \(f)") }
        print(failures.isEmpty ? "self-test: OK (\(warnings.count) warning(s))" : "self-test: FAILED (\(failures.count) failure(s), \(warnings.count) warning(s))")
        return failures.isEmpty ? 0 : 1
    }
}
