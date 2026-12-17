import Foundation

// Achievements storage: canonical JSON (the Windows app's achievements.json shape, byte for byte), the store
// (~/Library/Application Support/ResourceMonitor/achievements.json, merged with what is on disk before every write)
// and the queue of moments waiting to be shown. Port of src/achievements/json.rs and store.rs.

// MARK: - minimal JSON

/// A JSON value. Objects keep keys sorted as strings when written: that is the canonical form.
public indirect enum AchievementJSON: Equatable {
    case null
    case bool(Bool)
    case num(Double)
    case str(String)
    case arr([AchievementJSON])
    case obj([String: AchievementJSON])

    public subscript(key: String) -> AchievementJSON? {
        if case .obj(let m) = self { return m[key] }
        return nil
    }

    public var u64: UInt64? {
        switch self {
        case .num(let n) where n.isFinite && n >= 0: return n >= 1.8446744073709552e19 ? .max : UInt64(n)
        case .bool(let b): return b ? 1 : 0
        default: return nil
        }
    }

    public var string: String? { if case .str(let s) = self { return s }; return nil }
    public var array: [AchievementJSON]? { if case .arr(let a) = self { return a }; return nil }
    public var object: [String: AchievementJSON]? { if case .obj(let m) = self { return m }; return nil }

    /// Compact, keys sorted (byte order of their UTF-8, as Rust's BTreeMap<String, _>).
    public func write(into out: inout String) {
        switch self {
        case .null: out += "null"
        case .bool(let b): out += b ? "true" : "false"
        case .num(let n): Self.writeNum(n, into: &out)
        case .str(let s): Self.writeStr(s, into: &out)
        case .arr(let a):
            out += "["
            for (i, v) in a.enumerated() {
                if i > 0 { out += "," }
                v.write(into: &out)
            }
            out += "]"
        case .obj(let m):
            out += "{"
            for (i, k) in m.keys.sorted(by: { Array($0.utf8).lexicographicallyPrecedes(Array($1.utf8)) }).enumerated() {
                if i > 0 { out += "," }
                Self.writeStr(k, into: &out)
                out += ":"
                m[k]!.write(into: &out)
            }
            out += "}"
        }
    }

    public var text: String {
        var s = ""
        write(into: &s)
        return s
    }

    static func writeNum(_ n: Double, into out: inout String) {
        if n.isFinite && n.rounded(.towardZero) == n && abs(n) < 9.0e15 {
            out += String(Int64(n))
        } else if n.isFinite {
            out += "\(n)"
        } else {
            out += "0"
        }
    }

    static func writeStr(_ s: String, into out: inout String) {
        out += "\""
        for c in s.unicodeScalars {
            switch c {
            case "\"": out += "\\\""
            case "\\": out += "\\\\"
            case "\n": out += "\\n"
            case "\r": out += "\\r"
            case "\t": out += "\\t"
            default:
                if c.value < 0x20 {
                    out += String(format: "\\u%04x", c.value)
                } else {
                    out.unicodeScalars.append(c)
                }
            }
        }
        out += "\""
    }

    /// Parse one JSON document. nil on any syntax error or trailing garbage.
    public static func parse(_ text: String) -> AchievementJSON? {
        var p = Parser(b: Array(text.utf8))
        guard let v = p.value(0) else { return nil }
        p.ws()
        return p.i == p.b.count ? v : nil
    }

    struct Parser {
        let b: [UInt8]
        var i = 0

        mutating func ws() {
            while i < b.count, b[i] == 0x20 || b[i] == 0x09 || b[i] == 0x0a || b[i] == 0x0d { i += 1 }
        }

        mutating func eat(_ c: UInt8) -> Bool {
            ws()
            if i < b.count && b[i] == c { i += 1; return true }
            return false
        }

        mutating func lit(_ word: String, _ v: AchievementJSON) -> AchievementJSON? {
            let w = Array(word.utf8)
            guard i + w.count <= b.count, Array(b[i..<i + w.count]) == w else { return nil }
            i += w.count
            return v
        }

        mutating func value(_ depth: Int) -> AchievementJSON? {
            if depth > 32 { return nil }
            ws()
            guard i < b.count else { return nil }
            switch b[i] {
            case UInt8(ascii: "{"):
                i += 1
                var m: [String: AchievementJSON] = [:]
                if eat(UInt8(ascii: "}")) { return .obj(m) }
                while true {
                    ws()
                    guard let k = string() else { return nil }
                    guard eat(UInt8(ascii: ":")) else { return nil }
                    guard let v = value(depth + 1) else { return nil }
                    m[k] = v
                    if eat(UInt8(ascii: ",")) { continue }
                    if eat(UInt8(ascii: "}")) { return .obj(m) }
                    return nil
                }
            case UInt8(ascii: "["):
                i += 1
                var a: [AchievementJSON] = []
                if eat(UInt8(ascii: "]")) { return .arr(a) }
                while true {
                    guard let v = value(depth + 1) else { return nil }
                    a.append(v)
                    if eat(UInt8(ascii: ",")) { continue }
                    if eat(UInt8(ascii: "]")) { return .arr(a) }
                    return nil
                }
            case UInt8(ascii: "\""):
                return string().map { .str($0) }
            case UInt8(ascii: "t"): return lit("true", .bool(true))
            case UInt8(ascii: "f"): return lit("false", .bool(false))
            case UInt8(ascii: "n"): return lit("null", .null)
            default: return number()
            }
        }

        mutating func number() -> AchievementJSON? {
            let start = i
            while i < b.count {
                let c = b[i]
                if (c >= 0x30 && c <= 0x39) || c == UInt8(ascii: "-") || c == UInt8(ascii: "+") || c == UInt8(ascii: ".")
                    || c == UInt8(ascii: "e") || c == UInt8(ascii: "E") {
                    i += 1
                } else {
                    break
                }
            }
            guard i > start, let s = String(bytes: b[start..<i], encoding: .utf8), let d = Double(s) else { return nil }
            return .num(d)
        }

        mutating func hex4() -> UInt32? {
            guard i + 4 <= b.count, let s = String(bytes: b[i..<i + 4], encoding: .utf8), let v = UInt32(s, radix: 16) else { return nil }
            i += 4
            return v
        }

        mutating func string() -> String? {
            guard i < b.count, b[i] == UInt8(ascii: "\"") else { return nil }
            i += 1
            var out: [UInt8] = []
            while true {
                guard i < b.count else { return nil }
                let c = b[i]
                i += 1
                switch c {
                case UInt8(ascii: "\""):
                    return String(bytes: out, encoding: .utf8)
                case UInt8(ascii: "\\"):
                    guard i < b.count else { return nil }
                    let e = b[i]
                    i += 1
                    var ch: Unicode.Scalar
                    switch e {
                    case UInt8(ascii: "\""): ch = "\""
                    case UInt8(ascii: "\\"): ch = "\\"
                    case UInt8(ascii: "/"): ch = "/"
                    case UInt8(ascii: "b"): ch = "\u{8}"
                    case UInt8(ascii: "f"): ch = "\u{c}"
                    case UInt8(ascii: "n"): ch = "\n"
                    case UInt8(ascii: "r"): ch = "\r"
                    case UInt8(ascii: "t"): ch = "\t"
                    case UInt8(ascii: "u"):
                        guard var cp = hex4() else { return nil }
                        if (0xD800..<0xDC00).contains(cp) {
                            guard i + 1 < b.count, b[i] == UInt8(ascii: "\\"), b[i + 1] == UInt8(ascii: "u") else { return nil }
                            i += 2
                            guard let lo = hex4() else { return nil }
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (lo &- 0xDC00) & 0x3FF
                        }
                        guard let s = Unicode.Scalar(cp) else { return nil }
                        ch = s
                    default:
                        return nil
                    }
                    out += Array(String(ch).utf8)
                default:
                    out.append(c)
                }
            }
        }
    }
}

