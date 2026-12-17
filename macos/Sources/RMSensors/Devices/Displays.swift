import Foundation
import CoreGraphics
import IOKit

/// Pure: the distinct refresh rates (rounded to 0.01 Hz, NTSC 59.94 kept apart from 60) of the modes that
/// have the given size in points and pixels, ascending. Modes that report 0 Hz are left out.
func refreshRates(_ modes: [DisplayModeInfo], matching m: DisplayModeInfo) -> [Double] {
    var set = Set<Int>()
    for x in modes where x.width == m.width && x.height == m.height && x.pixelWidth == m.pixelWidth && x.pixelHeight == m.pixelHeight && x.refresh > 0 {
        set.insert(Int((x.refresh * 100).rounded()))
    }
    if m.refresh > 0 { set.insert(Int((m.refresh * 100).rounded())) }
    return set.sorted().map { Double($0) / 100 }
}

/// Pure: "HDMI", "DisplayPort", "USB-C" from the framebuffer's Transport dictionary ({Upstream, Downstream}).
func transportName(_ t: [String: Any]?) -> String? {
    guard let t = t else { return nil }
    let down = ((t["Downstream"] as? String) ?? "").uppercased()
    let up = ((t["Upstream"] as? String) ?? "").uppercased()
    if down.contains("HDMI") { return "HDMI" }
    if down.contains("DP") || up.contains("DP") { return "DisplayPort / USB-C" }
    if down.isEmpty && up.isEmpty { return nil }
    return down.isEmpty ? up : down
}

/// Screens from CoreGraphics (modes, sizes, refresh) plus, on Apple silicon, the display registry
/// (product name, the link, the panel's own top refresh). A read is a few hundred microseconds per
/// screen (the mode list is the slow part); the app re-reads when screens change.
public final class DisplayReader: @unchecked Sendable {
    public private(set) var notes: [String] = []

    public init() {}

    public func read() -> [DisplayInfo] {
        notes.removeAll()
        var count: UInt32 = 0
        guard CGGetActiveDisplayList(0, nil, &count) == .success, count > 0 else {
            notes.append("displays: no active display")
            return []
        }
        var ids = [CGDirectDisplayID](repeating: 0, count: Int(count))
        guard CGGetActiveDisplayList(count, &ids, &count) == .success else { return [] }
        let registry = DisplayReader.registry(notes: &notes)
        var out: [DisplayInfo] = []
        for id in ids.prefix(Int(count)) {
            out.append(describe(id, registry))
        }
        out.sort { a, b in a.builtIn != b.builtIn ? a.builtIn : (a.main != b.main ? a.main : a.id < b.id) }
        return out
    }

    private func describe(_ id: CGDirectDisplayID, _ registry: [Framebuffer]) -> DisplayInfo {
        var d = DisplayInfo(id: id)
        d.builtIn = CGDisplayIsBuiltin(id) != 0
        d.main = CGDisplayIsMain(id) != 0
        d.mirrored = CGDisplayIsInMirrorSet(id) != 0
        d.vendor = CGDisplayVendorNumber(id)
        d.model = CGDisplayModelNumber(id)
        let mm = CGDisplayScreenSize(id)
        d.widthMM = Double(mm.width)
        d.heightMM = Double(mm.height)
        d.rotation = CGDisplayRotation(id)

        let opts = [kCGDisplayShowDuplicateLowResolutionModes as String: true] as CFDictionary
        let cgModes = (CGDisplayCopyAllDisplayModes(id, opts) as? [CGDisplayMode]) ?? []
        let modes = cgModes.filter { $0.isUsableForDesktopGUI() }.map(DisplayReader.info)
        if let cur = CGDisplayCopyDisplayMode(id) {
            let m = DisplayReader.info(cur)
            d.current = m
            d.ratesHere = refreshRates(modes, matching: m)
        }
        let rates = modes.map(\.refresh).filter { $0 > 0 }
        d.bestHzAny = rates.max()
        if let native = modes.max(by: { $0.pixelWidth * $0.pixelHeight < $1.pixelWidth * $1.pixelHeight }) {
            d.nativeWidth = native.pixelWidth
            d.nativeHeight = native.pixelHeight
        }

        let fb = registry.first { $0.vendor == d.vendor && $0.product == d.model && $0.external != d.builtIn }
            ?? registry.first { $0.vendor == d.vendor && $0.product == d.model }
            ?? (d.builtIn ? registry.first { $0.external == false } : nil)
        if let f = fb {
            d.productName = f.name
            d.transport = d.builtIn ? nil : f.transport
            d.panelMaxHz = f.maxHz
        }
        var modeText = "nil"
        if let c = d.current { modeText = "\(c.width)x\(c.height) px \(c.pixelWidth)x\(c.pixelHeight) @\(c.refresh)" }
        notes.append("displays: id \(id) builtin=\(d.builtIn) vendor=\(d.vendor) model=\(d.model) mode=\(modeText) " +
                     "rates here=\(d.ratesHere) best any=\(d.bestHzAny ?? 0) modes=\(modes.count) registry=\(fb != nil)")
        return d
    }

