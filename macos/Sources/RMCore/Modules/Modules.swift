import Foundation

// Settings › Modules, the cartridge rack: what modules exist, what each reads, needs and costs, and the
// pure mapping from what the app knows (switches, Bluetooth access, the powermetrics run) to what each
// cartridge shows. No AppKit; unit-tested (ModulesTests).
//
// Built-ins sit in the rack from the start: slid in = on, lifted out = off. Add-ons wait on the shelf
// until they are slotted in; in the rack they switch like built-ins, and "Hold to pull out" puts them
// back on the shelf. A new module drops in by adding its `ModuleID` and its row in `Modules.all`.

/// Which module. The raw value is its settings key (`mod_<raw>`).
public enum ModuleID: String, CaseIterable, Codable, Sendable, Identifiable, Hashable {
    // Built in.
    case bluetooth, insights, achievements, godsEye = "godseye", admin
    // Add-ons (their panels live on Devices › Add-ons).
    case usb, micCamera = "mic_camera", earbuds, updates, thermal

    public var id: String { rawValue }
}

/// Part of the app from the start, or an add-on that waits on the shelf until it is slotted in.
public enum ModuleKind: Sendable, Equatable {
    case builtIn
    case addOn
}

/// What a module needs from macOS or the person.
public enum ModuleNeeds: Sendable, Equatable {
    case nothing
    /// The admin password, each time it runs (powermetrics runs as root).
    case password
    /// Bluetooth access (macOS asks once).
    case bluetooth

    public var word: String {
        switch self {
        case .nothing: return "Nothing"
        case .password: return "Your password"
        case .bluetooth: return "Bluetooth access"
        }
    }
}

/// One row of the registry.
public struct ModuleInfo: Sendable, Identifiable {
    public let id: ModuleID
    public let name: String
    public let kind: ModuleKind
    public let needs: ModuleNeeds
    /// One line for the shelf.
    public let blurb: String
    /// "What it reads", a few sentences.
    public let reads: String
    /// "What it costs": when it runs and how much.
    public let cost: String
    /// When it runs, two or three words for the fact tile.
    public let runs: String
    /// Where it shows.
    public let shows: String
    /// SF Symbol for lists and notes (the rack draws its own glyphs).
    public let symbol: String

    /// UserDefaults key of its on / off switch. Insights and Achievements keep their own keys.
    public var key: String {
        switch id {
        case .insights: return "insights"
        case .achievements: return "achievements"
        default: return "mod_\(id.rawValue)"
        }
    }

    /// UserDefaults key that says an add-on is in the rack.
    public var fittedKey: String { "mod_\(id.rawValue)_fitted" }
}

