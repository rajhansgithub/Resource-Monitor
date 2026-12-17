import AppKit
import RMCore
import SwiftUI

// The Achievements page: level and XP on top, the seven tiers with the Emulsion gate, the Server Room (three racks
// of four ladders and a records rack, each unit with its tier LEDs; the selected unit's medal in the tray below),
// every badge in a grid, and the medal inspector (the live Metal coin: turn it, flip it, zoom, rub the dust off).

enum AchievementColors {
    static func rgb(_ hex: UInt32) -> Color {
        Color(.sRGB, red: Double((hex >> 16) & 0xff) / 255, green: Double((hex >> 8) & 0xff) / 255, blue: Double(hex & 0xff) / 255)
    }

    /// The tier's colour (1...7); 0 = dim grey.
    static func tier(_ t: UInt8) -> Color {
        guard t >= 1 else { return Color.secondary }
        return rgb(AchievementLook.tierHex[Int(min(t, 7)) - 1])
    }

    /// The tier's colour as ink on the window: darker on a light background so it reads.
    static func ink(_ t: UInt8, _ scheme: ColorScheme) -> Color {
        guard t >= 1 else { return Color.secondary }
        let h = AchievementLook.tierHex[Int(min(t, 7)) - 1]
        if scheme == .dark { return rgb(h) }
        let k = 0.68
        return Color(.sRGB, red: Double((h >> 16) & 0xff) / 255 * k, green: Double((h >> 8) & 0xff) / 255 * k, blue: Double(h & 0xff) / 255 * k)
    }

    // The Server Room is dark steel in either appearance.
    static let rackFace = rgb(0x2b3037)
    static let rackName = rgb(0xcfd5dd)
    static let well = rgb(0x12151a)
    static let roomInk = rgb(0xe8ebf0)
    static let roomSoft = rgb(0x9aa3b0)
    static let zero = rgb(0x76808e)
    static let room = rgb(0x1b1f25)
}

struct AchievementsPage: View {
    let model: Model
    @ObservedObject var hub: AchievementHub
    @State private var inspect: String?
    @State private var selected: Int

    init(model: Model, hub: AchievementHub, inspect: String? = nil, selected: Int = 0) {
        self.model = model
        self.hub = hub
        _inspect = State(initialValue: inspect)
        _selected = State(initialValue: selected)
    }

    var body: some View {
        let _ = hub.rev
        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                if let id = inspect {
                    AchievementInspector(hub: hub, id: id, width: geo.size.width, height: geo.size.height, close: { inspect = nil }, go: { inspect = $0 })
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 16) {
                            if !hub.enabled { AchievementsOffNote(model: model) }
                            AchievementHeader(hub: hub, view: { inspect = AchievementRoom.earnedOrder(hub.state).first })
                            if !hub.pending.isEmpty { AchievementNewStrip(hub: hub, open: { inspect = $0 }) }
                            AchievementTiers(hub: hub, wide: geo.size.width > 900)
                            AchievementServerRoom(hub: hub, width: geo.size.width - 40, selected: $selected, open: { inspect = $0 })
                            AchievementBadgeGrid(hub: hub, open: { inspect = $0 })
                            Text("Medals gather dust from the day you earn them: one real hour is a day on the shelf. Open one and polish it.")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        .padding(20)
                        .frame(maxWidth: .infinity, alignment: .topLeading)
                    }
                }
            }
        }
        .onAppear { hub.pageOpened() }
        .onDisappear { hub.pageClosed() }
    }
}

private struct AchievementsOffNote: View {
    let model: Model
    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "pause.circle").foregroundStyle(.secondary)
            Text("Achievements are paused: nothing is counted. Your medals are kept.")
            Spacer()
            Button("Turn On") { model.settings.achievements = true }
        }
        .font(.callout)
        .padding(12)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

// MARK: - header

