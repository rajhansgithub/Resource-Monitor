import Foundation

// Achievements observer: feeds the app's own samples and events into the pure core. Port of
// src/achievements/observer.rs.
//
// No timers or threads of its own: it rides on the sample tick (`onSample`) and on events the app already has
// (alerts, Quit / Force Quit, an update installed, the billing cycle). The per-sample cost is folding a few numbers
// into the current minute's bucket (a struct, no allocation); the core runs once per finished minute.
//
// Active minute (Mac): a wall-clock minute in which the meters were in the menu bar of at least one display (and the
// displays were awake) AND the user gave input within the last 5 minutes. A minute counts when at least one of its
// samples saw recent input.
//
// Unavailable ids (badges this Mac cannot earn right now):
// * `fumes`: battery data never seen this run (desktop Macs).
// * `render`, `running_hot`: GPU load / GPU temperature never seen after the sensors were read for 3+ samples.
// * `under_cap`: no data cap set.

public enum AchievementAlertKind {
    public static let cpu: UInt8 = 0
    public static let ram: UInt8 = 1
    public static let disk: UInt8 = 2
    public static let battery: UInt8 = 3
    public static let cap: UInt8 = 4
}

/// Everything one sample tick tells the observer.
public struct AchievementSampleInput: Sendable {
    public var nowMs: UInt64 = 0
    public var cpu: Float = 0
    public var gpu: Float?
    public var gpuTemp: Float?
    public var netDown: UInt64 = 0
    public var netUp: UInt64 = 0
    /// (read + write) bytes/s times the elapsed seconds.
    public var diskBytes: UInt64 = 0
    public var ramPct: Float = 0
    public var diskUsedPct: Float?
    public var battery: AchievementBattery?
    public var uptimeS: UInt64 = 0
    /// Displays whose menu bar shows the meters (0 when the displays sleep or no meter is shown).
    public var menuBars: UInt8 = 0
    public var fullscreen = false
    /// User input within `inputWindowMs`.
    public var inputRecent = false
    /// The temperature sensors were read on this sample.
    public var gpuQueried = false
    public var capSet = false
    public init() {}
}

/// One wall-clock minute being accumulated.
public struct AchievementBucket: Equatable, Sendable {
    public var minute: UInt64
    var lastMs: UInt64
    var samples: UInt32 = 0
    var cpuSum: Double = 0
    var gpuSum: Double = 0
    var gpuN: UInt32 = 0
    var down: UInt64 = 0
    var up: UInt64 = 0
    var disk: UInt64 = 0
    var gpuTemp: Float?
    var ramMax: Float = 0
    var diskUsedPct: Float?
    var battery: AchievementBattery?
    var uptimeS: UInt64 = 0
    var menuBars: UInt8 = 0
    var fullscreen = false
    var inputOK = false

    init(_ s: AchievementSampleInput) {
        minute = s.nowMs / 60_000
        lastMs = s.nowMs
        add(s)
    }

    mutating func add(_ s: AchievementSampleInput) {
        lastMs = s.nowMs
        samples &+= 1
        cpuSum += Double(s.cpu)
        if let g = s.gpu {
            gpuSum += Double(g)
            gpuN &+= 1
        }
        down = satAdd(down, s.netDown)
        up = satAdd(up, s.netUp)
        disk = satAdd(disk, s.diskBytes)
        if let t = s.gpuTemp { gpuTemp = max(gpuTemp ?? t, t) }
        ramMax = max(ramMax, s.ramPct)
        if s.diskUsedPct != nil { diskUsedPct = s.diskUsedPct }
        if s.battery != nil { battery = s.battery }
        uptimeS = s.uptimeS
        menuBars = max(menuBars, s.menuBars)
        fullscreen = fullscreen || s.fullscreen
        inputOK = inputOK || s.inputRecent
    }

    /// A real minute: the meters were on a menu bar and the user was there.
    public var active: Bool { menuBars > 0 && inputOK }

    public func toMinute(tzOffsetMin: Int32) -> AchievementMinute {
        let n = Double(max(samples, 1))
        var m = AchievementMinute()
        m.widgetTaskbars = menuBars
        m.cpu = Float(cpuSum / n)
        m.gpu = gpuN > 0 ? Float(gpuSum / Double(gpuN)) : nil
        m.fullscreen = fullscreen
        m.netBytes = satAdd(down, up)
        m.downBytes = down
        m.upBytes = up
        m.diskBytes = disk
        m.gpuTemp = gpuTemp
        m.ramPct = ramMax
        m.diskUsedPct = diskUsedPct
        m.battery = battery
        m.uptimeS = uptimeS
        m.local = AchievementLocalTime.fromUnixMs(lastMs, tzOffsetMin: tzOffsetMin)
        m.nowMs = lastMs
        return m
    }