public enum Modules {
    /// Every module, in rack order: built-ins, then add-ons in shelf order.
    public static let all: [ModuleInfo] = [
        ModuleInfo(
            id: .bluetooth, name: "Bluetooth devices", kind: .builtIn, needs: .nothing,
            blurb: "Battery of AirPods, mice, keyboards and trackpads on the Bluetooth page.",
            reads: "The Bluetooth accessories macOS knows: name, kind, connected or not, and the battery each one reports, per bud and case for AirPods. From the IORegistry and system_profiler, so macOS asks no Bluetooth permission.",
            cost: "About a millisecond from the registry when the page opens. system_profiler (1 to 3 s) at most once a minute, only while the Bluetooth page is open, on a queue of its own.",
            runs: "Page open", shows: "Devices › Bluetooth", symbol: "dot.radiowaves.left.and.right"),
        ModuleInfo(
            id: .insights, name: "Insights", kind: .builtIn, needs: .nothing,
            blurb: "Incident cards, sleep verdicts, what holds the Mac back, before and after.",
            reads: "What the app already samples, plus what only macOS knows: display and system sleep, wake reasons, Low Power Mode and new diagnostic reports. Everything stays on this Mac.",
            cost: "A few microseconds a sample on the sampling thread, and one look at a diagnostic report when macOS writes one.",
            runs: "Each sample", shows: "Insights", symbol: "lightbulb"),
        ModuleInfo(
            id: .achievements, name: "Achievements", kind: .builtIn, needs: .nothing,
            blurb: "Medals for what your Mac does, counted from what the app already samples.",
            reads: "Nothing new: counted from the samples the app already takes (CPU, memory, network, disks, battery, uptime). Counts and medals stay on this Mac.",
            cost: "A few microseconds a sample. Medals are drawn with Metal only while the page is open.",
            runs: "Each sample", shows: "Achievements", symbol: "medal"),
        ModuleInfo(
            id: .godsEye, name: "God's Eye View", kind: .builtIn, needs: .nothing,
            blurb: "A 3D world of your computer, fed live.",
            reads: "The readings the app already has: network up and down, memory, disks and the busiest apps, pushed into the 3D page while its window is open.",
            cost: "Nothing while closed. Open, a WebKit window draws the scene and the busiest apps are sampled.",
            runs: "Window open", shows: "God's Eye View", symbol: "cube.transparent"),
        ModuleInfo(
            id: .admin, name: "Admin readings", kind: .builtIn, needs: .password,
            blurb: "CPU and GPU clocks and the watts each part draws, with your password.",
            reads: "Clock speed and busy time of the CPU clusters and GPU, the watts the CPU, GPU and Neural Engine draw, and thermal pressure, from macOS's powermetrics tool. It only runs as root, so each run asks for your password.",
            cost: "Nothing until you ask. A run lasts 2 minutes at one sample a second, then stops by itself. Nothing stays installed.",
            runs: "On request", shows: "Devices › Chip, Battery & power", symbol: "lock.shield"),
        ModuleInfo(
            id: .usb, name: "USB", kind: .addOn, needs: .nothing,
            blurb: "Spots devices stuck on a slow USB port.",
            reads: "Every USB device in the IORegistry, the speed its link runs at and what the device says it can do. Flags a fast drive or dock on a slow port, cable or hub.",
            cost: "One registry walk (about a millisecond) when the Add-ons page opens and when a device comes or goes. Nothing polls.",
            runs: "On change", shows: "Devices › Add-ons", symbol: "cable.connector"),
        ModuleInfo(
            id: .micCamera, name: "Mic and camera", kind: .addOn, needs: .nothing,
            blurb: "Shows when the microphone or a camera is in use, now and recently.",
            reads: "Whether each microphone and camera is running, from Core Audio and Core Media I/O, and when it started and stopped. Which app, for the microphone on macOS 14.2 and later. Nothing is recorded or listened to, and macOS asks no permission for it.",
            cost: "Event-driven: macOS tells the app when a device starts or stops. A light look every 3 s while the Add-ons page is open.",
            runs: "On change", shows: "Devices › Add-ons", symbol: "mic"),
        ModuleInfo(
            id: .earbuds, name: "Earbuds nearby", kind: .addOn, needs: .bluetooth,
            blurb: "Left, right and case levels for AirPods and Beats near this Mac, connected or not.",
            reads: "Connected AirPods and Beats from what macOS already shares. With Bluetooth access, also the levels AirPods and Beats advertise nearby: left, right, case and charging. Listens only; never connects or pairs.",
            cost: "Listens only while the Add-ons page is open; at most one update a second reaches the app. macOS asks once for Bluetooth access.",
            runs: "Page open", shows: "Devices › Add-ons", symbol: "airpodspro"),
        ModuleInfo(
            id: .updates, name: "Updates waiting", kind: .addOn, needs: .nothing,
            blurb: "Tells you when macOS updates wait to install, and how long since a restart.",
            reads: "The updates macOS found on its own last check, from its Software Update settings file, and the time since the last restart. Check now asks Software Update directly.",
            cost: "One small file read when the Add-ons page opens. softwareupdate runs only when you press Check now, never on a timer.",
            runs: "Page open", shows: "Devices › Add-ons", symbol: "arrow.triangle.2.circlepath"),
        ModuleInfo(
            id: .thermal, name: "Thermal", kind: .addOn, needs: .nothing,
            blurb: "Shows when macOS slows the Mac for heat.",
            reads: "The thermal pressure macOS reports (nominal to critical), the CPU speed limit where the Mac shares one, the temperatures the sensors give, and the slowdowns Held Back saw.",
            cost: "Nothing new: read from the regular sample.",
            runs: "Each sample", shows: "Devices › Add-ons", symbol: "thermometer.medium"),
    ]