private struct AchievementHeader: View {
    @ObservedObject var hub: AchievementHub
    var view: () -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let s = hub.state
        let xp = Achievements.totalXP(s)
        let lp = Achievements.levelProgress(xp)
        let rank = Achievements.rankOf(lp.level, gateOpen: s.g)
        let frac = lp.need > 0 ? Double(lp.into) / Double(lp.need) : 1
        HStack(alignment: .center, spacing: 20) {
            ZStack {
                Circle().stroke(Color.secondary.opacity(0.15), lineWidth: 8)
                Circle().trim(from: 0, to: CGFloat(min(max(frac, 0), 1)))
                    .stroke(AchievementColors.ink(rank.tier, scheme), style: StrokeStyle(lineWidth: 8, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                VStack(spacing: -2) {
                    Text("LEVEL").font(.system(size: 10, weight: .semibold)).foregroundStyle(.secondary)
                    Text("\(lp.level)").font(.system(size: 34, weight: .light)).monospacedDigit()
                }
            }
            .frame(width: 96, height: 96)
            VStack(alignment: .leading, spacing: 6) {
                Text("Level \(lp.level) \u{00B7} \(Achievements.titleOf(lp.level))").font(.title2.weight(.semibold))
                Text("\(AchievementLook.grouped(lp.into)) / \(AchievementLook.grouped(lp.need)) XP to level \(lp.level + 1) \u{00B7} \(AchievementLook.grouped(xp)) XP in all")
                    .monospacedDigit().foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    Text("\(rank.name) rank")
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(AchievementColors.ink(rank.tier, scheme))
                        .padding(.horizontal, 8).padding(.vertical, 3)
                        .background(AchievementColors.tier(rank.tier).opacity(0.16), in: Capsule())
                    Text(AchievementRoom.headerCounts(s)).font(.callout).foregroundStyle(.secondary)
                }
                HStack(spacing: 6) {
                    Image(systemName: "sparkles").foregroundStyle(.secondary)
                    Text("Shine \(AchievementLook.grouped(s.sh))").monospacedDigit()
                    if let g = Achievements.nextGoal(s) {
                        Text("\u{00B7} Next: \(g.name), \(Achievements.fmtAmount(g.left, g.unit)) to \(g.tierName)").foregroundStyle(.secondary)
                    }
                }
                .font(.callout)
                .lineLimit(1)
            }
            Spacer(minLength: 12)
            VStack(spacing: 8) {
                MedalStill(spec: hub.spec("rank", tier: rank.tier, px: 224), pt: 112)
                Button("View medals", action: view).disabled(AchievementRoom.earnedOrder(s).isEmpty)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .achievementCard()
    }
}

private struct AchievementNewStrip: View {
    @ObservedObject var hub: AchievementHub
    var open: (String) -> Void

    var body: some View {
        HStack(spacing: 12) {
            Text("NEW").font(.caption.weight(.bold)).foregroundStyle(.secondary)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 14) {
                    ForEach(hub.pending, id: \.key) { m in
                        if let d = hub.describe(m) {
                            Button {
                                if Achievements.badge(d.id) != nil { open(d.id) }
                            } label: {
                                HStack(spacing: 8) {
                                    MedalStill(spec: hub.spec(d.id, tier: d.tier, px: 64), pt: 32)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(d.title).font(.callout.weight(.medium)).lineLimit(1)
                                        Text(d.body).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                    }
                                }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            Button("Dismiss") { hub.dismissPending() }
        }
        .padding(12)
        .achievementCard()
    }
}

// MARK: - tiers

private struct AchievementTiers: View {
    @ObservedObject var hub: AchievementHub
    var wide: Bool
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let s = hub.state
        let best = Achievements.ladders.map { s.tier($0.id) }.max() ?? 0
        let gate = Achievements.gateProgress(s)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Tiers").font(.headline)
                Spacer()
                Text(best > 0 ? "Best ladder: \(Achievements.tierNames[Int(min(best, 7)) - 1])" : "No tier yet")
                    .font(.callout).foregroundStyle(.secondary)
            }
            HStack(alignment: .top, spacing: 0) {
                ForEach(1...7, id: \.self) { k in
                    let t = UInt8(k)
                    VStack(spacing: 6) {
                        MedalStill(spec: hub.spec("tier", tier: t, px: wide ? 160 : 128), pt: wide ? 80 : 64, dim: t > max(best, 1) && !(t == 7 && gate.open))
                        Text(Achievements.tierNames[k - 1]).font(.callout.weight(.medium))
                            .foregroundStyle(t <= best ? AchievementColors.ink(t, scheme) : .secondary)
                        Text(tierNote(t, best: best, gate: gate)).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                }
            }
            Divider()
            AchievementGateView(gate: gate)
        }
        .padding(16)
        .achievementCard()
    }

    private func tierNote(_ t: UInt8, best: UInt8, gate: AchievementGate) -> String {
        let n = Achievements.ladders.filter { hub.state.tier($0.id) >= t }.count
        if t == 7 && !gate.open { return "Gate closed" }
        return n == 0 ? "None yet" : n == 1 ? "1 ladder" : "\(n) ladders"
    }
}

private struct AchievementGateView: View {
    let gate: AchievementGate

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: gate.open ? "lock.open.fill" : "lock.fill").foregroundStyle(gate.open ? AchievementColors.tier(7) : .secondary)
                Text("Emulsion gate").font(.subheadline.weight(.semibold))
                Text(gate.open ? "Open: ladders can climb to Emulsion." : "Ladders stop at Ruby until all six are met.")
                    .font(.callout).foregroundStyle(.secondary)
            }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 200), spacing: 14)], alignment: .leading, spacing: 8) {
                ForEach(Array(gate.conditions.enumerated()), id: \.offset) { i, c in
                    VStack(alignment: .leading, spacing: 3) {
                        HStack {
                            Text(AchievementGate.labels[i]).font(.caption)
                            Spacer()
                            Text("\(AchievementLook.grouped(min(c.have, c.need))) / \(AchievementLook.grouped(c.need))")
                                .font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                        }
                        ProgressView(value: Double(min(c.have, c.need)), total: Double(max(c.need, 1)))
                            .progressViewStyle(.linear)
                            .tint(c.have >= c.need ? AchievementColors.tier(7) : .accentColor)
                    }
                }
            }
        }
    }
}

