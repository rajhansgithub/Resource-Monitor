import XCTest
@testable import RMSensors

/// The arithmetic behind the sensors, tested without touching the machine.
final class PureMathTests: XCTestCase {
    // MARK: counters

    func testCounterDelta() {
        XCTAssertEqual(counterDelta(10, 5), 5)
        XCTAssertEqual(counterDelta(5, 5), 0)
        XCTAssertEqual(counterDelta(0, 0), 0)
        XCTAssertEqual(counterDelta(UInt64.max, UInt64.max - 7), 7)
    }

    func testCounterDeltaOnResetIsZeroNotHuge() {
        // An interface that went down and came back reports a smaller counter: that is 0 new bytes,
        // never 2^64 - something.
        XCTAssertEqual(counterDelta(100, 5_000_000_000), 0)
        XCTAssertEqual(counterDelta(0, 1), 0)
        XCTAssertEqual(counterDelta(3, UInt64.max), 0)
    }

    func testCounterDeltaAcross32BitBoundary() {
        // 64-bit counters keep counting past 4 GB; the delta stays exact.
        let before: UInt64 = 4_294_967_000
        let after: UInt64 = 4_294_968_000
        XCTAssertEqual(counterDelta(after, before), 1000)
    }

    func testPerSecond() {
        XCTAssertEqual(perSecond(1_000, overNs: 1_000_000_000), 1_000, accuracy: 1e-9)
        XCTAssertEqual(perSecond(500, overNs: 500_000_000), 1_000, accuracy: 1e-9)
        XCTAssertEqual(perSecond(1_000, overNs: 0), 0)
    }

    func testClampPercent() {
        XCTAssertEqual(clampPercent(-4), 0)
        XCTAssertEqual(clampPercent(104), 100)
        XCTAssertEqual(clampPercent(42.5), 42.5)
        XCTAssertEqual(clampPercent(Double.nan), 0)
    }

    func testFourCC() {
        XCTAssertEqual(fourCC("TC0P"), 0x5443_3050)
        XCTAssertEqual(fourCC("flt "), 0x666C_7420)
        XCTAssertEqual(fourCC("ui8 "), 0x7569_3820)
        XCTAssertEqual(fourCC("F0"), 0x4630_2020)  // short names are space padded
    }

    // MARK: cpu

    func testCPULoadFromDeltas() {
        let l = cpuLoad(user: 50, system: 25, idle: 25, nice: 0)
        XCTAssertEqual(l.total, 75, accuracy: 1e-9)
        XCTAssertEqual(l.user, 50, accuracy: 1e-9)
        XCTAssertEqual(l.system, 25, accuracy: 1e-9)
    }

    func testCPULoadCountsNiceAsUser() {
        let l = cpuLoad(user: 10, system: 10, idle: 70, nice: 10)
        XCTAssertEqual(l.total, 30, accuracy: 1e-9)
        XCTAssertEqual(l.user, 20, accuracy: 1e-9)
        XCTAssertEqual(l.system, 10, accuracy: 1e-9)
    }

    func testCPULoadWithNoTicksIsZero() {
        XCTAssertEqual(cpuLoad(user: 0, system: 0, idle: 0, nice: 0), CPULoad())
    }

    func testCPULoadSurvivesTickWraparound() {
        let old = CPUTicks(user: UInt32.max - 1, system: 0, idle: 0, nice: 0)
        let new = CPUTicks(user: 3, system: 0, idle: 5, nice: 0)  // user advanced by 5 across the wrap
        let l = cpuLoad(from: old, to: new)
        XCTAssertEqual(l.total, 50, accuracy: 1e-9)
        XCTAssertEqual(l.user, 50, accuracy: 1e-9)
    }

    func testCPUTopologyEfficiencyCoresComeFirst() {
        // M1 Pro: 8 performance (level 0) + 2 efficiency (level 1): cpu0, cpu1 are the E cores.
        let t = cpuTopology(levelCounts: [8, 2], isEfficiency: [false, true], logical: 10)
        XCTAssertEqual(t.performanceCores, 8)
        XCTAssertEqual(t.efficiencyCores, 2)
        XCTAssertEqual(t.performanceIndices, Array(2..<10))

        // M1: 4 + 4.
        let m1 = cpuTopology(levelCounts: [4, 4], isEfficiency: [false, true], logical: 8)
        XCTAssertEqual(m1.performanceIndices, [4, 5, 6, 7])
    }

