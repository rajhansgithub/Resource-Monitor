import AppKit
import RMCore

/// The meters in the menu bar, drawn into the status item's button.
///
/// Layout (Default look, made for Mac): metrics go in columns. Stacked style pairs them
/// (CPU over Memory, upload over download); a metric left alone gets its sparkline
/// under its value. One-line style puts label and value side by side. Columns are as
/// wide as the widest value each metric can show, so nothing jitters as numbers change.
final class MeterView: NSView {
    private let model: Model
    private let cache = TextCache()
    private var columns: [[Metric]] = []
    private var widths: [CGFloat] = []
    /// Last drawn strings + colours: skip the redraw when nothing visible changed.
    private var drawnKey = ""
    var highlighted = false { didSet { if highlighted != oldValue { needsDisplay = true } } }

    static let pad: CGFloat = 5
    static let colGap: CGFloat = 9

    init(model: Model) {
        self.model = model
        super.init(frame: .zero)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }
    /// Clicks go to the status item's button underneath.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override var allowsVibrancy: Bool { true }

    private var labelFont: NSFont { Fonts.ui(model.settings.style == .stacked ? 8.5 : 11, .medium) }
    private var valueFont: NSFont {
        model.settings.style == .stacked ? Fonts.mono(10, .semibold) : Fonts.mono(11.5, .medium)
    }

    /// Recompute columns and their widths; returns the total width for the status item.
    func measure() -> CGFloat {
        let ms = model.menuBarMetrics
        let st = model.settings
        columns = []
        if st.style == .stacked {
            // Partners share a column (CPU over Memory, ▲ over ▼); a metric without its
            // partner next to it sits alone above its sparkline.
            columns = Metric.stackedColumns(ms)
        } else {
            columns = ms.map { [$0] }
        }
        widths = columns.map { col in
            col.map { m in
                let label = st.labels && st.style != .compact ? cache.width(m.short, labelFont) + 4 : 0
                return label + cache.width(m.template, valueFont)
            }.max() ?? 0
        }
        drawnKey = ""
        let total = widths.reduce(0, +) + CGFloat(max(widths.count - 1, 0)) * Self.colGap + Self.pad * 2
        return ceil(max(total, 24))
    }

    /// Redraw only if the strings or colours changed since the last frame.
    func refresh() {
        let key = columns.flatMap { $0 }.map { "\(model.value($0))|\(model.color($0).hex)" }.joined(separator: ",")
            + (model.settings.sparklines ? "\(model.samples)" : "")
        if key != drawnKey {
            drawnKey = key
            needsDisplay = true
        }
    }

    private var menuBarDark: Bool {
        effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let g = NSGraphicsContext.current?.cgContext else { return }
        let p = Painter(g: g, text: cache)
        let dark = menuBarDark
        let st = model.settings
        let ink = dark ? RGBA(255, 255, 255) : RGBA(0, 0, 0)
        let dim = ink.with(alpha: dark ? 160 : 140)
        let h = bounds.height
        var x = Self.pad
        for (ci, col) in columns.enumerated() {
            let w = widths[ci]
            if st.style == .stacked {
                // A lone metric with nothing to draw under it is centred instead.
                let lineUnder = col.count == 1 && st.sparklines && model.series(col[0]) != nil
                let rows: [CGFloat] = col.count == 2 ? [h / 2 - 1.5, h - 2.5] : [lineUnder ? h / 2 - 1.5 : h / 2 + 3.5]
                for (ri, m) in col.enumerated() {
                    drawMetric(p, m, x: x, w: w, baseline: rows[ri], dark: dark, dim: dim)
                }
                if lineUnder {
                    // Lone metric: its sparkline under the value.
                    let r = CGRect(x: x, y: h / 2 + 1, width: w, height: h / 2 - 4)
                    sparkline(p, col[0], r, dark: dark)
                }
            } else {
                drawMetric(p, col[0], x: x, w: w, baseline: h / 2 + 4, dark: dark, dim: dim)
                if st.sparklines {
                    let r = CGRect(x: x, y: h - 3.5, width: w, height: 2.5)
                    sparkline(p, col[0], r, dark: dark, thin: true)
                }
            }
            x += w + Self.colGap
        }
    }

    private func drawMetric(_ p: Painter, _ m: Metric, x: CGFloat, w: CGFloat, baseline: CGFloat, dark: Bool, dim: RGBA) {
        let st = model.settings
        if st.labels && st.style != .compact {
            p.text(m.short, labelFont, dim, x: x, baseline: baseline)
        }
        let v = model.value(m)
        let base = st.color(m, dark: dark)
        let c = model.percent(m).map { Heat.mark(base, pct: $0, warn: st.warnPct, crit: st.critPct) } ?? base
        p.textRight(v, valueFont, c, right: x + w, baseline: baseline)
    }

    private func sparkline(_ p: Painter, _ m: Metric, _ r: CGRect, dark: Bool, thin: Bool = false) {
        guard model.settings.sparklines, let (key, top) = model.series(m) else { return }
        let pts = model.history[key].points(.minute).suffix(30)
        let arr = Array(pts)
        let mx = top > 0 ? top : max(arr.max() ?? 1, 1)
        let c = model.settings.color(m, dark: dark)
        p.spark(arr, in: r, max: mx, color: c, width: thin ? 1 : 1.2, fill: thin ? nil : c.with(alpha: 60), slots: 30)
    }
}
