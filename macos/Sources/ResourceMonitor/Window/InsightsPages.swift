import AppKit
import RMCore
import SwiftUI

/// The five Insights pages share one layout: the verdict on top, a picture of the state next to
/// the facts, a chart, then the list (cards, nights, limits, changes). They redraw from the hub
/// (at most every 2 s while open), not on every sample.
struct InsightsPage: View {
    let model: Model
    @ObservedObject var hub: InsightsHub
    let page: Page

    var body: some View {
        Group {
            if hub.enabled {
                InsightsContent(hub: hub, page: page, panel: hub.panel(page), now: Date().timeIntervalSince1970)
            } else {
                InsightsOff(hub: hub)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .onAppear { hub.pageOpened() }
        .onDisappear { hub.pageClosed() }
        .toolbar {
            ToolbarItem {
                Menu {
                    Toggle("Insights", isOn: Binding(get: { hub.enabled }, set: { hub.set(insights: $0) }))
                    Toggle("Notifications", isOn: Binding(get: { hub.toasts }, set: { hub.set(toasts: $0) }))
                } label: {
                    Label("Insights options", systemImage: "slider.horizontal.3")
                }
                .help("Insights options")
            }
        }
    }
}

private struct InsightsContent: View {
    @ObservedObject var hub: InsightsHub
    let page: Page
    let panel: InsightPanel
    let now: Double

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                VerdictHeader(panel: panel, page: page)
                if panel.empty {
                    EmptyInsight(page: page, battery: hub.hasBattery)
                }
                if panel.visual != nil || !panel.facts.isEmpty {
                    ViewThatFits(in: .horizontal) {
                        HStack(alignment: .top, spacing: 16) { topPanels(fill: true) }
                            .fixedSize(horizontal: false, vertical: true)
                        VStack(spacing: 16) { topPanels(fill: false) }
                    }
                }
                if let c = panel.chart {
                    InsightCard(title: c.label) { InsightChartView(chart: c) }
                }
                if page == .sleep && hub.hasBattery {
                    BagGuardCard(hub: hub, bag: hub.bag)
                }
                if !panel.empty && !panel.itemsTitle.isEmpty {
                    ItemsCard(title: panel.itemsTitle, items: panel.items, page: page, now: now)
                }
                InsightsFooter(hub: hub)
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }

    @ViewBuilder
    private func topPanels(fill: Bool) -> some View {
        if page == .incidents && !panel.items.isEmpty {
            InsightCard(title: "What happened, last 7 days", fill: fill) { KindBars(items: panel.items) }
                .frame(minWidth: 340, idealWidth: 340, maxWidth: .infinity)
        }
        if let v = panel.visual {
            InsightCard(title: v.title(page: page), fill: fill) { VisualView(visual: v) }
                .frame(minWidth: 340, idealWidth: 340, maxWidth: .infinity)
        }
        if !panel.facts.isEmpty {
            InsightCard(title: "Details", fill: fill) {
                VStack(spacing: 9) {
                    ForEach(Array(panel.facts.enumerated()), id: \.offset) { _, f in
                        HStack(alignment: .firstTextBaseline, spacing: 12) {
                            Text(f.label).foregroundStyle(.secondary)
                            Spacer(minLength: 8)
                            Text(f.value).multilineTextAlignment(.trailing).monospacedDigit().textSelection(.enabled)
                        }
                        .font(.callout)
                    }
                }
            }
            .frame(minWidth: 300, idealWidth: 300, maxWidth: .infinity)
        }
    }
}

// MARK: - header, empty, off

private struct VerdictHeader: View {
    let panel: InsightPanel
    let page: Page

    var body: some View {
        let tone = panel.tone
        HStack(alignment: .center, spacing: 14) {
            ZStack {
                Circle().fill(tone.color.opacity(0.16))
                Image(systemName: tone.symbol).font(.system(size: 19, weight: .semibold)).foregroundStyle(tone.color)
            }
            .frame(width: 44, height: 44)
            VStack(alignment: .leading, spacing: 5) {
                Text(panel.headline)
                    .font(.title3.weight(.semibold))
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
                HStack(spacing: 8) {
                    Text(tone.label)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(tone.color)
                        .padding(.horizontal, 8).padding(.vertical, 2)
                        .background(tone.color.opacity(0.14), in: Capsule())
                    Text(page.blurb).font(.callout).foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tone.color.opacity(0.07), in: RoundedRectangle(cornerRadius: 14, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(tone.color.opacity(0.22)))
    }
}

private struct EmptyInsight: View {
    let page: Page
    let battery: Bool

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: page.symbol).font(.system(size: 34, weight: .light)).foregroundStyle(.tertiary)
            Text("Nothing yet").font(.title3.weight(.semibold))
            Text(page.emptyText(battery: battery))
                .multilineTextAlignment(.center)
                .foregroundStyle(.secondary)
                .frame(maxWidth: 440)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 36)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color(nsColor: .separatorColor).opacity(0.6)))
    }
}

