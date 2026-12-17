import Foundation

/// The five Insights together: one ring, one sample entry point, one file.
///
/// Per sample (`onSample`) every feature does O(1) work on plain values: no allocation in the
/// steady state, no text, no disk. `insights.json` is written at most once a minute when something
/// changed (`saveIfDue`), and on sleep and quit (`flush`), off the main thread.
public final class Insights {
    public static let pageKeys = ["incidents", "sleep", "heldback", "baseline", "ghost"]
    static let saveEvery: Double = 60

    public let ring = InsightRing()
    public let incidents = IncidentCards()
    public let sleep = SleepVerdict()
    public let held = HeldBack()
    public let baseline = IdleBaseline()
    public let ghost = GhostMemory()
    /// Where `insights.json` lives; nil = never written (demo, tests).
    public let url: URL?
    /// Built-in demo data (`RESMON_INSIGHTS_DEMO`): samples are not fed and nothing is saved.
    public internal(set) var demo: Demo = .off
    private var lastSave: Double = 0
    private var dirty = false
    private let io = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.insights", qos: .utility)

    /// Per-sample cost, measured by the caller around `onSample` (nanoseconds).
    public private(set) var costCount = 0
    public private(set) var costTotalNs: UInt64 = 0
    public private(set) var costMaxNs: UInt64 = 0

    public enum Demo: Equatable, Sendable {
        case off, laptop, desktop
        /// `RESMON_INSIGHTS_DEMO=1` / `laptop` / `desktop`.
        public static func from(_ v: String?) -> Demo {
            switch v?.trimmingCharacters(in: .whitespaces).lowercased() {
            case "1", "laptop", "true", "yes": return .laptop
            case "desktop": return .desktop
            default: return .off
            }
        }
    }

    public init(url: URL?, now: Double = Date().timeIntervalSince1970) {
        self.url = url
        if let url, let data = try? Data(contentsOf: url) { load(data, now: now) }
    }

    /// Process lists are wanted on the next sample (an incident or a night needs a culprit, or an
    /// idle window is open).
    public var wantsProcs: Bool {
        demo == .off && (incidents.wantsProcs || sleep.wantsProcs || baseline.wantsProcs)
    }

    /// One sample, right after the sensors. Returns notifications to show.
    public func onSample(_ s: InsightSample) -> [InsightNotice] {
        guard demo == .off else { return [] }
        ring.push(s)
        var out = incidents.onSample(s, ring: ring)
        let a = sleep.onSample(s)
        if !a.isEmpty { out += a }
        held.onSample(s)
        baseline.onSample(s)
        let g = ghost.onSample(s)
        if !g.isEmpty { out += g }
        return out
    }

    /// The caller timed one `onSample`.
    public func recordCost(ns: UInt64) {
        costCount += 1
        costTotalNs &+= ns
        costMaxNs = max(costMaxNs, ns)
    }

    public var costSummary: String {
        guard costCount > 0 else { return "no samples" }
        return String(format: "%.1f us avg, %.1f us max over %ld samples", Double(costTotalNs) / Double(costCount) / 1000, Double(costMaxNs) / 1000, costCount)
    }

    // MARK: events

    public func screensSlept(at t: Double) {
        guard demo == .off else { return }
        sleep.begin(t)
        incidents.addContext(t, "Display off")
    }

    public func screensWoke(at t: Double) {
        guard demo == .off else { return }
        sleep.end(t)
        incidents.addContext(t, "Display on")
    }

    public func willSleep(at t: Double) {
        guard demo == .off else { return }
        sleep.begin(t, systemSleep: true)
        incidents.addContext(t, "Sleep")
        flush()
    }

    /// The Mac woke. `displayAsleep`: the display stays off (the night goes on until it is back).
    public func didWake(at t: Double, reason: String?, displayAsleep: Bool) {
        guard demo == .off else { return }
        incidents.addContext(t, "Wake")
        if let r = reason { sleep.wakeReason(r, at: t) }
        if !displayAsleep { sleep.end(t) }
    }

    /// A diagnostic report showed up (`fresh`) or was found at start.
    public func onReport(_ r: IncidentCards.Report, now: Double, fresh: Bool) {
        guard demo == .off else { return }
        incidents.onReport(r, ring: ring, now: now, fresh: fresh)
    }

    /// The daily look at macOS, apps and background items.
    public func probe(build: String?, version: String?, apps: [String: String]?, appNames: [String: String], startup: [String]?, now: Double) {
        guard demo == .off else { return }
        baseline.probe(build: build, version: version, apps: apps, appNames: appNames, startup: startup, now: now)
    }

    // MARK: pages

    public func panel(_ key: String, now: Double) -> InsightPanel {
        switch key {
        case "incidents": return incidents.panel(now: now)
        case "sleep": return sleep.panel(now: now, battery: demo == .off ? nil : demo == .laptop)
        case "heldback": return held.panel(now: now)
        case "baseline": return baseline.panel(now: now)
        default: return ghost.panel(now: now)
        }
    }

    public func panels(now: Double) -> [InsightPanel] { Self.pageKeys.map { panel($0, now: now) } }

    /// This Mac has a battery (the demo decides in demo mode).
    public var hasBattery: Bool {
        switch demo {
        case .laptop: return true
        case .desktop: return false
        case .off: return sleep.hasBattery
        }
    }

    // MARK: persistence

    struct File: Codable {
        var v: Int
        var incidents: IncidentCards.Saved?
        var sleep: SleepVerdict.Saved?
        var held: HeldBack.Saved?
        var baseline: IdleBaseline.Saved?
        var ghost: GhostMemory.Saved?
    }

    var anyDirty: Bool { dirty || incidents.dirty || sleep.dirty || held.dirty || baseline.dirty || ghost.dirty }

    /// Write when something changed and the last write is a minute old. Cheap when nothing is due.
    public func saveIfDue(now: Double) {
        guard now - lastSave >= Self.saveEvery || now < lastSave else { return }
        lastSave = now
        if anyDirty { flush() }
    }

    /// Write now (sleep, quit, Insights switched off). Encoded here, written off the main thread.
    public func flush(sync: Bool = false) {
        guard demo == .off, let url, anyDirty, let data = encoded() else { return }
        dirty = false
        let write = {
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? data.write(to: url, options: .atomic)
        }
        if sync { io.sync(execute: write) } else { io.async(execute: write) }
    }

    public func encoded() -> Data? {
        let f = File(v: 1, incidents: incidents.save(), sleep: sleep.save(), held: held.save(), baseline: baseline.save(), ghost: ghost.save())
        let e = JSONEncoder()
        e.outputFormatting = [.sortedKeys]
        return try? e.encode(f)
    }

    public func load(_ data: Data, now: Double) {
        guard let f = try? JSONDecoder().decode(File.self, from: data) else { return }
        if let x = f.incidents { incidents.load(x, now: now) }
        if let x = f.sleep { sleep.load(x) }
        if let x = f.held { held.load(x, now: now) }
        if let x = f.baseline { baseline.load(x) }
        if let x = f.ghost { ghost.load(x) }
    }
}
