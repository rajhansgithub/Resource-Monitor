import Foundation

/// Reads the machine. Not thread-safe: call `sample` from one serial queue.
public final class SystemSampler {
    private var last: Date?
    public private(set) var machine = MachineInfo()

    public init() {}

    public func sample(_ options: SampleOptions) -> Snapshot {
        var s = Snapshot()
        let now = Date()
        s.time = now
        s.elapsed = last.map { now.timeIntervalSince($0) } ?? 0
        last = now
        s.uptime = ProcessInfo.processInfo.systemUptime
        s.thermals.state = ProcessInfo.processInfo.thermalState.rawValue
        return s
    }
}
