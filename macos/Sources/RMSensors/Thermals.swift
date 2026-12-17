import Foundation
import CDarwin

// Temperatures and fans.
//   Apple silicon: the HID temperature sensors (IOHIDEventSystemClient, usage page 0xff00 / usage 5),
//                  classified by product name; SMC keys only as a fallback.
//   Intel:         AppleSMC keys TC0P/TC0D/... (CPU), TG0P/TG0D (GPU), TB0T (battery).
//   Fans (both):   FNum, F<n>Ac / Mn / Mx from the SMC; fpe2 on Intel, flt on Apple silicon.
// Both private paths can be missing (virtual machines, future macOS): every failure ends in nil.

enum SensorKind: Equatable {
    case cpu, gpu, battery, other
}

/// Pure: which reading a HID temperature sensor feeds, from its product name.
///   "PMU tdie1" (SoC die), "pACC MTR Temp Sensor0" / "eACC MTR ..." (CPU clusters) -> CPU
///   "GPU MTR Temp Sensor1"                                                      -> GPU
///   "gas gauge battery"                                                         -> battery
/// Everything else (NAND, PMU tdev, SOC, ANE, ISP ...) is ignored.
func classifyThermalSensor(_ name: String) -> SensorKind {
    if name.hasPrefix("pACC MTR Temp") || name.hasPrefix("eACC MTR Temp") { return .cpu }
    if name.hasPrefix("PMU tdie") || name.hasPrefix("PMU2 tdie") { return .cpu }
    if name.hasPrefix("GPU MTR Temp") { return .gpu }
    let lower = name.lowercased()
    if lower.contains("gas gauge") || lower.hasSuffix("battery") { return .battery }
    return .other
}

/// Pure: sensors report garbage (0, NaN, 255) while waking up; real readings sit in this window.
func isPlausibleTemperature(_ v: Double) -> Bool {
    v.isFinite && v > 5 && v < 125
}

enum SMCType {
    static let ui8 = fourCC("ui8 ")
    static let ui16 = fourCC("ui16")
    static let ui32 = fourCC("ui32")
    static let flt = fourCC("flt ")
}

/// Pure: SMC value bytes to a number. Handles ui8/ui16/ui32, flt (little-endian float, Apple silicon),
/// and the fixed-point families "spXY" (signed) and "fpXY" (unsigned) where Y is the number of
/// fractional bits in hex: sp78 (temperatures on Intel), fpe2 (fan speed on Intel).
func decodeSMCValue(type: UInt32, size: Int, bytes: [UInt8]) -> Double? {
    guard size > 0, bytes.count >= size else { return nil }
    switch type {
    case SMCType.ui8:
        return Double(bytes[0])
    case SMCType.ui16:
        guard size >= 2 else { return nil }
        let v16 = (UInt16(bytes[0]) << 8) | UInt16(bytes[1])
        return Double(v16)
    case SMCType.ui32:
        guard size >= 4 else { return nil }
        var v: UInt32 = 0
        for i in 0..<4 { v = (v << 8) | UInt32(bytes[i]) }  // big-endian
        return Double(v)
    case SMCType.flt:
        guard size >= 4 else { return nil }
        var bits: UInt32 = 0
        for i in stride(from: 3, through: 0, by: -1) { bits = (bits << 8) | UInt32(bytes[i]) }  // little-endian
        let f = Float(bitPattern: bits)
        return f.isFinite ? Double(f) : nil
    default:
        break
    }
    let c0 = UInt8((type >> 24) & 0xff)
    let c1 = UInt8((type >> 16) & 0xff)
    let c3 = UInt8(type & 0xff)
    guard c1 == 0x70, c0 == 0x73 || c0 == 0x66, size >= 2 else { return nil }  // 'p' after 's' or 'f'
    let fraction: Int
    switch c3 {
    case 0x30...0x39: fraction = Int(c3) - 0x30
    case 0x61...0x66: fraction = Int(c3) - 0x61 + 10
    default: return nil
    }
    let raw = (UInt16(bytes[0]) << 8) | UInt16(bytes[1])
    let scale = Double(1 << fraction)
    return c0 == 0x73 ? Double(Int16(bitPattern: raw)) / scale : Double(raw) / scale
}

final class ThermalSampler {
    private struct Fan {
        let index: Int
        let actual: UInt32
        let minRPM: Double?
        let maxRPM: Double?
    }

    private static let intelCPUKeys = ["TC0P", "TC0D", "TC0E", "TC0F"].map(fourCC)
    private static let intelGPUKeys = ["TG0P", "TG0D"].map(fourCC)
    private static let intelBatteryKey = fourCC("TB0T")
    // Apple silicon SMC temperature keys (M1 ... M4), tried only when the HID sensors gave nothing.
    private static let siliconCPUKeys = ["Tp01", "Tp05", "Tp09", "Tp0D", "Tp0H", "Tp0L", "Tp0P", "Tp0T", "Tp0X", "Tp0b", "Tp0f", "Tp0j",
                                         "Te05", "Te09", "Te0L", "Te0P", "Te0S"].map(fourCC)
    private static let siliconGPUKeys = ["Tg05", "Tg0D", "Tg0L", "Tg0T", "Tg0f", "Tg0j"].map(fourCC)

    private let appleSilicon: Bool

    // HID sensors.
    private var hidScanned = false
    private var hidAvailable = false
    private var hidLastScanNs: UInt64 = 0
    private var hidNames: [String] = []
    private var hidKinds: [SensorKind] = []
    private var hidValues = [Double](repeating: 0, count: 128)

    // SMC.
    private var smcTried = false
    private var smcOpen = false
    private var absent = Set<UInt32>()
    private var smcBytes = [UInt8](repeating: 0, count: 32)
    private var fansDiscovered = false
    private var fans: [Fan] = []

