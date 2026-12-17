import Foundation

public enum Theme: String, CaseIterable, Codable, Sendable {
    case auto, dark, light
    public var label: String { self == .auto ? "Match macOS" : rawValue.capitalized }
}

/// How each metric sits in the menu bar.
public enum MenuBarStyle: String, CaseIterable, Codable, Sendable {
    /// Label and value on one line per metric.
    case inline
    /// Two metrics stacked per column (tiny label above value), half the width.
    case stacked
    /// Value only, coloured by metric.
    case compact
    public var label: String {
        switch self {
        case .inline: return "One line"
        case .stacked: return "Stacked"
        case .compact: return "Values only"
        }
    }
}

/// Every user setting. Stored in the app's defaults domain
/// (`defaults read in.emulsionlabs.ResourceMonitor`), one key per field, keys matching the
/// Windows settings.ini where the setting exists there.
public struct Settings: Equatable, Sendable {
    // Menu bar
    public var shown: Set<Metric> = Set(Metric.allCases.filter(\.defaultOn))
    public var order: [Metric] = Metric.allCases
    public var labels = true
    public var sparklines = true
    public var style: MenuBarStyle = .stacked
    public var colors: [Metric: RGBA] = [:]
    // Sampling
    public var intervalMs = 1000
    public var unit: SpeedUnit = .autoBytes
    /// BSD name ("en0") or empty = every physical interface.
    public var interface = ""
    // Look
    public var theme: Theme = .auto
    public var warnPct: Double = 75
    public var critPct: Double = 90
    // Data
    public var dataCapGB: Double = 0
    public var capResetDay = 1
    // Alerts
    public var alerts = AlertRules()
    // App
    public var autoUpdate = true
    public var procGroups = true
    public var insights = true
    /// Notifications from Insights (incidents, sleep verdicts, ghost memory).
    public var insightToasts = true
    /// Bag Guard: put a Mac that stays awake in a bag back to sleep. Off by default.
    public var bagGuard = false
    public var achievements = true
    /// Notifications when an achievement unlocks.
    public var achievementToasts = true
    public var uiSounds = false
    /// Settings › Modules: on / off and which add-ons are slotted in (`mod_<id>`, `mod_<id>_fitted`).
    public var modules = ModuleSwitches()
    public var firstRun = true
    public var lastPage = ""

    public init() {}

    /// Metrics in menu bar order that are switched on.
    public var visibleMetrics: [Metric] { order.filter { shown.contains($0) } }

    public func color(_ m: Metric, dark: Bool) -> RGBA { m.color(dark: dark, override: colors[m]) }

    /// Clamp everything to valid ranges (also after reading a hand-edited value).
    public mutating func normalize() {
        intervalMs = min(max(intervalMs, 250), 10_000)
        warnPct = min(max(warnPct, 1), 100)
        critPct = min(max(critPct, warnPct), 100)
        capResetDay = min(max(capResetDay, 1), 28)
        dataCapGB = max(dataCapGB, 0)
        alerts.seconds = min(max(alerts.seconds, 5), 3600)
        // Every metric exactly once in `order`, new ones appended.
        var seen = Set<Metric>()
        order = order.filter { seen.insert($0).inserted }
        order += Metric.allCases.filter { !seen.contains($0) }
    }
}

/// Reads and writes `Settings` in UserDefaults.
public final class SettingsStore {
    private let d: UserDefaults

    public init(defaults: UserDefaults = .standard) { d = defaults }

