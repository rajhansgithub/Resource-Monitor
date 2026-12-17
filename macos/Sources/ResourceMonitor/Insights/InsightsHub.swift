import AppKit
import Combine
import CoreGraphics
import RMCore
import RMSensors

/// The app side of Insights: turns each Snapshot into an `InsightSample`, feeds the pure core
/// (RMCore/Insights), and brings in what only the app sees: display and system sleep, wake reasons,
/// Low Power Mode, input idle, diagnostic reports, the daily look at macOS and apps, Bag Guard.
///
/// Per sample: one struct filled from values already in the Snapshot, one `onSample`, a timer
/// read around it. Input idle is read every 10 s; nothing else touches the system per sample.
/// Pages redraw at most every 2 s and only while one is open.
@MainActor
final class InsightsHub: ObservableObject {
    private(set) var core: Insights
    /// Bumped when an open page should redraw.
    @Published private(set) var rev = 0
    /// Mirrors of the settings the pages show (the pages do not observe the whole model).
    @Published private(set) var enabled = true
    @Published private(set) var toasts = true
    @Published private(set) var bagGuardOn = false
    let bag = BagGuard()
    var onNotice: ((InsightNotice) -> Void)?

    private weak var model: Model?
    private var subs: [AnyCancellable] = []
    private var observers: [NSObjectProtocol] = []
    private var watcher: DiagnosticWatcher?
    private var probeTimer: Timer?
    private var openPages = 0
    private var lastPublish: Double = 0
    private var screensAsleep = false
    private var lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
    private var idleAtRead: Double = 0
    private var idleReadAt: Double = -1_000
    private var lastOnAC: Bool?
    /// Temperatures and fans are read every other sample: carry the last reading across the gap.
    private var lastTemp: Double?
    private var lastFan: Double?
    private var lastLimit: Double?
    private var lastThermalAt: Double = 0

    var demo: Insights.Demo { core.demo }

    init(demo: Insights.Demo) {
        switch demo {
        case .off: core = Insights(url: Paths.insights)
        case .laptop: core = InsightsDemo.make(laptop: true)
        case .desktop: core = InsightsDemo.make(laptop: false)
        }
    }

