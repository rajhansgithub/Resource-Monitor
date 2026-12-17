import Foundation

// The marks engraved on the medals: stroke icons on a 24x24 view box, turned into line segments and then into a
// 512x512 coverage mask (round-capped strokes as a distance field). Port of the icon part of src/achievements/ui.rs.

public enum AchievementIcons {
    /// Side of an icon mask in px. 512 so the engraving stays crisp in the large view.
    public static let maskN = 512

    /// Marks (24x24 view box, stroke only). Elements are separated by `|`:
    /// `p:` path data, `r:` x,y,w,h,rx, `c:` cx,cy,r, `e:` cx,cy,rx,ry.
    static let specs: [String: String] = [
        "clock": "c:12,12,8.5|p:M12 7v5l3.5 2",
        "flame": "p:M12 3c1 3.5 5 5.5 5 10a5 5 0 0 1-10 0c0-2 1-3.2 2-4.2.2 1.4 1 2.2 1.8 2.5C10.5 8.5 11 5.5 12 3z",
        "gpu": "r:2.5,6.5,19,10,1.5|c:9,11.5,2.6|c:16,11.5,1.4|p:M5 16.5v3M2.5 19.5h6",
        "disk": "e:12,6,7.5,3|p:M4.5 6v12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3V6M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3",
        "globe": "c:12,12,8.5|p:M3.5 12h17M12 3.5c2.6 2.4 4 5.4 4 8.5s-1.4 6.1-4 8.5c-2.6-2.4-4-5.4-4-8.5s1.4-6.1 4-8.5z",
        "down": "p:M12 4v11M7 10.5l5 5 5-5M5 20h14",
        "up": "p:M12 20V9M7 13.5l5-5 5 5M5 4h14",
        "pad": "r:2.5,7.5,19,10,5|p:M8 10.5v4M6 12.5h4M16 11.5h.01M18 13.5h.01",
        "bell": "p:M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 2h-15zM10 20.5a2 2 0 0 0 4 0",
        "xcircle": "c:12,12,8.5|p:M8.5 8.5l7 7M15.5 8.5l-7 7",
        "calendar": "r:3.5,5,17,15,2|p:M3.5 10h17M8 3v4M16 3v4",
        "repeat": "p:M4 11V9a3 3 0 0 1 3-3h12M16 3l3 3-3 3M20 13v2a3 3 0 0 1-3 3H5M8 21l-3-3 3-3",
        "hourglass": "p:M7 3h10M7 21h10M8 3c0 5 8 5 8 9s-8 4-8 9M16 3c0 5-8 5-8 9s8 4 8 9",
        "power": "p:M12 3.5v8M7 6.5a7.5 7.5 0 1 0 10 0",
        "screens": "r:2.5,5,12,9,1.5|r:9.5,9,12,9,1.5",
        "refresh": "p:M20 11a8 8 0 1 0-1.5 5M20 5v6h-6",
        "gauge": "p:M4.5 17a8.5 8.5 0 1 1 15 0M12 17l4-5",
        "box": "p:M3.5 8l8.5-4.5L20.5 8v8L12 20.5 3.5 16zM3.5 8L12 12.5 20.5 8M12 12.5v8",
        "flag": "p:M5.5 21V4M5.5 5h11l-2.5 3.5 2.5 3.5h-11",
        "snow": "p:M12 3v18M4.2 7.5l15.6 9M19.8 7.5l-15.6 9",
        "stack": "p:M12 3.5l8.5 4.5-8.5 4.5L3.5 8zM3.5 12l8.5 4.5 8.5-4.5M3.5 16l8.5 4.5 8.5-4.5",
        "star": "p:M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 17l-5.2 2.7 1-5.9L3.5 9.7l5.9-.8z",
        "thermo": "p:M10 14.5V5a2 2 0 0 1 4 0v9.5a4 4 0 1 1-4 0zM12 9v7",
        "ram": "r:3,8,18,8,1|p:M7 11v2M11 11v2M15 11v2M5 16v2M9 16v2M13 16v2M17 16v2",
        "nowifi": "p:M3.5 9a13 13 0 0 1 17 0M6.5 12.5a8.5 8.5 0 0 1 11 0M9.5 16a4 4 0 0 1 5 0M12 19.5h.01M4 4l16 16",
        "shieldx": "p:M12 3.5l7 2.5v5.5c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6z|p:M9.5 9.5l5 5M14.5 9.5l-5 5",
        "battery": "r:2.5,8,17,8,1.5|p:M21.5 11v2M6 11v2",
        "moon": "p:M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10z",
        "sparkle": "p:M12 3.5l1.8 5.2 5.2 1.8-5.2 1.8L12 17.5l-1.8-5.2L5 10.5l5.2-1.8zM19 16.5v4M17 18.5h4",
        "server": "r:3.5,4,17,6,1.5|r:3.5,14,17,6,1.5|p:M7 7h.01M7 17h.01",
        "calcheck": "r:3.5,5,17,15,2|p:M3.5 10h17M8 3v4M16 3v4M9 15l2 2 4-4",
        "pulse": "p:M4 12h3.6l2-3.7 1.8 7.3 1.8-8.6 1.7 5h5.1",
    ]

