import AppKit
import Combine
import RMCore
import RMSensors
import SwiftUI

/// What only NSScreen knows about a display (read on the main thread; cheap).
struct ScreenExtras: Equatable {
    var name: String
    var scale: Double
    /// EDR headroom now, the most this screen can do, and its reference-mode value (1 = SDR).
    var edrNow: Double
    var edrMax: Double
    var edrReference: Double
    var maxFPS: Int
    var minInterval: Double
    var maxInterval: Double
    var colorSpace: String?
    var pointWidth: Double
    var pointHeight: Double
    /// ProMotion / adaptive sync: the screen refreshes anywhere in a range.
    var variable: Bool { maxInterval > minInterval + 0.0005 && minInterval > 0 }
}

/// One screen for the Displays page: CoreGraphics + registry facts and the NSScreen extras.
struct ScreenFacts: Identifiable, Equatable {
    var info: DisplayInfo
    var extras: ScreenExtras?
    var id: UInt32 { info.id }

    var name: String {
        if let n = extras?.name, !n.isEmpty { return n }
        return info.productName ?? (info.builtIn ? "Built-in Display" : "Display")
    }

    /// Refresh now: the mode's rate, else what NSScreen says it draws at.
    var currentHz: Double? {
        if let r = info.current?.refresh, r > 0 { return r }
        if let f = extras?.maxFPS, f > 0 { return Double(f) }
        return nil
    }

    /// Best refresh at this resolution (ProMotion screens: the top of the range).
    var bestHz: Double? {
        var best = info.bestHzHere ?? 0
        if let e = extras, e.variable, e.minInterval > 0 { best = max(best, (1 / e.minInterval).rounded()) }
        return best > 0 ? best : nil
    }

    var hdr: Bool { (extras?.edrMax ?? 1) > 1.05 }
}

enum MetricsState: Equatable {
    case idle
    /// The password dialog is up.
    case asking
    case running(until: Date)
    case done
    case cancelled
    case failed(String)
}

/// Data behind the device pages. Static facts are read on a background queue when a page opens (and
/// again when screens or drives change); live values tick only while a device page is on screen.
/// Nothing here runs while no device page is open.
@MainActor
final class DeviceStore: ObservableObject {
    static let shared = DeviceStore()

    @Published var drives: [DriveInfo] = []
    @Published var driveRates: [String: DriveRate] = [:]
    var driveHistory: [String: (read: [Float], write: [Float])] = [:]
    @Published var screens: [ScreenFacts] = []
    @Published var power: PowerSupplyInfo?
    var wattsHistory: [Float] = []
    @Published var bluetooth: [BTDevice] = []
    @Published var bluetoothUpdated: Date?
    @Published var bluetoothBusy = false
    @Published var wifi: WiFiInfo?
    @Published var wifiRead = false
    @Published var ports: [PortInfo] = []
    @Published var chip: ChipInfo?
    @Published var checks: [SpeedCheck] = []
    @Published var checkedAt: Date?
    @Published var metrics: PowerMetricsSample?
    @Published var metricsState: MetricsState = .idle
    /// Pages whose static facts have arrived at least once.
    @Published var loaded = Set<Page>()
    @Published private(set) var demo: Bool
    /// Swap in use, one point per 10 s (GB), for the Memory page.
    var swapHistory: [Float] = []
    var ifaceHistory: [String: (up: [Float], down: [Float])] = [:]
    let hasPowerPage: Bool

    static let sparkLength = 60

    private let queue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.devices", qos: .utility)
    private let btQueue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.bluetooth", qos: .utility)
    private let readers = DeviceReaders()
    private weak var model: Model?
    private var openPages = Set<Page>()
    private var timer: DispatchSourceTimer?
    private var tick = 0
    private var tickSub: AnyCancellable?
    private var swapPoints: [(t: TimeInterval, bytes: UInt64)] = []
    private var lastSwapPoint: TimeInterval = 0
    private var loadedAt: [Page: Date] = [:]
    private var metricsURL: URL?
    private var observers: [NSObjectProtocol] = []

