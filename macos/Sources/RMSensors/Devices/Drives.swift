import Foundation
import IOKit
import CDarwin

/// Pure: an NVMe SMART / Health Information log page (512 bytes, NVMe 1.4 figure 194) to numbers.
/// Counters are 128-bit little-endian; data units are thousands of 512-byte blocks.
func parseNVMeSMARTLog(_ b: [UInt8]) -> NVMeHealth? {
    guard b.count >= 512 else { return nil }
    func u128(_ off: Int) -> Double {
        var v = 0.0
        for i in stride(from: 15, through: 0, by: -1) { v = v * 256 + Double(b[off + i]) }
        return v
    }
    let kelvin = Int(b[1]) | (Int(b[2]) << 8)
    // An all-zero page is what a driver that ignored the request leaves behind.
    if b[0..<200].allSatisfy({ $0 == 0 }) { return nil }
    return NVMeHealth(
        criticalWarning: Int(b[0]),
        temperatureC: kelvin > 200 && kelvin < 400 ? Double(kelvin) - 273.15 : nil,
        availableSpare: Int(b[3]),
        spareThreshold: Int(b[4]),
        percentUsed: Int(b[5]),
        bytesRead: u128(32) * 512_000,
        bytesWritten: u128(48) * 512_000,
        powerOnHours: u128(128),
        powerCycles: u128(112),
        unsafeShutdowns: u128(144),
        mediaErrors: u128(160)
    )
}

/// Pure: the BSD names to try for a volume's device, most specific first ("disk3s1s1" -> "disk3s1s1",
/// "disk3s1", "disk3"); sealed system snapshots have no IOMedia of their own.
func bsdCandidates(_ name: String) -> [String] {
    var out = [name]
    var cur = name
    while let r = cur.range(of: "s[0-9]+$", options: .regularExpression), r.lowerBound > cur.startIndex {
        cur = String(cur[..<r.lowerBound])
        guard cur.hasPrefix("disk"), cur.count > 4 else { break }
        out.append(cur)
    }
    return out
}

/// Physical drives (internal SSD, USB / Thunderbolt externals; disk images left out), their volumes,
/// health and USB link, and per-drive throughput while the Drives page is open.
///
/// `read()` costs a few milliseconds (more the first time the NVMe plug-in loads, and a `diskutil` run per
/// drive without NVMe health, cached for 10 minutes): call it from a background queue when the page opens.
/// `sampleIO` is one registry property read per drive.
public final class DriveReader: @unchecked Sendable {
    private struct Handle {
        let driver: io_registry_entry_t
        let id: String
        let registryID: UInt64
    }

    private var handles: [Handle] = []
    private var prev: [String: DiskCounters] = [:]
    private var lastNs: UInt64 = 0
    private var smartCache: [String: (status: String?, at: UInt64)] = [:]
    /// Lines for --self-test: what each drive offered.
    public private(set) var notes: [String] = []

    public init() {}

    deinit {
        for h in handles { IOObjectRelease(h.driver) }
    }

    public func read() -> [DriveInfo] {
        for h in handles { IOObjectRelease(h.driver) }
        handles.removeAll()
        notes.removeAll()
        var drives: [DriveInfo] = []
        var byRegistry: [UInt64: Int] = [:]
        for driver in IOReg.services("IOBlockStorageDriver") {
            if rm_ancestor_class_contains(driver, "DiskImage") == 1 || rm_ancestor_class_contains(driver, "HDIX") == 1 {
                IOObjectRelease(driver)
                continue
            }
            guard let d = describe(driver) else {
                IOObjectRelease(driver)
                continue
            }
            let rid = IOReg.registryID(driver)
            handles.append(Handle(driver: driver, id: d.id, registryID: rid))
            byRegistry[rid] = drives.count
            drives.append(d)
        }
        attachVolumes(&drives, byRegistry: byRegistry)
        drives.sort { a, b in
            if a.isInternal != b.isInternal { return a.isInternal }
            return a.id.localizedStandardCompare(b.id) == .orderedAscending
        }
        return drives
    }

    /// Read / write bytes per second of every drive from the last `read()`, since the previous call.
    public func sampleIO() -> [String: DriveRate] {
        let nowNs = monotonicNs()
        let elapsed = lastNs == 0 ? 0 : nowNs &- lastNs
        var out: [String: DriveRate] = [:]
        var next: [String: DiskCounters] = [:]
        for h in handles {
            guard let c = DriveReader.counters(h.driver) else { continue }
            next[h.id] = c
            if elapsed > 0, let p = prev[h.id] {
                let d = diskDelta(from: p, to: c)
                out[h.id] = DriveRate(read: perSecond(d.readBytes, overNs: elapsed), write: perSecond(d.writeBytes, overNs: elapsed))
            } else {
                out[h.id] = DriveRate(read: 0, write: 0)
            }
        }
        prev = next
        lastNs = nowNs
        return out
    }