    public static var names: [String] { specs.keys.sorted() }

    /// The mark engraved on a badge (or a rack).
    public static func iconOf(_ id: String) -> String {
        switch id {
        case "watch": return "clock"
        case "heavy": return "flame"
        case "render": return "gpu"
        case "mover", "full_house": return "disk"
        case "bandwidth": return "globe"
        case "down": return "down"
        case "up": return "up"
        case "gameon": return "pad"
        case "responder": return "bell"
        case "taskmaster": return "xcircle"
        case "regular": return "calendar"
        case "ritual": return "repeat"
        case "stillhere": return "hourglass"
        case "power_on": return "power"
        case "second_screen": return "screens"
        case "up_to_date": return "refresh"
        case "under_cap": return "gauge"
        case "first_gb": return "box"
        case "marathon": return "flag"
        case "cool_week": return "snow"
        case "tb_month": return "stack"
        case "completionist": return "star"
        case "running_hot": return "thermo"
        case "red_line": return "ram"
        case "gone_dark": return "nowifi"
        case "access_denied": return "shieldx"
        case "fumes": return "battery"
        case "night_owl": return "moon"
        case "one_year": return "calcheck"
        case "spring_clean": return "sparkle"
        case "five_nines", "rack_watch", "rack_flow", "rack_care": return "server"
        default: return "pulse"
        }
    }

    /// A line segment (x0, y0, x1, y1) in view-box units (y down).
    public typealias Seg = SIMD4<Float>