    private init() {
        demo = ProcessInfo.processInfo.environment["RESMON_DEVICES_DEMO"] == "1"
        hasPowerPage = PowerReader.hasPowerPage()
        let ws = NSWorkspace.shared.notificationCenter
        for name in [NSWorkspace.didMountNotification, NSWorkspace.didUnmountNotification] {
            observers.append(ws.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated { self?.reloadIfOpen([.drives, .speed], loader: .drives) }
            })
        }
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reloadIfOpen([.displays, .speed], loader: .displays) }
        })
        observers.append(NotificationCenter.default.addObserver(forName: Notification.Name.NSProcessInfoPowerStateDidChange, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.reloadIfOpen([.power, .speed], loader: .power) }
        })
    }

    /// Hook the store to the model (swap history, interface rates, thermal and memory facts).
    func attach(_ model: Model) {
        guard self.model !== model else { return }
        self.model = model
        tickSub = model.ticked.sink { [weak self] in
            MainActor.assumeIsolated { self?.onSample() }
        }
    }

    // MARK: pages

    func open(_ page: Page, model: Model) {
        attach(model)
        openPages.insert(page)
        model.networkPageOpen = openPages.contains(.network)
        if demo {
            fillDemo()
            return
        }
        for l in loaders(for: page) { load(l, page: page) }
        if page == .speed { rebuildChecks() }
        startTimer()
    }

    func close(_ page: Page) {
        openPages.remove(page)
        model?.networkPageOpen = openPages.contains(.network)
        if openPages.isEmpty {
            timer?.cancel()
            timer = nil
        }
    }

    /// Re-read everything a page shows (the page's refresh button).
    func refresh(_ page: Page) {
        guard !demo else { return }
        for l in loaders(for: page) { load(l, page: page, force: true) }
    }

    /// Switch demo data on or off (snapshots render every device page both ways).
    func setDemo(_ on: Bool) {
        demo = on
        if on {
            fillDemo()
        } else {
            clearAll()
        }
    }

    /// Read every static fact now and wait for it (snapshots): `done` runs on the main thread.
    func loadEverything(_ model: Model, done: @escaping () -> Void) {
        attach(model)
        let r = readers
        queue.async {
            let drives = r.drives.read()
            let rates = r.drives.sampleIO()
            let displays = r.displays.read()
            let power = r.power.read()
            let wifi = r.network.wifi()
            let ports = r.network.ports()
            let chip = r.chip.read()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    defer { done() }
                    guard !self.demo else { return }
                    self.drives = drives
                    self.driveRates = rates
                    self.setScreens(displays)
                    self.power = power
                    self.wifi = wifi
                    self.wifiRead = true
                    self.ports = ports
                    self.chip = chip
                    self.loaded.formUnion(Page.allCases.filter { $0.isDevice })
                    self.rebuildChecks()
                }
            }
        }
        btQueue.async {
            let bt = r.bluetooth.read(allowProfiler: true, profilerMaxAge: 0)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.bluetooth = bt
                    self.bluetoothUpdated = Date()
                }
            }
        }
    }

    // MARK: loading

    enum Loader: Hashable { case drives, displays, power, bluetooth, network, chip }

    private func loaders(for page: Page) -> [Loader] {
        switch page {
        case .drives: return [.drives]
        case .displays: return [.displays]
        case .power: return [.power, .chip]
        case .bluetooth: return [.bluetooth]
        case .network: return [.network]
        case .chip: return [.chip]
        case .memory: return []
        case .speed: return [.displays, .drives, .power, .network, .chip]
        default: return []
        }
    }

    private func reloadIfOpen(_ pages: Set<Page>, loader: Loader) {
        guard !demo, !openPages.isDisjoint(with: pages) else { return }
        load(loader, page: pages.first ?? .speed, force: true)
    }

    private func load(_ l: Loader, page: Page, force: Bool = false) {
        // Static facts are reused for 10 s when you flip between pages.
        if !force, let at = loadedAt[pageKey(l)], Date().timeIntervalSince(at) < 10 {
            loaded.insert(page)
            return
        }
        loadedAt[pageKey(l)] = Date()
        let r = readers
        switch l {
        case .drives:
            queue.async {
                let d = r.drives.read()
                let rates = r.drives.sampleIO()
                DispatchQueue.main.async { MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.drives = d
                    self.driveRates = rates
                    self.finish(page)
                } }
            }
        case .displays:
            queue.async {
                let d = r.displays.read()
                DispatchQueue.main.async { MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.setScreens(d)
                    self.finish(page)
                } }
            }
        case .power:
            queue.async {
                let p = r.power.read()
                DispatchQueue.main.async { MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.power = p
                    self.finish(page)
                } }
            }
        case .network:
            queue.async {
                let w = r.network.wifi()
                let p = r.network.ports()
                DispatchQueue.main.async { MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.wifi = w
                    self.wifiRead = true
                    self.ports = p
                    self.finish(page)
                } }
            }
        case .chip:
            queue.async {
                let c = r.chip.read()
                DispatchQueue.main.async { MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    self.chip = c
                    self.finish(page)
                } }
            }
        case .bluetooth:
            loadBluetooth(force: force)
        }
    }

    private func pageKey(_ l: Loader) -> Page {
        switch l {
        case .drives: return .drives
        case .displays: return .displays
        case .power: return .power
        case .bluetooth: return .bluetooth
        case .network: return .network
        case .chip: return .chip
        }
    }

    private func finish(_ page: Page) {
        loaded.insert(page)
        if openPages.contains(.speed) || page == .speed { rebuildChecks() }
    }

    /// Bluetooth: the registry every time; system_profiler at most once a minute (the refresh button:
    /// at most every 10 s), never while the page is closed.
    private func loadBluetooth(force: Bool) {
        guard !bluetoothBusy else { return }
        bluetoothBusy = true
        let r = readers
        let maxAge: TimeInterval = force ? 10 : 60
        btQueue.async {
            let devices = r.bluetooth.read(allowProfiler: true, profilerMaxAge: maxAge)
            DispatchQueue.main.async { MainActor.assumeIsolated {
                self.bluetoothBusy = false
                guard !self.demo else { return }
                self.bluetooth = devices
                self.bluetoothUpdated = Date()
                self.bluetoothBusy = false
                self.loaded.insert(.bluetooth)
            } }
        }
    }

    private func setScreens(_ displays: [DisplayInfo]) {
        let extras = DeviceStore.screenExtras()
        screens = displays.map { ScreenFacts(info: $0, extras: extras[$0.id]) }
    }

    static func screenExtras() -> [UInt32: ScreenExtras] {
        var out: [UInt32: ScreenExtras] = [:]
        for s in NSScreen.screens {
            guard let n = s.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else { continue }
            out[n.uint32Value] = ScreenExtras(
                name: s.localizedName,
                scale: Double(s.backingScaleFactor),
                edrNow: Double(s.maximumExtendedDynamicRangeColorComponentValue),
                edrMax: Double(s.maximumPotentialExtendedDynamicRangeColorComponentValue),
                edrReference: Double(s.maximumReferenceExtendedDynamicRangeColorComponentValue),
                maxFPS: s.maximumFramesPerSecond,
                minInterval: s.minimumRefreshInterval,
                maxInterval: s.maximumRefreshInterval,
                colorSpace: s.colorSpace?.localizedName,
                pointWidth: Double(s.frame.width),
                pointHeight: Double(s.frame.height)
            )
        }
        return out
    }

    // MARK: live values (device pages open only)

    private func startTimer() {
        guard timer == nil else { return }
        let t = DispatchSource.makeTimerSource(queue: .main)
        t.schedule(deadline: .now() + 1, repeating: 1, leeway: .milliseconds(100))
        t.setEventHandler { [weak self] in MainActor.assumeIsolated { self?.onTimer() } }
        t.resume()
        timer = t
    }

    private func onTimer() {
        guard !demo else { return }
        tick += 1
        let r = readers
        if openPages.contains(.drives) {
            queue.async {
                let rates = r.drives.sampleIO()
                DispatchQueue.main.async { MainActor.assumeIsolated { if !self.demo { self.pushDriveRates(rates) } } }
            }
        }
        if openPages.contains(.power), tick % 2 == 0 {
            queue.async {
                let live = r.power.live()
                DispatchQueue.main.async { MainActor.assumeIsolated { if !self.demo { self.pushPower(live) } } }
            }
        }
        if openPages.contains(.power), tick % 10 == 0 { load(.power, page: .power, force: true) }
        if openPages.contains(.network), tick % 3 == 0 {
            queue.async {
                let w = r.network.wifi()
                DispatchQueue.main.async { MainActor.assumeIsolated { if !self.demo { self.wifi = w } } }
            }
        }
        if openPages.contains(.network), tick % 30 == 0 { load(.network, page: .network, force: true) }
        if openPages.contains(.bluetooth), tick % 60 == 0 { loadBluetooth(force: false) }
        if case .running(let until) = metricsState, tick % 2 == 0, let url = metricsURL {
            if Date() > until.addingTimeInterval(3) {
                metricsState = .done
                try? FileManager.default.removeItem(at: url)
                metricsURL = nil
            } else {
                queue.async {
                    let s = PowerMetricsRunner.latest(output: url)
                    DispatchQueue.main.async { MainActor.assumeIsolated { if let s = s { self.metrics = s } } }
                }
            }
        }
    }

    private func pushDriveRates(_ rates: [String: DriveRate]) {
        driveRates = rates
        for (id, r) in rates {
            var h = driveHistory[id] ?? (read: [], write: [])
            DeviceStore.push(&h.read, Float(r.read))
            DeviceStore.push(&h.write, Float(r.write))
            driveHistory[id] = h
        }
    }

    private func pushPower(_ live: PowerLive) {
        let w = live.systemWatts ?? live.batteryWatts.map { abs($0) }
        if let w = w { DeviceStore.push(&wattsHistory, Float(w)) }
        if var p = power {
            if let s = live.systemWatts { p.systemWatts = s }
            if let b = live.batteryWatts { p.batteryWatts = b }
            if let a = live.adapterInWatts, p.onAC { p.adapterInWatts = a }
            if let pct = live.percent { p.percent = pct }
            power = p
        }
    }

    static func push(_ a: inout [Float], _ v: Float, cap: Int = DeviceStore.sparkLength) {
        a.append(v.isFinite ? v : 0)
        if a.count > cap { a.removeFirst(a.count - cap) }
    }

    /// Every sample: swap points for the Memory page and the swap check, interface rates for the Network
    /// page, the Full speed checks while that page is open.
    private func onSample() {
        guard let m = model else { return }
        let now = ProcessInfo.processInfo.systemUptime
        if now - lastSwapPoint >= 10 {
            lastSwapPoint = now
            let used = m.snap.memory.swapUsed
            swapPoints.append((now, used))
            if swapPoints.count > 64 { swapPoints.removeFirst(swapPoints.count - 64) }
            DeviceStore.push(&swapHistory, Float(Double(used) / 1_073_741_824), cap: 60)
        }
        if openPages.contains(.network) {
            for i in m.snap.interfaces {
                var h = ifaceHistory[i.bsdName] ?? (up: [], down: [])
                DeviceStore.push(&h.up, Float(i.upBps))
                DeviceStore.push(&h.down, Float(i.downBps))
                ifaceHistory[i.bsdName] = h
            }
        }
        if openPages.contains(.speed), !demo, tick % 5 == 0 { rebuildChecks() }
    }

    /// Swap growth over the last five minutes (nil until a minute has been watched).
    func swapGrowth() -> Int64? {
        guard let last = swapPoints.last else { return nil }
        guard let first = swapPoints.first(where: { last.t - $0.t <= 300 }), last.t - first.t >= 60 else { return nil }
        return Int64(last.bytes) - Int64(first.bytes)
    }

    // MARK: admin: powermetrics

    func startMetrics() {
        if demo { return }
        switch metricsState {
        case .asking, .running: return
        default: break
        }
        metricsState = .asking
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("resmon-powermetrics-\(UUID().uuidString).plist")
        let seconds = 120
        DispatchQueue.global(qos: .userInitiated).async {
            let result = PowerMetricsRunner.start(output: url, seconds: seconds, intervalMs: 1000)
            DispatchQueue.main.async { MainActor.assumeIsolated {
                switch result {
                case .started:
                    self.metricsURL = url
                    self.metricsState = .running(until: Date().addingTimeInterval(TimeInterval(seconds)))
                    self.startTimer()
                case .cancelled:
                    self.metricsState = .cancelled
                case .failed(let why):
                    Log.write("powermetrics: \(why)")
                    self.metricsState = .failed(why)
                }
            } }
        }
    }

    // MARK: Full speed

    func rebuildChecks() {
        guard !demo else { return }
        let snap: Snapshot? = (model?.samples ?? 0) > 0 ? model?.snap : nil
        let f = DeviceStore.speedFacts(drives: drives, screens: screens, ports: ports, wifi: wifi, power: power, chip: chip,
                                       machine: model?.machine, snap: snap, swapGrowth: swapGrowth())
        checks = SpeedChecks.run(f)
        checkedAt = Date()
    }

    /// What the Full speed checks look at, from whatever has been read (shared with --self-test).
    nonisolated static func speedFacts(drives: [DriveInfo], screens: [ScreenFacts], ports: [PortInfo], wifi: WiFiInfo?, power: PowerSupplyInfo?,
                                       chip: ChipInfo?, machine: MachineInfo?, snap: Snapshot?, swapGrowth: Int64?) -> SpeedFacts {
        var f = SpeedFacts()
        f.displays = screens.map { s in
            SpeedFacts.Display(id: "\(s.id)", name: s.name, builtIn: s.info.builtIn, currentHz: s.currentHz, bestHz: s.bestHz,
                               bestAnyHz: s.info.bestHzAny, panelMaxHz: s.info.panelMaxHz, variable: s.extras?.variable ?? false)
        }
        f.usbDrives = drives.filter { !$0.isInternal && $0.usb != nil }.map {
            SpeedFacts.USBDrive(id: $0.id, name: $0.name, bcdUSB: $0.usb?.bcdUSB, linkBps: $0.usb?.linkBps)
        }
        var snapLinks: [String: UInt64] = [:]
        for i in snap?.interfaces ?? [] {
            if let l = i.linkBps, snapLinks[i.bsdName] == nil { snapLinks[i.bsdName] = l }
        }
        f.ethernet = ports.filter { $0.kind == "Ethernet" && $0.active && !$0.speeds.isEmpty }.map {
            SpeedFacts.Ethernet(id: $0.id, name: $0.name, linkBps: $0.linkBps ?? snapLinks[$0.id], maxBps: $0.maxBps)
        }
        if let w = wifi, w.connected {
            f.wifi = SpeedFacts.WiFi(bandGHz: w.bandGHz, rssi: w.rssi, txRateMbps: w.txRateMbps)
        }
        let p = power
        f.lowPowerMode = p?.lowPowerMode ?? ProcessInfo.processInfo.isLowPowerModeEnabled
        f.onAC = p.map { $0.hasBattery ? $0.onAC : true }
        f.hasBattery = p?.hasBattery ?? false
        f.adapterWatts = p?.adapter?.watts
        f.typicalWatts = ChargerGuide.typicalWatts(product: chip?.productName ?? machine?.model ?? "", chip: machine?.cpuName ?? "")
        f.batteryWatts = p?.batteryWatts
        f.batteryCharging = p?.charging ?? false
        f.batteryPercent = p?.percent
        f.batteryHealth = p?.health
        f.batteryCondition = BatteryWords.condition(health: p?.healthWord, condition: p?.condition, maxCapacity: p?.health)
        if let s = snap {
            f.thermalState = s.thermals.state
            f.memoryPressure = s.memory.pressure
        } else {
            f.thermalState = ProcessInfo.processInfo.thermalState.rawValue
        }
        f.swapGrowth = swapGrowth
        var seen = Set<String>()
        for d in drives {
            for v in d.volumes where !seen.contains(v.mountPoint) {
                seen.insert(v.mountPoint)
                f.volumes.append(SpeedFacts.Volume(id: v.mountPoint, name: v.name, total: v.total, available: v.available, boot: v.isBoot))
            }
        }
        if !seen.contains("/"), let b = snap?.bootVolume {
            f.volumes.insert(SpeedFacts.Volume(id: "/", name: b.name, total: b.total, available: b.available, boot: true), at: 0)
        }
        return f
    }

    private func clearAll() {
        drives = []; driveRates = [:]; driveHistory = [:]; screens = []; power = nil; wattsHistory = []
        bluetooth = []; bluetoothUpdated = nil; wifi = nil; wifiRead = false; ports = []; chip = nil
        checks = []; checkedAt = nil; metrics = nil; metricsState = .idle; loaded = []; loadedAt = [:]
        ifaceHistory = [:]
    }
}
