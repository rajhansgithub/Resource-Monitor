import AppKit
import RMCore
import RMSensors

/// Samples the machine on a background queue at the user's interval and hands each
/// snapshot to the model on the main thread.
///
/// Cost rules: one timer, coalesced (10 % leeway lets macOS batch wakeups); what is
/// collected follows what is on screen (processes only while the panel or Monitor page
/// is open, temperatures every other sample); with the displays asleep it samples every
/// 5 s (data usage stays exact: byte counters are cumulative).
@MainActor
final class Engine {
    private let model: Model
    private let queue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.sampler", qos: .utility)
    private let sampler: SystemSampler
    private var timer: DispatchSourceTimer?
    private var screensAsleep = false
    private var n = 0
    private var lastSave = Date()
    private var alerts = AlertEngine()
    var onAlert: ((Alert) -> Void)?

    init(model: Model) {
        self.model = model
        sampler = SystemSampler()
        model.machine = sampler.machine
        let ws = NSWorkspace.shared.notificationCenter
        ws.addObserver(forName: NSWorkspace.screensDidSleepNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.screensAsleep = true; self?.restart() }
        }
        ws.addObserver(forName: NSWorkspace.screensDidWakeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.screensAsleep = false; self?.restart() }
        }
        ws.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { _ = self?.model.usage.save() }
        }
    }

    var interval: TimeInterval {
        screensAsleep ? 5 : Double(model.settings.intervalMs) / 1000
    }

    func start() {
        restart()
        sampleNow()
    }

    /// Re-arm the timer (interval changed, screens slept or woke).
    func restart() {
        timer?.cancel()
        let t = DispatchSource.makeTimerSource(queue: .main)
        let iv = interval
        t.schedule(deadline: .now() + iv, repeating: iv, leeway: .milliseconds(Int(iv * 100)))
        t.setEventHandler { [weak self] in MainActor.assumeIsolated { self?.sampleNow() } }
        t.resume()
        timer = t
    }

    /// Collect one sample off the main thread now (also when a panel opens, so it
    /// never shows stale numbers).
    func sampleNow() {
        n += 1
        var o = SampleOptions()
        o.processes = model.panelOpen || model.monitorOpen || model.godsEyeOpen || model.menuBarMetrics.contains(.topProcess) || model.insights.wantsProcs
        o.allProcesses = model.monitorOpen
        o.interfaces = model.monitorOpen || model.networkPageOpen
        o.interface = model.settings.interface.isEmpty ? nil : model.settings.interface
        o.thermals = n % 2 == 1 || model.panelOpen || model.monitorOpen
        let sampler = self.sampler
        let thermals = o.thermals
        queue.async { [weak self] in
            let s = sampler.sample(o)
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.deliver(s, thermals: thermals) } }
        }
    }

    private func deliver(_ s: Snapshot, thermals: Bool) {
        model.apply(s)
        model.insights.feed(s, interval: interval, appleSilicon: model.machine.appleSilicon)
        var input = AlertInput(cpu: s.cpu.total, ram: s.memory.percent)
        if let v = s.bootVolume {
            input.diskUsedPercent = v.usedPercent
            input.diskTotal = v.total
            input.diskAvailable = v.available
        }
        if let b = s.battery {
            input.batteryPercent = b.percent
            input.batteryOnAC = b.onAC
            input.batteryCharging = b.charging
        }
        input.cap = model.cycle()
        var rules = model.settings.alerts
        rules.capGB = model.settings.dataCapGB
        let now = ProcessInfo.processInfo.systemUptime
        for a in alerts.check(input, rules: rules, now: now) {
            onAlert?(a)
        }
        model.achievements.feed(s, thermals: thermals, alert: input, rules: rules, now: now)
        if Date().timeIntervalSince(lastSave) >= 60 {
            lastSave = Date()
            model.usage.save()
        }
    }
}