// MARK: - the Server Room

private struct AchievementServerRoom: View {
    @ObservedObject var hub: AchievementHub
    var width: CGFloat
    @Binding var selected: Int
    var open: (String) -> Void

    var body: some View {
        let s = hub.state
        let racks = AchievementRoom.racks(s)
        let inner = width - 32
        let cols = inner >= 4 * 184 + 3 * 12 ? 4 : inner >= 2 * 184 + 12 ? 2 : 1
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text("Server Room").font(.headline).foregroundStyle(AchievementColors.roomInk)
                Spacer()
                Text("Certify a rack: all four units at the same tier").font(.caption).foregroundStyle(AchievementColors.roomSoft)
            }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 12, alignment: .top), count: cols), alignment: .leading, spacing: 12) {
                ForEach(Array(racks.enumerated()), id: \.offset) { k, r in
                    AchievementRack(hub: hub, rack: r, first: k * AchievementRoom.rackUnits, selected: $selected)
                }
            }
            AchievementTray(hub: hub, unit: AchievementRoom.plan()[min(max(selected, 0), AchievementRoom.plan().count - 1)], open: open)
        }
        .padding(16)
        .background(AchievementColors.room, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color.black.opacity(0.4)))
        .environment(\.colorScheme, .dark)
    }
}

private struct AchievementRack: View {
    @ObservedObject var hub: AchievementHub
    let rack: AchievementRackInfo
    let first: Int
    @Binding var selected: Int

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center) {
                Text(rack.tape.uppercased())
                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                    .foregroundStyle(Color(white: 0.16))
                    .padding(.horizontal, 6).padding(.vertical, 2)
                    .background(Color(.sRGB, red: 0.91, green: 0.88, blue: 0.79), in: RoundedRectangle(cornerRadius: 2))
                    .rotationEffect(.degrees(-1.2))
                Spacer()
                Text(rack.stamp)
                    .font(.system(size: 9, weight: .heavy, design: .monospaced))
                    .foregroundStyle(rack.stampTier > 0 ? AchievementColors.tier(rack.stampTier) : AchievementColors.zero)
                    .padding(.horizontal, 5).padding(.vertical, 2)
                    .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(rack.stampTier > 0 ? AchievementColors.tier(rack.stampTier) : AchievementColors.zero, lineWidth: 1.2))
                    .rotationEffect(.degrees(rack.stampTier > 0 ? -4 : 0))
            }
            VStack(spacing: 4) {
                ForEach(Array(rack.units.enumerated()), id: \.offset) { i, u in
                    AchievementUnitRow(info: AchievementRoom.unitInfo(hub.state, u), selected: selected == first + i)
                        .contentShape(Rectangle())
                        .onTapGesture { if u != .blank { selected = first + i } }
                }
            }
            .padding(6)
            .background(Color.black.opacity(0.35), in: RoundedRectangle(cornerRadius: 6))
            Text(rack.hint ?? " ").font(.caption2).foregroundStyle(AchievementColors.roomSoft).lineLimit(1)
        }
    }
}

