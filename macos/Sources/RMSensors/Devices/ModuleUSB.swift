import Foundation
import IOKit

/// One USB device as the IORegistry has it. Raw: RMCore's `ModuleUSB` judges the speeds.
public struct DeviceUSBEntry: Sendable, Equatable {
    public var registryID: UInt64
    public var name: String
    public var vendor: String?
    public var vendorID: Int?
    public var productID: Int?
    /// bcdUSB of the device descriptor.
    public var bcdUSB: Int?
    /// "UsbLinkSpeed", bits per second.
    public var linkSpeed: UInt64?
    /// "Device Speed" (0 low ... 3 super, 4 super+, 5 super+ 2x2).
    public var deviceSpeed: Int?
    /// "USBSpeed" (IOUSBHost numbering: 1 full, 2 low, 3 high, 4 super, 5 super+, 6 super+ 2x2).
    public var hostSpeed: Int?
    /// The device's own class (0: per interface).
    public var deviceClass: Int?
    /// Classes of its interfaces.
    public var interfaceClasses: [Int]
    public var locationID: UInt32?
    /// The USB device it hangs off (a hub); nil when straight into the Mac.
    public var parentID: UInt64?
    /// USB devices between it and the Mac.
    public var depth: Int

    public init(registryID: UInt64, name: String, vendor: String? = nil, vendorID: Int? = nil, productID: Int? = nil, bcdUSB: Int? = nil,
                linkSpeed: UInt64? = nil, deviceSpeed: Int? = nil, hostSpeed: Int? = nil, deviceClass: Int? = nil,
                interfaceClasses: [Int] = [], locationID: UInt32? = nil, parentID: UInt64? = nil, depth: Int = 0) {
        self.registryID = registryID; self.name = name; self.vendor = vendor; self.vendorID = vendorID; self.productID = productID
        self.bcdUSB = bcdUSB; self.linkSpeed = linkSpeed; self.deviceSpeed = deviceSpeed; self.hostSpeed = hostSpeed
        self.deviceClass = deviceClass; self.interfaceClasses = interfaceClasses; self.locationID = locationID
        self.parentID = parentID; self.depth = depth
    }
}

/// Every USB device in the IORegistry (IOUSBHostDevice; IOUSBDevice on old systems) with its link speed,
/// descriptor version, interface classes and the hub it hangs off. About a millisecond: call it from a
/// background queue when the Add-ons page opens and when `DeviceUSBWatcher` says something changed.
public final class DeviceUSBReader: @unchecked Sendable {
    public private(set) var notes: [String] = []

    public init() {}

    public func read() -> [DeviceUSBEntry] {
        notes.removeAll()
        var cls = "IOUSBHostDevice"
        var services = IOReg.services(cls)
        if services.isEmpty {
            cls = "IOUSBDevice"
            services = IOReg.services(cls)
        }
        var out: [DeviceUSBEntry] = []
        for s in services {
            defer { IOObjectRelease(s) }
            out.append(entry(s, cls: cls))
        }
        notes.append("usb: \(out.count) \(cls) entr\(out.count == 1 ? "y" : "ies")")
        return out
    }