    public static func info(_ id: ModuleID) -> ModuleInfo {
        all.first { $0.id == id } ?? all[0]
    }

    /// Add-ons, in shelf order.
    public static var addOns: [ModuleID] { all.filter { $0.kind == .addOn }.map(\.id) }

    /// Empty slots drawn after the last cartridge.
    public static let emptySlots = 2
}

// MARK: - switches

/// The rack's switches as stored: on / off per module (`mod_<id>`; missing = on) and which add-ons are
/// slotted in (`mod_<id>_fitted`). Insights and Achievements live in their own `Settings` fields.
public struct ModuleSwitches: Equatable, Sendable {
    public var on: [ModuleID: Bool] = [:]
    public var fitted: Set<ModuleID> = []

    public init() {}

    static let ownKeys: Set<ModuleID> = [.insights, .achievements]

    public static func load(_ d: UserDefaults) -> ModuleSwitches {
        var s = ModuleSwitches()
        for m in Modules.all where !ownKeys.contains(m.id) {
            if let v = d.object(forKey: m.key) as? Bool { s.on[m.id] = v }
            if m.kind == .addOn, (d.object(forKey: m.fittedKey) as? Bool) == true { s.fitted.insert(m.id) }
        }
        return s
    }

    public func save(_ d: UserDefaults) {
        for m in Modules.all where !ModuleSwitches.ownKeys.contains(m.id) {
            if let v = on[m.id] { d.set(v, forKey: m.key) } else { d.removeObject(forKey: m.key) }
            if m.kind == .addOn { d.set(fitted.contains(m.id), forKey: m.fittedKey) }
        }
    }
}

extension Settings {
    /// In the rack: built-ins always, add-ons once slotted in.
    public func moduleFitted(_ id: ModuleID) -> Bool {
        Modules.info(id).kind == .builtIn || modules.fitted.contains(id)
    }

    /// Switched on (and, for an add-on, in the rack).
    public func moduleOn(_ id: ModuleID) -> Bool {
        switch id {
        case .insights: return insights
        case .achievements: return achievements
        default: return moduleFitted(id) && (modules.on[id] ?? true)
        }
    }

    /// Slide a cartridge in (on) or lift it out (off).
    public mutating func setModule(_ id: ModuleID, on: Bool) {
        switch id {
        case .insights: insights = on
        case .achievements: achievements = on
        default: modules.on[id] = on
        }
    }

    /// Slot an add-on in from the shelf: it goes into the rack switched on.
    public mutating func fitModule(_ id: ModuleID) {
        guard Modules.info(id).kind == .addOn else { return }
        modules.fitted.insert(id)
        modules.on[id] = true
    }

    /// Pull an add-on out of the rack, back onto the shelf (built-ins stay).
    public mutating func pullModule(_ id: ModuleID) {
        guard Modules.info(id).kind == .addOn else { return }
        modules.fitted.remove(id)
        modules.on[id] = nil
    }

    /// The add-ons in the rack and switched on, in shelf order.
    public var addOnsOn: [ModuleID] { Modules.addOns.filter { moduleOn($0) } }
}

// MARK: - state

/// What macOS says about Bluetooth access (Earbuds nearby).
public enum BluetoothAccess: String, Sendable, Equatable {
    case notDetermined, denied, allowed, unsupported
}

/// The powermetrics run behind Admin readings.
public enum AdminRun: Equatable, Sendable {
    case idle
    /// The password dialog is up.
    case asking
    case live(until: Date)
    case failed(String)
}

/// Everything the cartridges are made from.
public struct ModuleInputs: Equatable, Sendable {
    public var on: Set<ModuleID>
    public var fitted: Set<ModuleID>
    public var bluetooth: BluetoothAccess
    public var admin: AdminRun
    /// "Not now" on a prompt, this session.
    public var later: Set<ModuleID>

