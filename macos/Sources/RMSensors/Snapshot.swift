// PUBLIC CONTRACT between the sensors and the app. The app reads only these types.
//
//   let sampler = SystemSampler()
//   let snap = sampler.sample(SampleOptions(...))   // ~once per interval, from ONE serial queue
//
// Rules for everything in RMSensors:
// * No AppKit, no SwiftUI. Darwin, mach, IOKit, SystemConfiguration, Foundation only.
// * Never block: no shelling out (no `ps`, `ioreg`, `system_profiler`, `powermetrics`) on the
//   sampling path. One sample must cost well under 2 ms of CPU on an M1 with ~500 processes.
// * Reuse buffers between samples; no per-sample allocation that grows with uptime.
// * A value the machine does not have is `nil` (no GPU counter → `gpu == nil`), never 0.
// * No root, no helper, no entitlements beyond an ordinary unsandboxed app.

import Foundation

/// One process, as listed in the top-N lists and the Monitor page's process table.
public struct ProcStat: Sendable, Equatable, Identifiable {
    public var id: Int32 { pid }
    public var pid: Int32
    /// Executable name ("Safari", "WindowServer").
    public var name: String
    /// Percent of one whole machine (all cores = 100), like the Windows app. 0...100.
    public var cpu: Double
    /// Physical footprint, bytes (Activity Monitor's "Memory" column).
    public var mem: UInt64
    /// Disk read + write, bytes per second.
    public var ioBps: Double
    public var threads: Int32
    /// Path of the executable when known (for "Show in Finder" and app icons).
    public var path: String?

    public init(pid: Int32, name: String, cpu: Double, mem: UInt64, ioBps: Double, threads: Int32 = 0, path: String? = nil) {
        self.pid = pid; self.name = name; self.cpu = cpu; self.mem = mem; self.ioBps = ioBps
        self.threads = threads; self.path = path
    }
}

public struct MemoryInfo: Sendable, Equatable {
    public var total: UInt64 = 0
    /// Activity Monitor's "Memory Used" = app + wired + compressed.
    public var used: UInt64 = 0
    public var app: UInt64 = 0
    public var wired: UInt64 = 0
    public var compressed: UInt64 = 0
    /// Cached files (file-backed + purgeable), free for the taking.
    public var cached: UInt64 = 0
    public var swapUsed: UInt64 = 0
    public var swapTotal: UInt64 = 0
    /// 0 normal, 1 warning, 2 critical (kern.memorystatus_vm_pressure_level mapped).
    public var pressure: Int = 0
    public var percent: Double { total > 0 ? Double(used) / Double(total) * 100 : 0 }
    public init() {}
}

public struct GPUInfo: Sendable, Equatable {
    /// "Apple M2 Pro", "AMD Radeon Pro 5500M".
    public var name: String = ""
    /// Device utilisation 0...100 (busiest GPU).
    public var utilization: Double = 0
    public var renderer: Double?
    public var tiler: Double?
    /// GPU memory in use, bytes (unified memory on Apple silicon: "In use system memory").
    public var memoryUsed: UInt64?
    /// Dedicated VRAM size when the GPU has its own (Intel Macs with AMD); nil on Apple silicon.
    public var memoryTotal: UInt64?
    public init() {}
}

public struct FanInfo: Sendable, Equatable {
    public var index: Int
    public var rpm: Double
    public var minRPM: Double?
    public var maxRPM: Double?
    public init(index: Int, rpm: Double, minRPM: Double? = nil, maxRPM: Double? = nil) {
        self.index = index; self.rpm = rpm; self.minRPM = minRPM; self.maxRPM = maxRPM
    }
}

public struct Thermals: Sendable, Equatable {
    /// Hottest CPU die sensor, deg C.
    public var cpu: Double?
    /// Hottest GPU sensor, deg C.
    public var gpu: Double?
    /// Battery temperature, deg C.
    public var battery: Double?
    public var fans: [FanInfo] = []
    /// ProcessInfo.thermalState: 0 nominal, 1 fair, 2 serious, 3 critical.
    public var state: Int = 0
    /// CPU speed limit 0...100 when the system caps it (Intel: IOPMCopyCPUPowerStatus), nil when unknown.
    public var cpuSpeedLimit: Double?
    public init() {}
}

public struct DiskIO: Sendable, Equatable {
    public var readBps: Double = 0
    public var writeBps: Double = 0
    /// Busy time of the busiest physical disk 0...100, from the driver's read/write time counters.
    public var active: Double?
    public init() {}
}

public struct VolumeSpace: Sendable, Equatable {
    public var name: String
    public var mountPoint: String
    public var total: UInt64
    /// Available for important usage (what Finder shows, purgeable counted as free).
    public var available: UInt64
    public var usedPercent: Double { total > 0 ? Double(total - min(available, total)) / Double(total) * 100 : 0 }
    public init(name: String, mountPoint: String, total: UInt64, available: UInt64) {
        self.name = name; self.mountPoint = mountPoint; self.total = total; self.available = available
    }
}