// MARK: - state <-> JSON

extension AchievementState {
    /// Canonical compact JSON (keys sorted). Two states with equal content give equal text.
    public func toJSON() -> String {
        typealias J = AchievementJSON
        func n<T: BinaryInteger>(_ x: T) -> J { .num(Double(x)) }
        let dj: J = .obj(["k": n(d.k), "flat": n(d.flat), "m": n(d.m), "a": n(d.a ? 1 : 0), "dm": n(d.dm)])
        var o: [String: J] = [:]
        o["v"] = n(v)
        o["u"] = .obj(u.mapValues { n($0) })
        o["k"] = .obj(k.mapValues { n($0) })
        o["kd"] = .obj(kd.mapValues { .arr($0.map { n($0) }) })
        o["ps"] = .obj(ps.mapValues { n($0) })
        o["lx"] = n(lx)
        o["c"] = .obj(c.mapValues { n($0) })
        o["f"] = n(f)
        o["d"] = dj
        o["days"] = .obj(Dictionary(uniqueKeysWithValues: days.map { (String($0.key), J.arr([n($0.value.days), n($0.value.weeks)])) }))
        o["first"] = n(first)
        o["w"] = .arr([n(week.monday), n(week.mask)])
        o["r"] = .arr([n(r.l), n(r.s), n(r.i)])
        o["cw"] = n(cw)
        o["tm"] = .arr([n(tm.month), n(tm.bytes)])
        o["al"] = .obj(Dictionary(uniqueKeysWithValues: al.map { (String($0.key), n($0.value)) }))
        o["g"] = n(g ? 1 : 0)
        o["ag"] = .obj(ag.mapValues { a in .arr([n(a.start), .num((Double(a.left) * 1000).rounded() / 1000), n(a.web)]) })
        o["sh"] = n(sh)
        return J.obj(o).text
    }