    private func entry(_ s: io_registry_entry_t, cls: String) -> DeviceUSBEntry {
        var name = IOReg.string(s, "USB Product Name") ?? IOReg.string(s, "kUSBProductString") ?? IOReg.string(s, "Product Name")
        if name == nil {
            var buf = [CChar](repeating: 0, count: 128)
            if IORegistryEntryGetName(s, &buf) == KERN_SUCCESS {
                let n = cString(fromBuffer: buf)
                if !n.isEmpty { name = n }
            }
        }
        var e = DeviceUSBEntry(registryID: IOReg.registryID(s), name: name ?? "USB device")
        e.vendor = IOReg.string(s, "USB Vendor Name") ?? IOReg.string(s, "kUSBVendorString")
        e.vendorID = IOReg.int(s, "idVendor")
        e.productID = IOReg.int(s, "idProduct")
        e.bcdUSB = IOReg.int(s, "bcdUSB")
        if let l = IOReg.number(IOReg.property(s, "UsbLinkSpeed"))?.uint64Value, l > 0 { e.linkSpeed = l }
        e.deviceSpeed = IOReg.int(s, "Device Speed")
        e.hostSpeed = IOReg.int(s, "USBSpeed")
        e.deviceClass = IOReg.int(s, "bDeviceClass")
        if let loc = IOReg.int(s, "locationID") { e.locationID = UInt32(truncatingIfNeeded: loc) }
        var classes: [Int] = []
        if let c = e.deviceClass, c != 0, c != 0xEF { classes.append(c) }
        let kids = IOReg.children(s)
        for k in kids where IOReg.conforms(k, "IOUSBHostInterface") || IOReg.conforms(k, "IOUSBInterface") {
            if let c = IOReg.int(k, "bInterfaceClass"), !classes.contains(c) { classes.append(c) }
        }
        IOReg.release(kids)
        e.interfaceClasses = classes
        // Up the service plane to the next USB device (a hub), counting the USB devices on the way.
        var parent: io_registry_entry_t = 0
        guard IORegistryEntryGetParentEntry(s, kIOServicePlane, &parent) == KERN_SUCCESS, parent != 0 else { return e }
        var cur = parent
        for _ in 0..<40 {
            if IOReg.conforms(cur, cls) {
                if e.parentID == nil { e.parentID = IOReg.registryID(cur) }
                e.depth += 1
            }
            if IOReg.conforms(cur, "IOUSBHostController") || IOReg.conforms(cur, "IOUSBController") { break }
            var next: io_registry_entry_t = 0
            let kr = IORegistryEntryGetParentEntry(cur, kIOServicePlane, &next)
            IOObjectRelease(cur)
            cur = 0
            guard kr == KERN_SUCCESS, next != 0 else { break }
            cur = next
        }
        if cur != 0 { IOObjectRelease(cur) }
        return e
    }
}

/// Tells when a USB device comes or goes (IOKit matching notifications on a dispatch queue), so the USB
/// panel re-reads only then. Nothing runs between events. `start` / `stop` from any thread.
public final class DeviceUSBWatcher: @unchecked Sendable {
    private let queue: DispatchQueue
    private let onChange: @Sendable () -> Void
    private var port: IONotificationPortRef?
    private var iterators: [io_iterator_t] = []

    public init(queue: DispatchQueue, onChange: @escaping @Sendable () -> Void) {
        self.queue = queue
        self.onChange = onChange
    }

    deinit {
        for it in iterators { IOObjectRelease(it) }
        if let p = port { IONotificationPortDestroy(p) }
    }

    public func start() {
        queue.async { self.arm() }
    }

    public func stop() {
        queue.async { self.disarm() }
    }

    /// On `queue`: armed now (for --self-test).
    public var armed: Bool { port != nil }

    func arm() {
        guard port == nil, let p = IONotificationPortCreate(kIOMainPortDefault) else { return }
        IONotificationPortSetDispatchQueue(p, queue)
        port = p
        let me = Unmanaged.passUnretained(self).toOpaque()
        let callback: IOServiceMatchingCallback = { refcon, iterator in
            DeviceUSBWatcher.drain(iterator)
            guard let refcon else { return }
            Unmanaged<DeviceUSBWatcher>.fromOpaque(refcon).takeUnretainedValue().onChange()
        }
        for type in [kIOFirstMatchNotification, kIOTerminatedNotification] {
            var it: io_iterator_t = 0
            if IOServiceAddMatchingNotification(p, type, IOServiceMatching("IOUSBHostDevice"), callback, me, &it) == KERN_SUCCESS {
                // Walking the first batch arms the notification.
                DeviceUSBWatcher.drain(it)
                iterators.append(it)
            }
        }
    }

    func disarm() {
        for it in iterators { IOObjectRelease(it) }
        iterators.removeAll()
        if let p = port { IONotificationPortDestroy(p) }
        port = nil
    }

    static func drain(_ it: io_iterator_t) {
        var o = IOIteratorNext(it)
        while o != 0 {
            IOObjectRelease(o)
            o = IOIteratorNext(it)
        }
    }

    /// Arm and disarm once on the calling thread, timed (for --self-test): microseconds.
    public static func armCost() -> Double {
        let q = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.usbwatch.test")
        let w = DeviceUSBWatcher(queue: q) {}
        let t0 = monotonicNs()
        q.sync { w.arm() }
        let us = microsSince(t0)
        q.sync { w.disarm() }
        return us
    }
}
