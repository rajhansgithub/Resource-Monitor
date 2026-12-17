import Foundation
import IOKit
import IOKit.ps

/// Pure: battery temperature from AppleSmartBattery's "Temperature" (hundredths of a degree C on Apple
/// silicon and recent Intel Macs; tenths of a kelvin on a few older ones). nil when implausible.
func batteryTemperature(_ raw: Int?) -> Double? {
    guard let r = raw, r > 0 else { return nil }
    let c = Double(r) / 100
    if c > 0 && c < 80 { return c }
    let k = Double(r) / 10 - 273.15
    if k > 0 && k < 80 { return k }
    return nil
}

/// Pure: watts from a PowerTelemetryData milliwatt value, nil when absent or absurd.
func milliwatts(_ v: Any?) -> Double? {
    guard let n = IOReg.number(v)?.doubleValue, n > 0, n < 500_000 else { return nil }
    return n / 1000
}

/// Battery, charger and power settings for the Battery & power page. `read()` is the full picture
/// (page open, ~0.5 ms: IOPowerSources + the AppleSmartBattery registry entry); `live()` reads only the
/// few numbers the watts spark needs (every 2 s while the page is open).
public final class PowerReader: @unchecked Sendable {
    public init() {}

    /// True when the Mac has a battery or a charger worth a page (cheap: IOPowerSources only).
    public static func hasPowerPage() -> Bool {
        if let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
           let list = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue(), CFArrayGetCount(list) > 0 {
            return true
        }
        if let d = IOPSCopyExternalPowerAdapterDetails()?.takeRetainedValue() {
            return CFDictionaryGetCount(d) > 0
        }
        return false
    }

    public func read() -> PowerSupplyInfo {
        var p = PowerSupplyInfo()
        p.lowPowerMode = ProcessInfo.processInfo.isLowPowerModeEnabled
        p.adapter = PowerReader.adapter()

        if let d = PowerReader.batterySource() {
            p.hasBattery = true
            let current = (d["Current Capacity"] as? Int) ?? 0
            let capacity = (d["Max Capacity"] as? Int) ?? 100
            p.percent = min(max(capacity > 0 ? Int((Double(current) / Double(capacity) * 100).rounded()) : current, 0), 100)
            p.charging = (d["Is Charging"] as? Bool) ?? false
            p.onAC = (d["Power Source State"] as? String) == "AC Power"
            p.fullyCharged = (d["Is Charged"] as? Bool) ?? false
            if let m = d["Time to Empty"] as? Int, m > 0, !p.onAC { p.minutesToEmpty = m }
            if let m = d["Time to Full Charge"] as? Int, m > 0, p.charging { p.minutesToFull = m }
            p.healthWord = d["BatteryHealth"] as? String
            p.condition = d["BatteryHealthCondition"] as? String
            for (k, v) in d where k.lowercased().contains("optimized") {
                if let n = v as? NSNumber { p.chargingOnHold = n.boolValue }
            }
        } else if p.adapter != nil {
            p.onAC = true
        }

        let svc = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"))
        if svc != 0 {
            defer { IOObjectRelease(svc) }
            let b = IOReg.properties(svc)
            func int(_ k: String) -> Int? { IOReg.number(b[k])?.intValue }
            if p.hasBattery {
                p.cycleCount = int("CycleCount")
                p.designCycles = int("DesignCycleCount9C") ?? int("DesignCycleCount")
                p.designCapacity = int("DesignCapacity")
                var full = int("AppleRawMaxCapacity") ?? int("NominalChargeCapacity")
                if full == nil, let m = int("MaxCapacity"), m > 100 { full = m }
                p.fullChargeCapacity = full
                if let f = full, let des = p.designCapacity, f > 0, des > 0 { p.health = min(Double(f) / Double(des) * 100, 100) }
                p.temperatureC = batteryTemperature(int("Temperature") ?? int("VirtualTemperature"))
                if let mv = int("Voltage"), mv > 0 { p.volts = Double(mv) / 1000 }
                if let a = int("InstantAmperage") ?? int("Amperage"), let mv = int("Voltage"), mv > 0 {
                    let w = Double(a) * Double(mv) / 1_000_000
                    if abs(w) < 500 { p.batteryWatts = w }
                }
                if let charger = b["ChargerData"] as? [String: Any], let reason = IOReg.number(charger["NotChargingReason"])?.intValue,
                   p.chargingOnHold == nil, p.onAC, !p.charging, !p.fullyCharged, reason != 0 {
                    p.chargingOnHold = true
                }
            }
            if let t = b["PowerTelemetryData"] as? [String: Any] {
                p.systemWatts = milliwatts(t["SystemLoad"]) ?? milliwatts(t["SystemPowerIn"])
                if p.onAC { p.adapterInWatts = milliwatts(t["SystemPowerIn"]) }
            }
        }
        return p
    }

