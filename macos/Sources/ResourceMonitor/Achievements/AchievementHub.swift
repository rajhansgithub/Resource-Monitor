import AppKit
import Combine
import CoreGraphics
import RMCore
import RMSensors

/// The app side of Achievements: turns each Snapshot into an `AchievementSampleInput` for the pure observer
/// (RMCore/Achievements), brings in the events only the app sees (alerts fired and cleared, Quit and Force Quit,
/// an update installed, a billing cycle closing), posts unlocks as notifications and saves on sleep and quit.
///
/// Per sample: one struct filled from values already in the Snapshot and one `onSample` (no allocation; the core
/// runs once per finished minute). Input idle is read only until a sample of the current minute saw input; the
/// full-screen check (a window list) at most every 20 s. `RESMON_ACHIEVEMENTS_DEMO=1` shows a mid-game state and
/// counts nothing.
@MainActor
final class AchievementHub: ObservableObject {
    let observer: AchievementObserver
    let demo: Bool
    /// Bumped when an open page should redraw.
    @Published private(set) var rev = 0
    @Published private(set) var enabled = true
    /// Unlocks not dismissed yet (the "New" strip on the page).
    @Published private(set) var pending: [AchievementMoment] = []
    /// Posts a notification: (title, body).
    var onNotice: ((String, String) -> Void)?

    private weak var model: Model?
    private var toasts = true
    private var subs: [AnyCancellable] = []
    private var observers: [NSObjectProtocol] = []
    private var watch = AchievementAlertWatch()
    private var openPages = 0
    private var lastMinute: UInt64 = 0
    private var inputMinute: UInt64 = .max
    private var fullscreenAt: Double = -1_000
    private var fullscreen = false
    private var screensAsleep = false
    /// Displays showing the meters, kept up to date by the screen-change notification (not read per sample).
    private var menuBarScreens: UInt8 = 1
    /// The time the medals' dust is drawn for: moves on in 10-minute steps so the stills are not redrawn all the time.
    private(set) var wearNow: UInt64

    var state: AchievementState { observer.state }
    /// The app's hub, for the Quit and Force Quit commands.
    static weak var current: AchievementHub?

    init(demo: Bool) {
        self.demo = demo
        let now = Achievements.unixMs()
        wearNow = now / 600_000 * 600_000
        if demo {
            observer = AchievementObserver(state: AchievementDemo.state(nowMs: now), storeURL: nil)
        } else {
            observer = AchievementObserver.live()
            pending = AchievementStore.readPending().filter { !$0.quiet }
        }
    }

    static func demoFromEnvironment() -> Bool {
        ProcessInfo.processInfo.environment["RESMON_ACHIEVEMENTS_DEMO"] == "1"
    }