    func testCPUTopologyWithoutEfficiencyLevel() {
        let t = cpuTopology(levelCounts: [6, 12], isEfficiency: [false, false], logical: 18)
        XCTAssertEqual(t.performanceCores, 18)
        XCTAssertEqual(t.efficiencyCores, 0)
        XCTAssertEqual(t.performanceIndices, Array(0..<18))
    }

    func testCPUTopologyMismatchKeepsCountsDropsIndices() {
        let t = cpuTopology(levelCounts: [8, 2], isEfficiency: [false, true], logical: 12)
        XCTAssertEqual(t.performanceCores, 8)
        XCTAssertEqual(t.efficiencyCores, 2)
        XCTAssertTrue(t.performanceIndices.isEmpty)
        XCTAssertEqual(cpuTopology(levelCounts: [], isEfficiency: [], logical: 4), CPUTopology())
    }

    // MARK: processes

    func testMachTicksToNs() {
        // Apple silicon: 125/3 ns per tick, so 24 MHz ticks.
        XCTAssertEqual(machTicksToNs(24_000_000, numer: 125, denom: 3), 1_000_000_000)
        XCTAssertEqual(machTicksToNs(3, numer: 125, denom: 3), 125)
        XCTAssertEqual(machTicksToNs(1, numer: 125, denom: 3), 41)  // truncated, not rounded
        // Intel: ticks are nanoseconds.
        XCTAssertEqual(machTicksToNs(123_456_789, numer: 1, denom: 1), 123_456_789)
        // A year of CPU time at 24 MHz does not overflow.
        let year: UInt64 = 31_536_000 * 24_000_000
        XCTAssertEqual(machTicksToNs(year, numer: 125, denom: 3), 31_536_000 * 1_000_000_000)
        // Garbage must not trap.
        _ = machTicksToNs(UInt64.max, numer: 125, denom: 3)
        XCTAssertEqual(machTicksToNs(77, numer: 125, denom: 0), 77)
    }

    func testProcessCPUPercentOfWholeMachine() {
        // One core's worth of CPU over one second on a 4-core machine is 25 %.
        XCTAssertEqual(processCPUPercent(deltaTicks: 1_000_000_000, numer: 1, denom: 1, wallNs: 1_000_000_000, cores: 4), 25, accuracy: 1e-9)
        // All 8 cores busy.
        XCTAssertEqual(processCPUPercent(deltaTicks: 8_000_000_000, numer: 1, denom: 1, wallNs: 1_000_000_000, cores: 8), 100, accuracy: 1e-9)
        // Same on Apple silicon ticks: 24e6 ticks = 1 s.
        XCTAssertEqual(processCPUPercent(deltaTicks: 24_000_000, numer: 125, denom: 3, wallNs: 1_000_000_000, cores: 4), 25, accuracy: 1e-9)
        // Half a second of CPU over two seconds on 2 cores.
        XCTAssertEqual(processCPUPercent(deltaTicks: 500_000_000, numer: 1, denom: 1, wallNs: 2_000_000_000, cores: 2), 12.5, accuracy: 1e-9)
    }

    func testProcessCPUPercentIsClampedAndSafe() {
        XCTAssertEqual(processCPUPercent(deltaTicks: 50_000_000_000, numer: 1, denom: 1, wallNs: 1_000_000_000, cores: 4), 100)
        XCTAssertEqual(processCPUPercent(deltaTicks: 1_000, numer: 1, denom: 1, wallNs: 0, cores: 4), 0)
        XCTAssertEqual(processCPUPercent(deltaTicks: 1_000, numer: 1, denom: 1, wallNs: 1_000, cores: 0), 0)
        XCTAssertEqual(processCPUPercent(deltaTicks: 0, numer: 125, denom: 3, wallNs: 1_000_000_000, cores: 8), 0)
    }