    /// The icon as line segments (curves and arcs flattened).
    public static func segments(_ name: String) -> [Seg] {
        let spec = specs[name] ?? specs["pulse"]!
        var segs: [Seg] = []
        for el in spec.split(separator: "|") {
            guard el.count >= 2 else { continue }
            let kind = el.prefix(2)
            let body = String(el.dropFirst(2))
            let v = body.split(separator: ",").compactMap { Float($0) }
            switch kind {
            case "p:":
                parsePath(body, &segs)
            case "r:" where v.count == 5:
                let (x, y, w, h) = (v[0], v[1], v[2], v[3])
                let r = min(v[4], w / 2, h / 2)
                if r < 0.05 {
                    let pts: [(Float, Float)] = [(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]
                    for k in 0..<4 { segs.append(Seg(pts[k].0, pts[k].1, pts[k + 1].0, pts[k + 1].1)) }
                } else {
                    let d = "M\(x + r) \(y)h\(w - 2 * r)a\(r) \(r) 0 0 1 \(r) \(r)v\(h - 2 * r)a\(r) \(r) 0 0 1 \(-r) \(r)h\(-(w - 2 * r))a\(r) \(r) 0 0 1 \(-r) \(-r)v\(-(h - 2 * r))a\(r) \(r) 0 0 1 \(r) \(-r)z"
                    parsePath(d, &segs)
                }
            case "c:" where v.count == 3:
                ellipse(&segs, v[0], v[1], v[2], v[2])
            case "e:" where v.count == 4:
                ellipse(&segs, v[0], v[1], v[2], v[3])
            default:
                break
            }
        }
        return segs
    }

    static func ellipse(_ out: inout [Seg], _ cx: Float, _ cy: Float, _ rx: Float, _ ry: Float) {
        let n = 40
        var prev = (cx + rx, cy)
        for k in 1...n {
            let t = 2 * Float.pi * Float(k) / Float(n)
            let p = (cx + rx * cos(t), cy + ry * sin(t))
            out.append(Seg(prev.0, prev.1, p.0, p.1))
            prev = p
        }
    }

    static func cubic(_ out: inout [Seg], _ p0: (Float, Float), _ p1: (Float, Float), _ p2: (Float, Float), _ p3: (Float, Float)) {
        var prev = p0
        for k in 1...12 {
            let t = Float(k) / 12
            let u = 1 - t
            let x = u * u * u * p0.0 + 3 * u * u * t * p1.0 + 3 * u * t * t * p2.0 + t * t * t * p3.0
            let y = u * u * u * p0.1 + 3 * u * u * t * p1.1 + 3 * u * t * t * p2.1 + t * t * t * p3.1
            out.append(Seg(prev.0, prev.1, x, y))
            prev = (x, y)
        }
    }

    /// SVG elliptical arc (endpoint form) as line segments.
    static func arc(_ out: inout [Seg], _ p1: (Float, Float), _ rx0: Float, _ ry0: Float, _ rot: Float, _ large: Bool, _ sweep: Bool, _ p2: (Float, Float)) {
        var rx = abs(rx0), ry = abs(ry0)
        if rx < 1e-4 || ry < 1e-4 || (p1.0 == p2.0 && p1.1 == p2.1) {
            out.append(Seg(p1.0, p1.1, p2.0, p2.1))
            return
        }
        let (sn, cs) = (sin(rot * .pi / 180), cos(rot * .pi / 180))
        let (dx, dy) = ((p1.0 - p2.0) / 2, (p1.1 - p2.1) / 2)
        let (x1, y1) = (cs * dx + sn * dy, -sn * dx + cs * dy)
        let lam = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry)
        if lam > 1 {
            let s = lam.squareRoot()
            rx *= s
            ry *= s
        }
        let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
        let den = rx * rx * y1 * y1 + ry * ry * x1 * x1
        var co = max(num / den, 0).squareRoot()
        if large == sweep { co = -co }
        let (cxp, cyp) = (co * rx * y1 / ry, -co * ry * x1 / rx)
        let cx = cs * cxp - sn * cyp + (p1.0 + p2.0) / 2
        let cy = sn * cxp + cs * cyp + (p1.1 + p2.1) / 2
        func ang(_ ux: Float, _ uy: Float, _ vx: Float, _ vy: Float) -> Float { atan2(ux * vy - uy * vx, ux * vx + uy * vy) }
        let th1 = ang(1, 0, (x1 - cxp) / rx, (y1 - cyp) / ry)
        var dth = ang((x1 - cxp) / rx, (y1 - cyp) / ry, (-x1 - cxp) / rx, (-y1 - cyp) / ry)
        if !sweep && dth > 0 { dth -= 2 * .pi } else if sweep && dth < 0 { dth += 2 * .pi }
        let n = max(Int((abs(dth) / (.pi / 12)).rounded(.up)), 2)
        var prev = p1
        for k in 1...n {
            let t = th1 + dth * Float(k) / Float(n)
            let p = (cs * rx * cos(t) - sn * ry * sin(t) + cx, sn * rx * cos(t) + cs * ry * sin(t) + cy)
            out.append(Seg(prev.0, prev.1, p.0, p.1))
            prev = p
        }
        out.append(Seg(prev.0, prev.1, p2.0, p2.1))
    }