    func attach(_ model: Model) {
        self.model = model
        Self.current = self
        enabled = model.settings.achievements
        toasts = model.settings.achievementToasts
        model.$settings.sink { [weak self] s in
            guard let self else { return }
            self.toasts = s.achievementToasts
            if s.achievements != self.enabled {
                self.enabled = s.achievements
                if !s.achievements { self.observer.pause() }
            }
        }.store(in: &subs)
        let ws = NSWorkspace.shared.notificationCenter
        observers.append(ws.addObserver(forName: NSWorkspace.screensDidSleepNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.screensAsleep = true }
        })
        observers.append(ws.addObserver(forName: NSWorkspace.screensDidWakeNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.screensAsleep = false }
        })
        observers.append(ws.addObserver(forName: NSWorkspace.willSleepNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.flush() }
        })
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.countScreens() }
        })
        countScreens()
    }

    // MARK: - feeding

    /// One sample. `thermals`: the temperature sensors were read for it. `alert`/`rules`/`now`: what the Engine's
    /// `AlertEngine` just checked (alert episodes are watched the same way).
    func feed(_ s: Snapshot, thermals: Bool, alert: AlertInput, rules: AlertRules, now: TimeInterval) {
        guard enabled, !demo, let model else { return }
        let nowMs = Achievements.unixMs()
        var i = AchievementSampleInput()
        i.nowMs = nowMs
        i.cpu = Float(s.cpu.total)
        i.gpu = s.gpu.map { Float($0.utilization) }
        i.gpuTemp = s.thermals.gpu.map { Float($0) }
        i.netDown = s.net.recvDelta
        i.netUp = s.net.sentDelta
        let disk = (s.disk.readBps + s.disk.writeBps) * max(s.elapsed, 0)
        i.diskBytes = disk.isFinite && disk > 0 ? UInt64(min(disk, 1e18)) : 0
        i.ramPct = Float(s.memory.percent)
        i.diskUsedPct = s.bootVolume.map { Float($0.usedPercent) }
        i.battery = s.battery.map { AchievementBattery(percent: UInt8(clamping: max($0.percent, 0)), plugged: $0.onAC) }
        i.uptimeS = UInt64(max(s.uptime, 0))
        i.menuBars = menuBars(model)
        i.fullscreen = fullscreenNow()
        let minute = nowMs / 60_000
        if inputMinute == minute {
            i.inputRecent = true
        } else if Self.secondsSinceInput() * 1000 < Double(Achievements.inputWindowMs) {
            inputMinute = minute
            i.inputRecent = true
        }
        i.gpuQueried = thermals
        i.capSet = model.settings.dataCapGB > 0
        var moments = observer.onSample(i)
        for (kind, fired) in watch.check(alert, rules: rules, now: now) {
            moments += observer.event(fired ? .alertFired(kind: kind, nowMs: nowMs) : .alertCleared(kind: kind, nowMs: nowMs))
        }
        if model.settings.dataCapGB > 0 && observer.cycleDue(nowMs: nowMs) {
            let reset = model.settings.capResetDay
            let start = Day.cycleStart(reset: reset, now: Day.today())
            if let closed = observer.cycleSeen(start: start, reset: reset) {
                let used = model.usage.range(closed, Day.prev(start)).total
                let under = Double(used) < model.settings.dataCapGB * 1_073_741_824
                moments += observer.event(.cycleClosed(underCap: under, nowMs: nowMs))
            }
        }
        deliver(moments)
        if minute != lastMinute {
            lastMinute = minute
            if openPages > 0 { refresh() }
        }
    }

    /// Quit or Force Quit from the panel or the Monitor page; `ok` false when macOS refused.
    func taskEnded(ok: Bool) {
        guard enabled, !demo else { return }
        deliver(observer.event(.taskEnded(ok: ok, nowMs: Achievements.unixMs())))
        if openPages > 0 { refresh() }
    }

    /// An automatic update installed itself.
    func updateInstalled() {
        guard enabled, !demo else { return }
        deliver(observer.event(.updateInstalled(nowMs: Achievements.unixMs())))
    }

    /// Displays whose menu bar shows the meters: every display when each has its own menu bar (Displays have
    /// separate Spaces), else the main one. None while the displays sleep or no meter is shown.
    private func menuBars(_ model: Model) -> UInt8 {
        if screensAsleep || model.settings.shown.isEmpty { return 0 }
        return menuBarScreens
    }

    private func countScreens() {
        menuBarScreens = NSScreen.screensHaveSeparateSpaces ? UInt8(clamping: max(NSScreen.screens.count, 1)) : 1
    }

    /// Seconds since the last keyboard, mouse or trackpad event.
    static func secondsSinceInput() -> Double {
        guard let any = CGEventType(rawValue: ~0) else { return .infinity }
        return CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: any)
    }

    /// An app other than this one fills a display (a full-screen window of the frontmost app). Looked at most every
    /// 20 s: a window list is not free.
    private func fullscreenNow() -> Bool {
        let t = ProcessInfo.processInfo.systemUptime
        if t - fullscreenAt < 20 { return fullscreen }
        fullscreenAt = t
        fullscreen = false
        guard let front = NSWorkspace.shared.frontmostApplication, front.processIdentifier != getpid(),
              let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]
        else { return false }
        let sizes = NSScreen.screens.map(\.frame.size)
        for w in list {
            guard (w[kCGWindowOwnerPID as String] as? Int32) == front.processIdentifier,
                  (w[kCGWindowLayer as String] as? Int) == 0,
                  let bd = w[kCGWindowBounds as String] as? NSDictionary,
                  let r = CGRect(dictionaryRepresentation: bd as CFDictionary) else { continue }
            if sizes.contains(where: { abs($0.width - r.width) < 1 && abs($0.height - r.height) < 1 }) {
                fullscreen = true
                break
            }
        }
        return fullscreen
    }

    // MARK: - unlocks

    private func deliver(_ moments: [AchievementMoment]) {
        let shown = moments.filter { !$0.quiet }
        guard !shown.isEmpty else { return }
        pending = Array((pending + shown).suffix(12))
        refresh()
        guard toasts else { return }
        let texts = shown.compactMap(describe)
        if texts.count > 3 {
            onNotice?("\(texts.count) achievements", texts.map { $0.title }.joined(separator: ", "))
        } else {
            for t in texts { onNotice?(t.title, t.body) }
        }
    }

    /// What a moment says (the Windows app's unlock pop-up, as a notification).
    func describe(_ m: AchievementMoment) -> (title: String, body: String, id: String, tier: UInt8)? {
        let s = observer.state
        switch m.kind {
        case "badge":
            guard let b = Achievements.badge(m.id) else { return nil }
            if b.isLadder {
                let t = UInt8(min(max(m.to, 1), 7))
                let what = "\(Achievements.fmtAmount(Double(b.tiers[Int(t) - 1]), b.unit)) reached"
                let head = m.from > 0 ? "Badge upgraded" : "Unlocked"
                return ("\(head): \(b.name) \u{00B7} \(Achievements.tierNames[Int(t) - 1])", "\(what). +\(m.xp) XP", b.id, t)
            }
            return ("Unlocked: \(b.name)", "\(b.line) +\(m.xp) XP", b.id, AchievementLook.singleTier(b.category))
        case "record":
            guard let set = Achievements.set(m.id) else { return nil }
            let t = UInt8(min(max(m.to, 1), 7))
            return ("Rack certified: \(set.name)", "All four medals at \(Achievements.tierNames[Int(t) - 1]). +\(m.xp) XP", set.id, t)
        case "gate":
            return ("Emulsion is open", "You met every condition. Ladders can now climb to Emulsion.", "gate", 7)
        case "level":
            let lv = max(m.to, 1)
            let rank = Achievements.rankOf(lv, gateOpen: s.g)
            let body = m.id.isEmpty ? Achievements.titleOf(lv) : "\(Achievements.titleOf(lv)). New rank: \(m.id)"
            return ("Level up: \(lv)", body, "rank", rank.tier)
        default:
            return nil
        }
    }

    /// The "New" strip was dismissed.
    func dismissPending() {
        if !demo {
            for m in pending { try? AchievementStore.popPending(m.key) }
        }
        pending = []
    }

    // MARK: - the page

    func pageOpened() {
        openPages += 1
        let now = Achievements.unixMs() / 600_000 * 600_000
        if now != wearNow { wearNow = now }
        refresh()
    }

    func pageClosed() { openPages = max(openPages - 1, 0) }

    func refresh() { rev &+= 1 }

    /// One rub of the polishing cloth. Returns the shine earned (0: already spotless).
    @discardableResult
    func polish(_ id: String) -> UInt64 {
        let gain = observer.polish(id)
        wearNow = Achievements.unixMs()
        refresh()
        return gain
    }

    /// Save now (sleep, quit).
    func flush() { observer.flush() }

    // MARK: - medal specs

    /// A medal of badge `id` at `tier` (0 = the badge's own), `px` pixels square, as the page draws it.
    func spec(_ id: String, tier: UInt8 = 0, px: Int, live: Bool = false) -> MedalSpec {
        let s = observer.state
        let b = Achievements.badge(id)
        let t: UInt8 = tier > 0 ? tier : (b.map { AchievementLook.badgeTier(s, $0) } ?? 1)
        let k = min(max(t, 1), 7)
        var m = MedalSpec(tier: k, size: px, time: AchievementLook.stillTime(tier: k))
        m.seed = AchievementLook.seedOf(id, tier: k)
        m.icon = AchievementIcons.iconOf(id)
        if live {
            m.ext = 1.24
            m.yaw = 0
            m.pitch = 0
            m.ss = 4
            if let b {
                let bl = AchievementLook.backLines(s, b, tier: k, tzOffsetMin: Achievements.tzOffsetMin())
                m.back = MedalBack(title: bl.title, sub: bl.sub)
            }
        } else {
            m.ss = px <= 360 ? 4 : 2
        }
        if k < 7, b != nil {
            let w = s.wear(id, nowMs: max(wearNow, s.u[id] ?? 0))
            m.dust = Self.q(AchievementLook.liveWear(w.dust))
            m.web = Self.q(AchievementLook.liveWear(w.web))
            m.webSeed = AchievementLook.webSeed(id)
        }
        return m
    }

    /// Wear rounded to 1/512 so a still is not redrawn for a change no one could see.
    private static func q(_ x: Float) -> Float { (x * 512).rounded() / 512 }
}
