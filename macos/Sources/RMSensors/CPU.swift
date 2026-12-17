import Foundation
import Darwin

/// One core's cumulative tick counters (`host_processor_info(PROCESSOR_CPU_LOAD_INFO)`; 32-bit, they wrap).
struct CPUTicks: Equatable {
    var user: UInt32 = 0
    var system: UInt32 = 0
    var idle: UInt32 = 0
    var nice: UInt32 = 0
}

struct CPULoad: Equatable {
    /// user + system + nice, percent of all ticks.
    var total: Double = 0
    /// user + nice.
    var user: Double = 0
    var system: Double = 0
}

/// Pure: percentages from tick deltas (already differenced, wrapping-safe by the caller).
func cpuLoad(user: UInt64, system: UInt64, idle: UInt64, nice: UInt64) -> CPULoad {
    let busy = user &+ system &+ nice
    let all = busy &+ idle
    guard all > 0 else { return CPULoad() }
    let d = Double(all)
    return CPULoad(
        total: clampPercent(Double(busy) / d * 100),
        user: clampPercent(Double(user &+ nice) / d * 100),
        system: clampPercent(Double(system) / d * 100)
    )
}

/// Pure: load between two readings of the same core. The 32-bit counters wrap, so subtract with wrapping.
func cpuLoad(from old: CPUTicks, to new: CPUTicks) -> CPULoad {
    cpuLoad(
        user: UInt64(new.user &- old.user),
        system: UInt64(new.system &- old.system),
        idle: UInt64(new.idle &- old.idle),
        nice: UInt64(new.nice &- old.nice)
    )
}

/// CPU usage from host_processor_info tick deltas, the same source Activity Monitor uses.
final class CPUSampler {
    private var prev: [CPUTicks] = []
    private var cur: [CPUTicks] = []
    private var loadAvg = [Double](repeating: 0, count: 3)
    private let performanceCores: [Int]

    init(performanceCores: [Int]) {
        self.performanceCores = performanceCores
    }

    func sample(into info: inout CPUInfo) {
        info.performanceCores = performanceCores
        if getloadavg(&loadAvg, 3) == 3 {
            info.load = (loadAvg[0], loadAvg[1], loadAvg[2])
        }
        guard readTicks(into: &cur) else { return }

        let n = cur.count
        info.perCore = [Double](repeating: 0, count: n)
        if prev.count == n, n > 0 {
            var sumUser: UInt64 = 0, sumSystem: UInt64 = 0, sumIdle: UInt64 = 0, sumNice: UInt64 = 0
            for i in 0..<n {
                let du = UInt64(cur[i].user &- prev[i].user)
                let ds = UInt64(cur[i].system &- prev[i].system)
                let di = UInt64(cur[i].idle &- prev[i].idle)
                let dn = UInt64(cur[i].nice &- prev[i].nice)
                sumUser &+= du; sumSystem &+= ds; sumIdle &+= di; sumNice &+= dn
                info.perCore[i] = cpuLoad(user: du, system: ds, idle: di, nice: dn).total
            }
            let all = cpuLoad(user: sumUser, system: sumSystem, idle: sumIdle, nice: sumNice)
            info.total = all.total
            info.user = all.user
            info.system = all.system
        }
        swap(&prev, &cur)
    }

    /// Reads the per-core counters into `out` (reused). The array host_processor_info allocates is
    /// handed back with vm_deallocate on every call.
    private func readTicks(into out: inout [CPUTicks]) -> Bool {
        var cpuCount: natural_t = 0
        var info: processor_info_array_t? = nil
        var infoCount: mach_msg_type_number_t = 0
        let kr = host_processor_info(MachHost.host, PROCESSOR_CPU_LOAD_INFO, &cpuCount, &info, &infoCount)
        guard kr == KERN_SUCCESS, let base = info else { return false }
        defer {
            _ = vm_deallocate(
                mach_task_self_,
                vm_address_t(UInt(bitPattern: base)),
                vm_size_t(infoCount) * vm_size_t(MemoryLayout<integer_t>.stride)
            )
        }
        let n = Int(cpuCount)
        let stride = 4  // CPU_STATE_MAX: user, system, idle, nice
        guard n > 0, Int(infoCount) >= n * stride else { return false }
        out.removeAll(keepingCapacity: true)
        for i in 0..<n {
            let o = i * stride
            out.append(CPUTicks(
                user: UInt32(bitPattern: base[o]),
                system: UInt32(bitPattern: base[o + 1]),
                idle: UInt32(bitPattern: base[o + 2]),
                nice: UInt32(bitPattern: base[o + 3])
            ))
        }
        return true
    }
}
