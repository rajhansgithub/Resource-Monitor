import Foundation

/// RESMON_MODULES_DEMO=1 (and the snapshot renderer): a filled rack and filled Add-ons panels, so the
/// pages can be checked on a Mac (or a CI VM) with no USB devices, cameras or AirPods.
///
/// The rack: most cartridges in and on, God's Eye View lifted out (off), Earbuds nearby in but waiting
/// for Bluetooth access, Admin readings ready for a password, and Updates waiting still on the shelf.
public enum ModuleDemo {
    public static func rack(_ base: Settings) -> Settings {
        var s = base
        s.insights = true
        s.achievements = true
        s.modules = ModuleSwitches()
        s.setModule(.godsEye, on: false)
        for id in [ModuleID.usb, .micCamera, .earbuds, .thermal] { s.fitModule(id) }
        return s
    }

    /// Every add-on in and on (the Add-ons page with every panel).
    public static func addOns(_ base: Settings) -> Settings {
        var s = rack(base)
        for id in Modules.addOns { s.fitModule(id) }
        return s
    }

    public static let bluetooth = BluetoothAccess.notDetermined

    /// A MacBook Pro with a USB-C hub: a USB 3 SSD stuck behind the hub's USB 2 side, a webcam, a keyboard,
    /// an iPhone, and a 10 Gb/s drive straight in.
    public static let usb: [ModuleUSBDevice] = [
        ModuleUSBDevice(id: "usb-hub2", name: "USB2.0 Hub", vendor: "Genesys Logic", kind: .hub, bcdUSB: 0x0210, linkBps: 480_000_000),
        ModuleUSBDevice(id: "usb-ssd", name: "Samsung PSSD T7", vendor: "Samsung", kind: .storage, bcdUSB: 0x0320, linkBps: 480_000_000,
                        depth: 1, hub: "USB2.0 Hub"),
        ModuleUSBDevice(id: "usb-cam", name: "Logitech BRIO", vendor: "Logitech", kind: .camera, bcdUSB: 0x0320, linkBps: 5_000_000_000),
        ModuleUSBDevice(id: "usb-kbd", name: "Magic Keyboard with Touch ID", vendor: "Apple Inc.", kind: .input, bcdUSB: 0x0200,
                        linkBps: 12_000_000, depth: 1, hub: "USB2.0 Hub"),
        ModuleUSBDevice(id: "usb-phone", name: "iPhone", vendor: "Apple Inc.", kind: .phone, bcdUSB: 0x0200, linkBps: 480_000_000,
                        depth: 1, hub: "USB2.0 Hub"),
        ModuleUSBDevice(id: "usb-drive", name: "SanDisk Extreme 55AE", vendor: "SanDisk", kind: .storage, bcdUSB: 0x0310,
                        linkBps: 10_000_000_000),
    ]

    public static func av(now: Date) -> (devices: [AVDevice], log: AVLog) {
        let devices = [
            AVDevice(id: "mic-builtin", name: "MacBook Pro Microphone", kind: .microphone, running: true, apps: ["zoom.us"]),
            AVDevice(id: "mic-brio", name: "Logitech BRIO", kind: .microphone, running: false),
            AVDevice(id: "cam-builtin", name: "FaceTime HD Camera", kind: .camera, running: true),
            AVDevice(id: "cam-brio", name: "Logitech BRIO", kind: .camera, running: false),
        ]
        let log = AVLog(uses: [
            AVUse(device: "mic-builtin", name: "MacBook Pro Microphone", kind: .microphone, apps: ["Microsoft Teams"],
                  start: now.addingTimeInterval(-3 * 3600), stop: now.addingTimeInterval(-2.4 * 3600)),
            AVUse(device: "cam-brio", name: "Logitech BRIO", kind: .camera, start: now.addingTimeInterval(-50 * 60),
                  stop: now.addingTimeInterval(-38 * 60)),
            AVUse(device: "mic-brio", name: "Logitech BRIO", kind: .microphone, apps: ["FaceTime"],
                  start: now.addingTimeInterval(-50 * 60), stop: now.addingTimeInterval(-38 * 60)),
            AVUse(device: "cam-builtin", name: "FaceTime HD Camera", kind: .camera, start: now.addingTimeInterval(-754)),
            AVUse(device: "mic-builtin", name: "MacBook Pro Microphone", kind: .microphone, apps: ["zoom.us"],
                  start: now.addingTimeInterval(-754)),
        ])
        return (devices, log)
    }

    public static let pods: [PodsReading] = {
        var mine = PodsReading(id: "pods-mine", name: "Raj's AirPods Pro", left: 80, right: 70, caseLevel: 40, source: .connected)
        mine.chargingCase = true
        let near = PodsReading(id: "pods-near", name: "Beats Studio Buds +", left: 50, right: 60, caseLevel: 90, source: .nearby, rssi: -61)
        let overEar = PodsReading(id: "pods-max", name: "AirPods Max", single: 30, source: .nearby, rssi: -78)
        return [mine, near, overEar]
    }()

    public static func updates(now: Date) -> UpdatesInfo {
        UpdatesInfo(count: 2, items: [
            UpdateItem(title: "macOS Sequoia 15.2", version: "15.2", bytes: 3_154_575_360, restart: true, recommended: true),
            UpdateItem(title: "Safari", version: "18.2", bytes: 190_740_480, restart: false, recommended: true),
        ], lastCheck: now.addingTimeInterval(-3 * 3600), automaticCheck: true, automaticDownload: true)
    }

    /// Uptime for the Updates panel: 6 days.
    public static let uptime: TimeInterval = 6 * 86_400 + 4 * 3600
}