    func testTopIndices() {
        let values: [Double] = [3, 9, 1, 9, 7, 0, 5]
        XCTAssertEqual(topIndices(count: values.count, n: 3) { values[$0] }, [1, 3, 4])  // tie: earlier index first
        XCTAssertEqual(topIndices(count: values.count, n: 1) { values[$0] }, [1])
        XCTAssertEqual(topIndices(count: values.count, n: 20) { values[$0] }, [1, 3, 4, 6, 0, 2, 5])
        XCTAssertEqual(topIndices(count: values.count, n: 0) { values[$0] }, [])
        XCTAssertEqual(topIndices(count: 0, n: 3) { _ in 1 }, [])
    }

    func testTopIndicesFloorAndNaN() {
        let values: [Double] = [0, 4, .nan, 0, 2]
        XCTAssertEqual(topIndices(count: values.count, n: 5, above: 0) { values[$0] }, [1, 4])
        XCTAssertEqual(topIndices(count: values.count, n: 2) { values[$0] }, [1, 4])
    }

    // MARK: memory

    func testMemoryBreakdownMatchesActivityMonitor() {
        let page: UInt64 = 16_384
        let b = memoryBreakdown(
            internalPages: 1000, purgeablePages: 200, externalPages: 300,
            wiredPages: 100, compressorPages: 50, pageSize: page, total: 1_000_000 * page
        )
        XCTAssertEqual(b.app, 800 * page)           // internal - purgeable
        XCTAssertEqual(b.wired, 100 * page)
        XCTAssertEqual(b.compressed, 50 * page)
        XCTAssertEqual(b.used, 950 * page)          // app + wired + compressed
        XCTAssertEqual(b.cached, 500 * page)        // external + purgeable
    }

    func testMemoryBreakdownEdgeCases() {
        let page: UInt64 = 4096
        // More purgeable than internal never underflows.
        let b = memoryBreakdown(internalPages: 10, purgeablePages: 50, externalPages: 0, wiredPages: 0, compressorPages: 0, pageSize: page, total: 1 << 30)
        XCTAssertEqual(b.app, 0)
        // Used is capped at the installed memory.
        let c = memoryBreakdown(internalPages: 1000, purgeablePages: 0, externalPages: 0, wiredPages: 1000, compressorPages: 1000, pageSize: page, total: 100 * page)
        XCTAssertEqual(c.used, 100 * page)
    }

    func testMemoryPressureMapping() {
        XCTAssertEqual(memoryPressure(fromSysctl: 1), 0)
        XCTAssertEqual(memoryPressure(fromSysctl: 2), 1)
        XCTAssertEqual(memoryPressure(fromSysctl: 4), 2)
        XCTAssertEqual(memoryPressure(fromSysctl: nil), 0)
        XCTAssertEqual(memoryPressure(fromSysctl: 99), 0)
    }

    // MARK: disk

    func testDiskDelta() {
        let a = DiskCounters(readBytes: 100, writeBytes: 200, readTimeNs: 1_000, writeTimeNs: 2_000)
        let b = DiskCounters(readBytes: 150, writeBytes: 260, readTimeNs: 4_000, writeTimeNs: 2_500)
        let d = diskDelta(from: a, to: b)
        XCTAssertEqual(d.readBytes, 50)
        XCTAssertEqual(d.writeBytes, 60)
        XCTAssertEqual(d.busyNs, 3_500)
    }

    func testDiskDeltaOnCounterResetIsZero() {
        let a = DiskCounters(readBytes: 1_000_000, writeBytes: 1_000_000, readTimeNs: 1_000_000, writeTimeNs: 1_000_000)
        let b = DiskCounters(readBytes: 10, writeBytes: 20, readTimeNs: 30, writeTimeNs: 40)
        XCTAssertEqual(diskDelta(from: a, to: b), DiskDelta())
    }

    func testDiskActivePercent() {
        XCTAssertEqual(diskActivePercent(busyNs: 250_000_000, elapsedNs: 1_000_000_000), 25, accuracy: 1e-9)
        XCTAssertEqual(diskActivePercent(busyNs: 3_000_000_000, elapsedNs: 1_000_000_000), 100)  // overlapping requests
        XCTAssertEqual(diskActivePercent(busyNs: 1, elapsedNs: 0), 0)
    }

    // MARK: network