    /// Lenient parse: unknown fields are dropped, missing ones default. nil only when the text is not a JSON object.
    public static func fromJSON(_ text: String) -> AchievementState? {
        guard let j = AchievementJSON.parse(text), j.object != nil else { return nil }
        func n(_ name: String) -> UInt64 { j[name]?.u64 ?? 0 }
        func dn(_ name: String) -> UInt64 { j["d"]?[name]?.u64 ?? 0 }
        func map(_ name: String) -> [String: UInt64] {
            var m: [String: UInt64] = [:]
            for (k, v) in j[name]?.object ?? [:] { if let x = v.u64 { m[k] = x } }
            return m
        }
        func nth(_ v: AchievementJSON?, _ i: Int) -> UInt64 {
            guard let a = v?.array, i < a.count else { return 0 }
            return a[i].u64 ?? 0
        }
        func u32(_ x: UInt64) -> UInt32 { UInt32(truncatingIfNeeded: x) }
        var s = AchievementState()
        s.v = u32(n("v"))
        s.u = map("u")
        s.k = map("k").mapValues { UInt8(min($0, 7)) }
        s.ps = map("ps").mapValues { UInt8(min($0, 7)) }
        s.lx = n("lx")
        s.c = map("c")
        s.f = n("f")
        s.d = AchievementDay(k: u32(dn("k")), flat: u32(dn("flat")), m: u32(dn("m")), a: dn("a") != 0, dm: u32(dn("dm")))
        s.first = u32(n("first"))
        s.week = AchievementWeek(u32(nth(j["w"], 0)), UInt8(truncatingIfNeeded: nth(j["w"], 1)))
        s.r = AchievementRun(l: nth(j["r"], 0), s: nth(j["r"], 1), i: u32(nth(j["r"], 2)))
        s.cw = u32(n("cw"))
        s.tm = AchievementTraffic(u32(nth(j["tm"], 0)), nth(j["tm"], 1))
        for (k, v) in j["al"]?.object ?? [:] {
            if let kk = UInt8(k), let x = v.u64 { s.al[kk] = x }
        }
        s.g = n("g") != 0
        s.sh = n("sh")
        for (key, v) in j["ag"]?.object ?? [:] {
            let arr = v.array ?? []
            var left: Float = 1
            if arr.count > 1, case .num(let x) = arr[1], x.isFinite { left = Float(min(max(x, 0), 1)) }
            s.ag[key] = AchievementAge(start: nth(v, 0), left: left, web: nth(v, 2))
        }
        for (id, v) in j["kd"]?.object ?? [:] {
            s.kd[id] = (v.array ?? []).map { $0.u64 ?? 0 }
        }
        for (k, v) in j["days"]?.object ?? [:] {
            if let kk = UInt32(k) { s.days[kk] = AchievementMonth(u32(nth(v, 0)), u32(nth(v, 1))) }
        }
        return Achievements.normalize(s)
    }
}