private struct InsightsOff: View {
    @ObservedObject var hub: InsightsHub

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "lightbulb.slash").font(.system(size: 40, weight: .light)).foregroundStyle(.secondary)
            Text("Insights are off").font(.title2.weight(.semibold))
            Text("Turn them on for incident cards, sleep verdicts, slowdowns, changes after updates and ghost memory. Everything stays on this Mac.")
                .multilineTextAlignment(.center).foregroundStyle(.secondary).frame(maxWidth: 440)
            Button("Turn On Insights") { hub.set(insights: true) }
                .buttonStyle(.borderedProminent).controlSize(.large)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct InsightsFooter: View {
    @ObservedObject var hub: InsightsHub

    var body: some View {
        HStack(spacing: 14) {
            Label("Worked out on this Mac. Nothing leaves it.", systemImage: "lock")
                .font(.caption).foregroundStyle(.secondary)
            Spacer()
            Toggle("Notifications", isOn: Binding(get: { hub.toasts }, set: { hub.set(toasts: $0) }))
                .toggleStyle(.switch).controlSize(.mini).font(.caption)
            Button("Turn Off Insights") { hub.set(insights: false) }
                .buttonStyle(.link).font(.caption)
        }
        .padding(.horizontal, 4)
    }
}

// MARK: - cards

/// Same look as `Card`; `fill` stretches it to the height of its row.
private struct InsightCard<Content: View>: View {
    var title: String
    var trailing: String? = nil
    var fill = false
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text(title).font(.headline)
                Spacer()
                if let t = trailing { Text(t).font(.callout).foregroundStyle(.secondary).monospacedDigit() }
            }
            content
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: fill ? .infinity : nil, alignment: .topLeading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color(nsColor: .separatorColor).opacity(0.6)))
    }
}

private struct ItemsCard: View {
    let title: String
    let items: [InsightItem]
    let page: Page
    let now: Double
    static let shown = 40

    var body: some View {
        InsightCard(title: title, trailing: items.isEmpty ? nil : "\(items.count)") {
            if items.isEmpty {
                Text(page.noItemsText).font(.callout).foregroundStyle(.secondary)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 340), spacing: 12, alignment: .top)], alignment: .leading, spacing: 12) {
                    ForEach(Array(items.prefix(Self.shown).enumerated()), id: \.offset) { _, item in
                        ItemRow(item: item, now: now, dayOnly: page == .beforeAfter)
                    }
                }
                if items.count > Self.shown {
                    Text("And \(items.count - Self.shown) older.").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }
}

private struct ItemRow: View {
    let item: InsightItem
    let now: Double
    /// Before / After changes are known by the day, not the minute.
    var dayOnly = false

    private var when: String {
        guard dayOnly else { return InsightTime.when(item.t, now: now) }
        let d = InsightTime.day(item.t), today = InsightTime.day(now)
        return d == today ? "Today" : d == today - 1 ? "Yesterday" : InsightTime.dayLabel(d)
    }

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(item.tone.color.opacity(0.15))
                .frame(width: 28, height: 28)
                .overlay(Image(systemName: item.glyph.symbol).font(.system(size: 13, weight: .semibold)).foregroundStyle(item.tone.color))
            VStack(alignment: .leading, spacing: 4) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(item.title).font(.callout.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
                    Spacer(minLength: 4)
                    Text(when).font(.caption).foregroundStyle(.secondary).monospacedDigit().lineLimit(1)
                }
                if !item.detail.isEmpty {
                    Text(item.detail).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                if !item.chips.isEmpty {
                    Flow(spacing: 5) {
                        ForEach(Array(item.chips.enumerated()), id: \.offset) { _, c in Chip(text: c) }
                    }
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color.secondary.opacity(0.06), in: RoundedRectangle(cornerRadius: 9, style: .continuous))
    }
}