    func testPhysicalInterfaceFilter() {
        for name in ["en0", "en1", "en12", "en100"] {
            XCTAssertTrue(isPhysicalInterface(name), name)
        }
        for name in ["", "en", "en0x", "enp0s3", "utun0", "utun3", "ipsec0", "ppp0", "awdl0", "llw0", "bridge0", "bridge100",
                     "lo0", "gif0", "stf0", "anpi0", "anpi1", "ap1", "vmenet0", "vnic0", "pdp_ip0", "XHC0"] {
            XCTAssertFalse(isPhysicalInterface(name), name)
        }
    }

    // MARK: thermals

    func testSensorClassification() {
        XCTAssertEqual(classifyThermalSensor("PMU tdie1"), .cpu)
        XCTAssertEqual(classifyThermalSensor("PMU tdie12"), .cpu)
        XCTAssertEqual(classifyThermalSensor("pACC MTR Temp Sensor3"), .cpu)
        XCTAssertEqual(classifyThermalSensor("eACC MTR Temp Sensor0"), .cpu)
        XCTAssertEqual(classifyThermalSensor("GPU MTR Temp Sensor1"), .gpu)
        XCTAssertEqual(classifyThermalSensor("gas gauge battery"), .battery)
        XCTAssertEqual(classifyThermalSensor("PMU tdev3"), .other)
        XCTAssertEqual(classifyThermalSensor("NAND CH0 temp"), .other)
        XCTAssertEqual(classifyThermalSensor("SOC MTR Temp Sensor0"), .other)
        XCTAssertEqual(classifyThermalSensor(""), .other)
    }

    func testPlausibleTemperature() {
        XCTAssertTrue(isPlausibleTemperature(41.5))
        XCTAssertFalse(isPlausibleTemperature(0))
        XCTAssertFalse(isPlausibleTemperature(-3))
        XCTAssertFalse(isPlausibleTemperature(255))
        XCTAssertFalse(isPlausibleTemperature(.nan))
        XCTAssertFalse(isPlausibleTemperature(.infinity))
    }

    func testSMCDecoding() {
        func bytes(_ b: [UInt8]) -> [UInt8] { b + [UInt8](repeating: 0, count: 32 - b.count) }
        // sp78: signed 8.8 fixed point (Intel temperatures): 0x2E80 = 46.5
        XCTAssertEqual(decodeSMCValue(type: fourCC("sp78"), size: 2, bytes: bytes([0x2E, 0x80])) ?? -1, 46.5, accuracy: 1e-9)
        XCTAssertEqual(decodeSMCValue(type: fourCC("sp78"), size: 2, bytes: bytes([0xFF, 0x00])) ?? 0, -1, accuracy: 1e-9)
        // fpe2: unsigned 14.2 (Intel fan speed): 0x1F40 = 8000 / 4 = 2000 rpm
        XCTAssertEqual(decodeSMCValue(type: fourCC("fpe2"), size: 2, bytes: bytes([0x1F, 0x40])) ?? -1, 2000, accuracy: 1e-9)
        XCTAssertEqual(decodeSMCValue(type: fourCC("fpe2"), size: 2, bytes: bytes([0x1F, 0x41])) ?? -1, 2000.25, accuracy: 1e-9)
        // flt: little-endian IEEE float (Apple silicon)
        let f = Float(1234.5).bitPattern
        let fb: [UInt8] = [UInt8(f & 0xff), UInt8((f >> 8) & 0xff), UInt8((f >> 16) & 0xff), UInt8((f >> 24) & 0xff)]
        XCTAssertEqual(decodeSMCValue(type: fourCC("flt "), size: 4, bytes: bytes(fb)) ?? -1, 1234.5, accuracy: 1e-6)
        // integers
        XCTAssertEqual(decodeSMCValue(type: fourCC("ui8 "), size: 1, bytes: bytes([2])), 2)
        XCTAssertEqual(decodeSMCValue(type: fourCC("ui16"), size: 2, bytes: bytes([0x01, 0x02])), 258)
        XCTAssertEqual(decodeSMCValue(type: fourCC("ui32"), size: 4, bytes: bytes([0, 0, 0x01, 0x00])), 256)
        // unknown type, short data, NaN
        XCTAssertNil(decodeSMCValue(type: fourCC("{fds"), size: 16, bytes: bytes([1, 2, 3])))
        XCTAssertNil(decodeSMCValue(type: fourCC("flt "), size: 2, bytes: bytes([1, 2])))
        XCTAssertNil(decodeSMCValue(type: fourCC("ui8 "), size: 0, bytes: bytes([1])))
        let nan = Float.nan.bitPattern
        let nb: [UInt8] = [UInt8(nan & 0xff), UInt8((nan >> 8) & 0xff), UInt8((nan >> 16) & 0xff), UInt8((nan >> 24) & 0xff)]
        XCTAssertNil(decodeSMCValue(type: fourCC("flt "), size: 4, bytes: bytes(nb)))
    }

