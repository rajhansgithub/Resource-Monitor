import AppKit
import RMCore
import RMSensors
import SwiftUI

// Shared pieces of the device pages (Chip, Memory, Drives, Displays, Battery & power, Bluetooth,
// Network, Full speed): a grid that reflows 1-4 cards per row with equal heights per row, the card,
// pills, meters, the verdict line and the admin button.

/// Cards in rows of 1...`maxColumns` (each at least `minWidth` wide), rows balanced (7 cards in room
/// for 6 go 4 + 3, not 6 + 1), every row spanning the full width, every card in a row as tall as the
/// tallest one.
struct DevGrid: Layout {
    var minWidth: CGFloat = 300
    var maxColumns: Int = 4
    var spacing: CGFloat = 16

    private func rows(count n: Int, width: CGFloat) -> [Range<Int>] {
        guard n > 0 else { return [] }
        let fit = max(1, min(maxColumns, Int((width + spacing) / (minWidth + spacing))))
        let rowCount = (n + fit - 1) / fit
        let perRow = (n + rowCount - 1) / rowCount
        var out: [Range<Int>] = []
        var i = 0
        while i < n {
            let end = min(i + perRow, n)
            out.append(i..<end)
            i = end
        }
        return out
    }

    private func columnWidth(_ width: CGFloat, _ count: Int) -> CGFloat {
        max((width - spacing * CGFloat(count - 1)) / CGFloat(max(count, 1)), 10)
    }

    private func height(_ row: Range<Int>, _ subviews: Subviews, _ w: CGFloat) -> CGFloat {
        var h: CGFloat = 0
        for i in row {
            h = max(h, subviews[i].sizeThatFits(ProposedViewSize(width: w, height: nil)).height)
        }
        return h
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? (minWidth * 2 + spacing)
        var total: CGFloat = 0
        let rs = rows(count: subviews.count, width: width)
        for (k, r) in rs.enumerated() {
            total += height(r, subviews, columnWidth(width, r.count))
            if k > 0 { total += spacing }
        }
        return CGSize(width: width, height: total)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var y = bounds.minY
        for r in rows(count: subviews.count, width: bounds.width) {
            let w = columnWidth(bounds.width, r.count)
            let h = height(r, subviews, w)
            for (k, i) in r.enumerated() {
                let x = bounds.minX + CGFloat(k) * (w + spacing)
                subviews[i].place(at: CGPoint(x: x, y: y), anchor: .topLeading, proposal: ProposedViewSize(width: w, height: h))
            }
            y += h + spacing
        }
    }
}

/// Tints for check states and levels.
enum DevTone {
    static let good = Color.green
    static let warn = Color.orange
    static let bad = Color.red
    static let info = Color.blue
    static let muted = Color.secondary

    static func of(_ s: CheckState) -> Color {
        switch s {
        case .fine: return good
        case .info: return info
        case .slow: return warn
        case .unknown: return muted
        }
    }

    static func symbol(_ s: CheckState) -> String {
        switch s {
        case .fine: return "checkmark.circle.fill"
        case .info: return "info.circle.fill"
        case .slow: return "exclamationmark.triangle.fill"
        case .unknown: return "questionmark.circle.fill"
        }
    }

    /// Green when there is plenty left, orange when low, red when nearly gone (battery charge, free space).
    static func level(_ fractionLeft: Double) -> Color {
        if fractionLeft < 0.1 { return bad }
        if fractionLeft < 0.2 { return warn }
        return good
    }

    /// Fullness of a volume: accent until 85 %, then orange, red past 95 %.
    static func fullness(_ used: Double) -> Color {
        if used > 0.95 { return bad }
        if used > 0.85 { return warn }
        return .accentColor
    }
}

/// A device card: icon, title, subtitle, a badge, then content. Fills the height its row gives it.
struct DeviceCard<Content: View>: View {
    var title: String
    var subtitle: String? = nil
    var symbol: String? = nil
    var tint: Color = .accentColor
    var badge: String? = nil
    var badgeTint: Color = .secondary
    var selected = false
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 10) {
                if let s = symbol {
                    Image(systemName: s)
                        .font(.system(size: 20, weight: .regular))
                        .foregroundStyle(tint)
                        .frame(width: 34, height: 34)
                        .background(tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.headline).lineLimit(1).truncationMode(.middle)
                    if let sub = subtitle {
                        Text(sub).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                if let b = badge { DevPill(text: b, tint: badgeTint) }
            }
            content
        }
        .padding(16)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(selected ? Color.accentColor : Color(nsColor: .separatorColor).opacity(0.6), lineWidth: selected ? 2 : 1)
        )
    }
}

/// Small rounded label.
struct DevPill: View {
    var text: String
    var tint: Color = .secondary

    var body: some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .lineLimit(1)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .foregroundStyle(tint)
            .background(tint.opacity(0.14), in: Capsule())
    }
}

