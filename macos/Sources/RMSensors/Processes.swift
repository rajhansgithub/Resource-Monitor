import Foundation
import Darwin
import CDarwin

/// Pure: CPU share of one process as percent of the whole machine (all cores = 100).
/// `deltaTicks` is the growth of ri_user_time + ri_system_time, which `proc_pid_rusage` reports in
/// mach absolute time units: nanoseconds on Intel, 125/3 ns per tick on Apple silicon.
func processCPUPercent(deltaTicks: UInt64, numer: UInt32, denom: UInt32, wallNs: UInt64, cores: Int) -> Double {
    guard wallNs > 0, cores > 0 else { return 0 }
    let cpuNs = machTicksToNs(deltaTicks, numer: numer, denom: denom)
    return clampPercent(Double(cpuNs) / (Double(wallNs) * Double(cores)) * 100)
}

/// Pure: indices of the `n` largest keys in `0..<count`, largest first (earlier index wins ties).
/// Keys that are not greater than `floor` (and NaN) are left out.
func topIndices(count: Int, n: Int, above floor: Double = -Double.infinity, key: (Int) -> Double) -> [Int] {
    guard n > 0, count > 0 else { return [] }
    var best: [(value: Double, index: Int)] = []
    best.reserveCapacity(n + 1)
    for i in 0..<count {
        let v = key(i)
        if !(v > floor) { continue }
        if best.count == n, v <= best[n - 1].value { continue }
        var pos = best.count
        while pos > 0, best[pos - 1].value < v { pos -= 1 }
        best.insert((value: v, index: i), at: pos)
        if best.count > n { best.removeLast() }
    }
    return best.map { $0.index }
}

/// Per-process CPU, memory and disk I/O from `proc_pid_rusage`, with name and path cached per
/// (pid, start time). Deltas are kept in a [pid: counters] table; dead pids are dropped every sample
/// and a reused pid is recognised by its start time.
final class ProcessSampler {
    private struct State {
        var startAbs: UInt64
        var cpuTicks: UInt64
        var ioBytes: UInt64
        var seen: Int
        /// A pid that refused `proc_pid_rusage` (not ours, no permission) is not asked again until then.
        var skipUntil: Int
    }

    private struct Row {
        var pid: Int32
        var startAbs: UInt64
        var cpu: Double
        var mem: UInt64
        var io: Double
        var threads: Int32
    }

    private struct Ident {
        var startAbs: UInt64
        var name: String
        var path: String?
    }

    // RUSAGE_INFO_V2 is the oldest flavor that carries everything read here (CPU time, footprint,
    // start time, disk bytes). Newer flavors make the kernel also walk every thread of the process
    // for QoS and billing counters, which is the bulk of the cost of the call.

    /// How many samples a refused pid is left alone.
    private static let retryAfter = 30

    private var pidBuf = [Int32](repeating: 0, count: 2048)
    private var states: [Int32: State] = [:]
    private var idents: [Int32: Ident] = [:]
    private var rows: [Row] = []
    private var stale: [Int32] = []
    private var generation = 0
    private var lastNs: UInt64 = 0
    private let cores: Int
    private let timebase = MachTimebase.current
    private var nameBuf = [CChar](repeating: 0, count: 64)
    private var pathBuf = [CChar](repeating: 0, count: 4096)

    // Diagnostics of the last sample.
    private(set) var lastPidCount = 0
    private(set) var lastRefused = 0

    init(logicalCores: Int) {
        self.cores = max(logicalCores, 1)
    }

    /// Fills the process fields of `s`. `topN` rows per top list; `all` also fills `s.processes` and
    /// counts threads of every process.
    func sample(nowNs: UInt64, topN: Int, all: Bool, into s: inout Snapshot) {
        generation += 1
        let dt = lastNs == 0 ? 0 : nowNs &- lastNs
        lastNs = nowNs

        let pidCount = listPids()
        rows.removeAll(keepingCapacity: true)

        var threadSum = 0
        var refused = 0
        var usage = rusage_info_v2()
        var task = proc_taskinfo()
        let taskSize = Int32(MemoryLayout<proc_taskinfo>.size)

        for i in 0..<pidCount {
            let pid = pidBuf[i]
            if pid <= 0 { continue }
            let previous = states[pid]
            if let st = previous, st.skipUntil > generation {
                states[pid]?.seen = generation
                refused += 1
                continue
            }

            let rc = withUnsafeMutablePointer(to: &usage) { p in
                p.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) { proc_pid_rusage(pid, RUSAGE_INFO_V2, $0) }
            }
            if rc != 0 {
                // Gone already: nothing to remember. Anything else (EPERM for other users' and system
                // processes): skip it for a while, it still counts in processCount.
                if errno != ESRCH {
                    states[pid] = State(startAbs: 0, cpuTicks: 0, ioBytes: 0, seen: generation, skipUntil: generation + ProcessSampler.retryAfter)
                    refused += 1
                }
                continue
            }

            let start = usage.ri_proc_start_abstime
            let ticks = usage.ri_user_time &+ usage.ri_system_time
            let io = usage.ri_diskio_bytesread &+ usage.ri_diskio_byteswritten
            var cpu = 0.0
            var ioRate = 0.0
            if dt > 0, let st = previous, st.startAbs == start {
                cpu = processCPUPercent(
                    deltaTicks: counterDelta(ticks, st.cpuTicks),
                    numer: timebase.numer, denom: timebase.denom,
                    wallNs: dt, cores: cores
                )
                ioRate = perSecond(counterDelta(io, st.ioBytes), overNs: dt)
            }
            states[pid] = State(startAbs: start, cpuTicks: ticks, ioBytes: io, seen: generation, skipUntil: 0)

            var threads: Int32 = 0
            if all, proc_pidinfo(pid, PROC_PIDTASKINFO, 0, &task, taskSize) == taskSize {
                threads = task.pti_threadnum
                threadSum += Int(threads)
            }
            rows.append(Row(pid: pid, startAbs: start, cpu: cpu, mem: usage.ri_phys_footprint, io: ioRate, threads: threads))
        }

