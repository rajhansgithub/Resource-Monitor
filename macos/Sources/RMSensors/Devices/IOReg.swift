import Foundation
import IOKit

/// Small IORegistry readers for the device pages (not the sampling path: these bridge to Swift types).
enum IOReg {
    static func property(_ e: io_registry_entry_t, _ key: String) -> AnyObject? {
        guard e != 0, let p = IORegistryEntryCreateCFProperty(e, key as CFString, kCFAllocatorDefault, 0) else { return nil }
        return p.takeRetainedValue()
    }

    /// All properties of an entry (can be large: page-open reads only).
    static func properties(_ e: io_registry_entry_t) -> [String: Any] {
        var props: Unmanaged<CFMutableDictionary>? = nil
        guard e != 0, IORegistryEntryCreateCFProperties(e, &props, kCFAllocatorDefault, 0) == KERN_SUCCESS,
              let dict = props?.takeRetainedValue() as? [String: Any] else { return [:] }
        return dict
    }

    /// A string property, also when it is stored as NUL-terminated bytes.
    static func string(_ e: io_registry_entry_t, _ key: String) -> String? {
        text(property(e, key))
    }

    static func text(_ obj: Any?) -> String? {
        var s: String? = nil
        if let str = obj as? String {
            s = str
        } else if let d = obj as? Data {
            s = String(decoding: d.prefix(while: { $0 != 0 }), as: UTF8.self)
        }
        guard let t = s?.trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty else { return nil }
        return t
    }

    static func number(_ obj: Any?) -> NSNumber? {
        if let n = obj as? NSNumber { return n }
        if let d = obj as? Data, d.count >= 1, d.count <= 8 {
            var v: UInt64 = 0
            for (i, b) in d.enumerated() { v |= UInt64(b) << (8 * UInt64(i)) }  // little-endian device-tree cells
            return NSNumber(value: v)
        }
        return nil
    }

    static func int(_ e: io_registry_entry_t, _ key: String) -> Int? { number(property(e, key))?.intValue }

    static func bool(_ e: io_registry_entry_t, _ key: String) -> Bool? {
        guard let p = property(e, key) else { return nil }
        if let n = p as? NSNumber { return n.boolValue }
        return nil
    }

    static func dict(_ e: io_registry_entry_t, _ key: String) -> [String: Any]? {
        property(e, key) as? [String: Any]
    }

    static func className(_ e: io_registry_entry_t) -> String {
        var buf = [CChar](repeating: 0, count: 128)
        guard IOObjectGetClass(e, &buf) == KERN_SUCCESS else { return "" }
        return cString(fromBuffer: buf)
    }

    static func conforms(_ e: io_registry_entry_t, _ cls: String) -> Bool {
        IOObjectConformsTo(e, cls) != 0
    }

    static func registryID(_ e: io_registry_entry_t) -> UInt64 {
        var id: UInt64 = 0
        IORegistryEntryGetRegistryEntryID(e, &id)
        return id
    }

    /// Walks up the service plane from `e` (itself first, at most `depth` parents) until `body` returns a
    /// value. Every entry is released; `e` itself is not consumed.
    static func up<T>(_ e: io_registry_entry_t, depth: Int = 16, _ body: (io_registry_entry_t) -> T?) -> T? {
        guard e != 0 else { return nil }
        IOObjectRetain(e)
        var cur = e
        for _ in 0...depth {
            if let v = body(cur) {
                IOObjectRelease(cur)
                return v
            }
            var parent: io_registry_entry_t = 0
            let kr = IORegistryEntryGetParentEntry(cur, kIOServicePlane, &parent)
            IOObjectRelease(cur)
            guard kr == KERN_SUCCESS, parent != 0 else { return nil }
            cur = parent
        }
        IOObjectRelease(cur)
        return nil
    }

    /// Every service matching `className`, retained; the caller releases them.
    static func services(_ className: String) -> [io_service_t] {
        var iter: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching(className), &iter) == KERN_SUCCESS else { return [] }
        defer { IOObjectRelease(iter) }
        var out: [io_service_t] = []
        var svc = IOIteratorNext(iter)
        while svc != 0 {
            out.append(svc)
            svc = IOIteratorNext(iter)
        }
        return out
    }

    /// Children of an entry in the service plane, retained; the caller releases them.
    static func children(_ e: io_registry_entry_t) -> [io_registry_entry_t] {
        var iter: io_iterator_t = 0
        guard IORegistryEntryGetChildIterator(e, kIOServicePlane, &iter) == KERN_SUCCESS else { return [] }
        defer { IOObjectRelease(iter) }
        var out: [io_registry_entry_t] = []
        var c = IOIteratorNext(iter)
        while c != 0 {
            out.append(c)
            c = IOIteratorNext(iter)
        }
        return out
    }

    static func release(_ list: [io_object_t]) {
        for o in list { IOObjectRelease(o) }
    }
}

/// Microseconds since `t0` (monotonic), for --self-test cost lines.
func microsSince(_ t0: UInt64) -> Double {
    Double(monotonicNs() &- t0) / 1000
}