/// Horizontal bar, 0...1.
struct DevMeter: View {
    var fraction: Double
    var tint: Color = .accentColor
    var height: CGFloat = 8

    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Color.secondary.opacity(0.15))
                Capsule().fill(tint)
                    .frame(width: g.size.width * CGFloat(min(max(fraction.isFinite ? fraction : 0, 0), 1)))
            }
        }
        .frame(height: height)
        .accessibilityHidden(true)
    }
}

/// A big number with a small unit and a caption under it.
struct DevBigValue: View {
    var value: String
    var unit: String = ""
    var caption: String? = nil
    var tint: Color = .primary

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                Text(value).font(.system(size: 30, weight: .light)).monospacedDigit().foregroundStyle(tint)
                if !unit.isEmpty { Text(unit).font(.callout).foregroundStyle(.secondary) }
            }
            if let c = caption { Text(c).font(.caption).foregroundStyle(.secondary).lineLimit(2) }
        }
    }
}

/// The page's one-line verdict with an icon.
struct DevVerdict: View {
    var symbol: String
    var tint: Color
    var title: String
    var detail: String? = nil

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: symbol)
                .font(.system(size: 22, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 30)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(.title3.weight(.semibold))
                if let d = detail { Text(d).font(.callout).foregroundStyle(.secondary) }
            }
            Spacer(minLength: 0)
        }
    }
}

/// Section heading between card grids.
struct DevSectionTitle: View {
    var text: String
    var body: some View {
        Text(text).font(.headline).foregroundStyle(.secondary).padding(.top, 4)
    }
}

/// Signal-strength bars (0...4).
struct DevSignalBars: View {
    var bars: Int
    var tint: Color

    var body: some View {
        HStack(alignment: .bottom, spacing: 4) {
            ForEach(0..<4, id: \.self) { i in
                RoundedRectangle(cornerRadius: 2)
                    .fill(i < bars ? tint : Color.secondary.opacity(0.2))
                    .frame(width: 9, height: CGFloat(10 + i * 9))
            }
        }
        .accessibilityElement()
        .accessibilityLabel("\(bars) of 4 bars")
    }
}

/// A screen drawn to its aspect ratio with its resolution inside.
struct DevScreenGlyph: View {
    var width: Int
    var height: Int
    var label: String
    var builtIn: Bool
    var tint: Color

    var body: some View {
        let aspect = height > 0 ? CGFloat(width) / CGFloat(height) : 16 / 10
        VStack(spacing: 0) {
            ZStack {
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(LinearGradient(colors: [tint.opacity(0.35), tint.opacity(0.12)], startPoint: .topLeading, endPoint: .bottomTrailing))
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(Color.primary.opacity(0.25), lineWidth: 3)
                Text(label).font(.system(.callout, design: .rounded).weight(.medium)).monospacedDigit()
            }
            .aspectRatio(aspect, contentMode: .fit)
            if builtIn {
                RoundedRectangle(cornerRadius: 2).fill(Color.primary.opacity(0.25)).frame(height: 5).padding(.horizontal, -8)
            } else {
                Rectangle().fill(Color.primary.opacity(0.2)).frame(width: 10, height: 8)
                RoundedRectangle(cornerRadius: 2).fill(Color.primary.opacity(0.2)).frame(width: 44, height: 4)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: 120)
        .accessibilityElement()
        .accessibilityLabel(label)
    }
}

/// Opens a page that asks for the admin password (powermetrics).
struct DevAdminButton: View {
    var title = "Show more (needs your password)"
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Label(title, systemImage: "lock.fill")
        }
        .buttonStyle(.bordered)
        .controlSize(.regular)
    }
}

/// Small "Details ›" link on Monitor page cards.
struct DevDetailsLink: View {
    var nav: Navigation?
    var page: Page

    var body: some View {
        if let nav = nav {
            HStack {
                Spacer()
                Button {
                    nav.page = page
                } label: {
                    HStack(spacing: 2) {
                        Text("Details")
                        Image(systemName: "chevron.right").font(.caption2.weight(.semibold))
                    }
                }
                .buttonStyle(.link)
                .font(.callout)
            }
        }
    }
}

/// Opens a System Settings pane.
func devOpenSettings(_ pane: SettingsPane) {
    if let url = URL(string: pane.url) { NSWorkspace.shared.open(url) }
}

/// "12:05".
func devClock(_ d: Date) -> String {
    let f = DateFormatter()
    f.timeStyle = .short
    f.dateStyle = .none
    return f.string(from: d)
}

/// Device pages shown in the sidebar's Devices section (Battery & power only when there is a battery or
/// a charger to show).
extension Page {
    @MainActor static var devices: [Page] {
        let all: [Page] = [.chip, .memory, .drives, .displays, .power, .bluetooth, .network, .speed]
        let store = DeviceStore.shared
        return store.hasPowerPage || store.demo ? all : all.filter { $0 != .power }
    }

    var isDevice: Bool {
        switch self {
        case .chip, .memory, .drives, .displays, .power, .bluetooth, .network, .speed: return true
        default: return false
        }
    }
}