    public init(settings: Settings, bluetooth: BluetoothAccess = .notDetermined, admin: AdminRun = .idle, later: Set<ModuleID> = []) {
        on = Set(ModuleID.allCases.filter { settings.moduleOn($0) })
        fitted = Set(ModuleID.allCases.filter { settings.moduleFitted($0) })
        self.bluetooth = bluetooth
        self.admin = admin
        self.later = later
    }
}

/// The status light of a cartridge.
public enum ModuleLED: Sendable, Equatable, Hashable {
    /// Accent, lit: on or running.
    case lit
    /// Amber, blinking: wants an answer (a permission not asked yet, a password dialog up).
    case blink
    /// Amber, steady: on, but waiting on something only you can give.
    case amber
    /// Red: it did not start.
    case crit
    /// Off.
    case dark
}

/// What a cartridge shows.
public enum ModuleState: Equatable, Sendable {
    case on
    case off
    /// An add-on not slotted in.
    case shelf
    /// Earbuds nearby: on, Bluetooth access not asked yet. `asking`: the prompt is up (not "Not now").
    case needsAccess(asking: Bool)
    /// Earbuds nearby: on, Bluetooth access refused in System Settings.
    case denied
    /// Admin readings: on, runs when you give the password.
    case ready
    /// Admin readings: the password dialog is up.
    case asking
    /// Admin readings: powermetrics runs.
    case live(until: Date)
    /// Admin readings: the run did not start.
    case failed(String)

    public var led: ModuleLED {
        switch self {
        case .on, .live: return .lit
        case .needsAccess(asking: true), .asking: return .blink
        case .needsAccess(asking: false), .denied, .ready: return .amber
        case .failed: return .crit
        case .off, .shelf: return .dark
        }
    }

    /// Slid into its slot: everything but off (and the shelf).
    public var seated: Bool {
        switch self {
        case .off, .shelf: return false
        default: return true
        }
    }

    public var inRack: Bool { self != .shelf }

    /// The one line under a cartridge's name.
    public var line: String {
        switch self {
        case .on: return "On"
        case .off: return "Off"
        case .shelf: return "On the shelf"
        case .needsAccess: return "Needs Bluetooth access"
        case .denied: return "Bluetooth access off"
        case .ready: return "On, asks for password"
        case .asking: return "Waiting for password"
        case .live: return "Live now"
        case .failed: return "Did not start"
        }
    }

    /// The LED blinks: the page animates it (unless Reduce Motion is on).
    public var busy: Bool { led == .blink }
}

extension Modules {
    public static func state(_ id: ModuleID, _ i: ModuleInputs) -> ModuleState {
        let m = info(id)
        if m.kind == .addOn && !i.fitted.contains(id) { return .shelf }
        guard i.on.contains(id) else { return .off }
        switch id {
        case .earbuds:
            switch i.bluetooth {
            case .notDetermined: return .needsAccess(asking: !i.later.contains(id))
            case .denied: return .denied
            case .allowed, .unsupported: return .on
            }
        case .admin:
            switch i.admin {
            case .idle: return .ready
            case .asking: return .asking
            case .live(let until): return .live(until: until)
            case .failed(let why): return .failed(why)
            }
        default:
            return .on
        }
    }

    /// The big word on the nameplate and the line under it (the page adds live readings where it has them).
    public static func reading(_ id: ModuleID, _ st: ModuleState) -> (big: String, sub: String) {
        let m = info(id)
        switch st {
        case .shelf: return ("On the shelf", "Slot it in to switch it on. Nothing to download: it is part of the app.")
        case .off: return ("Off", "Lifted out: it reads nothing and costs nothing. Slide it in to switch it on.")
        case .needsAccess: return ("Needs access", "Connected AirPods show already. Earbuds nearby need Bluetooth access.")
        case .denied: return ("No access", "Bluetooth access is off for Resource Monitor in System Settings.")
        case .ready: return ("Ready", "Runs when you ask, for 2 minutes, with your password.")
        case .asking: return ("Waiting", "Answer the macOS password dialog to start powermetrics.")
        case .live: return ("Live", "powermetrics is sampling once a second.")
        case .failed: return ("Did not start", "powermetrics did not start. Try again.")
        case .on: return ("On", "Shows on \(m.shows).")
        }
    }

