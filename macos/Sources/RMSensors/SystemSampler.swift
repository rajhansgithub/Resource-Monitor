import Foundation

/// Reads the machine. Not thread-safe: call `sample` from one serial queue.
///
/// Cost (M1, ~500 processes): a sample without processes is a few hundred microseconds, the process
/// pass is ~1-2 ms, thermals (HID + SMC) are the most expensive part and only run when asked for.
/// Rates (bytes/s, CPU %) are computed against a monotonic clock that stands still while the Mac
/// sleeps; `Snapshot.elapsed` is wall-clock time between samples, so a long sleep shows up as a gap.
///
/// `@unchecked Sendable` only so the one serial queue that owns the sampler can capture it in a
/// closure; the sampler itself is not safe to call from two threads at once.
public final class SystemSampler: @unchecked Sendable {
    public private(set) var machine: MachineInfo

    private let cpu: CPUSampler
    private let memory: MemorySampler
    private let gpu: GPUSampler
    private let disk = DiskSampler()
    private let volume = VolumeReader()
    private let network = NetworkSampler()
    private let processes: ProcessSampler
    private let battery = BatterySampler()
    private let thermals: ThermalSampler
    private let bootTime: Double
    private var lastDate: Date?

    public init() {
        let probe = MachineProbe.read()
        machine = probe.info
        cpu = CPUSampler(performanceCores: probe.topology.performanceIndices)
        memory = MemorySampler(total: probe.info.memoryTotal)
        gpu = GPUSampler(fallbackName: probe.info.appleSilicon ? probe.info.cpuName : "")
        processes = ProcessSampler(logicalCores: probe.info.logicalCores)
        thermals = ThermalSampler(appleSilicon: probe.info.appleSilicon)
        bootTime = SystemSampler.readBootTime()
    }

    public func sample(_ options: SampleOptions) -> Snapshot {
        var s = Snapshot()
        let now = Date()
        let nowNs = monotonicNs()
        s.time = now
        s.elapsed = lastDate.map { now.timeIntervalSince($0) } ?? 0
        lastDate = now

        cpu.sample(into: &s.cpu)
        memory.sample(into: &s.memory)
        s.gpu = gpu.sample(nowNs: nowNs)
        s.disk = disk.sample(nowNs: nowNs)
        s.bootVolume = volume.read(nowNs: nowNs)
        network.sample(nowNs: nowNs, options: options, net: &s.net, rows: &s.interfaces)
        if options.processes || options.allProcesses {
            processes.sample(nowNs: nowNs, topN: options.processes ? options.topN : 0, all: options.allProcesses, into: &s)
        }
        s.battery = battery.read(nowNs: nowNs)
        s.thermals.state = ProcessInfo.processInfo.thermalState.rawValue
        if options.thermals { thermals.sample(into: &s.thermals, nowNs: nowNs) }
        s.uptime = max(now.timeIntervalSince1970 - bootTime, 0)
        return s
    }

    /// Which sensor sources the machine offers (accelerators, disk drivers, HID sensors, SMC, ...), as
    /// printable lines. For `--self-test` and bug reports; not for the sampling path.
    public func diagnostics() -> [String] {
        var lines: [String] = []
        lines += gpu.diagnostics()
        lines += disk.diagnostics()
        lines += network.diagnostics()
        lines += processes.diagnostics()
        lines += thermals.diagnostics()
        return lines
    }

    /// Where one sample spends its time, section by section, in microseconds (summed over `samples`
    /// back-to-back samples). Runs the same sub-samplers as `sample`, so it keeps their deltas moving;
    /// for `--self-test` and profiling, not for the sampling path.
    public func profile(_ options: SampleOptions, samples: Int) -> [(name: String, microseconds: Double)] {
        let names = ["cpu", "memory", "gpu", "disk", "boot volume", "network", "processes", "battery", "thermals", "clock, uptime, thermal state"]
        var totals = [UInt64](repeating: 0, count: names.count)
        for _ in 0..<max(samples, 1) {
            var s = Snapshot()
            let nowNs = monotonicNs()
            func lap(_ index: Int, _ body: () -> Void) {
                let t0 = monotonicNs()
                body()
                totals[index] &+= monotonicNs() &- t0
            }
            lap(0) { cpu.sample(into: &s.cpu) }
            lap(1) { memory.sample(into: &s.memory) }
            lap(2) { s.gpu = gpu.sample(nowNs: nowNs) }
            lap(3) { s.disk = disk.sample(nowNs: nowNs) }
            lap(4) { s.bootVolume = volume.read(nowNs: nowNs) }
            lap(5) { network.sample(nowNs: nowNs, options: options, net: &s.net, rows: &s.interfaces) }
            lap(6) {
                if options.processes || options.allProcesses {
                    processes.sample(nowNs: nowNs, topN: options.processes ? options.topN : 0, all: options.allProcesses, into: &s)
                }
            }
            lap(7) { s.battery = battery.read(nowNs: nowNs) }
            lap(8) { if options.thermals { thermals.sample(into: &s.thermals, nowNs: nowNs) } }
            lap(9) {
                s.time = Date()
                s.thermals.state = ProcessInfo.processInfo.thermalState.rawValue
                s.uptime = max(s.time.timeIntervalSince1970 - bootTime, 0)
            }
        }
        return zip(names, totals).map { (name: $0, microseconds: Double($1) / 1000) }
    }

    private static func readBootTime() -> Double {
        var tv = timeval()
        if Sys.read("kern.boottime", into: &tv) {
            return Double(tv.tv_sec) + Double(tv.tv_usec) / 1_000_000
        }
        return Date().timeIntervalSince1970 - ProcessInfo.processInfo.systemUptime
    }
}