    private static func info(_ m: CGDisplayMode) -> DisplayModeInfo {
        DisplayModeInfo(width: m.width, height: m.height, pixelWidth: m.pixelWidth, pixelHeight: m.pixelHeight, refresh: m.refreshRate)
    }

    // MARK: display registry (Apple silicon)

    struct Framebuffer {
        var vendor: UInt32?
        var product: UInt32?
        var name: String?
        var transport: String?
        var maxHz: Double?
        var external: Bool?
    }

    /// Framebuffers that describe their screen ("DisplayAttributes": product, EDID limits; "Transport": the
    /// link). Intel Macs and VMs have none: every field stays nil and the page shows what CoreGraphics knows.
    static func registry(notes: inout [String]) -> [Framebuffer] {
        var out: [Framebuffer] = []
        var seen = Set<UInt64>()
        for cls in ["IOMobileFramebuffer", "IOMobileFramebufferShim", "AppleCLCD2"] {
            for svc in IOReg.services(cls) {
                defer { IOObjectRelease(svc) }
                let rid = IOReg.registryID(svc)
                guard !seen.contains(rid) else { continue }
                seen.insert(rid)
                guard let attrs = IOReg.dict(svc, "DisplayAttributes") else { continue }
                var f = Framebuffer()
                let product = attrs["ProductAttributes"] as? [String: Any] ?? [:]
                f.vendor = IOReg.number(product["LegacyManufacturerID"]).map { $0.uint32Value }
                f.product = IOReg.number(product["ProductID"]).map { $0.uint32Value }
                f.name = IOReg.text(product["ProductName"])
                f.transport = transportName(IOReg.dict(svc, "Transport"))
                f.external = IOReg.bool(svc, "external")
                var best = 0.0
                for (k, v) in attrs where k.lowercased().contains("refreshrate") && k.lowercased().contains("max") {
                    if let n = IOReg.number(v)?.doubleValue {
                        // Some report Hz, some 16.16 fixed point.
                        let hz = n > 1000 ? n / 65536 : n
                        if hz >= 24 && hz <= 600 { best = max(best, hz) }
                    }
                }
                f.maxHz = best > 0 ? best : nil
                out.append(f)
                let ext = f.external.map { $0 ? "yes" : "no" } ?? "nil"
                let keys = attrs.keys.sorted().joined(separator: ",")
                notes.append("displays: registry \(cls) '\(f.name ?? "?")' vendor=\(f.vendor ?? 0) product=\(f.product ?? 0) " +
                             "external=\(ext) transport=\(f.transport ?? "nil") maxHz=\(f.maxHz ?? 0) attrs=\(keys)")
            }
        }
        return out
    }
}
