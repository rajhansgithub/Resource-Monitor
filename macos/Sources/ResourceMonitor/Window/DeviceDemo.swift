import Foundation
import RMCore
import RMSensors

/// RESMON_DEVICES_DEMO=1 (and the snapshot renderer's demo pass): plausible data for a 14-inch M3
/// MacBook Pro with an external 120 Hz screen running at 60 Hz, a USB 3 drive stuck on a USB 2 link,
/// Wi-Fi, AirPods and Magic accessories, so every device page can be checked on a Mac (or CI VM)
/// that has none of it.
extension DeviceStore {
    func fillDemo() {
        let gb: UInt64 = 1_000_000_000
        var ssd = DriveInfo(id: "disk0", name: "APPLE SSD AP0512Z", vendor: "Apple", revision: "874.120.1",
                            interconnect: "Apple Fabric", isInternal: true, removable: false, solidState: true, capacity: 500 * gb)
        ssd.volumes = [DriveVolume(name: "Macintosh HD", mountPoint: "/", bsdName: "disk3s1s1", format: "APFS",
                                   total: 494 * gb, available: 212 * gb, isBoot: true)]
        ssd.nvme = NVMeHealth(criticalWarning: 0, temperatureC: 38, availableSpare: 100, spareThreshold: 99, percentUsed: 2,
                              bytesRead: 25.1e12, bytesWritten: 18.4e12, powerOnHours: 1840, powerCycles: 612,
                              unsafeShutdowns: 12, mediaErrors: 0)
        ssd.smartStatus = "Verified"
        var usb = DriveInfo(id: "disk4", name: "SanDisk Extreme 55AE", vendor: "SanDisk", revision: "1033",
                            interconnect: "USB", isInternal: false, removable: true, solidState: true, capacity: 1000 * gb)
        usb.volumes = [DriveVolume(name: "Backup", mountPoint: "/Volumes/Backup", bsdName: "disk5s1", format: "APFS",
                                   total: 1000 * gb, available: 310 * gb, isBoot: false)]
        usb.usb = USBLinkInfo(product: "Extreme 55AE", vendor: "SanDisk", bcdUSB: 0x0210, linkBps: 480_000_000)
        usb.smartStatus = "Not Supported"
        drives = [ssd, usb]
        driveRates = ["disk0": DriveRate(read: 48_000_000, write: 12_500_000), "disk4": DriveRate(read: 0, write: 38_000_000)]
        var hist: [String: (read: [Float], write: [Float])] = [:]
        hist["disk0"] = (DeviceStore.wave(60, base: 2e7, amp: 4e7, phase: 0), DeviceStore.wave(60, base: 5e6, amp: 1.2e7, phase: 1.3))
        hist["disk4"] = ([Float](repeating: 0, count: 60), DeviceStore.wave(60, base: 3.6e7, amp: 3e6, phase: 0.4))
        driveHistory = hist

        var builtIn = DisplayInfo(id: 1)
        builtIn.builtIn = true
        builtIn.main = true
        builtIn.widthMM = 302
        builtIn.heightMM = 196
        builtIn.current = DisplayModeInfo(width: 1512, height: 982, pixelWidth: 3024, pixelHeight: 1964, refresh: 120)
        builtIn.ratesHere = [47.95, 48, 50, 59.94, 60, 120]
        builtIn.bestHzAny = 120
        builtIn.nativeWidth = 3024
        builtIn.nativeHeight = 1964
        var lg = DisplayInfo(id: 2)
        lg.widthMM = 597
        lg.heightMM = 336
        lg.vendor = 7789
        lg.model = 30471
        lg.current = DisplayModeInfo(width: 2560, height: 1440, pixelWidth: 2560, pixelHeight: 1440, refresh: 60)
        lg.ratesHere = [50, 59.94, 60, 100, 120]
        lg.bestHzAny = 120
        lg.nativeWidth = 2560
        lg.nativeHeight = 1440
        lg.productName = "LG ULTRAGEAR"
        lg.transport = "HDMI"
        screens = [
            ScreenFacts(info: builtIn, extras: ScreenExtras(
                name: "Built-in Liquid Retina XDR Display", scale: 2, edrNow: 1.6, edrMax: 16, edrReference: 16,
                maxFPS: 120, minInterval: 1.0 / 120, maxInterval: 1.0 / 24, colorSpace: "Color LCD",
                pointWidth: 1512, pointHeight: 982)),
            ScreenFacts(info: lg, extras: ScreenExtras(
                name: "LG ULTRAGEAR", scale: 1, edrNow: 1, edrMax: 1, edrReference: 0,
                maxFPS: 60, minInterval: 1.0 / 60, maxInterval: 1.0 / 60, colorSpace: "LG ULTRAGEAR",
                pointWidth: 2560, pointHeight: 1440)),
        ]

        var p = PowerSupplyInfo()
        p.hasBattery = true
        p.percent = 76
        p.charging = true
        p.onAC = true
        p.minutesToFull = 65
        p.cycleCount = 214
        p.designCycles = 1000
        p.designCapacity = 6249
        p.fullChargeCapacity = 5812
        p.health = 93
        p.healthWord = "Good"
        p.temperatureC = 31.4
        p.volts = 12.61
        p.batteryWatts = 38.2
        p.systemWatts = 11.8
        p.adapterInWatts = 52.6
        p.adapter = AdapterInfo(watts: 70, name: "70W USB-C Power Adapter", manufacturer: "Apple Inc.", kind: "pd charger", volts: 20, amps: 3.5)
        p.lowPowerMode = false
        p.chargingOnHold = false
        power = p
        wattsHistory = DeviceStore.wave(60, base: 11, amp: 6, phase: 0.7)

        bluetooth = [
            BTDevice(id: "a", name: "AirPods Pro", kind: "Headphones", connected: true,
                     batteries: [BTBattery(label: "Left", percent: 100), BTBattery(label: "Right", percent: 97), BTBattery(label: "Case", percent: 45)]),
            BTDevice(id: "b", name: "Magic Keyboard", kind: "Keyboard", connected: true, batteries: [BTBattery(label: "", percent: 88)]),
            BTDevice(id: "c", name: "Magic Mouse", kind: "Mouse", connected: true, batteries: [BTBattery(label: "", percent: 18)]),
        ]
        bluetoothUpdated = Date()
        bluetoothBusy = false

        var w = WiFiInfo(interface: "en0")
        w.poweredOn = true
        w.connected = true
        w.rssi = -58
        w.noise = -94
        w.txRateMbps = 1201
        w.channel = 149
        w.bandGHz = 5
        w.channelWidthMHz = 80
        w.phy = "Wi-Fi 6 (802.11ax)"
        w.security = "WPA3 Personal"
        w.countryCode = "IN"
        wifi = w
        wifiRead = true
        ports = [
            PortInfo(id: "en0", name: "Wi-Fi", kind: "Wi-Fi", active: true),
            PortInfo(id: "en7", name: "USB 10/100/1G/2.5G LAN", kind: "Ethernet", active: true, linkBps: 1_000_000_000,
                     maxBps: 2_500_000_000, speeds: [10_000_000, 100_000_000, 1_000_000_000, 2_500_000_000]),
            PortInfo(id: "bridge0", name: "Thunderbolt Bridge", kind: "Bridge", active: false),
        ]
        ifaceHistory = [
            "en0": (DeviceStore.wave(60, base: 4e4, amp: 6e4, phase: 0.2), DeviceStore.wave(60, base: 9e5, amp: 1.4e6, phase: 1.1)),
            "en7": (DeviceStore.wave(60, base: 2e4, amp: 2e4, phase: 0.9), DeviceStore.wave(60, base: 2e5, amp: 3e5, phase: 2.0)),
        ]

        var c = ChipInfo()
        c.productName = "MacBook Pro (14-inch, Nov 2023)"
        c.gpuCores = 10
        c.clusters = [(name: "Performance", cores: 4), (name: "Efficiency", cores: 4)]
        chip = c
        var m = PowerMetricsSample()
        m.cpuWatts = 2.1
        m.gpuWatts = 0.4
        m.aneWatts = 0
        m.packageWatts = 2.5
        m.clusters = [PMCluster(name: "E-Cluster", freqMHz: 1260, active: 18), PMCluster(name: "P-Cluster", freqMHz: 3228, active: 42)]
        m.gpuFreqMHz = 1398
        m.gpuActive = 12
        m.thermalPressure = "Nominal"
        metrics = m
        metricsState = .done

        var f = SpeedFacts()
        f.displays = screens.map { s in
            SpeedFacts.Display(id: "\(s.id)", name: s.name, builtIn: s.info.builtIn, currentHz: s.currentHz, bestHz: s.bestHz,
                               bestAnyHz: s.info.bestHzAny, panelMaxHz: s.info.panelMaxHz, variable: s.extras?.variable ?? false)
        }
        f.usbDrives = [SpeedFacts.USBDrive(id: "disk4", name: usb.name, bcdUSB: 0x0210, linkBps: 480_000_000)]
        f.ethernet = [SpeedFacts.Ethernet(id: "en7", name: "USB 10/100/1G/2.5G LAN", linkBps: 1_000_000_000, maxBps: 2_500_000_000)]
        f.wifi = SpeedFacts.WiFi(bandGHz: 5, rssi: -58, txRateMbps: 1201)
        f.lowPowerMode = false
        f.onAC = true
        f.hasBattery = true
        f.adapterWatts = 70
        f.typicalWatts = 70
        f.batteryWatts = 38.2
        f.batteryCharging = true
        f.batteryPercent = 76
        f.batteryHealth = 93
        f.batteryCondition = "Normal"
        f.thermalState = 0
        f.memoryPressure = 0
        f.swapGrowth = 0
        f.volumes = [SpeedFacts.Volume(id: "/", name: "Macintosh HD", total: 494 * gb, available: 212 * gb, boot: true),
                     SpeedFacts.Volume(id: "/Volumes/Backup", name: "Backup", total: 1000 * gb, available: 310 * gb, boot: false)]
        checks = SpeedChecks.run(f)
        checkedAt = Date()
        swapHistory = DeviceStore.wave(60, base: 1.1, amp: 0.3, phase: 0.1)
        loaded = Set(Page.allCases.filter { $0.isDevice })
    }

    /// A smooth, positive demo series.
    static func wave(_ n: Int, base: Double, amp: Double, phase: Double) -> [Float] {
        (0..<n).map { i in
            let x = Double(i) / 6 + phase
            return Float(max(base + amp * (sin(x) * 0.6 + sin(x * 2.7) * 0.4), 0))
        }
    }
}
