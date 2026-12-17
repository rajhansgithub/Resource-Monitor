import Foundation
import IOKit

/// Static facts about the chip for the Chip page: the Mac's marketing name and GPU core count
/// (Apple silicon device tree / AGX accelerator), the core clusters. Read once; under a millisecond.
public final class ChipReader: @unchecked Sendable {
    public init() {}

    public func read() -> ChipInfo {
        var c = ChipInfo()
        c.productName = ChipReader.productName()
        for svc in IOReg.services("IOAccelerator") {
            if c.gpuCores == nil, let n = IOReg.int(svc, "gpu-core-count"), n > 0, n < 1000 { c.gpuCores = n }
            IOObjectRelease(svc)
        }
        if let levels = Sys.int("hw.nperflevels"), levels >= 1, levels <= 8 {
            for k in 0..<Int(levels) {
                let cores = Int(Sys.int("hw.perflevel\(k).logicalcpu") ?? 0)
                guard cores > 0 else { continue }
                c.clusters.append((name: Sys.string("hw.perflevel\(k).name") ?? "Level \(k)", cores: cores))
            }
        }
        if let hz = Sys.int("hw.cpufrequency_max"), hz > 0 { c.maxCPUMHz = Double(hz) / 1e6 }
        return c
    }

    /// "MacBook Pro (14-inch, Nov 2023)" from the device tree (Apple silicon only).
    static func productName() -> String? {
        let e = IORegistryEntryFromPath(kIOMainPortDefault, "IODeviceTree:/product")
        guard e != 0 else { return nil }
        defer { IOObjectRelease(e) }
        return IOReg.string(e, "product-name")
    }
}