    /// Type / Needs / Runs / Shows on.
    public static func facts(_ id: ModuleID) -> [(key: String, value: String)] {
        let m = info(id)
        return [
            ("Type", m.kind == .builtIn ? "Built in" : "Add-on"),
            ("Needs", m.needs.word),
            ("Runs", m.runs),
            ("Shows on", m.shows),
        ]
    }
}

// MARK: - prompts

/// An inline prompt on the nameplate (permission, password, a failed run).
public struct ModulePrompt: Equatable, Sendable {
    public enum Tone: Sendable, Equatable { case info, warn, bad }
    public enum Action: Sendable, Equatable { case allowBluetooth, openPrivacy, runAdmin, later }
    public struct Button: Equatable, Sendable {
        public var label: String
        public var accent: Bool
        public var action: Action
    }

    public var tone: Tone
    public var title: String
    public var text: String
    public var buttons: [Button]
}

extension Modules {
    public static func prompt(_ id: ModuleID, _ st: ModuleState) -> ModulePrompt? {
        typealias B = ModulePrompt.Button
        switch st {
        case .needsAccess(let asking):
            return ModulePrompt(
                tone: asking ? .warn : .info, title: "Needs Bluetooth access",
                text: "To hear earbuds near this Mac that are not connected, macOS asks once for Bluetooth access. It only listens; it never connects or pairs. Connected AirPods show without it.",
                buttons: asking ? [B(label: "Allow Bluetooth", accent: true, action: .allowBluetooth), B(label: "Not now", accent: false, action: .later)]
                    : [B(label: "Allow Bluetooth", accent: true, action: .allowBluetooth)])
        case .denied:
            return ModulePrompt(
                tone: .warn, title: "Bluetooth access is off",
                text: "Switch Resource Monitor on in System Settings › Privacy & Security › Bluetooth, then come back. Connected AirPods still show.",
                buttons: [B(label: "Open Privacy & Security", accent: true, action: .openPrivacy)])
        case .ready:
            return ModulePrompt(
                tone: .info, title: "Asks for your password",
                text: "macOS shares clocks and power per part only through powermetrics, which runs as root. Each run asks for your password and stops by itself after 2 minutes. Nothing stays installed.",
                buttons: [B(label: "Read now", accent: true, action: .runAdmin)])
        case .asking:
            return ModulePrompt(tone: .info, title: "Waiting for your password",
                                text: "Answer the macOS password dialog to start powermetrics.", buttons: [])
        case .failed(let why):
            return ModulePrompt(tone: .bad, title: "powermetrics did not start",
                                text: why.isEmpty ? "The run did not start." : why,
                                buttons: [B(label: "Try again", accent: true, action: .runAdmin)])
        case .on, .off, .shelf, .live:
            return nil
        }
    }
}

// MARK: - rack layout

/// The rack's grid: as many cartridges a row as fit at `min` points or more, `gap` apart, stretched to fill
/// the row (CSS `repeat(auto-fill, minmax(min, 1fr))`), at least one.
public enum ModuleRack {
    public static func columns(width: Double, min: Double, gap: Double) -> (count: Int, width: Double) {
        let mn = Swift.max(min, 1)
        let n = Swift.max(Int(((width + gap) / (mn + gap)).rounded(.down)), 1)
        let w = Swift.max((width - gap * Double(n - 1)) / Double(n), 1)
        return (n, w)
    }

    /// Top-left corner and width of each of `count` cells `height` tall, and the total height.
    public static func cells(count: Int, width: Double, min: Double, gap: Double, height: Double) -> (cells: [(x: Double, y: Double, w: Double)], height: Double) {
        let (n, cw) = columns(width: width, min: min, gap: gap)
        var out: [(x: Double, y: Double, w: Double)] = []
        out.reserveCapacity(count)
        for i in 0..<Swift.max(count, 0) {
            let c = i % n, r = i / n
            let x = Double(c) * (cw + gap)
            // The last column ends flush right.
            let w = c == n - 1 ? width - x : cw
            out.append((x, Double(r) * (height + gap), w))
        }
        let rows = (Swift.max(count, 0) + n - 1) / n
        return (out, rows == 0 ? 0 : Double(rows) * height + Double(rows - 1) * gap)
    }
}