    public func load() -> Settings {
        var s = Settings()
        for m in Metric.allCases {
            if let v = d.object(forKey: "show.\(m.rawValue)") as? Bool {
                if v { s.shown.insert(m) } else { s.shown.remove(m) }
            }
            if let hex = d.string(forKey: "color.\(m.rawValue)"), let c = RGBA(hexString: hex) { s.colors[m] = c }
        }
        if let o = d.string(forKey: "order") {
            s.order = o.split(separator: ",").compactMap { Metric(rawValue: String($0).trimmingCharacters(in: .whitespaces)) }
        }
        bool("labels", &s.labels)
        bool("sparklines", &s.sparklines)
        if let v = d.string(forKey: "menubar_style"), let st = MenuBarStyle(rawValue: v) { s.style = st }
        int("interval_ms", &s.intervalMs)
        if let v = d.string(forKey: "speed_unit"), let u = SpeedUnit(key: v) { s.unit = u }
        if let v = d.string(forKey: "adapter") { s.interface = v }
        if let v = d.string(forKey: "theme"), let t = Theme(rawValue: v) { s.theme = t }
        double("warn_pct", &s.warnPct)
        double("crit_pct", &s.critPct)
        double("data_cap_gb", &s.dataCapGB)
        int("cap_reset_day", &s.capResetDay)
        bool("alerts", &s.alerts.enabled)
        double("alert_cpu_pct", &s.alerts.cpuPercent)
        double("alert_ram_pct", &s.alerts.ramPercent)
        int("alert_secs", &s.alerts.seconds)
        double("alert_disk_free_pct", &s.alerts.diskFreePercent)
        int("alert_battery_pct", &s.alerts.batteryPercent)
        bool("alert_cap", &s.alerts.cap)
        bool("auto_update", &s.autoUpdate)
        bool("proc_groups", &s.procGroups)
        bool("insights", &s.insights)
        bool("insight_toasts", &s.insightToasts)
        bool("bag_guard", &s.bagGuard)
        bool("achievements", &s.achievements)
        bool("achievement_toasts", &s.achievementToasts)
        bool("ui_sounds", &s.uiSounds)
        s.modules = ModuleSwitches.load(d)
        bool("first_run", &s.firstRun)
        if let v = d.string(forKey: "window_page") { s.lastPage = v }
        s.alerts.capGB = s.dataCapGB
        s.normalize()
        return s
    }

    public func save(_ s: Settings) {
        for m in Metric.allCases {
            d.set(s.shown.contains(m), forKey: "show.\(m.rawValue)")
            if let c = s.colors[m] { d.set(c.hexString, forKey: "color.\(m.rawValue)") } else { d.removeObject(forKey: "color.\(m.rawValue)") }
        }
        d.set(s.order.map(\.rawValue).joined(separator: ","), forKey: "order")
        d.set(s.labels, forKey: "labels")
        d.set(s.sparklines, forKey: "sparklines")
        d.set(s.style.rawValue, forKey: "menubar_style")
        d.set(s.intervalMs, forKey: "interval_ms")
        d.set(s.unit.rawValue, forKey: "speed_unit")
        d.set(s.interface, forKey: "adapter")
        d.set(s.theme.rawValue, forKey: "theme")
        d.set(s.warnPct, forKey: "warn_pct")
        d.set(s.critPct, forKey: "crit_pct")
        d.set(s.dataCapGB, forKey: "data_cap_gb")
        d.set(s.capResetDay, forKey: "cap_reset_day")
        d.set(s.alerts.enabled, forKey: "alerts")
        d.set(s.alerts.cpuPercent, forKey: "alert_cpu_pct")
        d.set(s.alerts.ramPercent, forKey: "alert_ram_pct")
        d.set(s.alerts.seconds, forKey: "alert_secs")
        d.set(s.alerts.diskFreePercent, forKey: "alert_disk_free_pct")
        d.set(s.alerts.batteryPercent, forKey: "alert_battery_pct")
        d.set(s.alerts.cap, forKey: "alert_cap")
        d.set(s.autoUpdate, forKey: "auto_update")
        d.set(s.procGroups, forKey: "proc_groups")
        d.set(s.insights, forKey: "insights")
        d.set(s.insightToasts, forKey: "insight_toasts")
        d.set(s.bagGuard, forKey: "bag_guard")
        d.set(s.achievements, forKey: "achievements")
        d.set(s.achievementToasts, forKey: "achievement_toasts")
        d.set(s.uiSounds, forKey: "ui_sounds")
        s.modules.save(d)
        d.set(s.firstRun, forKey: "first_run")
        d.set(s.lastPage, forKey: "window_page")
    }

    private func bool(_ k: String, _ v: inout Bool) { if let x = d.object(forKey: k) as? Bool { v = x } }
    private func int(_ k: String, _ v: inout Int) { if let x = d.object(forKey: k) as? NSNumber { v = x.intValue } else if let s = d.string(forKey: k), let x = Int(s) { v = x } }
    private func double(_ k: String, _ v: inout Double) { if let x = d.object(forKey: k) as? NSNumber { v = x.doubleValue } else if let s = d.string(forKey: k), let x = Double(s) { v = x } }
}

/// ~/Library/Application Support/ResourceMonitor (usage.csv, achievements, insights data).
public enum Paths {
    public static var support: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support")
        return base.appendingPathComponent("ResourceMonitor", isDirectory: true)
    }
    public static var usage: URL { support.appendingPathComponent("usage.csv") }
    public static var insights: URL { support.appendingPathComponent("insights.json") }
    public static var logs: URL {
        FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask).first!
            .appendingPathComponent("Logs/ResourceMonitor", isDirectory: true)
    }
}