private struct AchievementUnitRow: View {
    let info: AchievementUnitInfo
    let selected: Bool

    var body: some View {
        Group {
            if info.unit == .blank {
                HStack(spacing: 3) {
                    ForEach(0..<14, id: \.self) { _ in
                        Capsule().fill(AchievementColors.well).frame(width: 7, height: 3)
                    }
                }
                .frame(maxWidth: .infinity, minHeight: 44)
                .background(AchievementColors.rackFace.opacity(0.6), in: RoundedRectangle(cornerRadius: 3))
            } else {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        Circle().fill(info.live ? Color.green : AchievementColors.zero).frame(width: 5, height: 5)
                        Text(info.title).font(.system(size: 12, weight: .semibold)).foregroundStyle(AchievementColors.roomInk).lineLimit(1)
                        Spacer(minLength: 4)
                        HStack(spacing: 3) {
                            ForEach(0..<max(info.of, 1), id: \.self) { k in
                                let lit = k < info.lit
                                Circle()
                                    .fill(lit ? AchievementColors.tier(info.ledTiers[min(k, info.ledTiers.count - 1)]) : AchievementColors.well)
                                    .frame(width: 6, height: 6)
                                    .shadow(color: lit ? AchievementColors.tier(info.ledTiers[min(k, info.ledTiers.count - 1)]).opacity(0.8) : .clear, radius: 2)
                            }
                        }
                    }
                    Text(info.sub).font(.system(size: 10)).foregroundStyle(AchievementColors.roomSoft).lineLimit(1)
                    GeometryReader { g in
                        ZStack(alignment: .leading) {
                            Capsule().fill(AchievementColors.well)
                            if let b = info.bar {
                                Capsule().fill(AchievementColors.tier(b.1)).frame(width: max(g.size.width * CGFloat(min(max(b.0, 0), 1)), 2))
                            }
                        }
                    }
                    .frame(height: 3)
                }
                .padding(.horizontal, 8).padding(.vertical, 6)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(AchievementColors.rackFace, in: RoundedRectangle(cornerRadius: 3))
                .overlay(RoundedRectangle(cornerRadius: 3).strokeBorder(selected ? Color.accentColor : Color.white.opacity(0.06), lineWidth: selected ? 1.5 : 1))
            }
        }
    }
}

/// The tray under the racks: the selected unit's medal, live, with what it is and what is next.
private struct AchievementTray: View {
    @ObservedObject var hub: AchievementHub
    let unit: AchievementUnit
    var open: (String) -> Void

