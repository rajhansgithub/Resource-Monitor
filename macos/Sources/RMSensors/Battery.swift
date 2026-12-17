import Foundation
import IOKit
import IOKit.ps

/// Pure: seconds until empty (on battery) or until full (charging) from IOPowerSources' minute
/// counts, where a negative number means "still calculating". nil when the system does not know.
func batterySecondsLeft(charging: Bool, onAC: Bool, minutesToEmpty: Int?, minutesToFull: Int?) -> Int? {
    if charging {
        if let m = minutesToFull, m >= 0 { return m * 60 }
        return nil
    }
    if onAC { return nil }
    if let m = minutesToEmpty, m >= 0 { return m * 60 }
    return nil
}

/// Pure: battery health, the full-charge capacity as a percentage of the design capacity.
func batteryHealth(maxCapacity: Int64?, designCapacity: Int64?) -> Double? {
    guard let design = designCapacity, design > 0, let full = maxCapacity, full > 0 else { return nil }
    return min(Double(full) / Double(design) * 100, 100)
}

/// Pure: watts from the battery's current (mA, negative = discharging) and voltage (mV).
func batteryWatts(milliamps: Int64?, millivolts: Int64?) -> Double? {
    guard let a = milliamps, let v = millivolts, v > 0 else { return nil }
    let w = Double(a) * Double(v) / 1_000_000
    return abs(w) < 500 ? w : nil
}

/// Battery state from IOPowerSources plus the AppleSmartBattery registry entry (cycles, health, watts).
/// Read at most every 10 s; a Mac without a battery is looked at again only every minute.
final class BatterySampler {
    private var cached: BatteryInfo?
    private var haveRead = false
    private var lastNs: UInt64 = 0

    func read(nowNs: UInt64) -> BatteryInfo? {
        let maxAge: UInt64 = cached == nil ? 60_000_000_000 : 10_000_000_000
        if haveRead, nowNs &- lastNs < maxAge { return cached }
        haveRead = true
        lastNs = nowNs
        cached = readNow()
        return cached
    }

    private func readNow() -> BatteryInfo? {
        guard let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue() else { return nil }
        guard let sources = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue() else { return nil }
        for i in 0..<CFArrayGetCount(sources) {
            guard let raw = CFArrayGetValueAtIndex(sources, i) else { continue }
            let source = unsafeBitCast(raw, to: CFTypeRef.self)
            guard let description = IOPSGetPowerSourceDescription(blob, source)?.takeUnretainedValue() as? [String: Any] else { continue }
            guard (description["Type"] as? String) == "InternalBattery" else { continue }

            let current = (description["Current Capacity"] as? Int) ?? 0
            let capacity = (description["Max Capacity"] as? Int) ?? 100
            let percent = capacity > 0 ? Int((Double(current) / Double(capacity) * 100).rounded()) : current
            let charging = (description["Is Charging"] as? Bool) ?? false
            let onAC = (description["Power Source State"] as? String) == "AC Power"

            var info = BatteryInfo(
                percent: min(max(percent, 0), 100),
                charging: charging,
                onAC: onAC,
                secondsLeft: batterySecondsLeft(
                    charging: charging, onAC: onAC,
                    minutesToEmpty: description["Time to Empty"] as? Int,
                    minutesToFull: description["Time to Full Charge"] as? Int
                )
            )
            let extra = smartBattery()
            info.cycleCount = extra.cycles
            info.health = extra.health
            info.watts = extra.watts
            return info
        }
        return nil
    }

    private func smartBattery() -> (cycles: Int?, health: Double?, watts: Double?) {
        let service = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"))
        guard service != 0 else { return (nil, nil, nil) }
        defer { IOObjectRelease(service) }
        var props: Unmanaged<CFMutableDictionary>? = nil
        guard IORegistryEntryCreateCFProperties(service, &props, kCFAllocatorDefault, 0) == KERN_SUCCESS,
              let dict = props?.takeRetainedValue() as? [String: Any] else { return (nil, nil, nil) }

        func int(_ key: String) -> Int64? { (dict[key] as? NSNumber)?.int64Value }

        let cycles = int("CycleCount").map { Int($0) }
        // Apple silicon publishes the real full-charge capacity as AppleRawMaxCapacity (mAh); on older
        // Macs MaxCapacity is in mAh, while on newer ones it is a percentage (<= 100).
        var fullCharge = int("AppleRawMaxCapacity") ?? int("NominalChargeCapacity")
        if fullCharge == nil, let m = int("MaxCapacity"), m > 100 { fullCharge = m }
        let health = batteryHealth(maxCapacity: fullCharge, designCapacity: int("DesignCapacity"))
        let watts = batteryWatts(milliamps: int("InstantAmperage") ?? int("Amperage"), millivolts: int("Voltage"))
        return (cycles, health, watts)
    }
}