private struct Chip: View {
    let text: String
    var body: some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .padding(.horizontal, 7).padding(.vertical, 3)
            .background(Color.secondary.opacity(0.13), in: Capsule())
    }
}

/// Lays chips out in rows, wrapping when a row is full.
private struct Flow: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxW = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, rowH: CGFloat = 0, widest: CGFloat = 0
        for v in subviews {
            let s = v.sizeThatFits(.unspecified)
            if x > 0 && x + s.width > maxW {
                x = 0
                y += rowH + spacing
                rowH = 0
            }
            x += s.width + spacing
            rowH = max(rowH, s.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: min(widest, maxW), height: y + rowH)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, rowH: CGFloat = 0
        for v in subviews {
            let s = v.sizeThatFits(.unspecified)
            if x > bounds.minX && x + s.width > bounds.maxX {
                x = bounds.minX
                y += rowH + spacing
                rowH = 0
            }
            v.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(s))
            x += s.width + spacing
            rowH = max(rowH, s.height)
        }
    }
}

private struct BagGuardCard: View {
    @ObservedObject var hub: InsightsHub
    @ObservedObject var bag: BagGuard

    var body: some View {
        InsightCard(title: "Bag Guard") {
            HStack(alignment: .center, spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Put the Mac back to sleep in a bag")
                    Text("If it stays awake with the lid closed and the battery drops fast, Bag Guard sends it back to sleep.")
                        .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                Toggle("Bag Guard", isOn: Binding(get: { hub.bagGuardOn }, set: { hub.set(bagGuard: $0) }))
                    .toggleStyle(.switch).labelsHidden()
            }
            if hub.bagGuardOn && bag.deep != .unsupported {
                Divider()
                HStack(alignment: .center, spacing: 10) {
                    Image(systemName: bag.deep == .on ? "checkmark.circle.fill" : "lock.fill")
                        .foregroundStyle(bag.deep == .on ? Color(nsColor: .systemGreen) : Color(nsColor: .systemOrange))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(bag.deep == .on ? "Deep sleep on battery is on" : "Deep sleep on battery is off")
                        Text("Battery sleep hibernates, so a sleeping Mac can't drain. macOS asks for your password to change it.")
                            .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                    Spacer(minLength: 8)
                    if bag.deep == .off {
                        Button(bag.asking ? "Waiting…" : "Needs your password") { bag.askDeep() }.disabled(bag.asking)
                    }
                }
            }
        }
    }
}

// MARK: - visuals

/// Incident Cards: how many of each kind, as bars.
private struct KindBars: View {
    let items: [InsightItem]
    static let order: [(InsightGlyph, String)] = [(.cpu, "CPU"), (.memory, "Memory"), (.disk, "Disk"), (.heat, "Heat"), (.fan, "Fans"),
                                                   (.crash, "Crashes"), (.hang, "Hangs"), (.panic, "Restarts")]

    struct Row {
        var glyph: InsightGlyph
        var name: String
        var count: Int
        var tone: InsightTone
    }

    var rows: [Row] {
        var out: [Row] = []
        for (g, name) in Self.order {
            let mine = items.filter { $0.glyph == g }
            if mine.isEmpty { continue }
            out.append(Row(glyph: g, name: name, count: mine.count, tone: mine.reduce(InsightTone.good) { $0.worse($1.tone) }))
        }
        let known = Set(Self.order.map { $0.0.rawValue })
        let others = items.filter { !known.contains($0.glyph.rawValue) }.count
        if others > 0 { out.append(Row(glyph: .info, name: "Other", count: others, tone: .info)) }
        return out
    }

    var body: some View {
        let rows = self.rows
        let top = max(rows.map { $0.count }.max() ?? 1, 1)
        VStack(alignment: .leading, spacing: 9) {
            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                HStack(spacing: 10) {
                    Image(systemName: r.glyph.symbol).font(.system(size: 12, weight: .semibold)).foregroundStyle(r.tone.color).frame(width: 18)
                    Text(r.name).font(.callout).frame(width: 70, alignment: .leading)
                    GeometryReader { geo in
                        RoundedRectangle(cornerRadius: 4, style: .continuous)
                            .fill(r.tone.color.opacity(0.8))
                            .frame(width: max(geo.size.width * CGFloat(r.count) / CGFloat(top), 6))
                    }
                    .frame(height: 10)
                    Text("\(r.count)").font(.callout.weight(.semibold)).monospacedDigit().frame(width: 28, alignment: .trailing)
                }
            }
        }
    }
}