    var body: some View {
        let s = hub.state
        Group {
            switch unit {
            case .ladder(let id):
                if let b = Achievements.badge(id) {
                    let t = AchievementLook.badgeTier(s, b)
                    HStack(alignment: .center, spacing: 16) {
                        if t > 0 {
                            MedalLive(spec: hub.spec(id, px: 0, live: true), pt: 150, onRub: { hub.polish(id) })
                        } else {
                            MedalStill(spec: hub.spec(id, tier: 1, px: 300), pt: 150, dim: true)
                        }
                        VStack(alignment: .leading, spacing: 6) {
                            Text(AchievementRoom.title(s, b)).font(.title3.weight(.semibold)).foregroundStyle(AchievementColors.roomInk)
                            Text(b.line).foregroundStyle(AchievementColors.roomSoft)
                            if let nn = AchievementRoom.nowNext(s, b) {
                                Text(nn).font(.system(size: 11, design: .monospaced)).foregroundStyle(AchievementColors.roomInk).lineLimit(2)
                            }
                            if t > 0 {
                                Text(AchievementLook.wearWords(s.wear(id, nowMs: Achievements.unixMs()))).font(.caption).foregroundStyle(AchievementColors.roomSoft)
                                HStack {
                                    Button("View large") { open(id) }
                                    Button("Polish") { hub.polish(id) }
                                }
                                .padding(.top, 2)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                }
            case .singles(let cat):
                AchievementSinglesTray(hub: hub, cat: cat, open: open)
            case .blank:
                EmptyView()
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.black.opacity(0.28), in: RoundedRectangle(cornerRadius: 8))
    }
}

private struct AchievementSinglesTray: View {
    @ObservedObject var hub: AchievementHub
    let cat: AchievementCategory
    var open: (String) -> Void

    var body: some View {
        let s = hub.state
        let all = Achievements.badges.filter { $0.category == cat }
        VStack(alignment: .leading, spacing: 8) {
            Text(AchievementLook.categoryName(cat)).font(.title3.weight(.semibold)).foregroundStyle(AchievementColors.roomInk)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 260), spacing: 12, alignment: .leading)], alignment: .leading, spacing: 8) {
                ForEach(all, id: \.id) { b in
                    let got = s.earned(b.id)
                    let hidden = cat == .secret && !got
                    HStack(spacing: 10) {
                        if hidden {
                            Text("?").font(.title2.weight(.bold)).foregroundStyle(AchievementColors.zero)
                                .frame(width: 44, height: 44)
                                .background(Circle().strokeBorder(AchievementColors.zero, style: StrokeStyle(lineWidth: 1.5, dash: [3, 3])))
                        } else {
                            MedalStill(spec: hub.spec(b.id, tier: AchievementLook.singleTier(cat), px: 88), pt: 44, dim: !got)
                        }
                        VStack(alignment: .leading, spacing: 2) {
                            Text(hidden ? "? ? ?" : b.name).font(.callout.weight(.medium)).foregroundStyle(AchievementColors.roomInk)
                            Text(hidden ? "Hidden until earned" : got ? "Earned \(AchievementLook.date(s.u[b.id] ?? 0, tzOffsetMin: Achievements.tzOffsetMin()))" : b.line)
                                .font(.caption).foregroundStyle(AchievementColors.roomSoft).lineLimit(2)
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                    .onTapGesture { if got { open(b.id) } }
                }
            }
        }
    }
}

// MARK: - badges

private struct AchievementBadgeGrid: View {
    @ObservedObject var hub: AchievementHub
    var open: (String) -> Void
    private static let cats: [AchievementCategory] = [.ladder, .start, .mastery, .accident, .secret]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Badges").font(.headline)
            ForEach(Self.cats, id: \.self) { cat in
                let list = Achievements.badges.filter { $0.category == cat }
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text(AchievementLook.categoryName(cat)).font(.subheadline.weight(.semibold))
                        Text("\(list.filter { AchievementLook.badgeTier(hub.state, $0) > 0 }.count) of \(list.count)")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 168), spacing: 10, alignment: .top)], alignment: .leading, spacing: 10) {
                        ForEach(list, id: \.id) { b in
                            AchievementTile(hub: hub, badge: b, open: open)
                        }
                    }
                }
            }
        }
        .padding(16)
        .achievementCard()
    }
}