    // MARK: battery

    func testBatterySecondsLeft() {
        XCTAssertEqual(batterySecondsLeft(charging: false, onAC: false, minutesToEmpty: 90, minutesToFull: nil), 5400)
        XCTAssertNil(batterySecondsLeft(charging: false, onAC: false, minutesToEmpty: -1, minutesToFull: nil))  // still calculating
        XCTAssertEqual(batterySecondsLeft(charging: true, onAC: true, minutesToEmpty: nil, minutesToFull: 30), 1800)
        XCTAssertNil(batterySecondsLeft(charging: true, onAC: true, minutesToEmpty: nil, minutesToFull: -1))
        XCTAssertNil(batterySecondsLeft(charging: false, onAC: true, minutesToEmpty: 0, minutesToFull: 0))  // full on AC
    }

    func testBatteryHealthAndWatts() {
        XCTAssertEqual(batteryHealth(maxCapacity: 4500, designCapacity: 5000) ?? -1, 90, accuracy: 1e-9)
        XCTAssertEqual(batteryHealth(maxCapacity: 5200, designCapacity: 5000) ?? -1, 100, accuracy: 1e-9)  // capped
        XCTAssertNil(batteryHealth(maxCapacity: nil, designCapacity: 5000))
        XCTAssertNil(batteryHealth(maxCapacity: 4500, designCapacity: 0))
        XCTAssertEqual(batteryWatts(milliamps: -1500, millivolts: 12_000) ?? 0, -18, accuracy: 1e-9)
        XCTAssertEqual(batteryWatts(milliamps: 2000, millivolts: 12_500) ?? 0, 25, accuracy: 1e-9)
        XCTAssertNil(batteryWatts(milliamps: nil, millivolts: 12_000))
        XCTAssertNil(batteryWatts(milliamps: 1_000_000, millivolts: 12_000))  // absurd
    }

    // MARK: sysctl

    func testSysctlHelpers() {
        XCTAssertGreaterThan(Sys.int("hw.ncpu") ?? 0, 0)
        XCTAssertGreaterThan(Sys.int("hw.memsize") ?? 0, 1 << 28)
        XCTAssertNil(Sys.int("hw.this.does.not.exist"))
        XCTAssertFalse((Sys.string("kern.osversion") ?? "").isEmpty)
        XCTAssertNil(Sys.string("hw.this.does.not.exist"))
        var tv = timeval()
        XCTAssertTrue(Sys.read("kern.boottime", into: &tv))
        XCTAssertGreaterThan(tv.tv_sec, 0)

        // A resolved MIB reads the same value as the by-name call.
        var cpus: Int32 = 0
        let handle = SysctlHandle("hw.ncpu")
        XCTAssertNotNil(handle)
        XCTAssertTrue(handle?.read(into: &cpus) ?? false)
        XCTAssertEqual(Int64(cpus), Sys.int("hw.ncpu"))
        XCTAssertNil(SysctlHandle("hw.this.does.not.exist"))
        var swap = xsw_usage()
        XCTAssertTrue(SysctlHandle("vm.swapusage")?.read(into: &swap) ?? false)
    }

    func testCStringHelpers() {
        let buf: [CChar] = [72, 105, 0, 88, 88]
        XCTAssertEqual(cString(fromBuffer: buf), "Hi")
        XCTAssertEqual(cString(fromBuffer: buf, length: 1), "H")
        XCTAssertEqual(cString(fromBuffer: [], length: 5), "")
        let tuple: (CChar, CChar, CChar, CChar) = (111, 107, 0, 0)
        XCTAssertEqual(cString(fromTuple: tuple), "ok")
    }
}