    /// The numbers behind the watts spark. ~100 µs: four registry property reads.
    public func live() -> PowerLive {
        var l = PowerLive()
        let svc = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"))
        guard svc != 0 else { return l }
        defer { IOObjectRelease(svc) }
        if let t = IOReg.dict(svc, "PowerTelemetryData") {
            l.systemWatts = milliwatts(t["SystemLoad"]) ?? milliwatts(t["SystemPowerIn"])
            l.adapterInWatts = milliwatts(t["SystemPowerIn"])
        }
        if let a = IOReg.int(svc, "InstantAmperage") ?? IOReg.int(svc, "Amperage"), let mv = IOReg.int(svc, "Voltage"), mv > 0 {
            let w = Double(a) * Double(mv) / 1_000_000
            if abs(w) < 500 { l.batteryWatts = w }
        }
        if let cur = IOReg.int(svc, "CurrentCapacity"), let mx = IOReg.int(svc, "MaxCapacity"), mx > 0, mx <= 100 {
            l.percent = min(max(Int((Double(cur) / Double(mx) * 100).rounded()), 0), 100)
        }
        return l
    }

    private static func batterySource() -> [String: Any]? {
        guard let blob = IOPSCopyPowerSourcesInfo()?.takeRetainedValue(),
              let list = IOPSCopyPowerSourcesList(blob)?.takeRetainedValue() else { return nil }
        for i in 0..<CFArrayGetCount(list) {
            guard let raw = CFArrayGetValueAtIndex(list, i) else { continue }
            let source = unsafeBitCast(raw, to: CFTypeRef.self)
            guard let d = IOPSGetPowerSourceDescription(blob, source)?.takeUnretainedValue() as? [String: Any] else { continue }
            if (d["Type"] as? String) == "InternalBattery" { return d }
        }
        return nil
    }

    private static func adapter() -> AdapterInfo? {
        guard let d = IOPSCopyExternalPowerAdapterDetails()?.takeRetainedValue() as? [String: Any] else { return nil }
        var a = AdapterInfo()
        a.watts = IOReg.number(d["Watts"])?.intValue
        a.name = IOReg.text(d["Name"])
        a.manufacturer = IOReg.text(d["Manufacturer"])
        a.kind = IOReg.text(d["Description"])
        if let mv = IOReg.number(d["AdapterVoltage"])?.doubleValue, mv > 0 { a.volts = mv / 1000 }
        if let ma = IOReg.number(d["Current"])?.doubleValue, ma > 0 { a.amps = ma / 1000 }
        a.wireless = (d["IsWireless"] as? Bool) ?? false
        if a.watts == nil && a.name == nil && a.volts == nil { return nil }
        if let w = a.watts, w <= 0 { a.watts = nil }
        return a
    }

    /// Lines for --self-test.
    public func diagnostics() -> [String] {
        var lines: [String] = []
        if let d = PowerReader.batterySource() {
            lines.append("power: battery source keys: \(d.keys.sorted().joined(separator: ", "))")
        } else {
            lines.append("power: no internal battery")
        }
        if let d = IOPSCopyExternalPowerAdapterDetails()?.takeRetainedValue() as? [String: Any] {
            lines.append("power: adapter keys: \(d.keys.sorted().joined(separator: ", "))")
        } else {
            lines.append("power: no adapter details")
        }
        let svc = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"))
        if svc != 0 {
            let t = IOReg.dict(svc, "PowerTelemetryData")
            lines.append("power: AppleSmartBattery telemetry keys: \(t.map { $0.keys.sorted().joined(separator: ", ") } ?? "none")")
            IOObjectRelease(svc)
        }
        lines.append("power: low power mode \(ProcessInfo.processInfo.isLowPowerModeEnabled)")
        return lines
    }
}