private struct AchievementTile: View {
    @ObservedObject var hub: AchievementHub
    let badge: AchievementBadge
    var open: (String) -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let s = hub.state
        let t = AchievementLook.badgeTier(s, badge)
        let hidden = badge.category == .secret && t == 0
        VStack(spacing: 6) {
            if hidden {
                Text("?").font(.system(size: 30, weight: .bold)).foregroundStyle(.tertiary)
                    .frame(width: 72, height: 72)
                    .background(Circle().strokeBorder(Color.secondary.opacity(0.4), style: StrokeStyle(lineWidth: 1.5, dash: [3, 3])).padding(6))
            } else {
                MedalStill(spec: hub.spec(badge.id, tier: max(t, badge.isLadder ? 1 : AchievementLook.singleTier(badge.category)), px: 144), pt: 72, dim: t == 0)
            }
            Text(hidden ? "? ? ?" : badge.name).font(.callout.weight(.medium)).lineLimit(1)
            Group {
                if badge.isLadder {
                    if let g = Achievements.goalOf(s, badge.id) {
                        VStack(spacing: 3) {
                            ProgressView(value: Double(g.frac)).progressViewStyle(.linear).tint(AchievementColors.ink(g.tier, scheme))
                            Text("\(t > 0 ? Achievements.tierNames[Int(t) - 1] : "Not started") \u{00B7} \(Achievements.fmtAmount(g.left, g.unit)) to \(g.tierName)")
                                .font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                        }
                    } else {
                        Text("\(Achievements.tierNames[Int(max(t, 1)) - 1]) \u{00B7} top tier").font(.caption2).foregroundStyle(.secondary)
                    }
                } else {
                    Text(hidden ? "Hidden until earned" : t > 0 ? "Earned \(AchievementLook.date(s.u[badge.id] ?? 0, tzOffsetMin: Achievements.tzOffsetMin()))" : "+\(badge.xp) XP \u{00B7} not yet")
                        .font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .frame(height: 26, alignment: .top)
        }
        .padding(10)
        .frame(maxWidth: .infinity)
        .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
        .contentShape(Rectangle())
        .onTapGesture { if t > 0 { open(badge.id) } }
        .help(hidden ? "A secret" : badge.line)
    }
}

// MARK: - the inspector

private struct AchievementInspector: View {
    @ObservedObject var hub: AchievementHub
    let id: String
    let width: CGFloat
    let height: CGFloat
    var close: () -> Void
    var go: (String) -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let s = hub.state
        let order = AchievementRoom.earnedOrder(s)
        let i = order.firstIndex(of: id)
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Button { close() } label: { Label("Back to racks", systemImage: "chevron.left") }
                Spacer()
                if let i {
                    Text("\(i + 1) of \(order.count)").font(.callout.monospacedDigit()).foregroundStyle(.secondary)
                }
                Button { if let i, i > 0 { go(order[i - 1]) } } label: { Label("Previous", systemImage: "chevron.up") }
                    .disabled(i == nil || i == 0)
                Button { if let i, i + 1 < order.count { go(order[i + 1]) } } label: { Label("Next", systemImage: "chevron.down") }
                    .disabled(i == nil || i! + 1 >= order.count)
            }
            if let b = Achievements.badge(id) {
                if width >= 760 {
                    // side by side: the coin as large as the room allows, the facts in a 340 pt column
                    HStack(alignment: .center, spacing: 24) {
                        coin(b, max(min(width - 40 - 24 - 340, height - 100, 560), 240))
                        ViewThatFits(in: .vertical) {
                            facts(b)
                            ScrollView { facts(b) }
                        }
                        .frame(width: 340, alignment: .leading)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 16) {
                            coin(b, min(width - 60, 360)).frame(maxWidth: .infinity)
                            facts(b)
                        }
                    }
                }
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    }

    private func coin(_ b: AchievementBadge, _ pt: CGFloat) -> some View {
        MedalLive(spec: hub.spec(b.id, px: 0, live: true), pt: pt, onRub: { hub.polish(b.id) })
            .id(b.id)
    }

    @ViewBuilder
    private func facts(_ b: AchievementBadge) -> some View {
        let s = hub.state
        let t = AchievementLook.badgeTier(s, b)
        let w = s.wear(b.id, nowMs: Achievements.unixMs())
        VStack(alignment: .leading, spacing: 10) {
            Text(t > 0 ? Achievements.tierNames[Int(t) - 1].uppercased() : "NOT EARNED")
                .font(.caption.weight(.bold)).foregroundStyle(AchievementColors.ink(t, scheme))
            Text(b.name).font(.largeTitle.weight(.semibold))
            Text(b.line).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Divider()
            Fact(label: "Struck", value: AchievementLook.date(AchievementLook.struckDay(s, b, tier: t), tzOffsetMin: Achievements.tzOffsetMin()))
            if b.isLadder {
                Fact(label: "Now", value: Achievements.fmtAmount(Achievements.amountOf(s, b), b.unit))
                if let g = Achievements.goalOf(s, b.id) {
                    Fact(label: "Next", value: "\(g.tierName) at \(Achievements.fmtAmount(Double(g.to), g.unit)) (+\(g.xp) XP)")
                } else {
                    Fact(label: "Next", value: "Top tier reached")
                }
            } else {
                Fact(label: "XP", value: "+\(b.xp)")
            }
            if t < 7 {
                Fact(label: "Condition", value: "\(w.condition)%")
                Text(AchievementLook.wearWords(w)).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Button(w.clean ? "Spotless" : "Polish") { hub.polish(b.id) }.disabled(w.clean)
                    Text("Shine \(AchievementLook.grouped(s.sh))").font(.callout.monospacedDigit()).foregroundStyle(.secondary)
                }
            } else {
                Text("Emulsion never gathers dust.").font(.callout).foregroundStyle(.secondary)
            }
            Text("Drag to turn it, click to flip it over, pinch or scroll to zoom. Option-drag back and forth to rub the dust off.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }
}

// MARK: - shared

private extension View {
    func achievementCard() -> some View {
        background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color(nsColor: .separatorColor).opacity(0.6)))
    }
}