    // MARK: one drive

    private func describe(_ driver: io_registry_entry_t) -> DriveInfo? {
        // The whole-disk IOMedia hangs below the driver; an empty card reader has none.
        let kids = IOReg.children(driver)
        defer { IOReg.release(kids) }
        guard let media = kids.first(where: { IOReg.conforms($0, "IOMedia") }),
              let bsd = IOReg.string(media, "BSD Name") else { return nil }
        let size = UInt64(max(IOReg.number(IOReg.property(media, "Size"))?.int64Value ?? 0, 0))
        let removable = IOReg.bool(media, "Removable") ?? false
        let ejectable = IOReg.bool(media, "Ejectable") ?? false

        let proto = IOReg.up(driver) { IOReg.dict($0, "Protocol Characteristics") } ?? [:]
        let chars = IOReg.up(driver) { IOReg.dict($0, "Device Characteristics") } ?? [:]
        var interconnect = (proto["Physical Interconnect"] as? String) ?? "Unknown"
        let location = (proto["Physical Interconnect Location"] as? String) ?? ""
        let thunderbolt = rm_ancestor_class_contains(driver, "Thunderbolt") == 1
        if thunderbolt && location != "Internal" { interconnect = "Thunderbolt" }
        let isInternal = location == "Internal" || (location.isEmpty && !removable && !ejectable && !thunderbolt)

        var name = IOReg.text(chars["Product Name"]) ?? ""
        let vendor = IOReg.text(chars["Vendor Name"])
        let medium = chars["Medium Type"] as? String

        let usb = IOReg.up(driver) { e -> USBLinkInfo? in
            guard IOReg.conforms(e, "IOUSBHostDevice") || IOReg.conforms(e, "IOUSBDevice") else { return nil }
            return DriveReader.usbLink(e)
        }
        if interconnect == "Unknown", usb != nil { interconnect = "USB" }
        if name.isEmpty { name = usb?.product ?? (isInternal ? "Internal drive" : "External drive") }
        if let v = vendor, !name.lowercased().hasPrefix(v.lowercased()), v.count > 1, !isInternal {
            name = "\(v) \(name)"
        }

        var d = DriveInfo(
            id: bsd, name: name, vendor: vendor, revision: IOReg.text(chars["Product Revision Level"]),
            interconnect: interconnect, isInternal: isInternal, removable: removable || ejectable,
            solidState: medium.map { $0 == "Solid State" }, capacity: size, usb: usb
        )

        // Health: the NVMe log through Apple's SMART plug-in, else diskutil's SMART status.
        var note = "no NVMe SMART interface"
        let nvme = IOReg.up(driver) { e -> NVMeHealth? in
            guard IOReg.bool(e, "NVMe SMART Capable") == true else { return nil }
            var buf = [UInt8](repeating: 0, count: 512)
            var ior: Int32 = 0
            let rc = rm_nvme_smart_log(e, &buf, Int32(buf.count), &ior)
            if rc != 0 {
                note = "NVMe SMART step \(rc) failed (0x\(String(UInt32(bitPattern: ior), radix: 16)))"
                return nil
            }
            guard let h = parseNVMeSMARTLog(buf) else {
                note = "NVMe SMART log empty"
                return nil
            }
            return h
        }
        d.nvme = nvme
        if let n = nvme {
            d.smartStatus = n.healthy ? "Verified" : "Failing"
            note = "NVMe SMART log read"
        } else {
            d.smartStatus = smartStatus(bsd)
            if d.smartStatus != nil { note += "; diskutil SMART \(d.smartStatus ?? "")" }
        }
        d.healthNote = note
        notes.append("drives: \(bsd) '\(name)' \(interconnect)\(isInternal ? " internal" : " external") \(DriveReader.gb(size)); \(note)" +
                     (usb.map { "; usb bcd=0x\(String($0.bcdUSB ?? 0, radix: 16)) link=\($0.linkBps ?? 0)" } ?? ""))
        return d
    }

    private static func usbLink(_ e: io_registry_entry_t) -> USBLinkInfo {
        var u = USBLinkInfo()
        u.product = IOReg.string(e, "USB Product Name") ?? IOReg.string(e, "kUSBProductString")
        u.vendor = IOReg.string(e, "USB Vendor Name") ?? IOReg.string(e, "kUSBVendorString")
        u.bcdUSB = IOReg.int(e, "bcdUSB")
        if let bps = IOReg.number(IOReg.property(e, "UsbLinkSpeed"))?.uint64Value, bps > 0 {
            u.linkBps = bps
        } else if let code = IOReg.int(e, "USBSpeed") ?? IOReg.int(e, "Device Speed") {
            u.linkBps = usbSpeedBps(code)
        }
        return u
    }

