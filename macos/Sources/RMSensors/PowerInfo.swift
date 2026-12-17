import Foundation
import IOKit

/// Power facts the Insights pages read on events, never per sample: why the Mac woke, whether the
/// lid is closed, the battery charge in mAh, the macOS build. Each read is one sysctl or one
/// registry lookup (well under a millisecond); nil when this Mac does not report it.
public enum PowerInfo {
    /// What macOS recorded as the last wake reason ("EC.LidOpen (User)", "XHC1", "RTC (Alarm)").
    public static func wakeReason() -> String? {
        if let s = Sys.string("kern.wakereason"), !s.isEmpty { return s }
        return rootDomainString("Wake Reason")
    }

    /// The lid is closed (AppleClamshellState). nil on Macs without a lid.
    public static func lidClosed() -> Bool? {
        guard let v = rootDomainProperty("AppleClamshellState") else { return nil }
        return (v as? Bool) ?? (v as? NSNumber)?.boolValue
    }

    /// Battery charge in mAh and the full charge in mAh, plus whether power is connected.
    public static func batteryCharge() -> (mah: Double, maxMah: Double, onAC: Bool)? {
        let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"))
        guard service != 0 else { return nil }
        defer { IOObjectRelease(service) }
        func num(_ key: String) -> Double? {
            guard let v = IORegistryEntryCreateCFProperty(service, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() else { return nil }
            return (v as? NSNumber)?.doubleValue
        }
        // Apple silicon reports CurrentCapacity / MaxCapacity in percent; the raw keys are mAh.
        var cur = num("AppleRawCurrentCapacity")
        var max = num("AppleRawMaxCapacity")
        if cur == nil || max == nil, let c = num("CurrentCapacity"), let m = num("MaxCapacity"), m > 100 {
            cur = c
            max = m
        }
        guard let c = cur, let m = max, m > 0 else { return nil }
        let ac = IORegistryEntryCreateCFProperty(service, "ExternalConnected" as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
        return (c, m, (ac as? Bool) ?? false)
    }

    /// The macOS build ("24C101").
    public static func osBuild() -> String? { Sys.string("kern.osversion") }

    private static func rootDomainProperty(_ key: String) -> Any? {
        let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceNameMatching("IOPMrootDomain"))
        guard service != 0 else { return nil }
        defer { IOObjectRelease(service) }
        return IORegistryEntryCreateCFProperty(service, key as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue()
    }

    private static func rootDomainString(_ key: String) -> String? {
        let v = rootDomainProperty(key)
        if let s = v as? String { return s.isEmpty ? nil : s }
        if let d = v as? Data { return String(data: d, encoding: .utf8)?.trimmingCharacters(in: .controlCharacters) }
        return nil
    }
}
