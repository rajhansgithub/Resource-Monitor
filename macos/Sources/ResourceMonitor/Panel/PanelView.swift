import AppKit
import RMCore
import RMSensors

/// The drop-down panel: three ring gauges, the chart span switch, network and disk
/// charts, today's data, the top apps and a footer. Drawn with CoreGraphics on the
/// panel's vibrancy material; redrawn once per sample while open, never while closed.
final class PanelView: NSView {
    private let model: Model
    private let cache = TextCache()
    var span: Span = .minute { didSet { needsDisplay = true } }
    var onOpenWindow: ((String) -> Void)?
    var onProcessMenu: ((ProcStat, NSEvent) -> Void)?
    private var hover: CGPoint?
    private var hits: [(CGRect, Hit)] = []

    enum Hit: Equatable {
        case span(Span), ring(String), process(Int), footer, chart(String)
    }

    static let width: CGFloat = 340
    private let pad: CGFloat = 14

    init(model: Model) {
        self.model = model
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width, height: 520))
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self, userInfo: nil))
    }

    required init?(coder: NSCoder) { fatalError() }
    override var isFlipped: Bool { true }

    /// Height for the current content.
    var idealHeight: CGFloat {
        let procs = max(min(model.snap.topCPU.count, 5), 1)
        return 532 - CGFloat(5 - procs) * 22
    }

    private var dark: Bool { effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua }

    override func draw(_ dirtyRect: NSRect) {
        guard let g = NSGraphicsContext.current?.cgContext else { return }
        let p = Painter(g: g, text: cache)
        let dk = dark
        let s = model.snap
        let st = model.settings
        let ink = dk ? RGBA(245, 245, 247) : RGBA(29, 29, 31)
        let dim = dk ? RGBA(235, 235, 245, 158) : RGBA(60, 60, 67, 168)
        let track = dk ? RGBA(255, 255, 255, 26) : RGBA(0, 0, 0, 20)
        let W = bounds.width
        hits.removeAll(keepingCapacity: true)
        func col(_ m: Metric) -> RGBA { st.color(m, dark: dk) }

        // ---- rings
        let rw = (W - pad * 2) / 3
        let rings: [(String, String, Double?, Metric, String)] = [
            ("CPU", "cpu", s.cpu.total, .cpu, s.thermals.cpu.map(Fmt.temperature) ?? "\(model.machine.logicalCores) cores"),
            ("Memory", "memory", s.memory.percent, .ram, Fmt.bytes(s.memory.used)),
            ("GPU", "gpu", s.gpu?.utilization, .gpu, s.thermals.gpu.map(Fmt.temperature) ?? shortGPU(s.gpu?.name)),
        ]
        for (i, r) in rings.enumerated() {
            let cx = pad + rw * CGFloat(i) + rw / 2, cy: CGFloat = 54
            let R = min(34, rw / 2 - 10)
            let v = r.2 ?? 0
            let c = Heat.mark(col(r.3), pct: v, warn: st.warnPct, crit: st.critPct)
            p.ring(center: CGPoint(x: cx, y: cy), radius: R, thickness: 7, fraction: v / 100, color: r.2 == nil ? track : c, track: track)
            let num = r.2.map { String(Int($0.rounded())) } ?? "–"
            let nf = Fonts.digits(22, .light), uf = Fonts.ui(11)
            let nw = p.width(num, nf), uw = r.2 == nil ? 0 : p.width("%", uf)
            let x0 = cx - (nw + uw) / 2
            p.text(num, nf, ink, x: x0, baseline: cy + 8)
            if r.2 != nil { p.text("%", uf, dim, x: x0 + nw + 1, baseline: cy + 8) }
            p.textCenter(r.0, Fonts.ui(12, .semibold), ink, cx: cx, baseline: cy + R + 20)
            p.textCenter(r.4, Fonts.ui(11), dim, cx: cx, baseline: cy + R + 34)
            hits.append((CGRect(x: cx - rw / 2, y: 10, width: rw, height: cy + R + 40), .ring(r.1)))
        }

        // ---- span switch
        var y: CGFloat = 146
        let segR = CGRect(x: pad - 2, y: y, width: W - pad * 2 + 4, height: 24)
        p.fill(segR, track, radius: 12)
        let sw = segR.width / CGFloat(Span.allCases.count)
        for (i, sp) in Span.allCases.enumerated() {
            let r = CGRect(x: segR.minX + sw * CGFloat(i), y: y, width: sw, height: 24)
            if sp == span { p.fill(r.insetBy(dx: 2, dy: 2), dk ? RGBA(255, 255, 255, 46) : RGBA(255, 255, 255), radius: 10) }
            p.textCenter(sp.label, Fonts.ui(11, .medium), sp == span ? ink : dim, cx: r.midX, baseline: y + 16)
            hits.append((r, .span(sp)))
        }

        // ---- network
        y += 46
        p.text("Network", Fonts.ui(12, .semibold), ink, x: pad, baseline: y)
        let mono = Fonts.mono(11, .medium)
        let up = "▲ " + Fmt.speed(s.net.upBps, st.unit), down = "▼ " + Fmt.speed(s.net.downBps, st.unit)
        p.textRight(up, mono, col(.up), right: W - pad, baseline: y)
        p.textRight(down, mono, col(.down), right: W - pad - p.width(up, mono) - 12, baseline: y)
        let dn = model.history[.down].points(span), upPts = model.history[.up].points(span)
        let nmax = max(dn.max() ?? 0, upPts.max() ?? 0, 1024)
        let nr = CGRect(x: pad, y: y + 8, width: W - pad * 2, height: 46)
        let slots = span == .hour ? 360 : span.rawValue
        p.spark(dn, in: nr, max: nmax * 1.1, color: col(.down), width: 1.5, fill: col(.down).with(alpha: 46), slots: slots)
        p.spark(upPts, in: nr, max: nmax * 1.1, color: col(.up), width: 1.5, slots: slots)
        hits.append((nr, .chart("network")))

        // ---- disk
        y += 78
        p.text("Disk", Fonts.ui(12, .semibold), ink, x: pad, baseline: y)
        let dtext = "R \(Fmt.rate(s.disk.readBps))   W \(Fmt.rate(s.disk.writeBps))"
        p.textRight(dtext, mono, dim, right: W - pad, baseline: y)
        let rd = model.history[.diskRead].points(span), wr = model.history[.diskWrite].points(span)
        let dmax = max(rd.max() ?? 0, wr.max() ?? 0, 1024)
        let dr = CGRect(x: pad, y: y + 8, width: W - pad * 2, height: 30)
        p.spark(rd, in: dr, max: dmax * 1.1, color: col(.diskRead), width: 1.5, fill: col(.diskRead).with(alpha: 46), slots: slots)
        p.spark(wr, in: dr, max: dmax * 1.1, color: col(.diskRead).mix(ink, 0.35), width: 1, slots: slots)
        hits.append((dr, .chart("disk")))

        // ---- today / cap
        y += 58
        let today = model.usage.get(Day.today())
        let row = CGRect(x: pad - 2, y: y - 14, width: W - pad * 2 + 4, height: 30)
        p.fill(row, track, radius: 8)
        if let cap = model.cycle() {
            let f = min(cap.percent / 100, 1)
            let c = Heat.mark(col(.todayDown), pct: cap.percent, warn: 90, crit: 100)
            p.fill(CGRect(x: row.minX, y: row.maxY - 3, width: row.width * f, height: 3), c, radius: 1.5)
        }
        p.text("Today", Fonts.ui(12, .medium), dim, x: pad + 8, baseline: y + 6)
        let tt = "▼ \(Fmt.bytes(today.recv))   ▲ \(Fmt.bytes(today.sent))"
        p.textRight(tt, Fonts.mono(12, .semibold), ink, right: W - pad - 8, baseline: y + 6)

        // ---- top apps
        y += 36
        p.text("Top apps", Fonts.ui(12, .semibold), ink, x: pad, baseline: y)
        p.textRight("CPU", Fonts.ui(11), dim, right: W - pad, baseline: y)
        let procs = Array(s.topCPU.prefix(5))
        let maxCPU = max(procs.first?.cpu ?? 1, 10)
        for (i, pr) in procs.enumerated() {
            let yy = y + 20 + CGFloat(i) * 22
            let rowR = CGRect(x: pad - 6, y: yy - 14, width: W - pad * 2 + 12, height: 22)
            if let h = hover, rowR.contains(h) { p.fill(rowR, track, radius: 6) }
            AppIcons.shared.draw(pr, in: CGRect(x: pad, y: yy - 11, width: 16, height: 16), g: p.g)
            p.text(trim(pr.name, Fonts.ui(12), W - 150, p), Fonts.ui(12), ink, x: pad + 22, baseline: yy + 1)
            let bar = CGRect(x: W - pad - 110, y: yy - 6, width: 58, height: 4)
            p.fill(bar, track, radius: 2)
            p.fill(CGRect(x: bar.minX, y: bar.minY, width: max(3, bar.width * CGFloat(pr.cpu / maxCPU)), height: 4), col(.cpu), radius: 2)
            p.textRight(String(format: "%.1f%%", pr.cpu), mono, dim, right: W - pad, baseline: yy + 1)
            hits.append((rowR, .process(i)))
        }

        // ---- footer
        let fy = bounds.height - 34
        p.fill(CGRect(x: pad - 2, y: fy - 8, width: W - pad * 2 + 4, height: 1), track)
        let fr = CGRect(x: pad - 6, y: fy - 4, width: W - pad * 2 + 12, height: 28)
        if let h = hover, fr.contains(h) { p.fill(fr, track, radius: 6) }
        p.text("Open Resource Monitor…", Fonts.ui(12, .medium), ink, x: pad, baseline: fy + 14)
        p.textRight("⌘,", Fonts.ui(12), dim, right: W - pad, baseline: fy + 14)
        hits.append((fr, .footer))
    }

    private func shortGPU(_ name: String?) -> String {
        guard let n = name, !n.isEmpty else { return "" }
        return n.replacingOccurrences(of: "Apple ", with: "")
    }

    private func trim(_ s: String, _ f: NSFont, _ maxW: CGFloat, _ p: Painter) -> String {
        if p.width(s, f) <= maxW { return s }
        var t = s
        while t.count > 1 && p.width(t + "…", f) > maxW { t.removeLast() }
        return t + "…"
    }

    private func hit(_ e: NSEvent) -> Hit? {
        let pt = convert(e.locationInWindow, from: nil)
        return hits.first { $0.0.contains(pt) }?.1
    }

    override func mouseMoved(with event: NSEvent) {
        hover = convert(event.locationInWindow, from: nil)
        needsDisplay = true
    }

    override func mouseExited(with event: NSEvent) {
        hover = nil
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        switch hit(event) {
        case .span(let s): span = s
        case .ring(let page): onOpenWindow?(page)
        case .chart(let page): onOpenWindow?(page)
        case .footer: onOpenWindow?("")
        case .process(let i):
            if i < model.snap.topCPU.count { onProcessMenu?(model.snap.topCPU[i], event) }
        case nil: break
        }
    }

    override func rightMouseUp(with event: NSEvent) {
        if case .process(let i) = hit(event), i < model.snap.topCPU.count {
            onProcessMenu?(model.snap.topCPU[i], event)
        }
    }

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}
