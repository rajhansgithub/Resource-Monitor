import Foundation
import IOKit

/// GPU utilisation from the accelerator's `PerformanceStatistics` registry property
/// (Apple silicon AGX, AMD, Intel). The accelerator services are found once and re-scanned
/// every 60 s (GPU switching, eGPUs); a sample is one registry property read per accelerator.
final class GPUSampler {
    private final class Accel {
        let service: io_service_t
        let name: String
        /// False once a read showed no utilization counter (VM GPUs): not asked again until the next scan.
        var reportsUtilization = true
        init(service: io_service_t, name: String) {
            self.service = service
            self.name = name
        }
    }

    private static let perfKey = "PerformanceStatistics" as CFString
    private static let deviceKeys: [CFString] = ["Device Utilization %" as CFString, "GPU Activity(%)" as CFString]
    private static let rendererKey = "Renderer Utilization %" as CFString
    private static let tilerKey = "Tiler Utilization %" as CFString
    private static let vramUsedKey = "vramUsedBytes" as CFString
    private static let vramFreeKey = "vramFreeBytes" as CFString
    private static let memoryKeys: [CFString] = ["In use system memory" as CFString, GPUSampler.vramUsedKey]

    private var accels: [Accel] = []
    private var scanned = false
    private var lastScanNs: UInt64 = 0
    private let fallbackName: String

    /// `fallbackName`: what to call the GPU when the registry gives no model (the SoC name on Apple silicon).
    init(fallbackName: String) {
        self.fallbackName = fallbackName
    }

    deinit {
        for a in accels { IOObjectRelease(a.service) }
    }

    /// The busiest GPU, or nil when the Mac has no accelerator that reports utilisation.
    func sample(nowNs: UInt64) -> GPUInfo? {
        if !scanned || nowNs &- lastScanNs > 60_000_000_000 {
            rescan()
            scanned = true
            lastScanNs = nowNs
        }
        var best: GPUInfo? = nil
        for a in accels where a.reportsUtilization {
            guard let dict = performanceStatistics(a.service) else { a.reportsUtilization = false; continue }
            var util: Double? = nil
            for key in GPUSampler.deviceKeys {
                if let v = CF.double(dict, key) { util = v; break }
            }
            guard let device = util else { a.reportsUtilization = false; continue }

            var g = GPUInfo()
            g.name = a.name
            g.utilization = clampPercent(device)
            if let r = CF.double(dict, GPUSampler.rendererKey) { g.renderer = clampPercent(r) }
            if let t = CF.double(dict, GPUSampler.tilerKey) { g.tiler = clampPercent(t) }
            for key in GPUSampler.memoryKeys {
                if let used = CF.uint64(dict, key) { g.memoryUsed = used; break }
            }
            // AMD cards report used and free VRAM; unified-memory GPUs have no fixed size.
            if let used = CF.uint64(dict, GPUSampler.vramUsedKey), let free = CF.uint64(dict, GPUSampler.vramFreeKey) {
                g.memoryTotal = used &+ free
            }
            if let current = best {
                if g.utilization > current.utilization { best = g }
            } else {
                best = g
            }
        }
        return best
    }

    /// Human-readable lines for `--self-test`: which accelerators exist and which statistics they publish.
    func diagnostics() -> [String] {
        if !scanned { rescan(); scanned = true }
        if accels.isEmpty { return ["gpu: no IOAccelerator service"] }
        var lines: [String] = []
        for a in accels {
            var keys = "no PerformanceStatistics"
            if let dict = performanceStatistics(a.service) {
                let swiftDict = (dict as NSDictionary) as? [String: Any] ?? [:]
                keys = swiftDict.keys.sorted().joined(separator: ", ")
            }
            lines.append("gpu: accelerator '\(a.name)' stats: \(keys)")
        }
        return lines
    }

    private func performanceStatistics(_ service: io_service_t) -> CFDictionary? {
        guard let p = IORegistryEntryCreateCFProperty(service, GPUSampler.perfKey, kCFAllocatorDefault, 0) else { return nil }
        return CF.dictionary(p.takeRetainedValue())
    }

    private func rescan() {
        for a in accels { IOObjectRelease(a.service) }
        accels.removeAll()
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &iter) == KERN_SUCCESS else { return }
        defer { IOObjectRelease(iter) }
        var svc = IOIteratorNext(iter)
        while svc != 0 {
            accels.append(Accel(service: svc, name: GPUSampler.modelName(of: svc, fallback: fallbackName)))
            svc = IOIteratorNext(iter)
        }
    }

    /// "Apple M2 Pro", "AMD Radeon Pro 5500M": the `model` property of the accelerator or its parent
    /// (a PCI device on Macs with a discrete GPU), else the GPU driver bundle name, else `fallback`.
    private static func modelName(of service: io_service_t, fallback: String) -> String {
        if let m = stringProperty(service, "model") { return m }
        var parent: io_registry_entry_t = 0
        if IORegistryEntryGetParentEntry(service, kIOServicePlane, &parent) == KERN_SUCCESS, parent != 0 {
            defer { IOObjectRelease(parent) }
            if let m = stringProperty(parent, "model") { return m }
            if let b = stringProperty(parent, "IOGLBundleName") { return b }
        }
        if !fallback.isEmpty { return fallback }
        if let b = stringProperty(service, "IOGLBundleName") { return b }
        return "GPU"
    }

    /// A registry property that is either a string or NUL-terminated bytes.
    private static func stringProperty(_ entry: io_registry_entry_t, _ key: String) -> String? {
        guard let p = IORegistryEntryCreateCFProperty(entry, key as CFString, kCFAllocatorDefault, 0) else { return nil }
        let obj = p.takeRetainedValue()
        var text: String? = nil
        if let s = obj as? String {
            text = s
        } else if let d = obj as? Data {
            text = String(decoding: d.prefix(while: { $0 != 0 }), as: UTF8.self)
        }
        guard let t = text?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty else { return nil }
        return t
    }
}