    static func parsePath(_ d: String, _ out: inout [Seg]) {
        let b = Array(d.utf8)
        var i = 0
        var cmd = UInt8(ascii: "M")
        var (x, y, sx, sy): (Float, Float, Float, Float) = (0, 0, 0, 0)
        var lastC: (Float, Float)?
        func isSep(_ c: UInt8) -> Bool { c == 0x20 || c == UInt8(ascii: ",") }
        func num() -> Float? {
            while i < b.count && isSep(b[i]) { i += 1 }
            let s = i
            if i < b.count && (b[i] == UInt8(ascii: "-") || b[i] == UInt8(ascii: "+")) { i += 1 }
            while i < b.count && b[i] >= 0x30 && b[i] <= 0x39 { i += 1 }
            if i < b.count && b[i] == UInt8(ascii: ".") {
                i += 1
                while i < b.count && b[i] >= 0x30 && b[i] <= 0x39 { i += 1 }
            }
            if i == s { return nil }
            return String(bytes: b[s..<i], encoding: .utf8).flatMap { Float($0) }
        }
        func isAlpha(_ c: UInt8) -> Bool { (c >= 0x41 && c <= 0x5a) || (c >= 0x61 && c <= 0x7a) }
        while true {
            while i < b.count && isSep(b[i]) { i += 1 }
            if i >= b.count { break }
            if isAlpha(b[i]) {
                cmd = b[i]
                i += 1
                if cmd == UInt8(ascii: "z") || cmd == UInt8(ascii: "Z") {
                    out.append(Seg(x, y, sx, sy))
                    x = sx
                    y = sy
                    lastC = nil
                    continue
                }
            }
            let rel = cmd >= 0x61
            let (ox, oy) = rel ? (x, y) : (0, 0)
            let start = i
            var cEnd: (Float, Float)?
            let up = rel ? cmd - 0x20 : cmd
            switch up {
            case UInt8(ascii: "M"), UInt8(ascii: "L"):
                guard let a = num(), let c = num() else { return }
                let p = (ox + a, oy + c)
                if up == UInt8(ascii: "M") {
                    sx = p.0
                    sy = p.1
                    cmd = rel ? UInt8(ascii: "l") : UInt8(ascii: "L")
                } else {
                    out.append(Seg(x, y, p.0, p.1))
                }
                x = p.0
                y = p.1
            case UInt8(ascii: "H"):
                guard let a = num() else { return }
                out.append(Seg(x, y, ox + a, y))
                x = ox + a
            case UInt8(ascii: "V"):
                guard let a = num() else { return }
                out.append(Seg(x, y, x, oy + a))
                y = oy + a
            case UInt8(ascii: "C"):
                var v = [Float](repeating: 0, count: 6)
                for k in 0..<6 { guard let a = num() else { return }; v[k] = a }
                let (p1, p2, p3) = ((ox + v[0], oy + v[1]), (ox + v[2], oy + v[3]), (ox + v[4], oy + v[5]))
                cubic(&out, (x, y), p1, p2, p3)
                cEnd = p2
                x = p3.0
                y = p3.1
            case UInt8(ascii: "S"):
                var v = [Float](repeating: 0, count: 4)
                for k in 0..<4 { guard let a = num() else { return }; v[k] = a }
                let p1 = lastC.map { (2 * x - $0.0, 2 * y - $0.1) } ?? (x, y)
                let (p2, p3) = ((ox + v[0], oy + v[1]), (ox + v[2], oy + v[3]))
                cubic(&out, (x, y), p1, p2, p3)
                cEnd = p2
                x = p3.0
                y = p3.1
            case UInt8(ascii: "A"):
                var v = [Float](repeating: 0, count: 7)
                for k in 0..<7 { guard let a = num() else { return }; v[k] = a }
                let p2 = (ox + v[5], oy + v[6])
                arc(&out, (x, y), v[0], v[1], v[2], v[3] != 0, v[4] != 0, p2)
                x = p2.0
                y = p2.1
            default:
                i += 1
            }
            lastC = cEnd
            if i == start { i += 1 } // never stall on unexpected text
        }
    }

    /// n x n coverage (row 0 = top) of the mark: round-capped strokes 1.9 units wide, as a distance field with an
    /// edge ramp n/128 px wide (the engraved walls keep the width they were tuned at, only smooth).
    public static func mask(_ name: String, n: Int = maskN) -> [UInt8] {
        let segs = segments(name)
        let k = Float(n) / 24
        let half = 0.95 * k
        let ramp = Float(n) / 128
        let reach = half + ramp
        var best = [Float](repeating: .greatestFiniteMagnitude, count: n * n)
        for s in segs {
            let (ax, ay, bx, by) = (s.x * k, s.y * k, s.z * k, s.w * k)
            let x0 = max(Int((min(ax, bx) - reach).rounded(.down)), 0), x1 = min(Int((max(ax, bx) + reach).rounded(.up)), n - 1)
            let y0 = max(Int((min(ay, by) - reach).rounded(.down)), 0), y1 = min(Int((max(ay, by) + reach).rounded(.up)), n - 1)
            if x0 > x1 || y0 > y1 { continue }
            let (dx, dy) = (bx - ax, by - ay)
            let l2 = dx * dx + dy * dy
            for py in y0...y1 {
                let y = Float(py) + 0.5
                for px in x0...x1 {
                    let x = Float(px) + 0.5
                    let t = l2 < 1e-9 ? 0 : min(max(((x - ax) * dx + (y - ay) * dy) / l2, 0), 1)
                    let qx = ax + dx * t - x, qy = ay + dy * t - y
                    let d2 = qx * qx + qy * qy
                    let j = py * n + px
                    if d2 < best[j] { best[j] = d2 }
                }
            }
        }
        var out = [UInt8](repeating: 0, count: n * n)
        for j in 0..<(n * n) where best[j] < reach * reach {
            let d = best[j].squareRoot()
            out[j] = UInt8(min(max((half - d) / ramp + 0.5, 0), 1) * 255)
        }
        return out
    }
}
