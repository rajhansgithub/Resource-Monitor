import AppKit
import Foundation
import RMCore
import RMSensors

/// The `--self-test` section for Settings › Modules: what each add-on's reader finds on this Mac and what
/// a read, an arm or a listener costs. Nothing here asks for a permission or scans for Bluetooth.
enum ModuleSelfTest {
    private static func us(_ v: Double) -> String { String(format: "%.0f us", v) }

    static func run(warn: (String) -> Void) {
        print("\n== modules")
        let s = SettingsStore().load()
        let on = Modules.all.filter { s.moduleOn($0.id) }.map(\.id.rawValue)
        print("switches     on: \(on.joined(separator: ", ")); fitted add-ons: \(Modules.addOns.filter { s.moduleFitted($0.id) }.count) of \(Modules.addOns.count)")

        // USB: one walk of the IOKit tree, the matching notifications the add-on arms instead of polling.
        let usbReader = DeviceUSBReader()
        let usb = DeviceReaders.timed { usbReader.read() }
        let devices = ModuleStore.usbDevices(usb.value)
        print("usb          \(usb.value.count) device(s), read \(us(usb.micros)); arm+disarm notifications \(us(DeviceUSBWatcher.armCost()))")
        for d in ModuleUSB.sorted(devices) {
            let bcd = d.bcdUSB.map { String(format: "0x%04x", $0) } ?? "-"
            let link = d.linkBps.map(DevFmt.bitrate) ?? "-"
            let can = d.canBps.map(DevFmt.bitrate) ?? "-"
            print("  '\(d.name)' \(d.kind.rawValue) depth \(d.depth) bcd \(bcd) link \(link) can \(can) -> \(d.verdict)")
        }
        for n in usbReader.notes { print("  note: \(n)") }

        // Mic and camera: the "running somewhere" flags, and what the listeners cost to wire and unwire.
        let av = DeviceMicCameraReader()
        let first = DeviceReaders.timed { av.read() }
        let next = DeviceReaders.timed { av.read() }
        let mics = first.value.filter { $0.kind == .microphone }
        let cams = first.value.filter { $0.kind == .camera }
        print("mic/camera   \(mics.count) microphone(s), \(cams.count) camera(s); read \(us(first.micros)) first, \(us(next.micros)) next")
        for d in first.value {
            let users = d.users.map { $0.bundleID ?? "pid \($0.pid)" }.joined(separator: ", ")
            print("  \(d.kind == .microphone ? "mic" : "cam") '\(d.name)' running \(d.running)\(users.isEmpty ? "" : " by \(users)")")
        }
        let q = DispatchQueue(label: "selftest.modules")
        let wire = DeviceReaders.timed { av.startWatching(queue: q) {} }
        for n in av.notes { print("  note: \(n)") }
        let unwire = DeviceReaders.timed { av.stopWatching() }
        print("  listeners on \(us(wire.micros)), off \(us(unwire.micros))")
        if #available(macOS 14.2, *) {
            print("  which app: Core Audio process objects (macOS 14.2+), microphones only")
        } else {
            print("  which app: not on this macOS (needs 14.2); devices and times only")
        }

        // Earbuds: what Bluetooth access stands at (no scan, no prompt here), and the connected read.
        print("earbuds      Bluetooth access \(DeviceEarbudsScanner.access.rawValue); scanning only while the Add-ons page is open")
        let bt = DeviceReaders.timed { BluetoothReader().read(allowProfiler: false, profilerMaxAge: 0) }
        let pods = ModuleStore.pods(bt.value)
        print("  connected read (no system_profiler) \(us(bt.micros)): \(pods.count) set(s) with levels")
        for p in pods {
            print("  '\(p.name)' L \(p.left.map(String.init) ?? "-") R \(p.right.map(String.init) ?? "-") case \(p.caseLevel.map(String.init) ?? "-") single \(p.single.map(String.init) ?? "-")")
        }

        // Updates waiting: the Software Update preferences file (softwareupdate -l only runs when asked).
        let file = DeviceReaders.timed { DeviceUpdatesReader.settingsFile() }
        if let data = file.value {
            let parsed = DeviceReaders.timed { SoftwareUpdates.parse(plist: data) }
            if let u = parsed.value {
                let last = u.lastCheck.map { String(format: "%.1f h ago", Date().timeIntervalSince($0) / 3600) } ?? "-"
                print("updates      \(DeviceUpdatesReader.path) \(data.count) bytes, read \(us(file.micros)), parse \(us(parsed.micros)): \(u.waiting) waiting, restart \(u.needsRestart), last check \(last), auto check \(u.automaticCheck.map { "\($0)" } ?? "-")")
                for i in u.items { print("  '\(i.title)' \(i.version ?? "-") restart \(i.restart.map { "\($0)" } ?? "?")") }
            } else {
                print("updates      \(DeviceUpdatesReader.path) did not parse")
                warn("modules: Software Update preferences did not parse")
            }
        } else {
            print("updates      \(DeviceUpdatesReader.path) not readable, read \(us(file.micros)) (the panel says it cannot tell)")
        }

        // Thermal: the add-on reads the state the sampler already has; no reader of its own.
        let thermal = ProcessInfo.processInfo.thermalState.rawValue
        print("thermal      state \(thermal) (\(ThermalWords.word(thermal))); no reader of its own")
    }
}
