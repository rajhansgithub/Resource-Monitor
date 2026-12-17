import Foundation
import Darwin
import CDarwin

/// Activity Monitor's memory breakdown from vm_statistics64 page counts.
struct MemoryBreakdown: Equatable {
    var app: UInt64 = 0
    var wired: UInt64 = 0
    var compressed: UInt64 = 0
    var used: UInt64 = 0
    var cached: UInt64 = 0
}

/// Pure: page counts to bytes, the way Activity Monitor adds them up.
///   app        = internal pages - purgeable pages
///   wired      = wired pages
///   compressed = pages held by the compressor
///   used       = app + wired + compressed          ("Memory Used")
///   cached     = external (file-backed) + purgeable pages ("Cached Files")
func memoryBreakdown(
    internalPages: UInt64, purgeablePages: UInt64, externalPages: UInt64,
    wiredPages: UInt64, compressorPages: UInt64, pageSize: UInt64, total: UInt64
) -> MemoryBreakdown {
    var b = MemoryBreakdown()
    let appPages = internalPages > purgeablePages ? internalPages - purgeablePages : 0
    b.app = appPages &* pageSize
    b.wired = wiredPages &* pageSize
    b.compressed = compressorPages &* pageSize
    var used = b.app &+ b.wired &+ b.compressed
    if total > 0 { used = min(used, total) }
    b.used = used
    b.cached = (externalPages &+ purgeablePages) &* pageSize
    return b
}

/// kern.memorystatus_vm_pressure_level (1 normal, 2 warning, 4 critical) as 0 / 1 / 2.
func memoryPressure(fromSysctl level: Int64?) -> Int {
    switch level {
    case 2?: return 1
    case 4?: return 2
    default: return 0
    }
}

final class MemorySampler {
    private let total: UInt64
    private let pageSize: UInt64
    private var stats = vm_statistics64_data_t()
    private let swapHandle = SysctlHandle("vm.swapusage")
    private let pressureHandle = SysctlHandle("kern.memorystatus_vm_pressure_level")

    init(total: UInt64) {
        self.total = total
        let ps = rm_kernel_page_size()
        self.pageSize = ps > 0 ? ps : UInt64(max(Sys.int("hw.pagesize") ?? 4096, 4096))
    }

    func sample(into m: inout MemoryInfo) {
        m.total = total

        var count = mach_msg_type_number_t(MemoryLayout<vm_statistics64_data_t>.stride / MemoryLayout<integer_t>.stride)
        let kr = withUnsafeMutablePointer(to: &stats) { ptr -> kern_return_t in
            ptr.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics64(MachHost.host, HOST_VM_INFO64, $0, &count)
            }
        }
        if kr == KERN_SUCCESS {
            let b = memoryBreakdown(
                internalPages: UInt64(stats.internal_page_count),
                purgeablePages: UInt64(stats.purgeable_count),
                externalPages: UInt64(stats.external_page_count),
                wiredPages: UInt64(stats.wire_count),
                compressorPages: UInt64(stats.compressor_page_count),
                pageSize: pageSize,
                total: total
            )
            m.app = b.app
            m.wired = b.wired
            m.compressed = b.compressed
            m.used = b.used
            m.cached = b.cached
        }

        var swapUsage = xsw_usage()
        if let h = swapHandle, h.read(into: &swapUsage) {
            m.swapUsed = swapUsage.xsu_used
            m.swapTotal = swapUsage.xsu_total
        }
        var level: Int32 = 0
        if let h = pressureHandle, h.read(into: &level) {
            m.pressure = memoryPressure(fromSysctl: Int64(level))
        }
    }
}