public struct NetIO: Sendable, Equatable {
    public var upBps: Double = 0
    public var downBps: Double = 0
    /// Exact bytes since the previous sample, for data-usage accounting (64-bit counters,
    /// physical interfaces only, no double counting through VPN tunnels).
    public var sentDelta: UInt64 = 0
    public var recvDelta: UInt64 = 0
    public init() {}
}

public struct NetInterface: Sendable, Equatable, Identifiable {
    public var id: String { bsdName }
    /// "en0".
    public var bsdName: String
    /// "Wi-Fi", "Ethernet", "Thunderbolt Bridge".
    public var displayName: String
    public var isWiFi: Bool
    public var isUp: Bool
    public var upBps: Double
    public var downBps: Double
    public var ipv4: String?
    /// Link speed bits/s when known.
    public var linkBps: UInt64?
    public init(bsdName: String, displayName: String, isWiFi: Bool, isUp: Bool, upBps: Double, downBps: Double, ipv4: String? = nil, linkBps: UInt64? = nil) {
        self.bsdName = bsdName; self.displayName = displayName; self.isWiFi = isWiFi; self.isUp = isUp
        self.upBps = upBps; self.downBps = downBps; self.ipv4 = ipv4; self.linkBps = linkBps
    }
}

public struct BatteryInfo: Sendable, Equatable {
    public var percent: Int
    public var charging: Bool
    public var onAC: Bool
    /// Seconds to empty (on battery) or to full (charging), when the system knows.
    public var secondsLeft: Int?
    public var cycleCount: Int?
    /// Max capacity as % of design capacity.
    public var health: Double?
    /// Watts in (positive, charging) or out (negative).
    public var watts: Double?
    public init(percent: Int, charging: Bool, onAC: Bool, secondsLeft: Int? = nil, cycleCount: Int? = nil, health: Double? = nil, watts: Double? = nil) {
        self.percent = percent; self.charging = charging; self.onAC = onAC; self.secondsLeft = secondsLeft
        self.cycleCount = cycleCount; self.health = health; self.watts = watts
    }
}

public struct CPUInfo: Sendable, Equatable {
    /// Total 0...100 over all cores (user + system + nice).
    public var total: Double = 0
    public var user: Double = 0
    public var system: Double = 0
    /// Per logical core 0...100, in core order.
    public var perCore: [Double] = []
    /// Apple silicon: indices of performance cores in `perCore` (empty on Intel).
    public var performanceCores: [Int] = []
    /// 1, 5, 15 minute load averages.
    public var load: (Double, Double, Double) = (0, 0, 0)
    public init() {}
    public static func == (a: CPUInfo, b: CPUInfo) -> Bool {
        a.total == b.total && a.user == b.user && a.system == b.system && a.perCore == b.perCore
            && a.performanceCores == b.performanceCores && a.load == b.load
    }
}

/// Static facts, read once.
public struct MachineInfo: Sendable, Equatable {
    /// "MacBook Pro (14-inch, 2023)" when known, else the model identifier ("Mac14,9").
    public var model: String = ""
    /// "Apple M2 Pro" / "Intel(R) Core(TM) i9-9980HK CPU @ 2.40GHz".
    public var cpuName: String = ""
    public var physicalCores: Int = 0
    public var logicalCores: Int = 0
    public var performanceCores: Int = 0
    public var efficiencyCores: Int = 0
    public var memoryTotal: UInt64 = 0
    /// "macOS 15.2 (24C101)".
    public var osVersion: String = ""
    public var appleSilicon: Bool = false
    public init() {}
}

/// What the next sample should collect. Costly parts are off unless asked for.
public struct SampleOptions: Sendable, Equatable {
    /// Top-N process lists (cpu, memory, disk).
    public var processes: Bool = false
    /// How many rows in each top list.
    public var topN: Int = 5
    /// Whole process list (Monitor page).
    public var allProcesses: Bool = false
    /// Temperatures and fans (SMC / HID sensors).
    public var thermals: Bool = true
    /// Per-interface rows.
    public var interfaces: Bool = false
    /// Only this interface counts for net up/down (bsd name), nil = all physical.
    public var interface: String? = nil
    public init() {}
}

/// One reading of the whole machine.
public struct Snapshot: Sendable {
    public var time: Date = Date()
    /// Seconds since the previous sample (first sample: 0).
    public var elapsed: Double = 0
    public var cpu = CPUInfo()
    public var memory = MemoryInfo()
    public var gpu: GPUInfo?
    public var thermals = Thermals()
    public var disk = DiskIO()
    /// Startup volume ("Macintosh HD").
    public var bootVolume: VolumeSpace?
    public var net = NetIO()
    public var interfaces: [NetInterface] = []
    public var topCPU: [ProcStat] = []
    public var topMemory: [ProcStat] = []
    public var topIO: [ProcStat] = []
    /// Filled only with `SampleOptions.allProcesses`.
    public var processes: [ProcStat] = []
    public var processCount: Int = 0
    public var threadCount: Int = 0
    public var battery: BatteryInfo?
    public var uptime: TimeInterval = 0
    public init() {}
}