    /// Wire to the model once it exists: settings, system events, the report watcher, the probe.
    func attach(_ model: Model) {
        self.model = model
        enabled = model.settings.insights
        toasts = model.settings.insightToasts
        bagGuardOn = model.settings.bagGuard
        var first = true
        model.$settings.sink { [weak self] s in
            guard let self else { return }
            let wasOn = self.enabled, wasGuard = self.bagGuardOn
            self.toasts = s.insightToasts
            self.bagGuardOn = s.bagGuard
            self.enabled = s.insights
            self.core.sleep.bagGuard = s.bagGuard && s.insights
            if first { first = false; return }
            if s.insights != wasOn { s.insights ? self.startSources() : self.stopSources() }
            if s.bagGuard != wasGuard && self.demo == .off { s.bagGuard ? self.bag.turnedOn() : self.bag.turnedOff() }
        }.store(in: &subs)
        guard demo == .off else { return }

        let sleep = core.sleep
        sleep.reader = { s in
            var r = SleepVerdict.percentRead(s)
            if let c = PowerInfo.batteryCharge() {
                r.present = true
                r.mah = c.mah
                r.maxMah = c.maxMah
                r.onAC = c.onAC
            }
            return r
        }
        sleep.lidClosed = { PowerInfo.lidClosed() ?? false }
        sleep.sleepNow = { BagGuard.sleepNow() }

        let ws = NSWorkspace.shared.notificationCenter
        func on(_ name: Notification.Name, _ center: NotificationCenter, _ f: @escaping (InsightsHub) -> Void) {
            observers.append(center.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { if let self { f(self) } }
            })
        }
        on(NSWorkspace.screensDidSleepNotification, ws) { h in
            h.screensAsleep = true
            if h.enabled { h.core.screensSlept(at: Date().timeIntervalSince1970) }
        }
        on(NSWorkspace.screensDidWakeNotification, ws) { h in
            h.screensAsleep = false
            h.idleReadAt = -1_000
            if h.enabled { h.core.screensWoke(at: Date().timeIntervalSince1970); h.publish() }
        }
        on(NSWorkspace.willSleepNotification, ws) { h in
            if h.enabled { h.core.willSleep(at: Date().timeIntervalSince1970) }
        }
        on(NSWorkspace.didWakeNotification, ws) { h in
            guard h.enabled else { return }
            let reason = PowerInfo.wakeReason().flatMap(WakeReason.clean)
            let dark = CGDisplayIsAsleep(CGMainDisplayID()) != 0
            h.screensAsleep = dark
            h.idleReadAt = -1_000
            h.core.didWake(at: Date().timeIntervalSince1970, reason: reason, displayAsleep: dark)
            h.publish()
        }
        on(.NSProcessInfoPowerStateDidChange, .default) { h in
            h.lowPower = ProcessInfo.processInfo.isLowPowerModeEnabled
        }
        if enabled { startSources() }
        if bagGuardOn { bag.refresh() }
    }

    // MARK: per sample

    /// Process lists are wanted on the next sample.
    var wantsProcs: Bool { enabled && core.wantsProcs }

    /// One snapshot, on the main thread right after the model took it.
    func feed(_ s: Snapshot, interval: Double, appleSilicon: Bool) {
        guard enabled, demo == .off else { return }
        let now = s.time.timeIntervalSince1970
        if now - idleReadAt >= 10 || now < idleReadAt {
            idleReadAt = now
            idleAtRead = CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: CGEventType(rawValue: ~0)!)
        }
        var x = InsightSample()
        x.time = now
        x.elapsed = s.elapsed
        x.interval = interval
        x.cpu = s.cpu.total
        let m = s.memory
        x.memPercent = m.percent
        x.memTotal = m.total
        x.memUsed = m.used
        x.memApp = m.app
        x.wired = m.wired
        x.compressed = m.compressed
        x.cached = m.cached
        x.swapUsed = m.swapUsed
        x.pressure = m.pressure
        x.gpuShared = appleSilicon ? s.gpu?.memoryUsed : nil
        x.gpu = s.gpu?.utilization
        x.diskBps = s.disk.readBps + s.disk.writeBps
        x.diskActive = s.disk.active
        x.netBps = s.net.upBps + s.net.downBps
        // Thermals come every other sample; keep the last reading for up to three intervals.
        let t = s.thermals
        if t.cpu != nil || !t.fans.isEmpty || t.cpuSpeedLimit != nil {
            lastTemp = t.cpu
            lastFan = t.fans.isEmpty ? nil : t.fans.reduce(0) { max($0, $1.rpm) }
            lastLimit = t.cpuSpeedLimit
            lastThermalAt = now
        } else if now - lastThermalAt > 3 * interval + 1 {
            lastTemp = nil
            lastFan = nil
            lastLimit = nil
        }
        x.cpuTemp = lastTemp
        x.fanRPM = lastFan
        x.speedLimit = lastLimit
        x.thermalState = t.state
        x.lowPower = lowPower
        if let b = s.battery {
            x.battery = b.percent
            x.onAC = b.onAC
            if let was = lastOnAC, was != b.onAC { core.incidents.addContext(now, b.onAC ? "Plugged in" : "Unplugged") }
            lastOnAC = b.onAC
        }
        x.procsSampled = !s.topCPU.isEmpty
        x.processCount = s.processCount
        let top = s.topCPU
        if top.count > 0 { x.top0 = InsightProc(name: top[0].name, cpu: top[0].cpu) }
        if top.count > 1 { x.top1 = InsightProc(name: top[1].name, cpu: top[1].cpu) }
        if top.count > 2 { x.top2 = InsightProc(name: top[2].name, cpu: top[2].cpu) }
        if let io = s.topIO.first { x.io = InsightProc(name: io.name, cpu: io.cpu, ioBps: io.ioBps) }
        x.displayOn = !screensAsleep
        x.inputIdle = idleAtRead + max(now - idleReadAt, 0)
        x.uptime = s.uptime

        let t0 = clock_gettime_nsec_np(CLOCK_UPTIME_RAW)
        let notes = core.onSample(x)
        core.recordCost(ns: clock_gettime_nsec_np(CLOCK_UPTIME_RAW) &- t0)

        for n in notes { notify(n) }
        core.saveIfDue(now: now)
        if openPages > 0 && (now - lastPublish >= 2 || now < lastPublish || !notes.isEmpty) {
            lastPublish = now
            rev &+= 1
        }
    }

    private func notify(_ n: InsightNotice) {
        Log.write("insight: \(n.title) — \(n.text)")
        if toasts { onNotice?(n) }
    }

    private func publish() {
        guard openPages > 0 else { return }
        lastPublish = Date().timeIntervalSince1970
        rev &+= 1
    }

    // MARK: pages

    func pageOpened() {
        openPages += 1
        rev &+= 1
    }

    func pageClosed() { openPages = max(openPages - 1, 0) }

    func panel(_ page: Page) -> InsightPanel {
        core.panel(page.insightKey, now: Date().timeIntervalSince1970)
    }

    var hasBattery: Bool { core.hasBattery }

    func set(insights: Bool? = nil, toasts: Bool? = nil, bagGuard: Bool? = nil) {
        guard let model else { return }
        if let v = insights { model.settings.insights = v }
        if let v = toasts { model.settings.insightToasts = v }
        if let v = bagGuard { model.settings.bagGuard = v }
    }

    // MARK: sources

    private func startSources() {
        guard demo == .off else { return }
        if watcher == nil {
            let w = DiagnosticWatcher { [weak self] report, fresh in
                guard let self, self.enabled else { return }
                // A panic or jetsam notice comes out with the next sample.
                self.core.onReport(report, now: Date().timeIntervalSince1970, fresh: fresh)
                self.publish()
            }
            w.start()
            watcher = w
        }
        if probeTimer == nil {
            DispatchQueue.main.asyncAfter(deadline: .now() + 90) { [weak self] in
                MainActor.assumeIsolated { self?.probe() }
            }
            let t = Timer(timeInterval: 6 * 3600, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.probe() }
            }
            t.tolerance = 600
            RunLoop.main.add(t, forMode: .common)
            probeTimer = t
        }
    }

    private func stopSources() {
        watcher?.stop()
        watcher = nil
        probeTimer?.invalidate()
        probeTimer = nil
        core.sleep.abandon()
        core.flush()
    }

    /// The daily look at macOS, apps and background items, off the main thread.
    private func probe() {
        guard enabled, demo == .off else { return }
        DispatchQueue.global(qos: .background).async { [weak self] in
            let r = ChangeProbe.read()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, self.enabled else { return }
                    self.core.probe(build: r.build, version: r.version, apps: r.apps, appNames: r.names, startup: r.startup,
                                    now: Date().timeIntervalSince1970)
                    self.publish()
                }
            }
        }
    }

    /// Quit: write now, on this thread.
    func flushNow() { core.flush(sync: true) }

    /// Snapshots: swap in other demo data (a desktop Mac).
    func replaceForDemo(_ demo: Insights.Demo) {
        guard demo != .off else { return }
        core = InsightsDemo.make(laptop: demo == .laptop)
        rev &+= 1
    }
}

extension Page {
    /// The core's key for an Insights page.
    var insightKey: String {
        switch self {
        case .incidents: return "incidents"
        case .sleep: return "sleep"
        case .heldBack: return "heldback"
        case .beforeAfter: return "baseline"
        default: return "ghost"
        }
    }

    /// The page for a notice's key.
    static func forInsight(_ key: String) -> Page {
        switch key {
        case "incidents": return .incidents
        case "sleep": return .sleep
        case "heldback": return .heldBack
        case "baseline": return .beforeAfter
        default: return .ghost
        }
    }
}
