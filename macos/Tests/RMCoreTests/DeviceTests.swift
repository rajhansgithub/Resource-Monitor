import XCTest
@testable import RMCore

final class DeviceFormatTests: XCTestCase {
    func testHzRoundsLikeSystemSettings() {
        XCTAssertEqual(DevFmt.hz(59.94), "60 Hz")
        XCTAssertEqual(DevFmt.hz(120), "120 Hz")
        XCTAssertEqual(DevFmt.hz(47.952), "48 Hz")
    }

    func testBitrate() {
        XCTAssertEqual(DevFmt.bitrate(480_000_000), "480 Mb/s")
        XCTAssertEqual(DevFmt.bitrate(1_000_000_000), "1 Gb/s")
        XCTAssertEqual(DevFmt.bitrate(2_500_000_000), "2.5 Gb/s")
        XCTAssertEqual(DevFmt.bitrate(10_000_000_000), "10 Gb/s")
        XCTAssertEqual(DevFmt.bitrate(100_000_000), "100 Mb/s")
        XCTAssertEqual(DevFmt.mbps(866.7), "867 Mb/s")
        XCTAssertEqual(DevFmt.mbps(1200.9), "1.2 Gb/s")
    }

    func testUSBNames() {
        XCTAssertEqual(DevFmt.usbName(linkBps: 12_000_000), "USB 1")
        XCTAssertEqual(DevFmt.usbName(linkBps: 480_000_000), "USB 2")
        XCTAssertEqual(DevFmt.usbName(linkBps: 5_000_000_000), "USB 3 (5 Gb/s)")
        XCTAssertEqual(DevFmt.usbName(linkBps: 10_000_000_000), "USB 3 (10 Gb/s)")
        XCTAssertEqual(DevFmt.usbName(linkBps: 40_000_000_000), "USB4")
    }

    func testDecimalCapacities() {
        XCTAssertEqual(DevFmt.capacity(500_277_790_720), "500 GB")
        XCTAssertEqual(DevFmt.capacity(994_662_584_320), "995 GB")
        XCTAssertEqual(DevFmt.capacity(2_000_398_934_016), "2 TB")
        XCTAssertEqual(DevFmt.decimal(18_400_000_000_000), "18.4 TB")
        XCTAssertEqual(DevFmt.decimal(512), "512 B")
        XCTAssertEqual(DevFmt.decimal(8_400_000_000), "8.4 GB")
    }

    func testWattsMinutesCounts() {
        XCTAssertEqual(DevFmt.watts(4.24), "4.2 W")
        XCTAssertEqual(DevFmt.watts(-12.4), "12 W")
        XCTAssertEqual(DevFmt.watts(0.35), "0.35 W")
        XCTAssertEqual(DevFmt.minutes(45), "45 min")
        XCTAssertEqual(DevFmt.minutes(65), "1 h 5 min")
        XCTAssertEqual(DevFmt.minutes(180), "3 h")
        XCTAssertEqual(DevFmt.count(1840), "1,840")
        XCTAssertEqual(DevFmt.count(1_234_567), "1,234,567")
        XCTAssertEqual(DevFmt.count(12), "12")
        XCTAssertEqual(DevFmt.dBm(-58), "\u{2212}58 dBm")
    }

    func testDiagonal() {
        // 14-inch MacBook Pro panel: 302 x 196 mm.
        let d = DevFmt.diagonalInches(widthMM: 302, heightMM: 196)
        XCTAssertEqual(d ?? 0, 14.2, accuracy: 0.1)
        XCTAssertNil(DevFmt.diagonalInches(widthMM: 0, heightMM: 0))
    }

