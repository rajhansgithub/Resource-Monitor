import CoreBluetooth
import Foundation

/// Bluetooth access as macOS has it for this app (reading it never asks).
public enum DeviceBluetoothAccess: String, Sendable, Equatable {
    case notDetermined, denied, allowed, unsupported
}

/// One Apple proximity pairing advertisement (company ID 0x004C, type 0x07), as heard.
public struct DeviceAdvert: Sendable, Equatable {
    /// CoreBluetooth's identifier of the sender (it changes as AirPods rotate their address).
    public var id: String
    /// Manufacturer data, company ID first.
    public var bytes: [UInt8]
    public var rssi: Int
    public var at: Date
    public init(id: String, bytes: [UInt8], rssi: Int, at: Date) { self.id = id; self.bytes = bytes; self.rssi = rssi; self.at = at }
}

/// Listens for the battery advertisements AirPods and Beats send (Bluetooth LE, Apple proximity pairing).
/// Never connects. The first `start` or `requestAccess` creates the Bluetooth manager, which is when macOS
/// asks for Bluetooth access (Info.plist NSBluetoothAlwaysUsageDescription); nothing here runs before that.
///
/// Scans only between `start` and `stop`. Every advertisement is checked on the scanner's own queue (a
/// few byte compares); what passes is kept per sender and handed over at most once a second.
public final class DeviceEarbudsScanner: NSObject, CBCentralManagerDelegate, @unchecked Sendable {
    public static var access: DeviceBluetoothAccess {
        switch CBManager.authorization {
        case .allowedAlways: return .allowed
        case .denied, .restricted: return .denied
        case .notDetermined: return .notDetermined
        @unknown default: return .notDetermined
        }
    }

    /// How long a sender stays listed after its last advertisement.
    public static let keep: TimeInterval = 60

    private let queue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.earbuds", qos: .utility)
    private var central: CBCentralManager?
    private var wanted = false
    private var adverts: [String: DeviceAdvert] = [:]
    private var dirty = false
    private var flush: DispatchSourceTimer?
    /// Advertisements heard, Apple or not (for the cost line).
    public private(set) var heard = 0
    /// Called on the scanner's queue, at most once a second, with every sender heard in the last minute.
    public var onAdverts: (@Sendable ([DeviceAdvert]) -> Void)?
    /// Called on the scanner's queue when access or the radio's state changes: access, powered on.
    public var onState: (@Sendable (DeviceBluetoothAccess, Bool) -> Void)?

    public override init() { super.init() }

    /// Create the manager (macOS asks for access the first time) without scanning.
    public func requestAccess() {
        queue.async { self.makeCentral() }
    }

    public func start() {
        queue.async {
            self.wanted = true
            self.makeCentral()
            self.scan()
            if self.flush == nil {
                let t = DispatchSource.makeTimerSource(queue: self.queue)
                t.schedule(deadline: .now() + 1, repeating: 1, leeway: .milliseconds(200))
                t.setEventHandler { [weak self] in self?.tick() }
                t.resume()
                self.flush = t
            }
        }
    }

    public func stop() {
        queue.async {
            self.wanted = false
            if self.central?.state == .poweredOn { self.central?.stopScan() }
            self.flush?.cancel()
            self.flush = nil
        }
    }

    private func makeCentral() {
        guard central == nil else { return }
        central = CBCentralManager(delegate: self, queue: queue, options: [CBCentralManagerOptionShowPowerAlertKey: false])
    }

    private func scan() {
        guard wanted, let c = central, c.state == .poweredOn, !c.isScanning else { return }
        c.scanForPeripherals(withServices: nil, options: [CBCentralManagerScanOptionAllowDuplicatesKey: true])
    }

    private func tick() {
        let now = Date()
        let before = adverts.count
        adverts = adverts.filter { now.timeIntervalSince($0.value.at) < DeviceEarbudsScanner.keep }
        guard dirty || adverts.count != before else { return }
        dirty = false
        let list = adverts.values.sorted { $0.rssi > $1.rssi }
        onAdverts?(list)
    }

    public func centralManagerDidUpdateState(_ central: CBCentralManager) {
        let on = central.state == .poweredOn
        let access: DeviceBluetoothAccess = central.state == .unsupported ? .unsupported : DeviceEarbudsScanner.access
        onState?(access, on)
        if on { scan() }
    }

    public func centralManager(_ central: CBCentralManager, didDiscover peripheral: CBPeripheral,
                               advertisementData: [String: Any], rssi RSSI: NSNumber) {
        heard &+= 1
        guard let d = advertisementData[CBAdvertisementDataManufacturerDataKey] as? Data, d.count >= 11 else { return }
        let s = d.startIndex
        guard d[s] == 0x4C, d[s + 1] == 0x00, d[s + 2] == 0x07 else { return }
        let id = peripheral.identifier.uuidString
        let bytes = [UInt8](d)
        if let old = adverts[id], old.bytes == bytes {
            adverts[id]?.at = Date()
            adverts[id]?.rssi = RSSI.intValue
            return
        }
        adverts[id] = DeviceAdvert(id: id, bytes: bytes, rssi: RSSI.intValue, at: Date())
        dirty = true
    }
}