private struct VisualView: View {
    let visual: InsightVisual

    var body: some View {
        switch visual {
        case let .gauge(g): GaugeView(g: g)
        case let .split(parts, unit): SplitView(parts: parts, unit: unit)
        case let .night(n): NightView(n: n)
        case let .compare(rows): CompareView(rows: rows)
        }
    }
}

/// Held Back: CPU in use against the speed limit, the heat level, Low Power Mode and power.
private struct GaugeView: View {
    let g: InsightVisual.Gauge
    static let heat = ["Normal", "Warm", "Hot", "Very hot"]
    static let heatColors: [Color] = [Color(nsColor: .systemGreen), Color(nsColor: .systemYellow), Color(nsColor: .systemOrange), Color(nsColor: .systemRed)]

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(alignment: .firstTextBaseline) {
                    Text("CPU in use").font(.callout).foregroundStyle(.secondary)
                    Spacer()
                    Text("\(Int(g.used.rounded()))%").font(.title2.weight(.semibold)).monospacedDigit()
                }
                Canvas { ctx, size in
                    let h = size.height
                    ctx.fill(Path(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: h / 2), with: .color(.secondary.opacity(0.15)))
                    if let c = g.ceiling, c < 100 {
                        let x = size.width * CGFloat(c / 100)
                        ctx.fill(Path(roundedRect: CGRect(x: x, y: 0, width: size.width - x, height: h), cornerRadius: h / 2),
                                 with: .color(Color(nsColor: .systemRed).opacity(0.22)))
                    }
                    let w = max(size.width * CGFloat(g.used / 100), h)
                    let fill = g.reason.isEmpty ? Color(nsColor: .systemBlue) : Color(nsColor: .systemOrange)
                    ctx.fill(Path(roundedRect: CGRect(x: 0, y: 0, width: w, height: h), cornerRadius: h / 2), with: .color(fill))
                    if let c = g.ceiling, c < 100 {
                        let x = size.width * CGFloat(c / 100)
                        ctx.stroke(Path { $0.move(to: CGPoint(x: x, y: -3)); $0.addLine(to: CGPoint(x: x, y: h + 3)) },
                                   with: .color(Color(nsColor: .systemRed)), lineWidth: 2)
                    }
                }
                .frame(height: 14)
                HStack {
                    Text("0%")
                    Spacer()
                    if let c = g.ceiling, c < 100 {
                        Text("Speed limit \(Int(c.rounded()))%").foregroundStyle(Color(nsColor: .systemRed))
                        Spacer()
                    }
                    Text("100%")
                }
                .font(.caption2).foregroundStyle(.secondary)
            }
            VStack(alignment: .leading, spacing: 6) {
                Text("Heat").font(.callout).foregroundStyle(.secondary)
                HStack(spacing: 4) {
                    ForEach(0..<4, id: \.self) { i in
                        VStack(spacing: 4) {
                            RoundedRectangle(cornerRadius: 3, style: .continuous)
                                .fill(i <= g.pressure ? Self.heatColors[i] : Color.secondary.opacity(0.15))
                                .frame(height: 8)
                            Text(Self.heat[i])
                                .font(.caption2.weight(i == g.pressure ? .semibold : .regular))
                                .foregroundStyle(i == g.pressure ? .primary : .secondary)
                        }
                    }
                }
            }
            HStack(spacing: 8) {
                StateChip(symbol: "leaf", text: g.lowPower ? "Low Power Mode on" : "Low Power Mode off",
                          color: g.lowPower ? Color(nsColor: .systemOrange) : nil)
                if let b = g.onBattery {
                    StateChip(symbol: b ? "battery.25" : "powerplug", text: b ? "On battery" : "Plugged in", color: nil)
                }
            }
        }
    }
}

private struct StateChip: View {
    let symbol: String
    let text: String
    let color: Color?

    var body: some View {
        Label(text, systemImage: symbol)
            .font(.caption.weight(.medium))
            .foregroundStyle(color ?? .secondary)
            .padding(.horizontal, 9).padding(.vertical, 4)
            .background((color ?? .secondary).opacity(0.13), in: Capsule())
    }
}