    func testWiFiWords() {
        XCTAssertEqual(WiFiWords.bars(rssi: -50), 4)
        XCTAssertEqual(WiFiWords.bars(rssi: -60), 3)
        XCTAssertEqual(WiFiWords.bars(rssi: -70), 2)
        XCTAssertEqual(WiFiWords.bars(rssi: -80), 1)
        XCTAssertEqual(WiFiWords.bars(rssi: -90), 0)
        XCTAssertEqual(WiFiWords.bars(rssi: 0), 0)
        XCTAssertEqual(WiFiWords.quality(rssi: -60), "Good")
        XCTAssertEqual(WiFiWords.bandGHz(bandCode: 1, channel: 6), 2)
        XCTAssertEqual(WiFiWords.bandGHz(bandCode: 3, channel: 37), 6)
        XCTAssertEqual(WiFiWords.bandGHz(bandCode: 0, channel: 149), 5)
        XCTAssertEqual(WiFiWords.bandGHz(bandCode: nil, channel: 11), 2)
        XCTAssertNil(WiFiWords.bandGHz(bandCode: nil, channel: nil))
        XCTAssertEqual(WiFiWords.bandName(2), "2.4 GHz")
        XCTAssertEqual(WiFiWords.widthMHz(3), 80)
        XCTAssertEqual(WiFiWords.phy(6), "Wi-Fi 6 (802.11ax)")
        XCTAssertEqual(WiFiWords.security(11), "WPA3 Personal")
        XCTAssertNil(WiFiWords.security(Int.max))
    }

    func testChargerGuide() {
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBook Air (13-inch, M3, 2024)", chip: "Apple M3"), 30)
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBook Air (15-inch, M3, 2024)", chip: "Apple M3"), 35)
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBook Pro (14-inch, Nov 2023)", chip: "Apple M3"), 70)
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBook Pro (14-inch, Nov 2023)", chip: "Apple M3 Pro"), 96)
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBook Pro (16-inch, Nov 2023)", chip: "Apple M3 Max"), 140)
        XCTAssertEqual(ChargerGuide.typicalWatts(product: "MacBookAir10,1", chip: "Apple M1"), 30)
        XCTAssertNil(ChargerGuide.typicalWatts(product: "Mac mini (2023)", chip: "Apple M2"))
        XCTAssertNil(ChargerGuide.typicalWatts(product: "MacBookPro18,3", chip: "Apple M1 Pro"))
    }

    func testBatteryWords() {
        XCTAssertEqual(BatteryWords.condition(health: "Good", condition: nil, maxCapacity: 95), "Normal")
        XCTAssertEqual(BatteryWords.condition(health: "Good", condition: "Check Battery", maxCapacity: 95), "Service recommended")
        XCTAssertEqual(BatteryWords.condition(health: "Poor", condition: nil, maxCapacity: nil), "Service recommended")
        XCTAssertEqual(BatteryWords.condition(health: nil, condition: nil, maxCapacity: 76), "Service recommended")
        XCTAssertNil(BatteryWords.condition(health: nil, condition: nil, maxCapacity: nil))
    }
}

final class SpeedCheckTests: XCTestCase {
    typealias F = SpeedFacts

    // MARK: displays

    func testExternalDisplayBelowItsBestRefreshIsSlow() {
        let c = SpeedChecks.display(F.Display(id: "2", name: "LG UltraGear", builtIn: false, currentHz: 60, bestHz: 120))
        XCTAssertEqual(c.state, .slow)
        XCTAssertEqual(c.now, "60 Hz")
        XCTAssertEqual(c.best, "120 Hz")
        XCTAssertEqual(c.fraction ?? 0, 0.5, accuracy: 0.001)
        XCTAssertEqual(c.settings, .displays)
        XCTAssertTrue(c.headline.contains("120 Hz"))
    }

    func testNTSCRatesCountAsTheSameRate() {
        let c = SpeedChecks.display(F.Display(id: "1", name: "Studio Display", builtIn: false, currentHz: 59.94, bestHz: 60))
        XCTAssertEqual(c.state, .fine)
        XCTAssertEqual(c.headline, "Full 60 Hz")
    }

    func testProMotionIsFine() {
        let c = SpeedChecks.display(F.Display(id: "1", name: "Built-in", builtIn: true, currentHz: 120, bestHz: 120, variable: true))
        XCTAssertEqual(c.state, .fine)
        XCTAssertEqual(c.headline, "ProMotion, up to 120 Hz")
    }

