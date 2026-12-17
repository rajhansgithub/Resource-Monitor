import AppKit
import Combine
import RMCore
import RMSensors

/// Everything the UI shows, owned by the main thread. One sample per interval lands here
/// (`Engine` collects it off the main thread) and observers redraw.
@MainActor
final class Model: ObservableObject {
    @Published var settings: Settings {
        didSet { if settings != oldValue { store.save(settings) } }
    }
    @Published private(set) var snap = Snapshot()
    @Published private(set) var samples = 0
    private(set) var history = History()
    let usage: UsageStore
    let store: SettingsStore
    /// Static facts about this Mac (set once the sampler read them).
    @Published var machine = MachineInfo()
    /// Sensors seen at least once; metrics without them hide from the menu bar.
    private(set) var seen = Set<Metric>()
    /// Fires after every sample (cheaper than observing the whole object).
    let ticked = PassthroughSubject<Void, Never>()

    /// Who is looking: these decide what the next sample collects.
    var panelOpen = false
    var monitorOpen = false
    /// God's Eye View window is open (it shows the busiest apps, so processes are sampled).
    @Published var godsEyeOpen = false
    /// The Network device page is open: the sample also lists interfaces.
    var networkPageOpen = false
    /// Insights (RESMON_INSIGHTS_DEMO=1 / desktop fills the pages with demo data).
    var insights: InsightsHub
    /// Achievements (RESMON_ACHIEVEMENTS_DEMO=1 fills the page with a mid-game demo).
    let achievements: AchievementHub

    init() {
        store = SettingsStore()
        settings = store.load()
        usage = UsageStore(url: Paths.usage)
        insights = InsightsHub(demo: .from(ProcessInfo.processInfo.environment["RESMON_INSIGHTS_DEMO"]))
        achievements = AchievementHub(demo: AchievementHub.demoFromEnvironment())
        insights.attach(self)
        achievements.attach(self)
        ModuleStore.shared.attach(self)
    }

    var dark: Bool {
        switch settings.theme {
        case .dark: return true
        case .light: return false
        case .auto: return NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        }
    }

    func saveSettings() { store.save(settings) }

    func apply(_ s: Snapshot) {
        snap = s
        samples += 1
        history.push(.cpu, s.cpu.total)
        history.push(.ram, s.memory.percent)
        history.push(.gpu, s.gpu?.utilization ?? 0)
        history.push(.vram, Double(s.gpu?.memoryUsed ?? 0))
        history.push(.diskRead, s.disk.readBps)
        history.push(.diskWrite, s.disk.writeBps)
        history.push(.diskActive, s.disk.active ?? 0)
        history.push(.up, s.net.upBps)
        history.push(.down, s.net.downBps)
        if let t = s.thermals.cpu { history.push(.cpuTemp, t) }
        if let t = s.thermals.gpu { history.push(.gpuTemp, t) }
        if let b = s.battery { history.push(.battery, Double(b.percent)) }
        usage.add(sent: s.net.sentDelta, recv: s.net.recvDelta)
        if s.gpu != nil { seen.insert(.gpu); seen.insert(.vram) }
        if s.gpu?.memoryUsed == nil { seen.remove(.vram) }
        if s.thermals.gpu != nil { seen.insert(.gpuTemp) }
        if s.thermals.cpu != nil { seen.insert(.cpuTemp) }
        if s.disk.active != nil { seen.insert(.diskActive) }
        if s.battery != nil { seen.insert(.battery) }
        if !s.thermals.fans.isEmpty { seen.insert(.fan) }
        ticked.send()
    }

    /// Metrics for the menu bar, in order, minus sensors this Mac lacks (decided after a
    /// few samples so nothing flickers in and out at launch).
    var menuBarMetrics: [Metric] {
        settings.visibleMetrics.filter { m in
            !m.needsSensor || seen.contains(m) || samples < 4
        }
    }

    func cycle() -> (used: UInt64, percent: Double)? {
        usage.cycle(capGB: settings.dataCapGB, resetDay: settings.capResetDay)
    }

    /// Usage %, for metrics that have one (drives the colour ramp).
    func percent(_ m: Metric) -> Double? {
        switch m {
        case .cpu: return snap.cpu.total
        case .ram: return snap.memory.percent
        case .gpu: return snap.gpu?.utilization
        case .diskActive: return snap.disk.active
        case .diskFree: return snap.bootVolume?.usedPercent
        case .todayUp, .todayDown: return cycle()?.percent
        case .gpuTemp: return snap.thermals.gpu.map { min(max(($0 - 40) / 55 * 100, 0), 100) }
        case .cpuTemp: return snap.thermals.cpu.map { min(max(($0 - 40) / 60 * 100, 0), 100) }
        case .battery: return snap.battery.map { 100 - Double($0.percent) }
        default: return nil
        }
    }

    /// The value text of a metric.
    func value(_ m: Metric) -> String {
        let s = snap
        switch m {
        case .cpu: return Fmt.percent(s.cpu.total)
        case .ram: return Fmt.percent(s.memory.percent)
        case .gpu: return s.gpu.map { Fmt.percent($0.utilization) } ?? "–"
        case .vram: return s.gpu?.memoryUsed.map(Fmt.bytes) ?? "–"
        case .gpuTemp: return s.thermals.gpu.map(Fmt.temperature) ?? "–"
        case .cpuTemp: return s.thermals.cpu.map(Fmt.temperature) ?? "–"
        case .diskRead: return Fmt.rate(s.disk.readBps)
        case .diskWrite: return Fmt.rate(s.disk.writeBps)
        case .diskActive: return s.disk.active.map(Fmt.percent) ?? "–"
        case .diskFree: return s.bootVolume.map { Fmt.percent($0.usedPercent) } ?? "–"
        case .up: return Fmt.speed(s.net.upBps, settings.unit)
        case .down: return Fmt.speed(s.net.downBps, settings.unit)
        case .todayUp: return Fmt.bytes(usage.get(Day.today()).sent)
        case .todayDown: return Fmt.bytes(usage.get(Day.today()).recv)
        case .topProcess: return s.topCPU.first?.name ?? "–"
        case .battery: return s.battery.map { "\($0.percent)%" } ?? "–"
        case .fan: return s.thermals.fans.map(\.rpm).max().map { "\(Int($0)) rpm" } ?? "–"
        }
    }

    /// Series for a metric's sparkline, when it has one.
    func series(_ m: Metric) -> (SeriesKey, Float)? {
        switch m {
        case .cpu: return (.cpu, 100)
        case .ram: return (.ram, 100)
        case .gpu: return (.gpu, 100)
        case .diskActive: return (.diskActive, 100)
        case .diskRead: return (.diskRead, 0)
        case .diskWrite: return (.diskWrite, 0)
        case .up: return (.up, 0)
        case .down: return (.down, 0)
        case .cpuTemp: return (.cpuTemp, 110)
        case .gpuTemp: return (.gpuTemp, 110)
        default: return nil
        }
    }

    func color(_ m: Metric) -> RGBA {
        let base = settings.color(m, dark: dark)
        guard let p = percent(m) else { return base }
        return Heat.mark(base, pct: p, warn: settings.warnPct, crit: settings.critPct)
    }

    func textColor(_ m: Metric, base: RGBA) -> RGBA {
        guard let p = percent(m) else { return base }
        let dk = dark
        return Heat.ink(base, pct: p, warn: settings.warnPct, crit: settings.critPct,
                        warnInk: dk ? RGBA(255, 183, 77) : RGBA(156, 90, 0),
                        critInk: dk ? RGBA(255, 105, 97) : RGBA(196, 47, 28))
    }
}
