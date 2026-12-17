import XCTest
@testable import RMSensors

/// The sampler against the real machine (CI: a Mac VM, so GPU / thermals / battery may be nil).
final class SamplerTests: XCTestCase {
    private func fullOptions() -> SampleOptions {
        var o = SampleOptions()
        o.processes = true
        o.allProcesses = true
        o.interfaces = true
        o.thermals = true
        o.topN = 5
        return o
    }

    func testSampleRuns() {
        let s = SystemSampler()
        _ = s.sample(SampleOptions())
        let b = s.sample(SampleOptions())
        XCTAssertGreaterThan(b.uptime, 0)
    }

    func testMachineInfo() {
        let m = SystemSampler().machine
        XCTAssertFalse(m.model.isEmpty)
        XCTAssertGreaterThan(m.logicalCores, 0)
        XCTAssertGreaterThan(m.physicalCores, 0)
        XCTAssertLessThanOrEqual(m.physicalCores, m.logicalCores)
        XCTAssertGreaterThan(m.memoryTotal, 1 << 28)
        XCTAssertTrue(m.osVersion.hasPrefix("macOS "), m.osVersion)
        if m.appleSilicon {
            // A VM may not publish its performance levels (both 0); when it does they add up.
            if m.performanceCores + m.efficiencyCores > 0 {
                XCTAssertEqual(m.performanceCores + m.efficiencyCores, m.logicalCores)
            }
        } else {
            XCTAssertEqual(m.performanceCores, 0)
        }
    }

    func testElapsedAndTime() {
        let s = SystemSampler()
        let a = s.sample(SampleOptions())
        XCTAssertEqual(a.elapsed, 0)
        Thread.sleep(forTimeInterval: 0.2)
        let b = s.sample(SampleOptions())
        XCTAssertGreaterThanOrEqual(b.elapsed, 0.19)
        XCTAssertLessThan(b.elapsed, 5)
        XCTAssertGreaterThan(b.time, a.time)
    }

    func testReadingsAreInRange() {
        let s = SystemSampler()
        _ = s.sample(fullOptions())
        Thread.sleep(forTimeInterval: 0.5)
        let snap = s.sample(fullOptions())

        // CPU
        XCTAssertGreaterThanOrEqual(snap.cpu.total, 0)
        XCTAssertLessThanOrEqual(snap.cpu.total, 100)
        XCTAssertLessThanOrEqual(snap.cpu.user + snap.cpu.system, 100.5)
        XCTAssertEqual(snap.cpu.perCore.count, s.machine.logicalCores)
        for v in snap.cpu.perCore {
            XCTAssertGreaterThanOrEqual(v, 0)
            XCTAssertLessThanOrEqual(v, 100)
        }
        XCTAssertGreaterThanOrEqual(snap.cpu.load.0, 0)

        // Memory
        let m = snap.memory
        XCTAssertEqual(m.total, s.machine.memoryTotal)
        XCTAssertGreaterThan(m.used, 0)
        XCTAssertLessThanOrEqual(m.used, m.total)
        XCTAssertGreaterThan(m.wired, 0)
        if m.swapTotal > 0 { XCTAssertLessThanOrEqual(m.swapUsed, m.swapTotal) }
        XCTAssertTrue((0...2).contains(m.pressure))
        XCTAssertGreaterThan(m.percent, 0)
        XCTAssertLessThanOrEqual(m.percent, 100)

        // GPU (nil is fine on a VM)
        if let g = snap.gpu {
            XCTAssertFalse(g.name.isEmpty)
            XCTAssertGreaterThanOrEqual(g.utilization, 0)
            XCTAssertLessThanOrEqual(g.utilization, 100)
        }

        // Disk
        XCTAssertGreaterThanOrEqual(snap.disk.readBps, 0)
        XCTAssertGreaterThanOrEqual(snap.disk.writeBps, 0)
        if let a = snap.disk.active {
            XCTAssertGreaterThanOrEqual(a, 0)
            XCTAssertLessThanOrEqual(a, 100)
        }
        XCTAssertNotNil(snap.bootVolume)
        if let v = snap.bootVolume {
            XCTAssertGreaterThan(v.total, 0)
            XCTAssertLessThanOrEqual(v.available, v.total)
            XCTAssertFalse(v.name.isEmpty)
        }

        // Network: counters are unsigned, rates must be finite and not negative.
        XCTAssertGreaterThanOrEqual(snap.net.upBps, 0)
        XCTAssertGreaterThanOrEqual(snap.net.downBps, 0)
        XCTAssertTrue(snap.net.upBps.isFinite && snap.net.downBps.isFinite)
        XCTAssertLessThan(snap.net.sentDelta, 1 << 40)
        XCTAssertLessThan(snap.net.recvDelta, 1 << 40)
        for i in snap.interfaces {
            XCTAssertTrue(isPhysicalInterface(i.bsdName), i.bsdName)
            XCTAssertGreaterThanOrEqual(i.upBps, 0)
            XCTAssertGreaterThanOrEqual(i.downBps, 0)
        }

        // Thermals
        XCTAssertTrue((0...3).contains(snap.thermals.state))
        for t in [snap.thermals.cpu, snap.thermals.gpu, snap.thermals.battery] {
            if let t = t { XCTAssertTrue(t > 0 && t < 150, "\(t)") }
        }
        for f in snap.thermals.fans { XCTAssertTrue(f.rpm >= 0 && f.rpm < 30_000) }
        if let limit = snap.thermals.cpuSpeedLimit { XCTAssertTrue((0...100).contains(limit)) }

        // Battery (nil on desktops and VMs)
        if let b = snap.battery { XCTAssertTrue((0...100).contains(b.percent)) }

        XCTAssertGreaterThan(snap.uptime, 0)
    }