    func testMissingRefreshIsUnknownNeverSlow() {
        XCTAssertEqual(SpeedChecks.display(F.Display(id: "1", name: "X", builtIn: true, currentHz: nil, bestHz: 120)).state, .unknown)
        XCTAssertEqual(SpeedChecks.display(F.Display(id: "1", name: "X", builtIn: true, currentHz: 0, bestHz: nil)).state, .unknown)
        // No mode list: current is the best we know of.
        XCTAssertEqual(SpeedChecks.display(F.Display(id: "1", name: "X", builtIn: false, currentHz: 60, bestHz: nil)).state, .fine)
    }

    func testCableLimitIsInfo() {
        let c = SpeedChecks.display(F.Display(id: "3", name: "Gaming", builtIn: false, currentHz: 60, bestHz: 60, panelMaxHz: 144))
        XCTAssertEqual(c.state, .info)
        XCTAssertEqual(c.best, "144 Hz")
    }

    // MARK: USB

    func testUSB3DriveOnUSB2LinkIsSlow() {
        let c = SpeedChecks.usb(F.USBDrive(id: "disk4", name: "SanDisk Extreme", bcdUSB: 0x0320, linkBps: 480_000_000))
        XCTAssertEqual(c.state, .slow)
        XCTAssertEqual(c.now, "480 Mb/s")
        XCTAssertNotNil(c.fix)
    }

    func testUSB21ReportAtHighSpeedIsSlow() {
        // A USB 3 device that fell back to a USB 2 link reports bcdUSB 2.10.
        XCTAssertEqual(SpeedChecks.usb(F.USBDrive(id: "d", name: "T7", bcdUSB: 0x0210, linkBps: 480_000_000)).state, .slow)
    }

    func testPlainUSB2DriveIsFine() {
        let c = SpeedChecks.usb(F.USBDrive(id: "d", name: "Old stick", bcdUSB: 0x0200, linkBps: 480_000_000))
        XCTAssertEqual(c.state, .fine)
        XCTAssertEqual(c.headline, "USB 2 drive at its full speed")
    }

    func testSuperSpeedIsFineAndUnknownLinkIsUnknown() {
        XCTAssertEqual(SpeedChecks.usb(F.USBDrive(id: "d", name: "SSD", bcdUSB: 0x0320, linkBps: 10_000_000_000)).state, .fine)
        XCTAssertEqual(SpeedChecks.usb(F.USBDrive(id: "d", name: "SSD", bcdUSB: 0x0320, linkBps: nil)).state, .unknown)
        XCTAssertEqual(SpeedChecks.usb(F.USBDrive(id: "d", name: "SSD", bcdUSB: nil, linkBps: 480_000_000)).state, .unknown)
    }

    // MARK: Ethernet

    func testEthernet100OnGigabitPortIsSlow() {
        let c = SpeedChecks.ethernet(F.Ethernet(id: "en7", name: "USB LAN", linkBps: 100_000_000, maxBps: 1_000_000_000))
        XCTAssertEqual(c.state, .slow)
        XCTAssertEqual(c.fraction ?? 0, 0.1, accuracy: 0.001)
    }

    func testEthernetGigabitOn10GPortIsInfoNotSlow() {
        XCTAssertEqual(SpeedChecks.ethernet(F.Ethernet(id: "en0", name: "Ethernet", linkBps: 1_000_000_000, maxBps: 10_000_000_000)).state, .info)
    }

    func testEthernetFullAndUnknown() {
        XCTAssertEqual(SpeedChecks.ethernet(F.Ethernet(id: "en0", name: "Ethernet", linkBps: 1_000_000_000, maxBps: 1_000_000_000)).state, .fine)
        XCTAssertEqual(SpeedChecks.ethernet(F.Ethernet(id: "en0", name: "Ethernet", linkBps: 1_000_000_000, maxBps: nil)).state, .fine)
        XCTAssertEqual(SpeedChecks.ethernet(F.Ethernet(id: "en0", name: "Ethernet", linkBps: nil, maxBps: 1_000_000_000)).state, .unknown)
    }