// MARK: - moments (one per unlock: what to show the user)

public struct AchievementMoment: Equatable, Sendable {
    /// "badge", "record", "level" or "gate".
    public var kind: String
    /// Badge id, set id, or (level) the new rank name when the rank changed; "" otherwise.
    public var id: String
    public var from: UInt32
    public var to: UInt32
    public var xp: UInt32
    /// Unix ms the unlock happened.
    public var at: UInt64
    /// Emulsion climb right after the gate opened: show nothing of its own.
    public var quiet: Bool

    public init(kind: String, id: String, from: UInt32, to: UInt32, xp: UInt32, at: UInt64, quiet: Bool) {
        self.kind = kind; self.id = id; self.from = from; self.to = to; self.xp = xp; self.at = at; self.quiet = quiet
    }

    public init(_ u: AchievementUnlock, at: UInt64) {
        switch u {
        case let .badge(id, from, to, xp, quiet): self.init(kind: "badge", id: id, from: UInt32(from), to: UInt32(to), xp: xp, at: at, quiet: quiet)
        case let .record(set, from, to, xp): self.init(kind: "record", id: set, from: UInt32(from), to: UInt32(to), xp: xp, at: at, quiet: false)
        case let .level(from, to, rank, _): self.init(kind: "level", id: rank?.name ?? "", from: from, to: to, xp: 0, at: at, quiet: false)
        case .gate: self.init(kind: "gate", id: "", from: 0, to: 0, xp: 0, at: at, quiet: false)
        }
    }

    /// Identity used to remove a shown moment: `kind:id:to:at`.
    public var key: String { "\(kind):\(id):\(to):\(at)" }

    var json: AchievementJSON {
        let n = { (v: UInt64) in AchievementJSON.num(Double(v)) }
        return .obj(["k": .str(kind), "id": .str(id), "f": n(UInt64(from)), "t": n(UInt64(to)), "x": n(UInt64(xp)), "at": n(at), "q": n(quiet ? 1 : 0)])
    }

    init?(json j: AchievementJSON) {
        guard let kind = j["k"]?.string else { return nil }
        let n = { (k: String) in j[k]?.u64 ?? 0 }
        self.init(kind: kind, id: j["id"]?.string ?? "", from: UInt32(truncatingIfNeeded: n("f")), to: UInt32(truncatingIfNeeded: n("t")),
                  xp: UInt32(truncatingIfNeeded: n("x")), at: n("at"), quiet: n("q") != 0)
    }
}

// MARK: - store

/// Files of the achievements. Every write merges with what is on disk first (union / max), so nothing earned is lost
/// to an older copy; unchanged content is never rewritten.
public enum AchievementStore {
    public static let fileName = "achievements.json"
    public static let pendingName = "achievements-new.json"
    public static let cycleName = "achievements-cycle.txt"
    static let pendingMax = 50

