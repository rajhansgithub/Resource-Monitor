import Foundation
import Darwin

// Small shared helpers: clocks, counter math, sysctl, C-string handling. Everything here is
// internal to RMSensors; the pure functions are unit-tested in RMSensorsTests.

/// Monotonic nanoseconds that stand still while the Mac sleeps (the mach_absolute_time clock).
/// Every rate in the sensors is computed against this clock, never against the wall clock.
@inline(__always)
func monotonicNs() -> UInt64 {
    clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
}

/// Growth of a 64-bit counter since the previous reading. A counter that went backwards (interface
/// reset, driver reload, process restarted under the same pid) gives 0, never a huge number.
@inline(__always)
func counterDelta(_ new: UInt64, _ old: UInt64) -> UInt64 {
    new >= old ? new &- old : 0
}

/// Clamps to 0...100 and turns NaN into 0.
@inline(__always)
func clampPercent(_ v: Double) -> Double {
    if v.isNaN { return 0 }
    return min(max(v, 0), 100)
}

/// Bytes (or events) per second from a delta and an interval in nanoseconds. 0 for an empty interval.
@inline(__always)
func perSecond(_ delta: UInt64, overNs ns: UInt64) -> Double {
    guard ns > 0 else { return 0 }
    return Double(delta) * 1e9 / Double(ns)
}

/// Mach absolute time ticks to nanoseconds (Apple silicon: 125/3, Intel: 1/1). Wrapping arithmetic,
/// so a corrupt counter can never trap.
func machTicksToNs(_ ticks: UInt64, numer: UInt32, denom: UInt32) -> UInt64 {
    guard denom > 0 else { return ticks }
    let n = UInt64(numer), d = UInt64(denom)
    return (ticks / d) &* n &+ ((ticks % d) &* n) / d
}

struct MachTimebase {
    let numer: UInt32
    let denom: UInt32
    static let current: MachTimebase = {
        var tb = mach_timebase_info_data_t()
        mach_timebase_info(&tb)
        return MachTimebase(numer: tb.numer == 0 ? 1 : tb.numer, denom: tb.denom == 0 ? 1 : tb.denom)
    }()
}

enum MachHost {
    /// mach_host_self() adds a port reference on every call: ask once.
    static let host: mach_port_t = mach_host_self()
}

/// A fixed-size C `char name[N]` (imported into Swift as a tuple) as a String.
func cString<T>(fromTuple t: T) -> String {
    withUnsafeBytes(of: t) { raw in
        String(decoding: raw.prefix(while: { $0 != 0 }), as: UTF8.self)
    }
}

/// A NUL-terminated CChar buffer as a String (at most `length` bytes).
func cString(fromBuffer buf: [CChar], length: Int = Int.max) -> String {
    let limit = min(max(length, 0), buf.count)
    var end = 0
    while end < limit && buf[end] != 0 { end += 1 }
    return String(decoding: buf[0..<end].lazy.map { UInt8(bitPattern: $0) }, as: UTF8.self)
}

/// Four characters packed big-endian, the way SMC keys and types are written ("TC0P", "flt ").
func fourCC(_ s: String) -> UInt32 {
    var v: UInt32 = 0
    var n = 0
    for b in s.utf8 {
        if n == 4 { break }
        v = (v << 8) | UInt32(b)
        n += 1
    }
    while n < 4 { v = (v << 8) | 0x20; n += 1 }
    return v
}

enum Sys {
    /// Integer sysctl (4 or 8 bytes wide), nil when the name does not exist.
    static func int(_ name: String) -> Int64? {
        var value: UInt64 = 0
        var size = MemoryLayout<UInt64>.size
        guard sysctlbyname(name, &value, &size, nil, 0) == 0 else { return nil }
        if size == 4 { return Int64(Int32(truncatingIfNeeded: value)) }
        return Int64(truncatingIfNeeded: value)
    }

    /// String sysctl, nil when the name does not exist or is empty.
    static func string(_ name: String) -> String? {
        var size = 0
        guard sysctlbyname(name, nil, &size, nil, 0) == 0, size > 0 else { return nil }
        var buf = [CChar](repeating: 0, count: size + 1)
        guard sysctlbyname(name, &buf, &size, nil, 0) == 0 else { return nil }
        let s = cString(fromBuffer: buf)
        return s.isEmpty ? nil : s
    }

    /// Struct sysctl read straight into `value`. False when the name is missing or the size differs.
    static func read<T>(_ name: String, into value: inout T) -> Bool {
        var size = MemoryLayout<T>.size
        guard sysctlbyname(name, &value, &size, nil, 0) == 0 else { return false }
        return size == MemoryLayout<T>.size
    }
}

/// A sysctl resolved to its numeric MIB once, so reading it every sample is one syscall, not two.
final class SysctlHandle {
    private var mib: [Int32]

    init?(_ name: String) {
        var resolved = [Int32](repeating: 0, count: 12)
        var length = resolved.count
        guard sysctlnametomib(name, &resolved, &length) == 0, length > 0 else { return nil }
        mib = Array(resolved[0..<length])
    }

    /// Reads the value straight into `value`. False when the call fails or the size differs.
    func read<T>(into value: inout T) -> Bool {
        var size = MemoryLayout<T>.size
        let count = u_int(mib.count)
        guard sysctl(&mib, count, &value, &size, nil, 0) == 0 else { return false }
        return size == MemoryLayout<T>.size
    }
}

// MARK: - CFDictionary readers (no Swift bridging on the sampling path)

enum CF {
    /// The dictionary behind a registry property, or nil when it is something else.
    static func dictionary(_ obj: CFTypeRef) -> CFDictionary? {
        guard CFGetTypeID(obj) == CFDictionaryGetTypeID() else { return nil }
        return unsafeBitCast(obj, to: CFDictionary.self)
    }

    static func number(_ dict: CFDictionary, _ key: CFString) -> CFNumber? {
        guard let raw = CFDictionaryGetValue(dict, Unmanaged.passUnretained(key).toOpaque()) else { return nil }
        let obj = unsafeBitCast(raw, to: CFTypeRef.self)
        guard CFGetTypeID(obj) == CFNumberGetTypeID() else { return nil }
        return unsafeBitCast(raw, to: CFNumber.self)
    }

    static func double(_ dict: CFDictionary, _ key: CFString) -> Double? {
        guard let n = number(dict, key) else { return nil }
        var v: Double = 0
        guard CFNumberGetValue(n, .doubleType, &v) else { return nil }
        return v
    }

    /// 64-bit counters: exact, negative values read as 0.
    static func uint64(_ dict: CFDictionary, _ key: CFString) -> UInt64? {
        guard let n = number(dict, key) else { return nil }
        var v: Int64 = 0
        guard CFNumberGetValue(n, .sInt64Type, &v) else { return nil }
        return v < 0 ? 0 : UInt64(v)
    }
}