    func testNothingCostlyUnlessAsked() {
        let s = SystemSampler()
        var o = SampleOptions()
        o.thermals = false
        o.processes = false
        o.allProcesses = false
        o.interfaces = false
        _ = s.sample(o)
        let snap = s.sample(o)
        XCTAssertTrue(snap.processes.isEmpty)
        XCTAssertTrue(snap.topCPU.isEmpty)
        XCTAssertTrue(snap.topMemory.isEmpty)
        XCTAssertTrue(snap.topIO.isEmpty)
        XCTAssertEqual(snap.processCount, 0)
        XCTAssertTrue(snap.interfaces.isEmpty)
        XCTAssertNil(snap.thermals.cpu)
        XCTAssertNil(snap.thermals.gpu)
        XCTAssertTrue(snap.thermals.fans.isEmpty)
    }

    func testProcessLists() {
        let s = SystemSampler()
        var o = SampleOptions()
        o.processes = true
        o.topN = 4
        _ = s.sample(o)
        Thread.sleep(forTimeInterval: 0.3)
        let snap = s.sample(o)

        XCTAssertGreaterThan(snap.processCount, 10)
        XCTAssertTrue(snap.processes.isEmpty, "allProcesses was not asked for")
        XCTAssertFalse(snap.topMemory.isEmpty)
        XCTAssertLessThanOrEqual(snap.topCPU.count, 4)
        XCTAssertLessThanOrEqual(snap.topMemory.count, 4)
        XCTAssertLessThanOrEqual(snap.topIO.count, 4)
        for (a, b) in zip(snap.topCPU, snap.topCPU.dropFirst()) { XCTAssertGreaterThanOrEqual(a.cpu, b.cpu) }
        for (a, b) in zip(snap.topMemory, snap.topMemory.dropFirst()) { XCTAssertGreaterThanOrEqual(a.mem, b.mem) }
        for (a, b) in zip(snap.topIO, snap.topIO.dropFirst()) { XCTAssertGreaterThanOrEqual(a.ioBps, b.ioBps) }
        for p in snap.topCPU + snap.topMemory + snap.topIO {
            XCTAssertFalse(p.name.isEmpty)
            XCTAssertGreaterThan(p.pid, 0)
            XCTAssertGreaterThanOrEqual(p.cpu, 0)
            XCTAssertLessThanOrEqual(p.cpu, 100)
            XCTAssertGreaterThanOrEqual(p.ioBps, 0)
        }
    }

    func testAllProcessesIncludesThisProcess() {
        let s = SystemSampler()
        var o = SampleOptions()
        o.allProcesses = true
        _ = s.sample(o)
        let snap = s.sample(o)
        let me = ProcessInfo.processInfo.processIdentifier
        let mine = snap.processes.first { $0.pid == me }
        XCTAssertNotNil(mine, "this test process is not in the list")
        XCTAssertGreaterThan(mine?.mem ?? 0, 1_000_000)
        XCTAssertGreaterThan(mine?.threads ?? 0, 0)
        XCTAssertGreaterThan(snap.threadCount, 0)
        XCTAssertLessThanOrEqual(snap.processes.count, snap.processCount)
        // Busiest first.
        for (a, b) in zip(snap.processes, snap.processes.dropFirst()) { XCTAssertGreaterThanOrEqual(a.cpu, b.cpu) }
    }

    func testProcessCPUSeesABusyLoop() {
        let s = SystemSampler()
        var o = SampleOptions()
        o.allProcesses = true
        _ = s.sample(o)
        let end = Date().addingTimeInterval(0.6)
        var x: UInt64 = 1
        while Date() < end {
            for _ in 0..<10_000 { x = x &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407 }
        }
        XCTAssertNotEqual(x, 0)
        let snap = s.sample(o)
        let me = ProcessInfo.processInfo.processIdentifier
        let mine = snap.processes.first { $0.pid == me }
        // One thread spinning is 1/cores of the machine; allow generous slack for a loaded runner.
        let expected = 100.0 / Double(max(s.machine.logicalCores, 1))
        XCTAssertGreaterThan(mine?.cpu ?? 0, expected * 0.3)
        XCTAssertLessThanOrEqual(mine?.cpu ?? 0, 100)
    }

    func testRepeatedSamplingDoesNotLeakPorts() {
        let s = SystemSampler()
        let o = fullOptions()
        for _ in 0..<3 { _ = s.sample(o) }  // lets every lazily opened connection settle
        let before = machPortCount()
        for _ in 0..<60 { _ = s.sample(o) }
        let after = machPortCount()
        XCTAssertGreaterThan(before, 0)
        XCTAssertLessThanOrEqual(after, before + 6, "mach ports grew from \(before) to \(after) over 60 samples")
    }

    // MARK: helpers

    /// Number of mach port names this process holds; a growing number means a leaked IOKit object.
    private func machPortCount() -> Int {
        var names: mach_port_name_array_t? = nil
        var namesCount: mach_msg_type_number_t = 0
        var types: mach_port_type_array_t? = nil
        var typesCount: mach_msg_type_number_t = 0
        let kr = mach_port_names(mach_task_self_, &names, &namesCount, &types, &typesCount)
        guard kr == KERN_SUCCESS else { return -1 }
        if let n = names {
            _ = vm_deallocate(mach_task_self_, vm_address_t(UInt(bitPattern: n)), vm_size_t(namesCount) * vm_size_t(MemoryLayout<mach_port_name_t>.stride))
        }
        if let t = types {
            _ = vm_deallocate(mach_task_self_, vm_address_t(UInt(bitPattern: t)), vm_size_t(typesCount) * vm_size_t(MemoryLayout<mach_port_type_t>.stride))
        }
        return Int(namesCount)
    }
}
