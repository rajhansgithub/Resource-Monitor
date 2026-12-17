// What the device pages read: drives, displays, battery and power, Bluetooth batteries, Wi-Fi and
// network ports, the chip, and the admin-only powermetrics sample. Additive to the Snapshot contract:
// none of this is part of the regular sample. Static facts are read when a device page opens (or the
// machine says something changed); live values only while a device page is on screen.
//
// Same rules as Snapshot.swift: no AppKit, nil for what the Mac does not report, no root.

import Foundation

// MARK: - drives

public struct DriveVolume: Sendable, Equatable, Identifiable {
    public var id: String { mountPoint }
    public var name: String
    public var mountPoint: String
    /// "disk3s1s1".
    public var bsdName: String
    /// "APFS", "ExFAT".
    public var format: String?
    public var total: UInt64
    /// Available for important usage (purgeable counted as free, like Finder).
    public var available: UInt64
    /// The startup volume.
    public var isBoot: Bool
    public var usedFraction: Double { total > 0 ? Double(total - min(available, total)) / Double(total) : 0 }
    public init(name: String, mountPoint: String, bsdName: String, format: String?, total: UInt64, available: UInt64, isBoot: Bool) {
        self.name = name; self.mountPoint = mountPoint; self.bsdName = bsdName; self.format = format
        self.total = total; self.available = available; self.isBoot = isBoot
    }
}

/// The NVMe SMART / Health Information log of a drive.
public struct NVMeHealth: Sendable, Equatable {
    /// Bit field: 0x1 spare low, 0x2 too hot, 0x4 reliability degraded, 0x8 read-only, 0x10 backup failed.
    public var criticalWarning: Int
    public var temperatureC: Double?
    /// Spare blocks left, % (100 = new).
    public var availableSpare: Int
    public var spareThreshold: Int
    /// Wear: % of rated life used (may pass 100).
    public var percentUsed: Int
    public var bytesRead: Double
    public var bytesWritten: Double
    public var powerOnHours: Double
    public var powerCycles: Double
    public var unsafeShutdowns: Double
    public var mediaErrors: Double
    public init(criticalWarning: Int, temperatureC: Double?, availableSpare: Int, spareThreshold: Int, percentUsed: Int,
                bytesRead: Double, bytesWritten: Double, powerOnHours: Double, powerCycles: Double, unsafeShutdowns: Double, mediaErrors: Double) {
        self.criticalWarning = criticalWarning; self.temperatureC = temperatureC; self.availableSpare = availableSpare
        self.spareThreshold = spareThreshold; self.percentUsed = percentUsed; self.bytesRead = bytesRead
        self.bytesWritten = bytesWritten; self.powerOnHours = powerOnHours; self.powerCycles = powerCycles
        self.unsafeShutdowns = unsafeShutdowns; self.mediaErrors = mediaErrors
    }
    /// Healthy by the drive's own account.
    public var healthy: Bool { criticalWarning == 0 && availableSpare >= spareThreshold }
}

/// The USB link a drive (or any USB device) sits on.
public struct USBLinkInfo: Sendable, Equatable {
    public var product: String?
    public var vendor: String?
    /// bcdUSB of the device descriptor (0x0200, 0x0210, 0x0320).
    public var bcdUSB: Int?
    /// Link speed now, bits per second.
    public var linkBps: UInt64?
    public init(product: String? = nil, vendor: String? = nil, bcdUSB: Int? = nil, linkBps: UInt64? = nil) {
        self.product = product; self.vendor = vendor; self.bcdUSB = bcdUSB; self.linkBps = linkBps
    }
}

public struct DriveInfo: Sendable, Equatable, Identifiable {
    /// BSD name of the whole disk: "disk0".
    public var id: String
    /// "APPLE SSD AP0512Z", "Samsung PSSD T7".
    public var name: String
    public var vendor: String?
    /// Firmware revision.
    public var revision: String?
    /// "Apple Fabric", "PCI-Express", "USB", "Thunderbolt", "SATA", "Virtual Interface".
    public var interconnect: String
    public var isInternal: Bool
    public var removable: Bool
    /// nil when the drive does not say.
    public var solidState: Bool?
    public var capacity: UInt64
    public var volumes: [DriveVolume]
    /// "Verified" / "Failing" / "Not Supported" when known.
    public var smartStatus: String?
    public var nvme: NVMeHealth?
    public var usb: USBLinkInfo?
    /// Why health is missing, for --self-test.
    public var healthNote: String?
    public init(id: String, name: String, vendor: String? = nil, revision: String? = nil, interconnect: String, isInternal: Bool,
                removable: Bool, solidState: Bool?, capacity: UInt64, volumes: [DriveVolume] = [], smartStatus: String? = nil,
                nvme: NVMeHealth? = nil, usb: USBLinkInfo? = nil, healthNote: String? = nil) {
        self.id = id; self.name = name; self.vendor = vendor; self.revision = revision; self.interconnect = interconnect
        self.isInternal = isInternal; self.removable = removable; self.solidState = solidState; self.capacity = capacity
        self.volumes = volumes; self.smartStatus = smartStatus; self.nvme = nvme; self.usb = usb; self.healthNote = healthNote
    }
}