    public static var url: URL { Paths.support.appendingPathComponent(fileName) }
    public static var pendingURL: URL { Paths.support.appendingPathComponent(pendingName) }
    public static var cycleURL: URL { Paths.support.appendingPathComponent(cycleName) }

    /// Read one copy. A file that exists but cannot be parsed is kept as `*.bad.json` (once) and treated as missing.
    public static func read(_ url: URL) -> AchievementState? {
        guard let data = try? Data(contentsOf: url), let text = String(data: data, encoding: .utf8) else { return nil }
        if let s = AchievementState.fromJSON(text) { return s }
        let bad = url.deletingPathExtension().appendingPathExtension("bad.json")
        if !FileManager.default.fileExists(atPath: bad.path) {
            try? FileManager.default.copyItem(at: url, to: bad)
        }
        return nil
    }

    /// Load (default state when missing or unreadable).
    public static func load(_ url: URL = url) -> AchievementState {
        read(url) ?? AchievementState()
    }

    /// Merge with what is on disk, then write atomically (skipped when the file already holds this content).
    /// Returns the merged state: adopt it as the new in-memory state.
    @discardableResult
    public static func save(_ state: AchievementState, to url: URL = url) throws -> AchievementState {
        let merged = Achievements.merge(state, load(url))
        try writeIfChanged(url, merged.toJSON())
        return merged
    }

    static func writeIfChanged(_ url: URL, _ text: String) throws {
        if let old = try? String(contentsOf: url, encoding: .utf8), old == text { return }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try text.write(to: url, atomically: true, encoding: .utf8)
    }

    /// Same content, whatever the key order or whitespace of the stored text.
    public static func sameContent(_ a: AchievementState, _ b: AchievementState) -> Bool {
        Achievements.normalize(a).toJSON() == Achievements.normalize(b).toJSON()
    }

    /// Canonical form of stored text (nil when it is not a state).
    public static func canonical(_ text: String) -> String? {
        AchievementState.fromJSON(text)?.toJSON()
    }

    // MARK: pending moments

    public static func readPending(_ url: URL = pendingURL) -> [AchievementMoment] {
        guard let text = try? String(contentsOf: url, encoding: .utf8), let a = AchievementJSON.parse(text)?.array else { return [] }
        return a.compactMap { AchievementMoment(json: $0) }
    }

    static func writePending(_ url: URL, _ items: [AchievementMoment]) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try AchievementJSON.arr(items.map(\.json)).text.write(to: url, atomically: true, encoding: .utf8)
    }

    /// Append moments (the same `key` is not queued twice; keeps the newest 50).
    public static func pushPending(_ items: [AchievementMoment], to url: URL = pendingURL) throws {
        if items.isEmpty { return }
        var all = readPending(url)
        for it in items where !all.contains(where: { $0.key == it.key }) { all.append(it) }
        if all.count > pendingMax { all.removeFirst(all.count - pendingMax) }
        try writePending(url, all)
    }

    /// Remove a shown moment by its `key`.
    public static func popPending(_ key: String, from url: URL = pendingURL) throws {
        var all = readPending(url)
        let n = all.count
        all.removeAll { $0.key == key }
        if all.count == n { return }
        try writePending(url, all)
    }

    // MARK: billing cycle bookkeeping ("start reset")

    public static func readCycle(_ url: URL = cycleURL) -> (start: Int, reset: Int)? {
        guard let t = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let parts = t.split(whereSeparator: { $0 == " " || $0 == "\n" || $0 == "\t" || $0 == "\r" })
        guard parts.count >= 2, let s = Int(parts[0]), let r = Int(parts[1]) else { return nil }
        return (s, r)
    }

    public static func writeCycle(_ c: (start: Int, reset: Int)?, _ url: URL = cycleURL) {
        guard let c else { return }
        try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? "\(c.start) \(c.reset)\n".write(to: url, atomically: true, encoding: .utf8)
    }
}