        // Forget pids that are gone.
        stale.removeAll(keepingCapacity: true)
        for (pid, st) in states where st.seen != generation { stale.append(pid) }
        for pid in stale { states.removeValue(forKey: pid) }
        if idents.count > states.count + 128 {
            stale.removeAll(keepingCapacity: true)
            for pid in idents.keys where states[pid] == nil { stale.append(pid) }
            for pid in stale { idents.removeValue(forKey: pid) }
        }

        lastPidCount = pidCount
        lastRefused = refused
        s.processCount = pidCount
        if all {
            s.threadCount = threadSum
        } else {
            let t = Int(rm_thread_count())
            s.threadCount = t > 0 ? t : 0
        }

        let snapshotRows = rows
        if topN > 0 {
            let byCPU = topIndices(count: snapshotRows.count, n: topN) { snapshotRows[$0].cpu }
            let byMem = topIndices(count: snapshotRows.count, n: topN) { Double(snapshotRows[$0].mem) }
            let byIO = topIndices(count: snapshotRows.count, n: topN, above: 0) { snapshotRows[$0].io }
            s.topCPU = byCPU.map { stat(snapshotRows[$0]) }
            s.topMemory = byMem.map { stat(snapshotRows[$0]) }
            s.topIO = byIO.map { stat(snapshotRows[$0]) }
        }
        if all {
            // Busiest first, memory as the tie-break.
            let sorted = snapshotRows.sorted { a, b in
                a.cpu != b.cpu ? a.cpu > b.cpu : a.mem > b.mem
            }
            s.processes = sorted.map { stat($0) }
        }
    }

    func diagnostics() -> [String] {
        ["proc: \(lastPidCount) pids, \(lastRefused) refused proc_pid_rusage, timebase \(timebase.numer)/\(timebase.denom), \(cores) logical cores"]
    }

    // MARK: - pid list

    private func listPids() -> Int {
        for _ in 0..<8 {
            let bytes = Int32(pidBuf.count * MemoryLayout<Int32>.stride)
            let n = Int(proc_listallpids(&pidBuf, bytes))
            if n < 0 { return 0 }
            if n >= pidBuf.count {
                pidBuf.append(contentsOf: repeatElement(0, count: pidBuf.count))
                continue
            }
            if n + 64 > pidBuf.count {
                pidBuf.append(contentsOf: repeatElement(0, count: pidBuf.count))  // room for next time
            }
            return n
        }
        return 0
    }

    // MARK: - names

    private func stat(_ row: Row) -> ProcStat {
        let id = ident(pid: row.pid, startAbs: row.startAbs)
        return ProcStat(pid: row.pid, name: id.name, cpu: row.cpu, mem: row.mem, ioBps: row.io, threads: row.threads, path: id.path)
    }

    /// Name and path of a process, looked up once per (pid, start time).
    private func ident(pid: Int32, startAbs: UInt64) -> Ident {
        if let cached = idents[pid], cached.startAbs == startAbs { return cached }

        let nameCap = UInt32(nameBuf.count)
        let nameLen = Int(proc_name(pid, &nameBuf, nameCap))
        var name = nameLen > 0 ? cString(fromBuffer: nameBuf, length: nameLen) : ""

        let pathCap = UInt32(pathBuf.count)
        let pathLen = Int(proc_pidpath(pid, &pathBuf, pathCap))
        let path: String? = pathLen > 0 ? cString(fromBuffer: pathBuf, length: pathLen) : nil

        // proc_name keeps 31 characters: a longer name is better taken from the executable's path.
        if let p = path, name.isEmpty || name.utf8.count >= 31 {
            if let last = p.split(separator: "/").last { name = String(last) }
        }
        if name.isEmpty { name = "pid \(pid)" }

        let id = Ident(startAbs: startAbs, name: name, path: path)
        idents[pid] = id
        return id
    }
}