/// Bytes per second of one drive.
public struct DriveRate: Sendable, Equatable {
    public var read: Double
    public var write: Double
    public init(read: Double, write: Double) { self.read = read; self.write = write }
}

// MARK: - displays

public struct DisplayModeInfo: Sendable, Equatable {
    /// Size in points ("looks like").
    public var width: Int
    public var height: Int
    public var pixelWidth: Int
    public var pixelHeight: Int
    /// Hz; 0 when the display does not say (older built-in panels).
    public var refresh: Double
    public init(width: Int, height: Int, pixelWidth: Int, pixelHeight: Int, refresh: Double) {
        self.width = width; self.height = height; self.pixelWidth = pixelWidth; self.pixelHeight = pixelHeight; self.refresh = refresh
    }
}

/// One screen as CoreGraphics and the display registry see it. The app adds what only NSScreen knows
/// (name, EDR headroom, ProMotion range).
public struct DisplayInfo: Sendable, Equatable, Identifiable {
    /// CGDirectDisplayID.
    public var id: UInt32
    public var builtIn: Bool
    public var main: Bool
    public var mirrored: Bool
    public var vendor: UInt32
    public var model: UInt32
    public var widthMM: Double
    public var heightMM: Double
    public var rotation: Double
    public var current: DisplayModeInfo?
    /// Distinct refresh rates offered at the current resolution, ascending.
    public var ratesHere: [Double]
    /// Highest refresh in any mode.
    public var bestHzAny: Double?
    /// Largest pixel size any mode offers (the panel's native resolution).
    public var nativeWidth: Int?
    public var nativeHeight: Int?
    /// From the display registry (Apple silicon): product name, link ("HDMI", "DisplayPort"), the panel's
    /// own top refresh.
    public var productName: String?
    public var transport: String?
    public var panelMaxHz: Double?
    public init(id: UInt32) {
        self.id = id; builtIn = false; main = false; mirrored = false; vendor = 0; model = 0
        widthMM = 0; heightMM = 0; rotation = 0; current = nil; ratesHere = []
    }
    /// Highest refresh at the current resolution.
    public var bestHzHere: Double? { ratesHere.max() }
}

// MARK: - power

public struct AdapterInfo: Sendable, Equatable {
    public var watts: Int?
    /// "96W USB-C Power Adapter".
    public var name: String?
    public var manufacturer: String?
    /// "pd charger", "magsafe".
    public var kind: String?
    /// Volts and amps negotiated.
    public var volts: Double?
    public var amps: Double?
    public var wireless: Bool
    public init(watts: Int? = nil, name: String? = nil, manufacturer: String? = nil, kind: String? = nil, volts: Double? = nil, amps: Double? = nil, wireless: Bool = false) {
        self.watts = watts; self.name = name; self.manufacturer = manufacturer; self.kind = kind; self.volts = volts; self.amps = amps; self.wireless = wireless
    }
}

public struct PowerSupplyInfo: Sendable, Equatable {
    public var hasBattery = false
    public var percent: Int?
    public var charging = false
    public var onAC = false
    public var fullyCharged = false
    public var minutesToEmpty: Int?
    public var minutesToFull: Int?
    public var cycleCount: Int?
    /// Cycles the battery is rated for (1000 on recent Mac laptops).
    public var designCycles: Int?
    /// mAh.
    public var designCapacity: Int?
    public var fullChargeCapacity: Int?
    /// Max capacity, % of design.
    public var health: Double?
    /// IOPowerSources "BatteryHealth" and "BatteryHealthCondition".
    public var healthWord: String?
    public var condition: String?
    public var temperatureC: Double?
    public var volts: Double?
    /// Into the battery (+) or out of it (−).
    public var batteryWatts: Double?
    /// What the whole Mac draws now (Apple silicon power telemetry), when reported.
    public var systemWatts: Double?
    /// What comes in from the charger now, when reported.
    public var adapterInWatts: Double?
    public var adapter: AdapterInfo?
    public var lowPowerMode: Bool?
    /// Charging is on hold (Optimized Battery Charging / charge limit), when the system says.
    public var chargingOnHold: Bool?
    public init() {}
}