    /// Add a sample to the current bucket. When it belongs to another minute (a clock that went back too) the old
    /// bucket is returned, finished.
    public static func roll(_ cur: inout AchievementBucket?, _ s: AchievementSampleInput) -> AchievementBucket? {
        if cur != nil && cur!.minute == s.nowMs / 60_000 {
            cur!.add(s)
            return nil
        }
        let old = cur
        cur = AchievementBucket(s)
        return old
    }
}

/// The alert rules of `AlertEngine` seen as episodes: (kind, fired) when an alert starts and (kind, cleared) when its
/// condition clears. `AlertEngine` only reports the starts (that is all a notification needs); the achievements also
/// need the clears (First Responder). Same thresholds and hysteresis, same inputs.
public struct AchievementAlertWatch: Sendable {
    private var cpuSince: TimeInterval?
    private var cpuDone = false
    private var ramSince: TimeInterval?
    private var ramDone = false
    private var diskDone = false
    private var batteryDone = false
    private var capLevel = 0

    public init() {}

    /// (alert kind, fired?) in the order they happened.
    public mutating func check(_ i: AlertInput, rules r: AlertRules, now: TimeInterval) -> [(kind: UInt8, fired: Bool)] {
        guard r.enabled else { return [] }
        var out: [(kind: UInt8, fired: Bool)] = []
        func sustained(_ kind: UInt8, _ v: Double, _ lim: Double, _ since: inout TimeInterval?, _ done: inout Bool) {
            guard lim > 0 else { return }
            if v >= lim {
                let t = since ?? now
                since = t
                if !done && now - t >= Double(r.seconds) {
                    done = true
                    out.append((kind, true))
                }
            } else if v < lim - 5 {
                since = nil
                if done {
                    done = false
                    out.append((kind, false))
                }
            }
        }
        sustained(AchievementAlertKind.cpu, i.cpu, r.cpuPercent, &cpuSince, &cpuDone)
        sustained(AchievementAlertKind.ram, i.ram, r.ramPercent, &ramSince, &ramDone)
        if let used = i.diskUsedPercent {
            let free = 100 - used
            if r.diskFreePercent > 0 && free < r.diskFreePercent {
                if !diskDone {
                    diskDone = true
                    out.append((AchievementAlertKind.disk, true))
                }
            } else if free > r.diskFreePercent + 2 && diskDone {
                diskDone = false
                out.append((AchievementAlertKind.disk, false))
            }
        }
        if let pct = i.batteryPercent {
            let low = !i.batteryOnAC && !i.batteryCharging && r.batteryPercent > 0 && pct <= r.batteryPercent
            if low && !batteryDone {
                batteryDone = true
                out.append((AchievementAlertKind.battery, true))
            } else if !low && batteryDone {
                batteryDone = false
                out.append((AchievementAlertKind.battery, false))
            }
        }
        if r.cap, let c = i.cap {
            let level = c.percent >= 100 ? 2 : (c.percent >= 90 ? 1 : 0)
            if level > capLevel { out.append((AchievementAlertKind.cap, true)) }
            if level == 0 && capLevel > 0 { out.append((AchievementAlertKind.cap, false)) }
            capLevel = level
        }
        return out
    }
}

extension Achievements {
    /// Input younger than this makes the user "there".
    public static let inputWindowMs: UInt64 = 5 * 60_000
    /// Samples with the sensors read before "no GPU data" counts as unavailable.
    static let gpuTries: UInt32 = 3

    /// Billing cycle bookkeeping. `stored` = (cycle start, reset day) last seen (day keys yyyymmdd). Returns the new
    /// stored value and the start of a cycle that just closed: only the immediate predecessor counts (not a changed
    /// reset day, nor a cycle long gone while no cap or no app was around).
    public static func cycleStep(_ stored: (start: Int, reset: Int)?, start: Int, reset: Int) -> (stored: (start: Int, reset: Int)?, closed: Int?) {
        guard let st = stored else { return ((start, reset), nil) }
        if st.start == start && st.reset == reset { return (st, nil) }
        let closed = st.reset == reset && Day.cycleStart(reset: reset, now: Day.prev(start)) == st.start
        return ((start, reset), closed ? st.start : nil)
    }

    /// Badge ids this Mac cannot earn right now (see the file comment).
    public static func unavailableIds(batterySeen: Bool, samples: UInt32, gpuTries: UInt32, gpuSeen: Bool, tempSeen: Bool, capSet: Bool) -> [String] {
        var v: [String] = []
        if samples > 0 && !batterySeen { v.append("fumes") }
        if gpuTries >= Self.gpuTries {
            if !gpuSeen { v.append("render") }
            if !tempSeen { v.append("running_hot") }
        }
        if !capSet { v.append("under_cap") }
        return v
    }

    /// Unix milliseconds now.
    public static func unixMs(_ d: Date = Date()) -> UInt64 {
        UInt64(max(d.timeIntervalSince1970 * 1000, 0))
    }

    /// The local UTC offset in minutes (DST included) at `d`.
    public static func tzOffsetMin(_ d: Date = Date()) -> Int32 {
        Int32(TimeZone.current.secondsFromGMT(for: d) / 60)
    }
}

