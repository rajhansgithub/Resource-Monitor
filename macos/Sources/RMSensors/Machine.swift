import Foundation

/// How the logical cores are laid out. On Apple silicon `host_processor_info` lists the cores of
/// the lowest performance level first (efficiency cores), then the higher levels, so with
/// hw.perflevel0 = Performance and hw.perflevel1 = Efficiency the E cores are cpu0..cpu(E-1).
struct CPUTopology: Equatable {
    var performanceCores: Int = 0
    var efficiencyCores: Int = 0
    /// Indices (in `perCore` order) of the performance cores. Empty on Intel.
    var performanceIndices: [Int] = []
}

/// Pure: turns the per-level core counts (index 0 = fastest level) into the core order of
/// `host_processor_info`. `isEfficiency[k]` marks a level made of efficiency cores.
/// Counts that do not add up to `logical` give no indices (the counts are still returned).
func cpuTopology(levelCounts: [Int], isEfficiency: [Bool], logical: Int) -> CPUTopology {
    var topo = CPUTopology()
    guard !levelCounts.isEmpty, levelCounts.count == isEfficiency.count else { return topo }
    for (k, count) in levelCounts.enumerated() {
        if isEfficiency[k] { topo.efficiencyCores += count } else { topo.performanceCores += count }
    }
    guard levelCounts.reduce(0, +) == logical else { return topo }
    var next = 0
    for k in stride(from: levelCounts.count - 1, through: 0, by: -1) {
        let count = levelCounts[k]
        if !isEfficiency[k] {
            topo.performanceIndices.append(contentsOf: next..<(next + count))
        }
        next += count
    }
    return topo
}

enum MachineProbe {
    static func read() -> (info: MachineInfo, topology: CPUTopology) {
        var m = MachineInfo()
        m.model = Sys.string("hw.model") ?? ""
        m.cpuName = Sys.string("machdep.cpu.brand_string") ?? ""
        m.logicalCores = Int(Sys.int("hw.logicalcpu") ?? Int64(ProcessInfo.processInfo.processorCount))
        m.physicalCores = Int(Sys.int("hw.physicalcpu") ?? Int64(m.logicalCores))
        m.memoryTotal = UInt64(max(Sys.int("hw.memsize") ?? Int64(ProcessInfo.processInfo.physicalMemory), 0))
        m.appleSilicon = (Sys.int("hw.optional.arm64") ?? 0) == 1

        var topo = CPUTopology()
        // Intel Macs report one perf level too; P/E cores only mean something on Apple silicon.
        if m.appleSilicon, let levels = Sys.int("hw.nperflevels"), levels >= 1, levels <= 8 {
            var counts: [Int] = []
            var eff: [Bool] = []
            for k in 0..<Int(levels) {
                counts.append(Int(Sys.int("hw.perflevel\(k).logicalcpu") ?? 0))
                let name = (Sys.string("hw.perflevel\(k).name") ?? "").lowercased()
                // "Performance", "Efficiency" (and on newer chips further names). Without a name the
                // fastest level is performance and everything below it efficiency.
                eff.append(name.isEmpty ? k > 0 : name.contains("efficien"))
            }
            topo = cpuTopology(levelCounts: counts, isEfficiency: eff, logical: m.logicalCores)
        }
        m.performanceCores = topo.performanceCores
        m.efficiencyCores = topo.efficiencyCores

        m.osVersion = osVersionString()
        return (m, topo)
    }

    static func osVersionString() -> String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        var s = "macOS \(v.majorVersion).\(v.minorVersion)"
        if v.patchVersion > 0 { s += ".\(v.patchVersion)" }
        if let build = Sys.string("kern.osversion") { s += " (\(build))" }
        return s
    }
}
