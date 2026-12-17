import AppKit
import Combine
import RMCore
import RMSensors

/// Data behind Settings › Modules and Devices › Add-ons, and the switch that arms each add-on's reader.
///
/// Cost rules: nothing reads while its module is off. USB reads when the Add-ons page opens and again only
/// when IOKit says a device came or went. Mic and camera are event-driven while the module is on (Core
/// Audio / Core Media I/O call back when a device starts or stops), plus a light look every 3 s while the
/// page is open. Earbuds nearby listens only while the page is open (and only with Bluetooth access).
/// Updates waiting reads one small file when the page opens; softwareupdate runs only on Check now.
/// RESMON_MODULES_DEMO=1 fills everything with demo data and arms nothing.
@MainActor
final class ModuleStore: ObservableObject {
    static let shared = ModuleStore()

    @Published private(set) var demo: Bool
    @Published private(set) var usb: [ModuleUSBDevice] = []
    @Published private(set) var usbRead = false
    @Published private(set) var av: [AVDevice] = []
    @Published private(set) var avLog = AVLog()
    @Published private(set) var avRead = false
    @Published private(set) var pods: [PodsReading] = []
    @Published private(set) var podsRead = false
    @Published private(set) var bluetoothAccess: BluetoothAccess
    @Published private(set) var bluetoothOn = true
    @Published private(set) var updates: UpdatesInfo?
    @Published private(set) var checking = false
    @Published private(set) var checkNote: String?
    /// "Not now" on a prompt, this session.
    @Published var later: Set<ModuleID> = []

    private weak var model: Model?
    private var subs: [AnyCancellable] = []
    private var pageOpen = false
    private let queue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.modules", qos: .utility)
    private let usbReader = DeviceUSBReader()
    private var usbWatcher: DeviceUSBWatcher?
    private var usbPending = false
    private let avReader = DeviceMicCameraReader()
    private var avWatching = false
    private var avPending = false
    private var scanner: DeviceEarbudsScanner?
    private var scanning = false
    private var nearby: [PodsReading] = []
    private var connected: [PodsReading] = []
    private let btQueue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.modules.bt", qos: .utility)
    private let btReader = BluetoothReader()
    private var btBusy = false
    private var poll: DispatchSourceTimer?
    private var names: [Int32: String] = [:]
    private var observers: [NSObjectProtocol] = []

    private init() {
        let d = ProcessInfo.processInfo.environment["RESMON_MODULES_DEMO"] == "1"
        demo = d
        bluetoothAccess = d ? ModuleDemo.bluetooth : ModuleStore.access(DeviceEarbudsScanner.access)
        if d { fillDemo() }
    }

    static func access(_ a: DeviceBluetoothAccess) -> BluetoothAccess {
        switch a {
        case .notDetermined: return .notDetermined
        case .denied: return .denied
        case .allowed: return .allowed
        case .unsupported: return .unsupported
        }
    }