    // MARK: Wi-Fi

    func testWiFi() {
        XCTAssertEqual(SpeedChecks.wifi(F.WiFi(bandGHz: 2, rssi: -50, txRateMbps: 144)).state, .slow)
        XCTAssertEqual(SpeedChecks.wifi(F.WiFi(bandGHz: 5, rssi: -80, txRateMbps: 54)).state, .slow)
        XCTAssertEqual(SpeedChecks.wifi(F.WiFi(bandGHz: 5, rssi: -70, txRateMbps: 400)).state, .info)
        let good = SpeedChecks.wifi(F.WiFi(bandGHz: 5, rssi: -55, txRateMbps: 1201))
        XCTAssertEqual(good.state, .fine)
        XCTAssertEqual(good.now, "1.2 Gb/s")
        XCTAssertEqual(SpeedChecks.wifi(F.WiFi(bandGHz: nil, rssi: nil, txRateMbps: nil)).state, .unknown)
        XCTAssertEqual(SpeedChecks.wifi(F.WiFi(bandGHz: 6, rssi: nil, txRateMbps: nil)).state, .fine)
    }

    // MARK: power

    func testLowPowerMode() {
        XCTAssertEqual(SpeedChecks.lowPower(true, onAC: true).state, .slow)
        XCTAssertEqual(SpeedChecks.lowPower(true, onAC: false).state, .info)
        XCTAssertEqual(SpeedChecks.lowPower(false, onAC: true).state, .fine)
        XCTAssertEqual(SpeedChecks.lowPower(nil, onAC: true).state, .unknown)
    }

    private func power(_ watts: Int?, typical: Int?, onAC: Bool = true, battery: Double? = 5, charging: Bool = true) -> SpeedFacts {
        var f = SpeedFacts()
        f.hasBattery = true
        f.onAC = onAC
        f.adapterWatts = watts
        f.typicalWatts = typical
        f.batteryWatts = battery
        f.batteryCharging = charging
        f.batteryPercent = 50
        return f
    }

    func testCharger() {
        XCTAssertEqual(SpeedChecks.charger(power(30, typical: 96)).state, .slow)
        XCTAssertEqual(SpeedChecks.charger(power(67, typical: 96)).state, .fine)
        XCTAssertEqual(SpeedChecks.charger(power(96, typical: 96)).state, .fine)
        XCTAssertEqual(SpeedChecks.charger(power(60, typical: nil)).state, .fine)
        XCTAssertEqual(SpeedChecks.charger(power(nil, typical: 70)).state, .unknown)
        XCTAssertEqual(SpeedChecks.charger(power(96, typical: 96, onAC: false)).state, .unknown)
        // Draining while plugged in: the charger can't keep up, whatever its label says.
        XCTAssertEqual(SpeedChecks.charger(power(96, typical: 96, battery: -8, charging: false)).state, .slow)
    }

    func testBatteryHealth() {
        XCTAssertEqual(SpeedChecks.battery(health: 93, condition: "Normal").state, .fine)
        XCTAssertEqual(SpeedChecks.battery(health: 76, condition: "Normal").state, .slow)
        XCTAssertEqual(SpeedChecks.battery(health: 90, condition: "Service recommended").state, .slow)
        XCTAssertEqual(SpeedChecks.battery(health: nil, condition: nil).state, .unknown)
        XCTAssertEqual(SpeedChecks.battery(health: nil, condition: "Normal").state, .fine)
    }

    // MARK: heat, memory, disk

    func testThermal() {
        XCTAssertEqual(SpeedChecks.thermal(0).state, .fine)
        XCTAssertEqual(SpeedChecks.thermal(1).state, .info)
        XCTAssertEqual(SpeedChecks.thermal(2).state, .slow)
        XCTAssertEqual(SpeedChecks.thermal(3).state, .slow)
        XCTAssertEqual(SpeedChecks.thermal(nil).state, .unknown)
    }