    /// Pure: IOUSBHost connection speed code to bits per second (0 low, 1 full, 2 high, 3 super,
    /// 4 super+, 5 super+ 2x2).
    static func usbSpeedBps(_ code: Int) -> UInt64? {
        switch code {
        case 0: return 1_500_000
        case 1: return 12_000_000
        case 2: return 480_000_000
        case 3: return 5_000_000_000
        case 4: return 10_000_000_000
        case 5: return 20_000_000_000
        default: return nil
        }
    }

    private static func gb(_ b: UInt64) -> String { String(format: "%.0f GB", Double(b) / 1e9) }

    /// `diskutil info -plist` SMART status ("Verified", "Failing", "Not Supported"), cached 10 minutes.
    private func smartStatus(_ bsd: String) -> String? {
        let now = monotonicNs()
        if let c = smartCache[bsd], now &- c.at < 600_000_000_000 { return c.status }
        var status: String? = nil
        if let data = runTool("/usr/sbin/diskutil", ["info", "-plist", bsd], timeout: 5),
           let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
           let s = plist["SMARTStatus"] as? String, !s.isEmpty {
            status = s
        }
        smartCache[bsd] = (status, now)
        return status
    }

    private static func counters(_ service: io_registry_entry_t) -> DiskCounters? {
        guard let stats = IOReg.dict(service, "Statistics") else { return nil }
        guard let rb = IOReg.number(stats["Bytes (Read)"])?.uint64Value,
              let wb = IOReg.number(stats["Bytes (Write)"])?.uint64Value else { return nil }
        return DiskCounters(readBytes: rb, writeBytes: wb, readTimeNs: 0, writeTimeNs: 0)
    }

    // MARK: volumes

    private func attachVolumes(_ drives: inout [DriveInfo], byRegistry: [UInt64: Int]) {
        let keys: [URLResourceKey] = [.volumeLocalizedNameKey, .volumeTotalCapacityKey,
                                      .volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey,
                                      .volumeLocalizedFormatDescriptionKey]
        guard let urls = FileManager.default.mountedVolumeURLs(includingResourceValuesForKeys: keys, options: [.skipHiddenVolumes]) else { return }
        for url in urls {
            var st = statfs()
            guard statfs(url.path, &st) == 0 else { continue }
            let from = cString(fromTuple: st.f_mntfromname)
            guard from.hasPrefix("/dev/") else { continue }
            let bsd = String(from.dropFirst(5))
            guard let rid = DriveReader.driverRegistryID(forBSD: bsd), let index = byRegistry[rid] else { continue }
            guard let v = try? url.resourceValues(forKeys: Set(keys)) else { continue }
            let total = UInt64(max(v.volumeTotalCapacity ?? 0, 0))
            guard total > 0 else { continue }
            let important = v.volumeAvailableCapacityForImportantUsage ?? 0
            let plain = Int64(v.volumeAvailableCapacity ?? 0)
            let available = UInt64(max(important > 0 ? important : plain, 0))
            let path = url.path
            drives[index].volumes.append(DriveVolume(
                name: v.volumeLocalizedName ?? url.lastPathComponent, mountPoint: path, bsdName: bsd,
                format: v.volumeLocalizedFormatDescription, total: total, available: min(available, total), isBoot: path == "/"))
        }
        for i in drives.indices {
            drives[i].volumes.sort { a, b in a.isBoot != b.isBoot ? a.isBoot : a.name < b.name }
        }
    }

    /// The registry ID of the IOBlockStorageDriver a BSD device ("disk3s1s1") ultimately sits on.
    static func driverRegistryID(forBSD bsd: String) -> UInt64? {
        for name in bsdCandidates(bsd) {
            let media = IOServiceGetMatchingService(kIOMainPortDefault, IOBSDNameMatching(kIOMainPortDefault, 0, name))
            guard media != 0 else { continue }
            defer { IOObjectRelease(media) }
            if let rid = IOReg.up(media, depth: 24, { e -> UInt64? in
                IOReg.conforms(e, "IOBlockStorageDriver") ? IOReg.registryID(e) : nil
            }) {
                return rid
            }
        }
        return nil
    }
}

/// Runs a system tool with a time limit and returns its standard output (nil on failure).
/// Never on the sampling path: device pages only, from a background queue.
func runTool(_ path: String, _ args: [String], timeout: TimeInterval) -> Data? {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    let out = Pipe()
    p.standardOutput = out
    p.standardError = FileHandle.nullDevice
    p.standardInput = FileHandle.nullDevice
    do { try p.run() } catch { return nil }
    let killer = DispatchWorkItem { if p.isRunning { p.terminate() } }
    DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: killer)
    let data = out.fileHandleForReading.readDataToEndOfFile()
    p.waitUntilExit()
    killer.cancel()
    return p.terminationStatus == 0 ? data : nil
}
