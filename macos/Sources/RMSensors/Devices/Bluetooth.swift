import Foundation
import IOKit

/// Pure: "85%" / "85" / 85 -> 85; nil when not a percentage.
func percentValue(_ v: Any?) -> Int? {
    if let n = v as? NSNumber { let i = n.intValue; return (0...100).contains(i) ? i : nil }
    guard let s = v as? String else { return nil }
    let digits = s.trimmingCharacters(in: CharacterSet(charactersIn: "% ").union(.whitespaces))
    guard let i = Int(digits), (0...100).contains(i) else { return nil }
    return i
}

/// Pure: a device kind from a minor type or a product name.
func bluetoothKind(minorType: String?, name: String) -> String {
    let t = (minorType ?? "").lowercased()
    let n = name.lowercased()
    if t.contains("mouse") || n.contains("mouse") { return "Mouse" }
    if t.contains("keyboard") || n.contains("keyboard") { return "Keyboard" }
    if t.contains("trackpad") || n.contains("trackpad") { return "Trackpad" }
    if t.contains("headphone") || t.contains("headset") || n.contains("airpods") || n.contains("beats") || n.contains("buds") { return "Headphones" }
    if t.contains("gamepad") || t.contains("joystick") || n.contains("controller") { return "Gamepad" }
    if t.contains("speaker") || t.contains("loudspeaker") { return "Speaker" }
    if t.contains("pencil") || t.contains("pen") { return "Pen" }
    return "Other"
}

/// Pure: devices from `system_profiler SPBluetoothDataType -json` (macOS 13+ shape: "device_connected" /
/// "device_not_connected" lists; macOS 12 shape: "devices_list" with "device_connected": "attrib_Yes").
func parseBluetoothProfile(_ data: Data) -> [BTDevice] {
    guard let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
          let items = root["SPBluetoothDataType"] as? [[String: Any]] else { return [] }
    var out: [BTDevice] = []
    func add(_ entry: [String: Any], connected: Bool?) {
        for (name, value) in entry {
            guard let d = value as? [String: Any] else { continue }
            var isConnected = connected ?? false
            if connected == nil, let c = d["device_connected"] as? String { isConnected = c == "attrib_Yes" }
            var batteries: [BTBattery] = []
            if let v = percentValue(d["device_batteryLevelMain"]) { batteries.append(BTBattery(label: "", percent: v)) }
            if let v = percentValue(d["device_batteryLevelLeft"]) { batteries.append(BTBattery(label: "Left", percent: v)) }
            if let v = percentValue(d["device_batteryLevelRight"]) { batteries.append(BTBattery(label: "Right", percent: v)) }
            if let v = percentValue(d["device_batteryLevelCase"]) { batteries.append(BTBattery(label: "Case", percent: v)) }
            if batteries.isEmpty, let v = percentValue(d["device_batteryLevel"]) { batteries.append(BTBattery(label: "", percent: v)) }
            let address = (d["device_address"] as? String) ?? name
            out.append(BTDevice(id: address, name: name, kind: bluetoothKind(minorType: d["device_minorType"] as? String, name: name),
                                connected: isConnected, batteries: batteries))
        }
    }
    for item in items {
        for (key, connected) in [("device_connected", true), ("device_not_connected", false)] {
            if let list = item[key] as? [[String: Any]] { list.forEach { add($0, connected: connected) } }
        }
        if let list = item["devices_list"] as? [[String: Any]] { list.forEach { add($0, connected: nil) } }
    }
    return out
}

/// Pure: one list from the registry's HID batteries and system_profiler's devices; the registry's
/// (fresher) number wins for a device both know, matched by address or name.
func mergeBluetooth(registry: [BTDevice], profile: [BTDevice]) -> [BTDevice] {
    func key(_ s: String) -> String { s.lowercased().replacingOccurrences(of: "-", with: ":") }
    var out = profile.filter { $0.connected }
    for r in registry {
        if let i = out.firstIndex(where: { key($0.id) == key(r.id) || $0.name.lowercased() == r.name.lowercased() }) {
            if !r.batteries.isEmpty { out[i].batteries = r.batteries }
            out[i].connected = true
        } else {
            out.append(r)
        }
    }
    return out.sorted { a, b in
        if a.batteries.isEmpty != b.batteries.isEmpty { return !a.batteries.isEmpty }
        return a.name.localizedStandardCompare(b.name) == .orderedAscending
    }
}

/// Batteries of connected Bluetooth accessories. Two sources, no Bluetooth permission prompt:
///   * the IORegistry: Apple HID accessories (Magic Mouse / Keyboard / Trackpad) publish "BatteryPercent";
///     ~1 ms, read when the page opens and every minute while it is open;
///   * `system_profiler SPBluetoothDataType -json` for everything else (AirPods left / right / case):
///     ~1-3 s, so at most once a minute, only while the Bluetooth page is open, on a background queue.
public final class BluetoothReader: @unchecked Sendable {
    private var lastProfileNs: UInt64 = 0
    private var profile: [BTDevice] = []
    public private(set) var notes: [String] = []

    public init() {}

    /// `allowProfiler`: also run system_profiler when its last run is older than `profilerMaxAge`.
    public func read(allowProfiler: Bool, profilerMaxAge: TimeInterval = 60) -> [BTDevice] {
        notes.removeAll()
        let registry = BluetoothReader.registryDevices()
        notes.append("bluetooth: \(registry.count) registry device(s) with a battery")
        let now = monotonicNs()
        if allowProfiler, lastProfileNs == 0 || Double(now &- lastProfileNs) / 1e9 >= profilerMaxAge {
            lastProfileNs = now
            let t0 = monotonicNs()
            if let data = runTool("/usr/sbin/system_profiler", ["SPBluetoothDataType", "-json"], timeout: 20) {
                profile = parseBluetoothProfile(data)
                notes.append("bluetooth: system_profiler \(profile.count) device(s), \(profile.filter(\.connected).count) connected, \(Int(microsSince(t0) / 1000)) ms")
            } else {
                notes.append("bluetooth: system_profiler gave nothing (\(Int(microsSince(t0) / 1000)) ms)")
            }
        }
        return mergeBluetooth(registry: registry, profile: profile)
    }

    static func registryDevices() -> [BTDevice] {
        var out: [BTDevice] = []
        var seen = Set<String>()
        for cls in ["AppleDeviceManagementHIDEventService", "IOHIDDevice", "AppleBluetoothHIDKeyboard", "BNBMouseDevice", "BNBTrackpadDevice"] {
            for svc in IOReg.services(cls) {
                defer { IOObjectRelease(svc) }
                guard let pct = percentValue(IOReg.property(svc, "BatteryPercent")) else { continue }
                let name = IOReg.up(svc, depth: 4) { IOReg.string($0, "Product") } ?? "Accessory"
                let address = IOReg.up(svc, depth: 4) { IOReg.string($0, "DeviceAddress") ?? IOReg.string($0, "SerialNumber") } ?? name
                guard !seen.contains(address) else { continue }
                seen.insert(address)
                out.append(BTDevice(id: address, name: name, kind: bluetoothKind(minorType: nil, name: name), connected: true,
                                    batteries: [BTBattery(label: "", percent: pct)]))
            }
        }
        return out
    }
}