/// Ghost Memory: where the memory is, one bar, with a legend.
private struct SplitView: View {
    let parts: [InsightVisual.SplitPart]
    let unit: String

    var body: some View {
        let total = max(parts.reduce(0) { $0 + max($1.value, 0) }, 0.001)
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(String(format: "%.1f", total)).font(.title2.weight(.semibold)).monospacedDigit()
                Text("\(unit) in all").font(.callout).foregroundStyle(.secondary)
            }
            Canvas { ctx, size in
                ctx.clip(to: Path(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: 6))
                var x: CGFloat = 0
                for p in parts where p.value > 0 {
                    let w = size.width * CGFloat(p.value / total)
                    ctx.fill(Path(CGRect(x: x, y: 0, width: max(w - 1.5, 0), height: size.height)), with: .color(p.role.color))
                    x += w
                }
            }
            .frame(height: 22)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 210), spacing: 18)], alignment: .leading, spacing: 8) {
                ForEach(Array(parts.enumerated()), id: \.offset) { _, p in
                    HStack(spacing: 6) {
                        RoundedRectangle(cornerRadius: 2).fill(p.role.color).frame(width: 10, height: 10)
                        Text(p.label)
                            .fontWeight(p.role == .warn ? .semibold : .regular)
                            .foregroundStyle(p.role == .warn ? .primary : .secondary)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        Text(String(format: "%.1f %@", p.value, unit)).monospacedDigit()
                    }
                    .font(.callout)
                }
            }
        }
    }
}

/// Sleep Verdict: the night as a ring (asleep / awake), the battery lost, dark wakes.
private struct NightView: View {
    let n: InsightVisual.NightPicture
    static let asleep = Color(nsColor: .systemIndigo)
    static let awake = Color(nsColor: .systemOrange)

    var body: some View {
        let frac = n.total > 0 ? min(max(n.awake / n.total, 0), 1) : 0
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 22) {
                ZStack {
                    Circle().stroke(Self.asleep.opacity(0.85), lineWidth: 12)
                    Circle().trim(from: 0, to: CGFloat(frac))
                        .stroke(Self.awake, style: StrokeStyle(lineWidth: 12, lineCap: .butt))
                        .rotationEffect(.degrees(-90))
                    VStack(spacing: 1) {
                        Text(InsightText.hm(n.total)).font(.title3.weight(.semibold)).monospacedDigit()
                        Text("in all").font(.caption).foregroundStyle(.secondary)
                    }
                }
                .frame(width: 112, height: 112)
                VStack(alignment: .leading, spacing: 10) {
                    if let lost = n.lost {
                        BigStat(value: "-\(Int(lost.rounded()))%", label: n.perHour.map { String(format: "battery, %.1f%% an hour", $0) } ?? "battery",
                                color: n.tone.color)
                    }
                    BigStat(value: "\(Int((frac * 100).rounded()))%", label: "of the time awake", color: frac > 0.3 ? Self.awake : nil)
                    BigStat(value: "\(n.darkWakes)", label: n.darkWakes == 1 ? "dark wake" : "dark wakes", color: nil)
                }
                Spacer(minLength: 0)
            }
            HStack(spacing: 14) {
                Legend(color: Self.asleep, text: "Asleep")
                Legend(color: Self.awake, text: "Awake")
            }
        }
    }
}

private struct BigStat: View {
    let value: String
    let label: String
    let color: Color?

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text(value).font(.title3.weight(.semibold)).monospacedDigit().foregroundStyle(color ?? .primary)
            Text(label).font(.callout).foregroundStyle(.secondary)
        }
    }
}

private struct Legend: View {
    let color: Color
    let text: String
    var dashed = false

    var body: some View {
        HStack(spacing: 5) {
            if dashed {
                Canvas { ctx, size in
                    ctx.stroke(Path { $0.move(to: CGPoint(x: 0, y: size.height / 2)); $0.addLine(to: CGPoint(x: size.width, y: size.height / 2)) },
                               with: .color(color), style: StrokeStyle(lineWidth: 2, dash: [3, 2]))
                }
                .frame(width: 14, height: 8)
            } else {
                RoundedRectangle(cornerRadius: 2).fill(color).frame(width: 10, height: 10)
            }
            Text(text)
        }
        .font(.caption).foregroundStyle(.secondary)
    }
}