    init(appleSilicon: Bool) {
        self.appleSilicon = appleSilicon
    }

    deinit {
        if smcOpen { rm_smc_close() }
    }

    func sample(into t: inout Thermals, nowNs: UInt64) {
        var cpu: Double? = nil
        var gpu: Double? = nil
        var battery: Double? = nil

        if appleSilicon { readHID(cpu: &cpu, gpu: &gpu, battery: &battery, nowNs: nowNs) }

        openSMCIfNeeded()
        if smcOpen {
            if !appleSilicon {
                cpu = maxSMC(ThermalSampler.intelCPUKeys)
                gpu = maxSMC(ThermalSampler.intelGPUKeys)
                battery = smcTemperature(ThermalSampler.intelBatteryKey)
            } else {
                if cpu == nil { cpu = maxSMC(ThermalSampler.siliconCPUKeys) }
                if gpu == nil { gpu = maxSMC(ThermalSampler.siliconGPUKeys) }
            }
            if !fansDiscovered { discoverFans() }
            for fan in fans {
                guard let rpm = smcValue(fan.actual), rpm >= 0, rpm < 30_000 else { continue }
                t.fans.append(FanInfo(index: fan.index, rpm: rpm, minRPM: fan.minRPM, maxRPM: fan.maxRPM))
            }
        }

        t.cpu = cpu
        t.gpu = gpu
        t.battery = battery
        if !appleSilicon {
            let limit = rm_cpu_speed_limit()
            t.cpuSpeedLimit = (limit >= 0 && limit <= 100) ? Double(limit) : nil
        }
    }

    /// Lines for `--self-test`: every HID sensor with its classification and current value.
    func diagnostics() -> [String] {
        var lines: [String] = []
        if appleSilicon {
            if !hidScanned { rescanHID(nowNs: monotonicNs()) }
            if !hidAvailable {
                lines.append("thermal: IOHIDEventSystem symbols not available")
            } else {
                let cap = Int32(hidValues.count)
                let n = Int(rm_hid_values(&hidValues, cap))
                lines.append("thermal: \(hidNames.count) HID temperature service(s)")
                for i in 0..<min(hidNames.count, max(n, 0)) {
                    lines.append("thermal:   \(hidNames[i]) [\(hidKinds[i])] = \(hidValues[i])")
                }
            }
        }
        openSMCIfNeeded()
        if smcOpen {
            if !fansDiscovered { discoverFans() }
            lines.append("thermal: AppleSMC open, \(fans.count) fan(s)")
        } else {
            lines.append("thermal: AppleSMC not available")
        }
        return lines
    }

    // MARK: - HID

    private func readHID(cpu: inout Double?, gpu: inout Double?, battery: inout Double?, nowNs: UInt64) {
        if !hidScanned || (hidNames.isEmpty && nowNs &- hidLastScanNs > 60_000_000_000) {
            rescanHID(nowNs: nowNs)
        }
        guard hidAvailable, !hidNames.isEmpty else { return }
        let cap = Int32(hidValues.count)
        let n = Int(rm_hid_values(&hidValues, cap))
        guard n > 0 else { return }
        for i in 0..<min(n, hidKinds.count) {
            let v = hidValues[i]
            guard isPlausibleTemperature(v) else { continue }
            switch hidKinds[i] {
            case .cpu: cpu = max(cpu ?? v, v)
            case .gpu: gpu = max(gpu ?? v, v)
            case .battery: battery = max(battery ?? v, v)
            case .other: break
            }
        }
    }

    private func rescanHID(nowNs: UInt64) {
        hidScanned = true
        hidLastScanNs = nowNs
        let n = Int(rm_hid_rescan())
        guard n >= 0 else {
            hidAvailable = false
            hidNames = []
            hidKinds = []
            return
        }
        hidAvailable = true
        var names: [String] = []
        names.reserveCapacity(n)
        for i in 0..<n { names.append(String(cString: rm_hid_name(Int32(i)))) }
        hidNames = names
        hidKinds = names.map(classifyThermalSensor)
        if hidValues.count < n { hidValues = [Double](repeating: 0, count: n) }
    }

    // MARK: - SMC

    private func openSMCIfNeeded() {
        guard !smcTried else { return }
        smcTried = true
        smcOpen = rm_smc_open() == 0
    }

    /// Reads one SMC key; nil when the key does not exist (remembered) or the read failed.
    private func smcValue(_ key: UInt32) -> Double? {
        if absent.contains(key) { return nil }
        var type: UInt32 = 0
        var size: UInt32 = 0
        let rc = rm_smc_read(key, &type, &size, &smcBytes)
        if rc != 0 {
            if rc == -3 || rc == -4 { absent.insert(key) }
            return nil
        }
        return decodeSMCValue(type: type, size: Int(size), bytes: smcBytes)
    }

    private func smcTemperature(_ key: UInt32) -> Double? {
        guard let v = smcValue(key), isPlausibleTemperature(v) else { return nil }
        return v
    }

    private func maxSMC(_ keys: [UInt32]) -> Double? {
        var best: Double? = nil
        for key in keys {
            if let v = smcTemperature(key) { best = max(best ?? v, v) }
        }
        return best
    }

    private func discoverFans() {
        fansDiscovered = true
        guard let count = smcValue(fourCC("FNum")), count >= 1, count <= 8 else { return }
        for i in 0..<Int(count) {
            let actual = fourCC("F\(i)Ac")
            guard smcValue(actual) != nil else { continue }
            fans.append(Fan(
                index: i,
                actual: actual,
                minRPM: smcValue(fourCC("F\(i)Mn")),
                maxRPM: smcValue(fourCC("F\(i)Mx"))
            ))
        }
    }
}
