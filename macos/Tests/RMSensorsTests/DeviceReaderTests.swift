import XCTest
@testable import RMSensors

/// The parsing behind the device pages, tested without the hardware.
final class DeviceReaderTests: XCTestCase {
    func testNVMeSMARTLog() {
        var b = [UInt8](repeating: 0, count: 512)
        b[0] = 0                          // no critical warning
        b[1] = 0x37; b[2] = 0x01          // 311 K = 37.85 C
        b[3] = 100; b[4] = 99; b[5] = 3   // spare 100 %, threshold 99 %, 3 % used
        // data units written: 36_000_000 units of 512_000 bytes = 18.4 TB
        var w: UInt64 = 36_000_000
        for i in 0..<8 { b[48 + i] = UInt8(w & 0xff); w >>= 8 }
        b[128] = 0x30; b[129] = 0x07      // 1840 power-on hours
        b[144] = 12                       // unsafe shutdowns
        let h = parseNVMeSMARTLog(b)
        XCTAssertNotNil(h)
        XCTAssertEqual(h?.temperatureC ?? 0, 37.85, accuracy: 0.01)
        XCTAssertEqual(h?.availableSpare, 100)
        XCTAssertEqual(h?.percentUsed, 3)
        XCTAssertEqual(h?.bytesWritten ?? 0, 18_432_000_000_000, accuracy: 1)
        XCTAssertEqual(h?.powerOnHours, 1840)
        XCTAssertEqual(h?.unsafeShutdowns, 12)
        XCTAssertEqual(h?.healthy, true)
        b[0] = 0x4
        XCTAssertEqual(parseNVMeSMARTLog(b)?.healthy, false)
        XCTAssertNil(parseNVMeSMARTLog([UInt8](repeating: 0, count: 512)), "an untouched buffer is no reading")
        XCTAssertNil(parseNVMeSMARTLog([1, 2, 3]))
    }

    func testBSDCandidates() {
        XCTAssertEqual(bsdCandidates("disk3s1s1"), ["disk3s1s1", "disk3s1", "disk3"])
        XCTAssertEqual(bsdCandidates("disk10s2"), ["disk10s2", "disk10"])
        XCTAssertEqual(bsdCandidates("disk4"), ["disk4"])
    }

    func testUSBSpeedCodes() {
        XCTAssertEqual(DriveReader.usbSpeedBps(2), 480_000_000)
        XCTAssertEqual(DriveReader.usbSpeedBps(3), 5_000_000_000)
        XCTAssertNil(DriveReader.usbSpeedBps(9))
    }

    func testRefreshRatesAtCurrentResolution() {
        let cur = DisplayModeInfo(width: 2560, height: 1440, pixelWidth: 2560, pixelHeight: 1440, refresh: 60)
        let modes = [
            cur,
            DisplayModeInfo(width: 2560, height: 1440, pixelWidth: 2560, pixelHeight: 1440, refresh: 120),
            DisplayModeInfo(width: 2560, height: 1440, pixelWidth: 2560, pixelHeight: 1440, refresh: 59.94),
            DisplayModeInfo(width: 1920, height: 1080, pixelWidth: 1920, pixelHeight: 1080, refresh: 144),
            DisplayModeInfo(width: 1280, height: 720, pixelWidth: 2560, pixelHeight: 1440, refresh: 100),
        ]
        XCTAssertEqual(refreshRates(modes, matching: cur), [59.94, 60, 120])
        let silent = DisplayModeInfo(width: 1512, height: 982, pixelWidth: 3024, pixelHeight: 1964, refresh: 0)
        XCTAssertEqual(refreshRates([silent], matching: silent), [])
    }

    func testTransportNames() {
        XCTAssertEqual(transportName(["Upstream": "DP", "Downstream": "HDMI"]), "HDMI")
        XCTAssertEqual(transportName(["Upstream": "DP", "Downstream": "DP"]), "DisplayPort / USB-C")
        XCTAssertNil(transportName(nil))
        XCTAssertNil(transportName([:]))
    }

    func testBatteryTemperatureAndMilliwatts() {
        XCTAssertEqual(batteryTemperature(3062) ?? 0, 30.62, accuracy: 0.001)
        XCTAssertEqual(batteryTemperature(3032) ?? 0, 30.32, accuracy: 0.001)
        XCTAssertNil(batteryTemperature(0))
        XCTAssertNil(batteryTemperature(nil))
        XCTAssertEqual(milliwatts(NSNumber(value: 6250)) ?? 0, 6.25, accuracy: 0.0001)
        XCTAssertNil(milliwatts(NSNumber(value: 0)))
        XCTAssertNil(milliwatts("x"))
    }

    func testBluetoothProfileParsing() {
        let json = """
        {"SPBluetoothDataType":[{"controller_properties":{"controller_state":"attrib_on"},
          "device_connected":[
            {"AirPods Pro":{"device_address":"AA:BB:CC:DD:EE:01","device_batteryLevelLeft":"100%","device_batteryLevelRight":"97%","device_batteryLevelCase":"45%","device_minorType":"Headphones"}},
            {"Magic Mouse":{"device_address":"AA:BB:CC:DD:EE:02","device_batteryLevelMain":"64%","device_minorType":"Mouse"}}],
          "device_not_connected":[{"Old Speaker":{"device_address":"AA:BB:CC:DD:EE:03","device_minorType":"Speaker"}}]}]}
        """
        let d = parseBluetoothProfile(Data(json.utf8))
        XCTAssertEqual(d.count, 3)
        let pods = d.first { $0.name == "AirPods Pro" }
        XCTAssertEqual(pods?.batteries.map(\.label), ["Left", "Right", "Case"])
        XCTAssertEqual(pods?.lowest, 45)
        XCTAssertEqual(pods?.kind, "Headphones")
        XCTAssertEqual(d.first { $0.name == "Magic Mouse" }?.batteries.first?.percent, 64)
        XCTAssertEqual(d.first { $0.name == "Old Speaker" }?.connected, false)

        let legacy = """
        {"SPBluetoothDataType":[{"devices_list":[{"Keyboard":{"device_connected":"attrib_Yes","device_batteryLevelMain":"88%","device_minorType":"Keyboard"}}]}]}
        """
        let l = parseBluetoothProfile(Data(legacy.utf8))
        XCTAssertEqual(l.first?.connected, true)
        XCTAssertEqual(l.first?.batteries.first?.percent, 88)
        XCTAssertEqual(parseBluetoothProfile(Data("not json".utf8)), [])
    }