/// Before / After: each measure before and after the change, with which way it moved.
private struct CompareView: View {
    let rows: [InsightVisual.CompareRow]

    var body: some View {
        Grid(alignment: .leading, horizontalSpacing: 14, verticalSpacing: 10) {
            GridRow {
                Text("")
                Text("Before").font(.caption).foregroundStyle(.secondary)
                Text("")
                Text("After").font(.caption).foregroundStyle(.secondary)
            }
            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                GridRow {
                    Text(r.label).foregroundStyle(.secondary)
                    Text(r.before).monospacedDigit()
                    Image(systemName: "arrow.right").font(.caption).foregroundStyle(.tertiary)
                    HStack(spacing: 4) {
                        Text(r.after).monospacedDigit().fontWeight(.semibold).foregroundStyle(color(r.trend))
                        if r.trend != 0 {
                            Image(systemName: r.trend > 0 ? "arrow.up" : "arrow.down")
                                .font(.caption.weight(.bold)).foregroundStyle(color(r.trend))
                        }
                    }
                }
                .font(.callout)
            }
        }
    }

    private func color(_ trend: Int) -> Color {
        trend > 0 ? Color(nsColor: .systemOrange) : trend < 0 ? Color(nsColor: .systemGreen) : .primary
    }
}

// MARK: - chart