    func testMemory() {
        let mb: Int64 = 1_048_576
        XCTAssertEqual(SpeedChecks.memory(pressure: 0, swapGrowth: 0).state, .fine)
        XCTAssertEqual(SpeedChecks.memory(pressure: 1, swapGrowth: 10 * mb).state, .info)
        XCTAssertEqual(SpeedChecks.memory(pressure: 1, swapGrowth: 500 * mb).state, .slow)
        XCTAssertEqual(SpeedChecks.memory(pressure: 2, swapGrowth: nil).state, .slow)
        XCTAssertEqual(SpeedChecks.memory(pressure: nil, swapGrowth: 500 * mb).state, .unknown)
    }

    func testDisk() {
        let gb: UInt64 = 1_000_000_000
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/", name: "Macintosh HD", total: 500 * gb, available: 8 * gb, boot: true)).state, .slow)
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/", name: "Macintosh HD", total: 500 * gb, available: 60 * gb, boot: true)).state, .info)
        let fine = SpeedChecks.disk(F.Volume(id: "/", name: "Macintosh HD", total: 500 * gb, available: 200 * gb, boot: true))
        XCTAssertEqual(fine.state, .fine)
        XCTAssertEqual(fine.headline, "200 GB free")
        XCTAssertEqual(fine.now, "60% full")
        XCTAssertEqual(fine.fraction ?? 0, 0.6, accuracy: 0.001)
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/x", name: "X", total: 0, available: 0, boot: false)).state, .unknown)
        // Small external volumes go by share: a mostly empty 8 GB stick is fine, a full one is not.
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/v", name: "USB", total: 8 * gb, available: 7 * gb, boot: false)).state, .fine)
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/v", name: "USB", total: 8 * gb, available: gb / 5, boot: false)).state, .slow)
        // The startup disk needs 10 GB however big it is.
        XCTAssertEqual(SpeedChecks.disk(F.Volume(id: "/", name: "HD", total: 4_000 * gb, available: 9 * gb, boot: true)).state, .slow)
    }

    // MARK: the whole page

    func testRunPutsSlowedPartsFirstAndSkipsBatteryOnDesktops() {
        var f = SpeedFacts()
        f.displays = [F.Display(id: "1", name: "Built-in", builtIn: true, currentHz: 120, bestHz: 120, variable: true),
                      F.Display(id: "2", name: "External", builtIn: false, currentHz: 60, bestHz: 120)]
        f.lowPowerMode = false
        f.thermalState = 0
        f.memoryPressure = 0
        f.swapGrowth = 0
        let checks = SpeedChecks.run(f)
        XCTAssertEqual(checks.first?.id, "display-2")
        XCTAssertFalse(checks.contains { $0.kind == .charger || $0.kind == .battery })
        XCTAssertEqual(SpeedChecks.summary(checks), "1 thing holds this Mac back")
        XCTAssertEqual(checks.map(\.state), checks.map(\.state).sorted())
    }

    func testEmptyFactsAreAllUnknownNeverSlow() {
        var f = SpeedFacts()
        f.hasBattery = true
        let checks = SpeedChecks.run(f)
        XCTAssertFalse(checks.isEmpty)
        XCTAssertTrue(checks.allSatisfy { $0.state == .unknown }, "\(checks.map { "\($0.id): \($0.state)" })")
        XCTAssertEqual(SpeedChecks.summary(checks), "Not enough to tell yet")
    }

    func testIDsAreUnique() {
        var f = SpeedFacts()
        f.displays = [F.Display(id: "1", name: "A", builtIn: true, currentHz: 60, bestHz: 60),
                      F.Display(id: "2", name: "B", builtIn: false, currentHz: 60, bestHz: 60)]
        f.usbDrives = [F.USBDrive(id: "disk4", name: "A", bcdUSB: 0x200, linkBps: 480_000_000)]
        f.volumes = [F.Volume(id: "/", name: "HD", total: 100, available: 50, boot: true),
                     F.Volume(id: "/Volumes/X", name: "X", total: 100, available: 50, boot: false)]
        f.hasBattery = true
        let ids = SpeedChecks.run(f).map(\.id)
        XCTAssertEqual(Set(ids).count, ids.count)
    }
}