/// Watts for the live spark, read every couple of seconds while the power page is open.
public struct PowerLive: Sendable, Equatable {
    public var systemWatts: Double?
    public var batteryWatts: Double?
    public var adapterInWatts: Double?
    public var percent: Int?
    public init(systemWatts: Double? = nil, batteryWatts: Double? = nil, adapterInWatts: Double? = nil, percent: Int? = nil) {
        self.systemWatts = systemWatts; self.batteryWatts = batteryWatts; self.adapterInWatts = adapterInWatts; self.percent = percent
    }
}

// MARK: - Bluetooth

public struct BTBattery: Sendable, Equatable {
    /// "" for a single battery, else "Left", "Right", "Case".
    public var label: String
    public var percent: Int
    public init(label: String, percent: Int) { self.label = label; self.percent = percent }
}

public struct BTDevice: Sendable, Equatable, Identifiable {
    public var id: String
    public var name: String
    /// "Mouse", "Keyboard", "Trackpad", "Headphones", "Gamepad", "Speaker", "Other".
    public var kind: String
    public var connected: Bool
    public var batteries: [BTBattery]
    public init(id: String, name: String, kind: String, connected: Bool, batteries: [BTBattery]) {
        self.id = id; self.name = name; self.kind = kind; self.connected = connected; self.batteries = batteries
    }
    public var lowest: Int? { batteries.map(\.percent).min() }
}

// MARK: - network

public struct WiFiInfo: Sendable, Equatable {
    public var interface: String
    public var poweredOn = false
    /// Associated with a network.
    public var connected = false
    /// nil unless macOS shares it (it asks for location access, which this app never requests).
    public var ssid: String?
    public var rssi: Int?
    public var noise: Int?
    public var txRateMbps: Double?
    public var channel: Int?
    public var bandGHz: Int?
    public var channelWidthMHz: Int?
    public var phy: String?
    public var security: String?
    public var countryCode: String?
    public var transmitPowerMW: Int?
    public init(interface: String) { self.interface = interface }
}

public struct PortInfo: Sendable, Equatable, Identifiable {
    /// BSD name: "en0".
    public var id: String
    /// "Ethernet", "Wi-Fi", "USB 10/100/1G/2.5G LAN", "Thunderbolt Bridge".
    public var name: String
    /// "Ethernet", "Wi-Fi", "Bridge", "Other".
    public var kind: String
    /// Link up (cable in / associated).
    public var active: Bool
    public var linkBps: UInt64?
    /// Fastest speed the port lists.
    public var maxBps: UInt64?
    /// Every speed the port lists, ascending.
    public var speeds: [UInt64]
    public init(id: String, name: String, kind: String, active: Bool, linkBps: UInt64? = nil, maxBps: UInt64? = nil, speeds: [UInt64] = []) {
        self.id = id; self.name = name; self.kind = kind; self.active = active; self.linkBps = linkBps; self.maxBps = maxBps; self.speeds = speeds
    }
}

// MARK: - chip

public struct ChipInfo: Sendable, Equatable {
    /// "MacBook Pro (14-inch, Nov 2023)" (Apple silicon device tree), nil elsewhere.
    public var productName: String?
    public var gpuCores: Int?
    /// Core clusters ("Performance" 4, "Efficiency" 4).
    public var clusters: [(name: String, cores: Int)]
    /// Highest CPU clock (Intel sysctl), MHz.
    public var maxCPUMHz: Double?
    public init() { clusters = [] }
    public static func == (a: ChipInfo, b: ChipInfo) -> Bool {
        a.productName == b.productName && a.gpuCores == b.gpuCores && a.maxCPUMHz == b.maxCPUMHz
            && a.clusters.map(\.name) == b.clusters.map(\.name) && a.clusters.map(\.cores) == b.clusters.map(\.cores)
    }
}

// MARK: - powermetrics (admin)

public struct PMCluster: Sendable, Equatable {
    /// "E-Cluster", "P-Cluster", "P0-Cluster".
    public var name: String
    public var freqMHz: Double
    /// Busy share 0...100.
    public var active: Double
    public init(name: String, freqMHz: Double, active: Double) { self.name = name; self.freqMHz = freqMHz; self.active = active }
}

/// One `powermetrics` sample (needs root: the app asks for the password once).
public struct PowerMetricsSample: Sendable, Equatable {
    public var cpuWatts: Double?
    public var gpuWatts: Double?
    public var aneWatts: Double?
    /// CPU + GPU + ANE (Apple silicon "combined_power"), or the Intel package.
    public var packageWatts: Double?
    public var clusters: [PMCluster] = []
    public var gpuFreqMHz: Double?
    public var gpuActive: Double?
    /// "Nominal", "Moderate", "Heavy", "Trapping", "Sleeping".
    public var thermalPressure: String?
    public init() {}
    public var isEmpty: Bool { cpuWatts == nil && gpuWatts == nil && packageWatts == nil && clusters.isEmpty && gpuFreqMHz == nil }
}