/// Bars or a line, newest on the right, with event markers, an optional dashed second line
/// (Held Back's speed limit) and an optional state strip under it.
struct InsightChartView: View {
    let chart: InsightChart
    var height: CGFloat = 150
    static let axisWidth: CGFloat = 44

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Canvas { ctx, size in draw(ctx, size) }
                .frame(height: height + (chart.strip.isEmpty ? 0 : 12))
                .accessibilityLabel(chart.label)
            HStack {
                Text(chart.xLabels.first ?? "")
                Spacer()
                Text(chart.xLabels.count > 1 ? chart.xLabels[1] : "")
                Spacer()
                Text(chart.xLabels.last ?? "")
            }
            .font(.caption).foregroundStyle(.secondary)
            .padding(.leading, Self.axisWidth)
            if !chart.line2.isEmpty || !chart.strip.isEmpty {
                HStack(spacing: 14) {
                    Legend(color: Color(nsColor: .systemBlue), text: "CPU")
                    if !chart.line2.isEmpty { Legend(color: Color(nsColor: .systemRed), text: "Speed limit", dashed: true) }
                    if !chart.strip.isEmpty {
                        Legend(color: InsightTone.good.stripColor, text: "Full power")
                        Legend(color: InsightTone.info.stripColor, text: "Warm")
                        Legend(color: InsightTone.warn.stripColor, text: "Held back")
                        Legend(color: InsightTone.bad.stripColor, text: "Hot")
                    }
                }
                .padding(.leading, Self.axisWidth)
            }
        }
    }

    private func draw(_ ctx: GraphicsContext, _ size: CGSize) {
        let c = chart
        let top: CGFloat = c.markers.isEmpty ? 6 : 18
        let stripH: CGFloat = c.strip.isEmpty ? 0 : 12
        let plot = CGRect(x: Self.axisWidth, y: top, width: max(size.width - Self.axisWidth, 1), height: max(size.height - top - stripH - 7, 1))
        let maxV = c.axisMax
        let accent = Color(nsColor: .systemBlue)

        // Grid and axis labels.
        for f in [0.0, 0.5, 1.0] {
            let y = plot.maxY - plot.height * CGFloat(f)
            ctx.stroke(Path { $0.move(to: CGPoint(x: plot.minX, y: y)); $0.addLine(to: CGPoint(x: plot.maxX, y: y)) },
                       with: .color(.secondary.opacity(f == 0 ? 0.3 : 0.12)), lineWidth: 1)
            ctx.draw(Text(Self.axis(maxV * f, c.unit)).font(.caption2).foregroundColor(.secondary),
                     at: CGPoint(x: plot.minX - 6, y: y), anchor: .trailing)
        }

        let count = c.points.count
        let slots = c.slots > 0 ? max(c.slots, count) : (c.bars ? max(count, 14) : max(count, 2))
        let offset = slots - count
        let slotW = plot.width / CGFloat(slots)
        func x(_ i: Int) -> CGFloat { plot.minX + (CGFloat(offset + i) + 0.5) * slotW }
        func y(_ v: Double) -> CGFloat { plot.maxY - plot.height * CGFloat(min(max(v / maxV, 0), 1)) }

        if c.bars {
            let w = min(max(slotW * 0.68, 2), 26)
            for (i, v) in c.points.enumerated() where v.isFinite {
                let h = max(plot.maxY - y(v), v > 0 ? 2 : 0)
                let r = CGRect(x: x(i) - w / 2, y: plot.maxY - h, width: w, height: h)
                let color = i < c.tones.count ? c.tones[i].barColor : accent
                ctx.fill(Path(roundedRect: r, cornerRadius: min(3, w / 2)), with: .color(color))
            }
        } else {
            for seg in Self.segments(c.points) {
                var line = Path()
                for (k, i) in seg.enumerated() {
                    let p = CGPoint(x: x(i), y: y(c.points[i]))
                    k == 0 ? line.move(to: p) : line.addLine(to: p)
                }
                if seg.count > 1 {
                    var area = line
                    area.addLine(to: CGPoint(x: x(seg[seg.count - 1]), y: plot.maxY))
                    area.addLine(to: CGPoint(x: x(seg[0]), y: plot.maxY))
                    area.closeSubpath()
                    ctx.fill(area, with: .linearGradient(Gradient(colors: [accent.opacity(0.28), accent.opacity(0.03)]),
                                                         startPoint: CGPoint(x: 0, y: plot.minY), endPoint: CGPoint(x: 0, y: plot.maxY)))
                }
                ctx.stroke(line, with: .color(accent), style: StrokeStyle(lineWidth: 1.6, lineCap: .round, lineJoin: .round))
            }
        }

        if !c.line2.isEmpty {
            let red = Color(nsColor: .systemRed)
            for seg in Self.segments(c.line2) {
                var line = Path()
                for (k, i) in seg.enumerated() {
                    let p = CGPoint(x: x(i), y: y(c.line2[i]))
                    k == 0 ? line.move(to: p) : line.addLine(to: p)
                }
                ctx.stroke(line, with: .color(red), style: StrokeStyle(lineWidth: 1.6, dash: [4, 3]))
            }
        }

        // Event markers: a dashed line and a label on top (labels that would overlap are skipped).
        var lastRight: CGFloat = -.infinity
        for m in c.markers.sorted(by: { $0.index < $1.index }) where m.index >= 0 && m.index < max(count, 1) {
            let mx = x(m.index)
            let color = m.tone.color
            ctx.stroke(Path { $0.move(to: CGPoint(x: mx, y: plot.minY - 2)); $0.addLine(to: CGPoint(x: mx, y: plot.maxY)) },
                       with: .color(color.opacity(0.75)), style: StrokeStyle(lineWidth: 1, dash: [3, 3]))
            let text = ctx.resolve(Text(m.label).font(.caption2.weight(.medium)).foregroundColor(color))
            let w = text.measure(in: CGSize(width: 200, height: 20)).width
            var left = mx - w / 2
            left = min(max(left, plot.minX), plot.maxX - w)
            guard left > lastRight + 6 else { continue }
            ctx.draw(text, at: CGPoint(x: left, y: 1), anchor: .topLeading)
            lastRight = left + w
        }

        // State strip.
        if !c.strip.isEmpty {
            let sy = plot.maxY + 5
            let n = max(c.strip.count, 1)
            let sw = plot.width / CGFloat(n)
            for (i, t) in c.strip.enumerated() {
                guard let t else { continue }
                ctx.fill(Path(CGRect(x: plot.minX + CGFloat(i) * sw, y: sy, width: sw + 0.5, height: 6)), with: .color(t.stripColor))
            }
        }
    }

    /// Runs of finite values (NaN is a gap).
    static func segments(_ v: [Double]) -> [[Int]] {
        var out: [[Int]] = [], cur: [Int] = []
        for (i, x) in v.enumerated() {
            if x.isFinite { cur.append(i) } else if !cur.isEmpty { out.append(cur); cur = [] }
        }
        if !cur.isEmpty { out.append(cur) }
        return out
    }

    static func axis(_ v: Double, _ unit: String) -> String {
        let n = abs(v - v.rounded()) < 0.05 ? "\(Int(v.rounded()))" : String(format: "%.1f", v)
        if unit.isEmpty { return n }
        return unit.hasPrefix("%") ? n + unit : n + " " + unit
    }
}

