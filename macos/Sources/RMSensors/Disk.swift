import Foundation
import IOKit
import CDarwin

/// Cumulative counters of one block-storage driver (IOBlockStorageDriver "Statistics").
struct DiskCounters: Equatable {
    var readBytes: UInt64 = 0
    var writeBytes: UInt64 = 0
    /// Total time the driver spent on reads / writes, nanoseconds.
    var readTimeNs: UInt64 = 0
    var writeTimeNs: UInt64 = 0
}

struct DiskDelta: Equatable {
    var readBytes: UInt64 = 0
    var writeBytes: UInt64 = 0
    /// Read + write driver time spent between the two readings.
    var busyNs: UInt64 = 0
}

/// Pure: growth between two readings; a counter that went backwards counts as 0.
func diskDelta(from old: DiskCounters, to new: DiskCounters) -> DiskDelta {
    DiskDelta(
        readBytes: counterDelta(new.readBytes, old.readBytes),
        writeBytes: counterDelta(new.writeBytes, old.writeBytes),
        busyNs: counterDelta(new.readTimeNs, old.readTimeNs) &+ counterDelta(new.writeTimeNs, old.writeTimeNs)
    )
}

/// Pure: share of the interval a disk was busy, 0...100 (requests overlap, so it is clamped).
func diskActivePercent(busyNs: UInt64, elapsedNs: UInt64) -> Double {
    guard elapsedNs > 0 else { return 0 }
    return clampPercent(Double(busyNs) / Double(elapsedNs) * 100)
}

/// Disk throughput and busy time from the IOBlockStorageDriver statistics of every physical disk.
/// Disk images (.dmg) are skipped so a mounted installer does not count as a drive.
final class DiskSampler {
    private struct Driver {
        let service: io_registry_entry_t
        let id: UInt64
    }

    private static let statsKey = "Statistics" as CFString
    private static let readBytesKey = "Bytes (Read)" as CFString
    private static let writeBytesKey = "Bytes (Write)" as CFString
    private static let readTimeKey = "Total Time (Read)" as CFString
    private static let writeTimeKey = "Total Time (Write)" as CFString

    private var drivers: [Driver] = []
    private var skipped = 0
    private var scanned = false
    private var lastScanNs: UInt64 = 0
    private var prev: [UInt64: DiskCounters] = [:]
    private var next: [UInt64: DiskCounters] = [:]
    private var lastNs: UInt64 = 0

    deinit {
        for d in drivers { IOObjectRelease(d.service) }
    }

    func sample(nowNs: UInt64) -> DiskIO {
        if !scanned || nowNs &- lastScanNs > 60_000_000_000 {
            rescan()
            scanned = true
            lastScanNs = nowNs
        }
        var io = DiskIO()
        let elapsed = lastNs == 0 ? 0 : nowNs &- lastNs
        var readBytes: UInt64 = 0
        var writeBytes: UInt64 = 0
        var maxActive = 0.0
        var anyRead = false

        next.removeAll(keepingCapacity: true)
        for d in drivers {
            guard let c = counters(d.service) else { continue }
            anyRead = true
            next[d.id] = c
            if elapsed > 0, let p = prev[d.id] {
                let delta = diskDelta(from: p, to: c)
                readBytes &+= delta.readBytes
                writeBytes &+= delta.writeBytes
                maxActive = max(maxActive, diskActivePercent(busyNs: delta.busyNs, elapsedNs: elapsed))
            }
        }
        swap(&prev, &next)
        lastNs = nowNs

        io.readBps = perSecond(readBytes, overNs: elapsed)
        io.writeBps = perSecond(writeBytes, overNs: elapsed)
        io.active = anyRead ? clampPercent(maxActive) : nil
        return io
    }

    func diagnostics() -> [String] {
        if !scanned { rescan(); scanned = true }
        return ["disk: \(drivers.count) physical block-storage driver(s), \(skipped) disk image(s) skipped"]
    }

    private func counters(_ service: io_registry_entry_t) -> DiskCounters? {
        guard let p = IORegistryEntryCreateCFProperty(service, DiskSampler.statsKey, kCFAllocatorDefault, 0) else { return nil }
        guard let dict = CF.dictionary(p.takeRetainedValue()) else { return nil }
        var c = DiskCounters()
        guard let rb = CF.uint64(dict, DiskSampler.readBytesKey), let wb = CF.uint64(dict, DiskSampler.writeBytesKey) else { return nil }
        c.readBytes = rb
        c.writeBytes = wb
        c.readTimeNs = CF.uint64(dict, DiskSampler.readTimeKey) ?? 0
        c.writeTimeNs = CF.uint64(dict, DiskSampler.writeTimeKey) ?? 0
        return c
    }

    private func rescan() {
        for d in drivers { IOObjectRelease(d.service) }
        drivers.removeAll()
        skipped = 0
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOBlockStorageDriver"), &iter) == KERN_SUCCESS else { return }
        defer { IOObjectRelease(iter) }
        var svc = IOIteratorNext(iter)
        while svc != 0 {
            var id: UInt64 = 0
            let isImage = rm_ancestor_class_contains(svc, "DiskImage") == 1 || rm_ancestor_class_contains(svc, "HDIX") == 1
            if isImage || IORegistryEntryGetRegistryEntryID(svc, &id) != KERN_SUCCESS {
                if isImage { skipped += 1 }
                IOObjectRelease(svc)
            } else {
                drivers.append(Driver(service: svc, id: id))
            }
            svc = IOIteratorNext(iter)
        }
    }
}

/// Space on the startup volume, refreshed at most every 30 s (the resource-value query is the
/// slowest thing in the disk path).
final class VolumeReader {
    private var cached: VolumeSpace?
    private var lastNs: UInt64 = 0

    func read(nowNs: UInt64) -> VolumeSpace? {
        if cached != nil, nowNs &- lastNs < 30_000_000_000 { return cached }
        lastNs = nowNs
        let url = URL(fileURLWithPath: "/")
        let keys: Set<URLResourceKey> = [.volumeTotalCapacityKey, .volumeAvailableCapacityForImportantUsageKey, .volumeLocalizedNameKey]
        guard let v = try? url.resourceValues(forKeys: keys) else { return cached }
        let total = UInt64(max(v.volumeTotalCapacity ?? 0, 0))
        guard total > 0 else { return cached }
        let available = UInt64(max(v.volumeAvailableCapacityForImportantUsage ?? 0, 0))
        cached = VolumeSpace(
            name: v.volumeLocalizedName ?? "Macintosh HD",
            mountPoint: "/",
            total: total,
            available: min(available, total)
        )
        return cached
    }
}
