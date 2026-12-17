import AppKit
import Foundation
import RMCore
import RMSensors

/// The `--self-test` section for the device pages: what each reader found on this Mac, why something
/// is missing, the Full speed verdicts, and what every read costs (µs per call).
enum DeviceSelfTest {
    private static func gb(_ b: UInt64) -> String { DevFmt.capacity(b) }
    private static func us(_ v: Double) -> String { String(format: "%.0f us", v) }
    /// "-" for nil.
    private static func o<T>(_ v: T?) -> String {
        guard let v = v else { return "-" }
        return "\(v)"
    }

    static func run(warn: (String) -> Void) {
        _ = NSApplication.shared
        let r = DeviceReaders()
        print("\n== devices")

        // Drives
        let drives = DeviceReaders.timed { r.drives.read() }
        print("drives       \(drives.value.count) found, read \(us(drives.micros))")
        for d in drives.value {
            print("  \(d.id)  '\(d.name)'  \(d.interconnect) \(d.isInternal ? "internal" : "external")  \(gb(d.capacity))  ssd=\(d.solidState.map { "\($0)" } ?? "?")  rev=\(d.revision ?? "-")")
            if let n = d.nvme {
                let temp = n.temperatureC.map { String(format: "%.0f C", $0) } ?? "-"
                print("    nvme: temp \(temp), used \(n.percentUsed)%, spare \(n.availableSpare)%/\(n.spareThreshold)%, read \(DevFmt.decimal(n.bytesRead)), written \(DevFmt.decimal(n.bytesWritten)), \(Int(n.powerOnHours)) h, warning \(n.criticalWarning), media errors \(Int(n.mediaErrors))")
            }
            if let s = d.smartStatus { print("    smart: \(s)") }
            if let u = d.usb {
                let bcd = u.bcdUSB.map { String(format: "0x%04x", $0) } ?? "-"
                print("    usb: bcd \(bcd), link \(u.linkBps.map(DevFmt.bitrate) ?? "-"), product '\(u.product ?? "-")'")
            }
            for v in d.volumes {
                print("    volume '\(v.name)' \(v.mountPoint) \(v.bsdName) \(v.format ?? "?") \(gb(v.available)) free of \(gb(v.total))\(v.isBoot ? " (boot)" : "")")
            }
            if let h = d.healthNote { print("    health: \(h)") }
        }
        for n in r.drives.notes { print("  note: \(n)") }
        let io1 = DeviceReaders.timed { r.drives.sampleIO() }
        usleep(200_000)
        let io2 = DeviceReaders.timed { r.drives.sampleIO() }
        print("  per-drive io sample \(us(io1.micros)) first, \(us(io2.micros)) next: " +
              io2.value.sorted { $0.key < $1.key }.map { "\($0.key) r \(Fmt.rate($0.value.read)) w \(Fmt.rate($0.value.write))" }.joined(separator: ", "))
        if drives.value.isEmpty { warn("devices: no physical drive found") }

        // Displays
        let displays = DeviceReaders.timed { r.displays.read() }
        print("displays     \(displays.value.count) found, read \(us(displays.micros))")
        let extrasT = DeviceReaders.timed { MainActor.assumeIsolated { DeviceStore.screenExtras() } }
        var screens: [ScreenFacts] = []
        for d in displays.value {
            let e = extrasT.value[d.id]
            let s = ScreenFacts(info: d, extras: e)
            screens.append(s)
            let mode = d.current.map { "\($0.width)x\($0.height) (\($0.pixelWidth)x\($0.pixelHeight) px) @ \($0.refresh) Hz" } ?? "no mode"
            print("  \(d.id) '\(s.name)' \(d.builtIn ? "built-in" : "external")\(d.main ? " main" : "")  \(mode)")
            print("    rates here \(d.ratesHere), best any \(o(d.bestHzAny)), native \(d.nativeWidth ?? 0)x\(d.nativeHeight ?? 0), product '\(d.productName ?? "-")', link \(d.transport ?? "-"), panel max \(o(d.panelMaxHz))")
            if let e = e {
                print(String(format: "    screen: scale %.0f, EDR now %.2f max %.2f ref %.2f, %ld fps, interval %.4f-%.4f s, %@", e.scale, e.edrNow, e.edrMax, e.edrReference,
                             e.maxFPS, e.minInterval, e.maxInterval, e.colorSpace ?? "-"))
            }
            print("    now \(o(s.currentHz)) Hz, best \(o(s.bestHz)) Hz, hdr \(s.hdr), variable \(e?.variable ?? false)")
        }
        print("  NSScreen extras \(us(extrasT.micros))")
        for n in r.displays.notes { print("  note: \(n)") }
        if displays.value.isEmpty { warn("devices: no display found") }

        // Power
        let power = DeviceReaders.timed { r.power.read() }
        let p = power.value
        print("power        read \(us(power.micros)); battery \(p.hasBattery), \(p.percent.map { "\($0)%" } ?? "-"), charging \(p.charging), on AC \(p.onAC), full \(p.fullyCharged)")
        if p.hasBattery {
            print("  cycles \(o(p.cycleCount)) of \(o(p.designCycles)), health \(p.health.map { String(format: "%.1f%%", $0) } ?? "-") '\(p.healthWord ?? "-")' condition '\(p.condition ?? "-")', \(o(p.fullChargeCapacity)) of \(o(p.designCapacity)) mAh, temp \(p.temperatureC.map { String(format: "%.1f C", $0) } ?? "-"), on hold \(o(p.chargingOnHold))")
            print("  to empty \(p.minutesToEmpty.map { "\($0) min" } ?? "-"), to full \(p.minutesToFull.map { "\($0) min" } ?? "-")")
        }
        print("  watts: system \(p.systemWatts.map(DevFmt.watts) ?? "-"), battery \(p.batteryWatts.map { String(format: "%+.2f W", $0) } ?? "-"), from charger \(p.adapterInWatts.map(DevFmt.watts) ?? "-")")
        if let a = p.adapter {
            print("  adapter '\(a.name ?? "-")' \(a.watts.map { "\($0) W" } ?? "-") \(a.volts.map { String(format: "%.1f V", $0) } ?? "-") \(a.amps.map { String(format: "%.2f A", $0) } ?? "-") kind '\(a.kind ?? "-")' wireless \(a.wireless)")
        }
        print("  low power mode \(o(p.lowPowerMode)), power page shown \(PowerReader.hasPowerPage())")
        let live = DeviceReaders.timed { r.power.live() }
        print("  live read \(us(live.micros)): system \(live.value.systemWatts.map(DevFmt.watts) ?? "-"), battery \(live.value.batteryWatts.map { String(format: "%+.2f W", $0) } ?? "-")")
        for l in r.power.diagnostics() { print("  note: \(l)") }

        // Bluetooth
        let bt = DeviceReaders.timed { r.bluetooth.read(allowProfiler: true, profilerMaxAge: 0) }
        print("bluetooth    \(bt.value.count) device(s), read \(us(bt.micros)) (with system_profiler; the page runs it at most once a minute)")
        for d in bt.value {
            print("  '\(d.name)' \(d.kind) connected \(d.connected): " + (d.batteries.isEmpty ? "no battery" : d.batteries.map { "\($0.label.isEmpty ? "" : $0.label + " ")\($0.percent)%" }.joined(separator: ", ")))
        }
        let btQuick = DeviceReaders.timed { r.bluetooth.read(allowProfiler: false) }
        print("  registry only \(us(btQuick.micros)), \(btQuick.value.count) device(s)")
        for n in r.bluetooth.notes { print("  note: \(n)") }

        // Network
        let wifi = DeviceReaders.timed { r.network.wifi() }
        if let w = wifi.value {
            print("wifi         read \(us(wifi.micros)); \(w.interface) on \(w.poweredOn), connected \(w.connected), ssid \(w.ssid == nil ? "hidden" : "shared"), rssi \(o(w.rssi)), noise \(o(w.noise)), tx \(o(w.txRateMbps)) Mb/s, channel \(o(w.channel)) band \(o(w.bandGHz)) width \(o(w.channelWidthMHz)), \(w.phy ?? "-"), \(w.security ?? "-")")
        } else {
            print("wifi         none (read \(us(wifi.micros)))")
        }
        let ports = DeviceReaders.timed { r.network.ports() }
        print("ports        \(ports.value.count) found, read \(us(ports.micros))")
        for port in ports.value {
            print("  \(port.id) '\(port.name)' \(port.kind) active \(port.active), link \(port.linkBps.map(DevFmt.bitrate) ?? "-"), max \(port.maxBps.map(DevFmt.bitrate) ?? "-")")
        }
        for n in r.network.notes { print("  note: \(n)") }

        // Chip
        let chip = DeviceReaders.timed { r.chip.read() }
        let c = chip.value
        print("chip         read \(us(chip.micros)); product '\(c.productName ?? "-")', gpu cores \(o(c.gpuCores)), clusters \(c.clusters.map { "\($0.name) \($0.cores)" }), max clock \(c.maxCPUMHz.map { "\($0) MHz" } ?? "-")")
        print("powermetrics needs the admin password: not run here (the Chip and Battery pages offer it)")

        // Full speed
        let sampler = SystemSampler()
        _ = sampler.sample(SampleOptions())
        usleep(100_000)
        var opts = SampleOptions()
        opts.interfaces = true
        let snap = sampler.sample(opts)
        let facts = DeviceStore.speedFacts(drives: drives.value, screens: screens, ports: ports.value, wifi: wifi.value, power: p, chip: c,
                                           machine: sampler.machine, snap: snap, swapGrowth: nil)
        let checks = DeviceReaders.timed { SpeedChecks.run(facts) }
        print("full speed   \(checks.value.count) checks in \(us(checks.micros)): \(SpeedChecks.summary(checks.value))")
        for k in checks.value {
            print("  [\(k.state.word)] \(k.title): \(k.headline)" + (k.now.map { "  now \($0)" } ?? "") + (k.best.map { " best \($0)" } ?? ""))
        }
        if checks.value.isEmpty { warn("devices: no Full speed check ran") }
    }
}