// MARK: - words and colours

extension Page {
    /// One plain line under the verdict.
    var blurb: String {
        switch self {
        case .incidents: return "Spikes, crashes and slowdowns, with their cause."
        case .sleep: return "What happened while the Mac slept."
        case .heldBack: return "Is macOS slowing this Mac down, and why."
        case .beforeAfter: return "This Mac at idle, before and after changes."
        default: return "Memory macOS and drivers hold that no app owns."
        }
    }

    func emptyText(battery: Bool) -> String {
        switch self {
        case .incidents: return "Cards appear when something happens: a spike, a crash, a hang, the Mac running hot."
        case .sleep: return battery ? "A verdict appears after the Mac sleeps: battery lost, time awake, what woke it."
            : "A verdict appears after the Mac sleeps: time awake, what woke it."
        case .heldBack: return "The first reading comes with the next sample."
        case .beforeAfter: return "Each day's idle fingerprint is taken while you are away (5 minutes without input, display on)."
        default: return "The first reading comes within a minute."
        }
    }

    var noItemsText: String {
        switch self {
        case .incidents: return "No incidents in the last 7 days."
        case .sleep: return "No nights yet."
        case .heldBack: return "Not held back in the last 7 days."
        case .beforeAfter: return "No macOS, app or background item changes seen yet."
        default: return ""
        }
    }
}

private extension InsightVisual {
    func title(page: Page) -> String {
        switch self {
        case .gauge: return "Right now"
        case .split: return "Memory right now"
        case .night: return "Last sleep"
        case .compare: return "At idle, before and after"
        }
    }
}

extension InsightTone {
    var color: Color {
        switch self {
        case .good: return Color(nsColor: .systemGreen)
        case .info: return Color(nsColor: .systemBlue)
        case .warn: return Color(nsColor: .systemOrange)
        case .bad: return Color(nsColor: .systemRed)
        case .learning, .unavailable: return Color(nsColor: .systemGray)
        }
    }

    var symbol: String {
        switch self {
        case .good: return "checkmark"
        case .info: return "info"
        case .warn: return "exclamationmark"
        case .bad: return "exclamationmark.triangle.fill"
        case .learning: return "hourglass"
        case .unavailable: return "minus"
        }
    }

    /// Bars: calm tones in the accent colour, the rest in their own.
    var barColor: Color {
        switch self {
        case .good, .info, .learning, .unavailable: return Color(nsColor: .systemBlue).opacity(0.75)
        case .warn: return Color(nsColor: .systemOrange)
        case .bad: return Color(nsColor: .systemRed)
        }
    }

    /// Held Back's state strip.
    var stripColor: Color {
        switch self {
        case .good: return Color(nsColor: .systemGreen).opacity(0.55)
        case .info: return Color(nsColor: .systemYellow)
        case .warn: return Color(nsColor: .systemOrange)
        case .bad: return Color(nsColor: .systemRed)
        case .learning, .unavailable: return Color.secondary.opacity(0.2)
        }
    }
}

extension InsightRole {
    var color: Color {
        switch self {
        case .accent: return Color(nsColor: .systemBlue)
        case .accentAlt: return Color(nsColor: .systemTeal)
        case .gpu: return Color(nsColor: .systemPurple)
        case .warn: return Color(nsColor: .systemOrange)
        case .neutral: return Color(nsColor: .systemGray).opacity(0.55)
        case .track: return Color.secondary.opacity(0.16)
        }
    }
}

extension InsightGlyph {
    var symbol: String {
        switch self {
        case .cpu: return "cpu"
        case .memory: return "memorychip"
        case .disk: return "internaldrive"
        case .network: return "network"
        case .heat: return "thermometer"
        case .fan: return "wind"
        case .crash: return "exclamationmark.triangle"
        case .hang: return "hourglass"
        case .panic: return "bolt.trianglebadge.exclamationmark"
        case .battery: return "battery.25"
        case .sleep: return "moon.zzz"
        case .wake: return "sunrise"
        case .power: return "powerplug"
        case .update: return "arrow.triangle.2.circlepath"
        case .app: return "app.badge"
        case .startup: return "power"
        case .limit: return "speedometer"
        case .ghost: return "memorychip"
        case .info: return "info.circle"
        }
    }
}