    func testBluetoothMergePrefersRegistryAndDropsDisconnected() {
        let profile = [
            BTDevice(id: "aa:bb", name: "Magic Mouse", kind: "Mouse", connected: true, batteries: [BTBattery(label: "", percent: 60)]),
            BTDevice(id: "cc:dd", name: "Gone", kind: "Other", connected: false, batteries: []),
        ]
        let registry = [
            BTDevice(id: "AA-BB", name: "Magic Mouse", kind: "Mouse", connected: true, batteries: [BTBattery(label: "", percent: 58)]),
            BTDevice(id: "ee", name: "Magic Keyboard", kind: "Keyboard", connected: true, batteries: [BTBattery(label: "", percent: 90)]),
        ]
        let m = mergeBluetooth(registry: registry, profile: profile)
        XCTAssertEqual(m.map(\.name), ["Magic Keyboard", "Magic Mouse"])
        XCTAssertEqual(m.first { $0.name == "Magic Mouse" }?.lowest, 58)
    }

    func testPercentAndKind() {
        XCTAssertEqual(percentValue("85%"), 85)
        XCTAssertEqual(percentValue(NSNumber(value: 40)), 40)
        XCTAssertNil(percentValue("n/a"))
        XCTAssertNil(percentValue(NSNumber(value: 140)))
        XCTAssertEqual(bluetoothKind(minorType: nil, name: "Magic Trackpad"), "Trackpad")
        XCTAssertEqual(bluetoothKind(minorType: "Gamepad", name: "Xbox Wireless"), "Gamepad")
    }

    func testEthernetMedia() {
        // IFM_ETHER | subtype (| IFM_FDX 0x100000 must not matter)
        XCTAssertEqual(ethernetMediaBps(0x20 | 16), 1_000_000_000)
        XCTAssertEqual(ethernetMediaBps(0x20 | 16 | 0x100000), 1_000_000_000)
        XCTAssertEqual(ethernetMediaBps(0x20 | 6), 100_000_000)
        XCTAssertEqual(ethernetMediaBps(0x20 | 22), 2_500_000_000)
        XCTAssertEqual(ethernetMediaBps(0x20 | 21), 10_000_000_000)
        XCTAssertNil(ethernetMediaBps(0x20 | 0), "autoselect is not a speed")
        XCTAssertNil(ethernetMediaBps(0x80 | 16), "Wi-Fi media is not Ethernet")
    }

    func testPowerMetricsPlist() throws {
        let root: [String: Any] = [
            "elapsed_ns": 1_000_000_000,
            "thermal_pressure": "Nominal",
            "processor": [
                "cpu_power": 2100.0, "gpu_power": 400.0, "ane_power": 0.0, "combined_power": 2500.0,
                "clusters": [
                    ["name": "E-Cluster", "freq_hz": 1_260_000_000.0, "idle_ratio": 0.82] as [String: Any],
                    ["name": "P-Cluster", "freq_hz": 3_228_000_000.0, "idle_ratio": 0.58] as [String: Any],
                ] as [[String: Any]],
            ] as [String: Any],
            "gpu": ["freq_hz": 1398.0, "idle_ratio": 0.88] as [String: Any],
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: root, format: .xml, options: 0)
        var stream = Data("garbage-from-an-earlier-sample".utf8)
        stream.append(0)
        stream.append(data)
        stream.append(0)
        stream.append(Data("<?xml version=\"1.0\"?><plist><dict><key>half".utf8))  // still being written
        let s = latestPowerMetrics(stream)
        XCTAssertEqual(s?.cpuWatts ?? 0, 2.1, accuracy: 0.001)
        XCTAssertEqual(s?.gpuWatts ?? 0, 0.4, accuracy: 0.001)
        XCTAssertEqual(s?.packageWatts ?? 0, 2.5, accuracy: 0.001)
        XCTAssertEqual(s?.clusters.map(\.name), ["E-Cluster", "P-Cluster"])
        XCTAssertEqual(s?.clusters.last?.freqMHz ?? 0, 3228, accuracy: 0.1)
        XCTAssertEqual(s?.clusters.last?.active ?? 0, 42, accuracy: 0.1)
        XCTAssertEqual(s?.gpuFreqMHz ?? 0, 1398, accuracy: 0.1)
        XCTAssertEqual(s?.gpuActive ?? 0, 12, accuracy: 0.1)
        XCTAssertEqual(s?.thermalPressure, "Nominal")
        XCTAssertNil(latestPowerMetrics(Data()))
    }

    func testPowerMetricsEnergyFallback() {
        let s = powerMetricsSample(["elapsed_ns": 2_000_000_000, "processor": ["cpu_energy": 4000.0] as [String: Any]])
        XCTAssertEqual(s.cpuWatts ?? 0, 2.0, accuracy: 0.001)
        XCTAssertEqual(s.packageWatts ?? 0, 2.0, accuracy: 0.001)
    }
}