/// Holds the state, turns samples into active minutes, runs the core and saves (every 60 s at most, at once on an
/// unlock or a polish, and on `flush`: sleep, quit).
public final class AchievementObserver {
    public private(set) var state: AchievementState
    var bucket: AchievementBucket?
    public private(set) var dirty = false
    private var lastSave: UInt64 = DispatchTime.now().uptimeNanoseconds
    /// nil = nothing is written (tests, demo).
    let storeURL: URL?
    let pendingURL: URL?
    let cycleURL: URL?
    public var tzOverride: Int32?
    static let saveEveryNs: UInt64 = 60_000_000_000
    // What the Mac has shown us this run.
    private var samples: UInt32 = 0
    private var batterySeen = false
    private var gpuTries: UInt32 = 0
    private var gpuSeen = false
    private var tempSeen = false
    private var capSet = false
    private var cycle: (start: Int, reset: Int)?
    private var lastCycleMinute: UInt64 = 0

    public init(state: AchievementState, storeURL: URL?, pendingURL: URL? = nil, cycleURL: URL? = nil) {
        self.state = state
        self.storeURL = storeURL
        self.pendingURL = pendingURL
        self.cycleURL = cycleURL
        if let cycleURL { cycle = AchievementStore.readCycle(cycleURL) }
    }

    /// The real one: the state from ~/Library/Application Support/ResourceMonitor, saved back there.
    public static func live() -> AchievementObserver {
        AchievementObserver(state: AchievementStore.load(), storeURL: AchievementStore.url, pendingURL: AchievementStore.pendingURL,
                            cycleURL: AchievementStore.cycleURL)
    }

    /// One rub of the polishing cloth on medal `id`. Saved at once. Returns the shine earned.
    @discardableResult
    public func polish(_ id: String, nowMs: UInt64 = Achievements.unixMs()) -> UInt64 {
        let gain = state.polish(id, nowMs: nowMs).gain
        if gain > 0 {
            dirty = true
            saveIfDue(force: true)
        }
        return gain
    }

    /// Achievements switched off: forget the half-built minute.
    public func pause() { bucket = nil }

    /// One sample tick. Returns the moments unlocked by a minute that just ended (almost always none).
    public func onSample(_ s: AchievementSampleInput) -> [AchievementMoment] {
        samples &+= 1
        if s.battery != nil { batterySeen = true }
        if s.gpu != nil { gpuSeen = true }
        if s.gpuTemp != nil { tempSeen = true }
        if s.gpuQueried { gpuTries &+= 1 }
        capSet = s.capSet
        var out: [AchievementMoment] = []
        if let done = AchievementBucket.roll(&bucket, s), done.active {
            let tz = tzOverride ?? Achievements.tzOffsetMin()
            out = run(.activeMinute(done.toMinute(tzOffsetMin: tz)))
        }
        saveIfDue(force: false)
        return out
    }

    /// Alert, quit, update and cycle events.
    public func event(_ ev: AchievementEvent) -> [AchievementMoment] {
        let out = run(ev)
        saveIfDue(force: false)
        return out
    }

    /// True once per wall-clock minute: time to look at the billing cycle.
    public func cycleDue(nowMs: UInt64) -> Bool {
        let m = nowMs / 60_000
        let due = m != lastCycleMinute
        lastCycleMinute = m
        return due
    }

    /// Feed the current cycle start; returns the start of a cycle that just closed.
    public func cycleSeen(start: Int, reset: Int) -> Int? {
        let (stored, closed) = Achievements.cycleStep(cycle, start: start, reset: reset)
        if stored?.start != cycle?.start || stored?.reset != cycle?.reset {
            cycle = stored
            if let cycleURL { AchievementStore.writeCycle(stored, cycleURL) }
        }
        return closed
    }

    /// Save now (sleep, quit), if anything changed.
    public func flush() { saveIfDue(force: true) }

    var unavailable: [String] {
        Achievements.unavailableIds(batterySeen: batterySeen, samples: samples, gpuTries: gpuTries, gpuSeen: gpuSeen, tempSeen: tempSeen, capSet: capSet)
    }

    private func run(_ ev: AchievementEvent) -> [AchievementMoment] {
        let (next, unlocks) = Achievements.apply(state, ev, AchievementContext(unavailable: unavailable))
        if next != state {
            state = next
            dirty = true
        }
        if unlocks.isEmpty { return [] }
        let at = ev.nowMs
        let moments = unlocks.map { AchievementMoment($0, at: at) }
        if let pendingURL { try? AchievementStore.pushPending(moments, to: pendingURL) }
        saveIfDue(force: true) // rare: write unlocks at once so a crash cannot repeat the moment
        return moments
    }

    private func saveIfDue(force: Bool) {
        guard dirty, let storeURL else { return }
        let now = DispatchTime.now().uptimeNanoseconds
        if !force && now &- lastSave < Self.saveEveryNs { return }
        lastSave = now
        if let merged = try? AchievementStore.save(state, to: storeURL) {
            state = merged
            dirty = false
        }
    }
}