    /// Hook to the model: arm and disarm readers as switches change.
    func attach(_ model: Model) {
        guard self.model !== model else { return }
        self.model = model
        subs.removeAll()
        model.$settings
            .map { s in ModuleID.allCases.filter { s.moduleOn($0) } }
            .removeDuplicates()
            .sink { [weak self] on in MainActor.assumeIsolated { self?.rearm(Set(on)) } }
            .store(in: &subs)
        observers.append(NotificationCenter.default.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            // Back from System Settings: Bluetooth access may have changed.
            MainActor.assumeIsolated { self?.refreshAccess() }
        })
    }

    func setDemo(_ on: Bool) {
        demo = on
        if on {
            disarmAll()
            fillDemo()
        } else {
            usb = []; usbRead = false; av = []; avLog = AVLog(); avRead = false; pods = []; podsRead = false; updates = nil
            bluetoothAccess = ModuleStore.access(DeviceEarbudsScanner.access)
            if let m = model { rearm(Set(ModuleID.allCases.filter { m.settings.moduleOn($0) })) }
        }
    }

    /// Demo only: what Bluetooth access shows (the snapshots draw the Add-ons page with access given).
    func setDemoAccess(_ a: BluetoothAccess) {
        guard demo else { return }
        bluetoothAccess = a
    }

    /// What the cartridges are made from.
    func inputs(_ s: Settings, admin: MetricsState) -> ModuleInputs {
        ModuleInputs(settings: s, bluetooth: bluetoothAccess, admin: demo ? .idle : ModuleStore.adminRun(admin), later: later)
    }

    static func adminRun(_ m: MetricsState) -> AdminRun {
        switch m {
        case .asking: return .asking
        case .running(let until): return .live(until: until)
        case .failed(let why): return .failed(why)
        case .idle, .done, .cancelled: return .idle
        }
    }

    // MARK: the Add-ons page

    func open(_ model: Model) {
        attach(model)
        pageOpen = true
        guard !demo else { return }
        rearm(Set(ModuleID.allCases.filter { model.settings.moduleOn($0) }))
    }

    func close() {
        pageOpen = false
        guard !demo, let m = model else { return }
        rearm(Set(ModuleID.allCases.filter { m.settings.moduleOn($0) }))
    }

    private func rearm(_ on: Set<ModuleID>) {
        guard !demo else { return }
        // USB: on and the page open.
        if on.contains(.usb) && pageOpen {
            if usbWatcher == nil {
                let w = DeviceUSBWatcher(queue: queue) { [weak self] in
                    DispatchQueue.main.async { MainActor.assumeIsolated { self?.readUSB(soon: true) } }
                }
                w.start()
                usbWatcher = w
            }
            readUSB(soon: false)
        } else if let w = usbWatcher {
            w.stop()
            usbWatcher = nil
        }
        // Mic and camera: event-driven while on; a light look every 3 s while the page is open.
        if on.contains(.micCamera) {
            if !avWatching {
                avWatching = true
                let r = avReader
                let q = queue
                let changed: @Sendable () -> Void = { [weak self] in
                    DispatchQueue.main.async { MainActor.assumeIsolated { self?.readAV() } }
                }
                q.async { r.startWatching(queue: q, onChange: changed) }
            }
            readAV()
        } else if avWatching {
            avWatching = false
            let r = avReader
            queue.async { r.stopWatching() }
            av = []
            avLog = AVLog()
            avRead = false
        }
        if on.contains(.micCamera) && pageOpen {
            startPoll()
        } else {
            poll?.cancel()
            poll = nil
        }
        // Earbuds: connected ones from macOS when the page opens; nearby ones while it is open, with access.
        if on.contains(.earbuds) && pageOpen {
            readConnectedPods()
            if bluetoothAccess == .allowed { startScan() }
        } else {
            stopScan()
        }
        // Updates: the settings file when the page opens.
        if on.contains(.updates) && pageOpen { readUpdates() }
        // God's Eye View lifted out: close its window.
        if !on.contains(.godsEye) && GodsEye.shared.isOpen { GodsEye.shared.close() }
    }

    private func disarmAll() {
        usbWatcher?.stop()
        usbWatcher = nil
        if avWatching {
            avWatching = false
            let r = avReader
            queue.async { r.stopWatching() }
        }
        poll?.cancel()
        poll = nil
        stopScan()
    }

    private func startPoll() {
        guard poll == nil else { return }
        let t = DispatchSource.makeTimerSource(queue: .main)
        t.schedule(deadline: .now() + 3, repeating: 3, leeway: .milliseconds(500))
        t.setEventHandler { [weak self] in MainActor.assumeIsolated { self?.readAV() } }
        t.resume()
        poll = t
    }

    // MARK: USB

    /// Read the USB tree (`soon`: a device came or went; wait a moment so a burst of events is one read).
    private func readUSB(soon: Bool) {
        guard !usbPending else { return }
        usbPending = true
        let r = usbReader
        queue.asyncAfter(deadline: .now() + (soon ? 0.4 : 0)) {
            let entries = r.read()
            let devices = ModuleStore.usbDevices(entries)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.usbPending = false
                    guard !self.demo else { return }
                    self.usb = devices
                    self.usbRead = true
                }
            }
        }
    }

    nonisolated static func usbDevices(_ entries: [DeviceUSBEntry]) -> [ModuleUSBDevice] {
        let byID = Dictionary(entries.map { ($0.registryID, $0) }, uniquingKeysWith: { a, _ in a })
        let list = entries.map { e -> ModuleUSBDevice in
            let link = ModuleUSB.linkBps(linkSpeed: e.linkSpeed, deviceSpeed: e.deviceSpeed, hostSpeed: e.hostSpeed)
            return ModuleUSBDevice(id: "usb-\(e.registryID)", name: e.name, vendor: e.vendor,
                                   kind: ModuleUSB.kind(classes: e.interfaceClasses, name: e.name),
                                   bcdUSB: e.bcdUSB, linkBps: link, depth: e.depth, hub: e.parentID.flatMap { byID[$0]?.name })
        }
        return ModuleUSB.sorted(list)
    }

    // MARK: mic and camera

    private func readAV() {
        guard !avPending, !demo else { return }
        avPending = true
        let r = avReader
        queue.async {
            let list = r.read()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.avPending = false
                    guard !self.demo, self.avWatching else { return }
                    let devices = list.map { d in
                        AVDevice(id: d.id, name: d.name, kind: d.kind == .microphone ? .microphone : .camera, running: d.running,
                                 apps: d.users.map { self.appName($0) })
                    }
                    self.av = devices
                    var log = self.avLog
                    log.feed(devices, now: Date())
                    if log != self.avLog { self.avLog = log }
                    self.avRead = true
                }
            }
        }
    }

    /// An app's name from its process (the bundle ID when it has quit).
    private func appName(_ u: DeviceAVUser) -> String {
        if let n = names[u.pid] { return n }
        let n = NSRunningApplication(processIdentifier: u.pid)?.localizedName ?? u.bundleID ?? "PID \(u.pid)"
        names[u.pid] = n
        return n
    }

    // MARK: earbuds

    func allowBluetooth() {
        guard !demo else { return }
        let s = makeScanner()
        s.requestAccess()
    }

    private func makeScanner() -> DeviceEarbudsScanner {
        if let s = scanner { return s }
        let s = DeviceEarbudsScanner()
        s.onState = { [weak self] access, on in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, !self.demo else { return }
                    self.bluetoothAccess = ModuleStore.access(access)
                    self.bluetoothOn = on
                    if access == .allowed, self.pageOpen, self.model?.settings.moduleOn(.earbuds) == true { self.startScan() }
                }
            }
        }
        s.onAdverts = { [weak self] adverts in
            let readings = adverts.compactMap { a -> PodsReading? in
                guard let p = ProximityPairing.parse(a.bytes) else { return nil }
                return ProximityPairing.reading(id: a.id, p, rssi: a.rssi)
            }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, !self.demo else { return }
                    self.nearby = readings
                    self.mergePods()
                }
            }
        }
        scanner = s
        return s
    }

    private func startScan() {
        guard !scanning, !demo, bluetoothAccess == .allowed else { return }
        scanning = true
        makeScanner().start()
    }

    private func stopScan() {
        guard scanning else { return }
        scanning = false
        scanner?.stop()
        nearby = []
        mergePods()
    }

    private func refreshAccess() {
        guard !demo else { return }
        let a = ModuleStore.access(DeviceEarbudsScanner.access)
        if a != bluetoothAccess { bluetoothAccess = a }
        if a == .allowed, pageOpen, model?.settings.moduleOn(.earbuds) == true { startScan() }
    }

    /// Connected AirPods and Beats from what the Bluetooth page reads (fresh enough), else read now.
    private func readConnectedPods() {
        let store = DeviceStore.shared
        if let at = store.bluetoothUpdated, Date().timeIntervalSince(at) < 60, !store.demo {
            connected = ModuleStore.pods(store.bluetooth)
            podsRead = true
            mergePods()
            return
        }
        guard !btBusy else { return }
        btBusy = true
        let r = btReader
        btQueue.async {
            let devices = r.read(allowProfiler: true, profilerMaxAge: 60)
            let pods = ModuleStore.pods(devices)
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.btBusy = false
                    guard !self.demo else { return }
                    self.connected = pods
                    self.podsRead = true
                    self.mergePods()
                }
            }
        }
    }

    nonisolated static func pods(_ devices: [BTDevice]) -> [PodsReading] {
        devices.filter(\.connected).compactMap { d in
            ProximityPairing.connected(id: d.id, name: d.name, batteries: d.batteries.map { (label: $0.label, percent: $0.percent) })
        }
    }

    private func mergePods() {
        guard !demo else { return }
        pods = ProximityPairing.merge(connected: connected, nearby: nearby)
    }

    var scanningNow: Bool { scanning }

    // MARK: updates

    private func readUpdates() {
        queue.async {
            let info = DeviceUpdatesReader.settingsFile().flatMap { SoftwareUpdates.parse(plist: $0) }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard !self.demo else { return }
                    // A Check now result stays until the file says something newer.
                    if let c = self.updates?.checked, let info, (info.lastCheck ?? .distantPast) < c { return }
                    self.updates = info ?? UpdatesInfo()
                }
            }
        }
    }

    /// Check now: `softwareupdate -l`, on request only.
    func checkUpdates() {
        guard !checking, !demo else { return }
        checking = true
        checkNote = nil
        DispatchQueue.global(qos: .userInitiated).async {
            let r = DeviceUpdatesReader.list()
            let items = SoftwareUpdates.parse(list: r.text)
            let none = r.text.contains("No new software available")
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.checking = false
                    guard !self.demo else { return }
                    if !r.ok && items.isEmpty && !none {
                        self.checkNote = "Software Update did not answer. Try again later."
                        return
                    }
                    var u = self.updates ?? UpdatesInfo()
                    u.items = items
                    u.count = items.count
                    u.checked = Date()
                    self.updates = u
                }
            }
        }
    }

    // MARK: demo

    private func fillDemo() {
        let now = Date()
        usb = ModuleUSB.sorted(ModuleDemo.usb)
        usbRead = true
        let a = ModuleDemo.av(now: now)
        av = a.devices
        avLog = a.log
        avRead = true
        pods = ModuleDemo.pods
        podsRead = true
        updates = ModuleDemo.updates(now: now)
        bluetoothAccess = ModuleDemo.bluetooth
    }

    // MARK: live lines for the nameplate

    /// A live reading for a module that is on, when there is one.
    func live(_ id: ModuleID, model: Model) -> String? {
        switch id {
        case .bluetooth:
            let d = DeviceStore.shared.bluetooth
            if d.isEmpty { return DeviceStore.shared.bluetoothUpdated == nil ? "Reads when the Bluetooth page opens." : "No Bluetooth batteries right now." }
            return "\(d.filter(\.connected).count) connected, \(d.filter { !$0.batteries.isEmpty }.count) with a battery."
        case .usb:
            guard usbRead else { return "Reads when the Add-ons page opens." }
            let n = usb.filter { $0.kind != .hub }
            let slow = n.filter { $0.verdict == .slow }.count
            return slow > 0 ? "\(n.count) devices, \(slow) on a slow port." : "\(n.count) devices, all at full speed."
        case .micCamera:
            let mic = !avLog.open(.microphone).isEmpty, cam = !avLog.open(.camera).isEmpty
            switch (mic, cam) {
            case (true, true): return "Microphone and camera in use now."
            case (true, false): return "Microphone in use now."
            case (false, true): return "Camera in use now."
            case (false, false): return avRead ? "Nothing in use now." : nil
            }
        case .earbuds:
            guard podsRead else { return "Reads when the Add-ons page opens." }
            if pods.isEmpty { return "No AirPods or Beats right now." }
            return pods.map { p in "\(p.name) \(p.lowest.map { "\($0)%" } ?? "")" }.prefix(2).joined(separator: ", ")
        case .updates:
            guard let u = updates else { return "Reads when the Add-ons page opens." }
            return u.waiting == 0 ? "Nothing waiting." : "\(u.waiting) waiting\(u.needsRestart ? ", restart needed" : "")."
        case .thermal:
            return "macOS says: \(ThermalWords.word(model.snap.thermals.state).lowercased())."
        case .insights, .achievements, .godsEye, .admin:
            return nil
        }
    }
}

/// Words for macOS's thermal state.
enum ThermalWords {
    static func word(_ state: Int) -> String {
        switch state {
        case ..<1: return "Nominal"
        case 1: return "Fair"
        case 2: return "Serious"
        default: return "Critical"
        }
    }
}
