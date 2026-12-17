import AppKit
import RMCore
import RMSensors
import SwiftUI

// Settings › Modules: the cartridge rack (the Windows app's Settings › Modules, drawn natively).
//
// * Rack: a raised panel of slots, one cartridge per built-in and per slotted-in add-on, then two empty
//   slots. As many a row as fit at 136 pt or more, stretched to the row (`ModuleRack`). A cartridge slid
//   down into its slot is on; lifted up out of it (the slot's contacts show) it is off. Its LED says the
//   rest: lit (on), amber (waiting on you), blinking (asks now), red (did not start), dark (off).
// * Shelf: add-ons not in the rack, each with "Slot in": it drops into the rack, switched on.
// * Nameplate: the selected cartridge: big glyph, what it shows now, its switch, "Hold to pull out" for an
//   add-on, the permission or password prompt it needs, and what it reads, needs and costs.
//
// Cost: nothing runs while the page is idle. Slide, drop and lift are springs (none with Reduce Motion);
// an LED blinks only while something asks for an answer.

/// Rack sizes, points.
enum RackMetrics {
    static let minWidth: CGFloat = 136
    static let gap: CGFloat = 10
    static let cellHeight: CGFloat = 200
    static let cartridgeHeight: CGFloat = 172
    /// Cartridge top in its slot: slid in, lifted out.
    static let seatedY: CGFloat = 24
    static let raisedY: CGFloat = 2
}

/// Colours of the rack, light and dark.
enum RackColors {
    static func rack(_ s: ColorScheme) -> Color { s == .dark ? Color.white.opacity(0.045) : Color.black.opacity(0.035) }
    static func well(_ s: ColorScheme) -> Color { s == .dark ? Color.black.opacity(0.42) : Color.black.opacity(0.09) }
    static func wellEdge(_ s: ColorScheme) -> Color { s == .dark ? Color.black.opacity(0.6) : Color.black.opacity(0.12) }
    static func card(_ s: ColorScheme) -> Color { s == .dark ? Color(white: 0.235) : Color(white: 0.995) }
    static func lip(_ s: ColorScheme) -> Color { s == .dark ? Color.black.opacity(0.55) : Color.black.opacity(0.16) }
    static func contact(_ s: ColorScheme) -> Color {
        s == .dark ? Color(red: 0.66, green: 0.53, blue: 0.27) : Color(red: 0.83, green: 0.69, blue: 0.36)
    }
    static func raised(_ s: ColorScheme) -> Color { s == .dark ? Color.white.opacity(0.05) : Color.black.opacity(0.035) }
    static var border: Color { Color(nsColor: .separatorColor).opacity(0.8) }
}

struct ModulesPage: View {
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    @ObservedObject var store: ModuleStore
    @ObservedObject var devices: DeviceStore
    @State private var picked: ModuleID?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    init(model: Model, nav: Navigation, selected: ModuleID? = nil) {
        self.model = model
        self.nav = nav
        store = ModuleStore.shared
        devices = DeviceStore.shared
        _picked = State(initialValue: selected)
    }

    var body: some View {
        let inputs = store.inputs(model.settings, admin: devices.metricsState)
        let rack = Modules.all.map(\.id).filter { inputs.fitted.contains($0) }
        let shelf = Modules.all.map(\.id).filter { !inputs.fitted.contains($0) }
        let selected = picked ?? ModulesPage.firstAsking(rack, inputs) ?? .bluetooth
        let state = Modules.state(selected, inputs)
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Text("Slide a cartridge in to switch it on, lift it out to switch it off. Add-ons wait on the shelf until you slot them in; nothing downloads.")
                    .font(.callout).foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                RackPanel(rack: rack, inputs: inputs, selected: selected, select: select, toggle: toggle)
                ShelfPanel(shelf: shelf, selected: selected, select: select, slotIn: slotIn)
                Nameplate(id: selected, state: state, live: state == .on || state.led == .lit ? store.live(selected, model: model) : nil,
                          liveUntil: ModulesPage.until(state),
                          toggle: { toggle(selected) }, slotIn: { slotIn(selected) }, pullOut: { pullOut(selected) },
                          act: { act(selected, $0) })
                    .id(selected)
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
    }

    /// The first cartridge that asks for an answer (shown first when nothing is picked yet).
    static func firstAsking(_ rack: [ModuleID], _ inputs: ModuleInputs) -> ModuleID? {
        rack.first { Modules.state($0, inputs).led == .blink }
    }

    static func until(_ st: ModuleState) -> String? {
        if case .live(let u) = st { return "Live until \(devClock(u)). Nothing stays installed." }
        return nil
    }

    private var spring: Animation? { reduceMotion ? nil : .spring(response: 0.45, dampingFraction: 0.62) }

    private func select(_ id: ModuleID) { picked = id }

    private func toggle(_ id: ModuleID) {
        picked = id
        let on = !model.settings.moduleOn(id)
        withAnimation(spring) { model.settings.setModule(id, on: on) }
    }

    private func slotIn(_ id: ModuleID) {
        picked = id
        withAnimation(spring) { model.settings.fitModule(id) }
    }

    private func pullOut(_ id: ModuleID) {
        withAnimation(spring) { model.settings.pullModule(id) }
    }

    private func act(_ id: ModuleID, _ a: ModulePrompt.Action) {
        switch a {
        case .allowBluetooth: store.allowBluetooth()
        case .openPrivacy:
            if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth") { NSWorkspace.shared.open(u) }
        case .runAdmin: devices.startMetrics()
        case .later: store.later.insert(id)
        }
    }
}

// MARK: - rack

/// "RACK · 8 CARTRIDGES".
private struct RackLabel: View {
    let text: String
    var body: some View {
        Text(text.uppercased())
            .font(.system(size: 10.5, weight: .semibold))
            .tracking(0.6)
            .foregroundStyle(.secondary)
    }
}

private struct RackPanel: View {
    let rack: [ModuleID]
    let inputs: ModuleInputs
    let selected: ModuleID
    let select: (ModuleID) -> Void
    let toggle: (ModuleID) -> Void
    @Environment(\.colorScheme) private var scheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        VStack(alignment: .leading, spacing: 12) {
            RackLabel(text: "Rack \u{00B7} \(rack.count) cartridge\(rack.count == 1 ? "" : "s")")
            RackGrid(minWidth: RackMetrics.minWidth, gap: RackMetrics.gap, cellHeight: RackMetrics.cellHeight) {
                ForEach(rack) { id in
                    CartridgeSlot(id: id, state: Modules.state(id, inputs), selected: id == selected,
                                  select: { select(id) }, toggle: { toggle(id) })
                        .transition(dropIn)
                }
                ForEach(0..<Modules.emptySlots, id: \.self) { _ in
                    EmptySlot()
                }
            }
        }
        .padding(14)
        .background(RackColors.rack(scheme), in: shape)
        .overlay(shape.strokeBorder(RackColors.border))
    }

    /// Slotted in: drops into place from above. Pulled out: lifts away.
    private var dropIn: AnyTransition {
        if reduceMotion { return .opacity }
        return .asymmetric(insertion: .offset(y: -44).combined(with: .opacity), removal: .offset(y: -44).combined(with: .opacity))
    }
}

/// Cells of `ModuleRack.cells`: every cell the same height, the last column flush right.
struct RackGrid: Layout {
    var minWidth: CGFloat
    var gap: CGFloat
    var cellHeight: CGFloat

    private func width(_ proposal: ProposedViewSize) -> CGFloat {
        guard let w = proposal.width, w.isFinite, w > 0 else { return minWidth * 4 + gap * 3 }
        return w
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = width(proposal)
        let r = ModuleRack.cells(count: subviews.count, width: Double(w), min: Double(minWidth), gap: Double(gap), height: Double(cellHeight))
        return CGSize(width: w, height: CGFloat(r.height))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let r = ModuleRack.cells(count: subviews.count, width: Double(bounds.width), min: Double(minWidth), gap: Double(gap), height: Double(cellHeight))
        for (i, c) in r.cells.enumerated() where i < subviews.count {
            subviews[i].place(at: CGPoint(x: bounds.minX + CGFloat(c.x), y: bounds.minY + CGFloat(c.y)), anchor: .topLeading,
                              proposal: ProposedViewSize(width: CGFloat(c.w), height: cellHeight))
        }
    }
}

/// One slot of the rack with its cartridge, slid in (on) or lifted out (off).
private struct CartridgeSlot: View {
    let id: ModuleID
    let state: ModuleState
    let selected: Bool
    let select: () -> Void
    let toggle: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        let seated = state.seated
        let m = Modules.info(id)
        ZStack(alignment: .top) {
            SlotWell()
            Cartridge(id: id, state: state, selected: selected, toggle: toggle)
                .frame(height: RackMetrics.cartridgeHeight)
                .padding(.horizontal, 4)
                .offset(y: seated ? RackMetrics.seatedY : RackMetrics.raisedY)
                .shadow(color: Color.black.opacity(seated ? 0.06 : 0.16), radius: seated ? 1 : 4, y: seated ? 0.5 : 3)
                .animation(reduceMotion ? nil : .spring(response: 0.42, dampingFraction: 0.6), value: seated)
        }
        .frame(height: RackMetrics.cellHeight)
        .contentShape(Rectangle())
        .simultaneousGesture(TapGesture().onEnded { select() })
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(m.name), \(m.kind == .builtIn ? "built in" : "add-on")")
        .accessibilityValue(state.line)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { select() }
        .accessibilityAction(named: seated ? "Lift out (switch off)" : "Slide in (switch on)") { toggle() }
    }
}

/// The recess a cartridge sits in, with the contacts at its bottom (seen when the cartridge is lifted out).
private struct SlotWell: View {
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        ZStack(alignment: .bottom) {
            shape.fill(RackColors.well(scheme))
            shape.strokeBorder(RackColors.wellEdge(scheme), lineWidth: 1)
            HStack(spacing: 4) {
                ForEach(0..<9, id: \.self) { _ in
                    RoundedRectangle(cornerRadius: 1.2, style: .continuous)
                        .fill(RackColors.contact(scheme))
                        .frame(width: 5, height: 10)
                }
            }
            .padding(.bottom, 7)
        }
    }
}

/// An empty slot: a dashed outline.
private struct EmptySlot: View {
    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        ZStack {
            shape.strokeBorder(Color.secondary.opacity(0.45), style: StrokeStyle(lineWidth: 1.2, dash: [6, 4]))
            Text("Empty slot").font(.callout).foregroundStyle(.secondary)
        }
        .frame(height: RackMetrics.cellHeight)
        .accessibilityElement(children: .combine)
    }
}

/// The cartridge: LED, kind chip, glyph, name, state line and its switch, on a body with a lip.
private struct Cartridge: View {
    let id: ModuleID
    let state: ModuleState
    let selected: Bool
    let toggle: () -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let m = Modules.info(id)
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        VStack(spacing: 0) {
            HStack(alignment: .center, spacing: 4) {
                ModuleLEDView(led: state.led).id(state.led)
                Spacer(minLength: 2)
                KindChip(kind: m.kind)
            }
            .padding(.horizontal, 7)
            .padding(.top, 6)
            ModuleGlyph(id: id, on: state.seated)
                .frame(width: 48, height: 48)
                .padding(.top, 2)
            Text(m.name)
                .font(.system(size: 12.5, weight: .semibold))
                .multilineTextAlignment(.center)
                .lineLimit(2)
                .frame(height: 32)
                .padding(.horizontal, 8)
                .padding(.top, 5)
            Text(state.line)
                .font(.caption)
                .foregroundStyle(lineColor)
                .lineLimit(1)
                .minimumScaleFactor(0.85)
                .padding(.horizontal, 6)
            Spacer(minLength: 2)
            Toggle("", isOn: Binding(get: { state.seated }, set: { _ in toggle() }))
                .toggleStyle(.switch)
                .labelsHidden()
                .controlSize(.small)
                .padding(.bottom, 11)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background {
            ZStack(alignment: .top) {
                shape.fill(RackColors.lip(scheme))
                shape.fill(RackColors.card(scheme)).padding(.bottom, 3)
            }
        }
        .overlay(shape.strokeBorder(selected ? Color.accentColor : RackColors.border, lineWidth: selected ? 2 : 1))
    }

    private var lineColor: Color {
        switch state.led {
        case .crit: return .red
        case .blink, .amber: return .orange
        default: return .secondary
        }
    }
}

private struct KindChip: View {
    let kind: ModuleKind
    var body: some View {
        Text(kind == .builtIn ? "BUILT IN" : "ADD-ON")
            .font(.system(size: 8.5, weight: .semibold))
            .tracking(0.4)
            .foregroundStyle(kind == .addOn ? Color.primary : Color.secondary)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .overlay(Capsule().strokeBorder(Color.secondary.opacity(0.45)))
    }
}

/// A cartridge's status light.
struct ModuleLEDView: View {
    let led: ModuleLED
    /// Snapshots draw the light steady.
    static var still = false
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var dim = false

    var body: some View {
        let c = ModuleLEDView.color(led)
        ZStack {
            if led == .lit {
                Circle().fill(c.opacity(0.32)).frame(width: 16, height: 16).blur(radius: 2.5)
            }
            Circle().fill(c).frame(width: 8, height: 8)
            if led != .dark {
                Circle().fill(Color.white.opacity(0.55)).frame(width: 3, height: 3).offset(x: -1.2, y: -1.2)
            }
        }
        .frame(width: 16, height: 16)
        .opacity(led == .blink && dim ? 0.25 : 1)
        .onAppear {
            guard led == .blink, !reduceMotion, !ModuleLEDView.still else { return }
            withAnimation(.easeInOut(duration: 0.55).repeatForever(autoreverses: true)) { dim = true }
        }
        .accessibilityHidden(true)
    }

    static func color(_ l: ModuleLED) -> Color {
        switch l {
        case .lit: return .accentColor
        case .blink, .amber: return .orange
        case .crit: return .red
        case .dark: return Color.primary.opacity(0.18)
        }
    }
}

// MARK: - shelf

private struct ShelfPanel: View {
    let shelf: [ModuleID]
    let selected: ModuleID
    let select: (ModuleID) -> Void
    let slotIn: (ModuleID) -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            RackLabel(text: shelf.isEmpty ? "Shelf is empty \u{00B7} every add-on is in the rack" : "Shelf \u{00B7} add-ons to slot in")
            ForEach(shelf) { id in
                ShelfRow(id: id, selected: id == selected, select: { select(id) }, slotIn: { slotIn(id) })
                    .transition(reduceMotion ? .opacity : .move(edge: .leading).combined(with: .opacity))
            }
        }
    }
}

private struct ShelfRow: View {
    let id: ModuleID
    let selected: Bool
    let select: () -> Void
    let slotIn: () -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let m = Modules.info(id)
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        HStack(spacing: 12) {
            ModuleGlyph(id: id, on: false)
                .frame(width: 40, height: 40)
            VStack(alignment: .leading, spacing: 2) {
                Text(m.name).font(.headline)
                Text(m.blurb).font(.callout).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 8)
            Button("Slot in", action: slotIn)
                .buttonStyle(.borderedProminent)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(RackColors.card(scheme), in: shape)
        .overlay(shape.strokeBorder(selected ? Color.accentColor : RackColors.border, lineWidth: selected ? 2 : 1))
        .contentShape(shape)
        .simultaneousGesture(TapGesture().onEnded { select() })
    }
}

// MARK: - nameplate

private struct Nameplate: View {
    let id: ModuleID
    let state: ModuleState
    let live: String?
    let liveUntil: String?
    let toggle: () -> Void
    let slotIn: () -> Void
    let pullOut: () -> Void
    let act: (ModulePrompt.Action) -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        ViewThatFits(in: .horizontal) {
            HStack(alignment: .top, spacing: 22) {
                left.frame(width: 240, alignment: .topLeading)
                right.frame(minWidth: 400, idealWidth: 440, maxWidth: .infinity, alignment: .topLeading)
            }
            VStack(alignment: .leading, spacing: 18) {
                left
                right
            }
        }
        .padding(18)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(RackColors.card(scheme), in: shape)
        .overlay(shape.strokeBorder(RackColors.border))
    }

    private var left: some View {
        let m = Modules.info(id)
        let r = Modules.reading(id, state)
        return VStack(alignment: .leading, spacing: 8) {
            ModuleGlyph(id: id, on: state.seated)
                .frame(width: 96, height: 96)
            Text(m.name).font(.title3.weight(.semibold))
            Text(r.big)
                .font(.system(size: 30, weight: .light))
                .foregroundStyle(bigColor)
            Text(r.sub)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            if let l = liveUntil ?? live {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Circle().fill(Color.accentColor).frame(width: 6, height: 6)
                    Text(l).font(.callout).fixedSize(horizontal: false, vertical: true)
                }
            }
            controls.padding(.top, 4)
        }
    }

    @ViewBuilder private var controls: some View {
        if state == .shelf {
            Button("Slot in", action: slotIn)
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
        } else {
            HStack(spacing: 12) {
                Toggle(state.seated ? "Slid in" : "Lifted out", isOn: Binding(get: { state.seated }, set: { _ in toggle() }))
                    .toggleStyle(.switch)
                if Modules.info(id).kind == .addOn {
                    HoldToPullOut(action: pullOut)
                }
            }
        }
    }

    private var bigColor: Color {
        switch state.led {
        case .crit: return .red
        case .blink, .amber: return .orange
        case .dark: return .secondary
        case .lit: return .primary
        }
    }

    private var right: some View {
        let m = Modules.info(id)
        return VStack(alignment: .leading, spacing: 12) {
            if let p = Modules.prompt(id, state) {
                PromptBox(prompt: p, symbol: id == .admin ? "lock.fill" : "hand.raised.fill", act: act)
            }
            FactTiles(facts: Modules.facts(id))
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .top, spacing: 12) {
                    InfoBox(title: "What it reads", text: m.reads).frame(minWidth: 200, idealWidth: 214, maxWidth: .infinity, maxHeight: .infinity)
                    InfoBox(title: "What it costs", text: m.cost).frame(minWidth: 200, idealWidth: 214, maxWidth: .infinity, maxHeight: .infinity)
                }
                .fixedSize(horizontal: false, vertical: true)
                VStack(alignment: .leading, spacing: 12) {
                    InfoBox(title: "What it reads", text: m.reads)
                    InfoBox(title: "What it costs", text: m.cost)
                }
            }
        }
    }
}

/// Type / Needs / Runs / Shows on.
private struct FactTiles: View {
    let facts: [(key: String, value: String)]
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 118), spacing: 6)], alignment: .leading, spacing: 6) {
            ForEach(facts.indices, id: \.self) { i in
                let f = facts[i]
                VStack(alignment: .leading, spacing: 2) {
                    Text(f.key.uppercased())
                        .font(.system(size: 9.5, weight: .semibold))
                        .tracking(0.4)
                        .foregroundStyle(.secondary)
                    Text(f.value)
                        .font(.callout.weight(.semibold))
                        .lineLimit(2)
                        .minimumScaleFactor(0.85)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RackColors.raised(scheme), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
        }
    }
}

private struct InfoBox: View {
    let title: String
    let text: String
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(.headline)
            Text(text)
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(12)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(RackColors.raised(scheme), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }
}

/// A permission or password prompt, inline.
private struct PromptBox: View {
    let prompt: ModulePrompt
    let symbol: String
    let act: (ModulePrompt.Action) -> Void

    var body: some View {
        let tint = PromptBox.tint(prompt.tone)
        let shape = RoundedRectangle(cornerRadius: 10, style: .continuous)
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: prompt.tone == .bad ? "exclamationmark.octagon.fill" : symbol)
                .font(.system(size: 18, weight: .medium))
                .foregroundStyle(tint)
                .frame(width: 22)
            VStack(alignment: .leading, spacing: 6) {
                Text(prompt.title).font(.headline)
                Text(prompt.text)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if !prompt.buttons.isEmpty {
                    HStack(spacing: 8) {
                        ForEach(prompt.buttons, id: \.label) { b in
                            if b.accent {
                                Button(b.label) { act(b.action) }.buttonStyle(.borderedProminent)
                            } else {
                                Button(b.label) { act(b.action) }.buttonStyle(.bordered)
                            }
                        }
                    }
                    .padding(.top, 2)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(14)
        .background(tint.opacity(0.09), in: shape)
        .overlay(shape.strokeBorder(tint.opacity(0.45)))
    }

    static func tint(_ t: ModulePrompt.Tone) -> Color {
        switch t {
        case .info: return .accentColor
        case .warn: return .orange
        case .bad: return .red
        }
    }
}

/// "Hold to pull out": press and hold 0.8 s (it fills as you hold) to put an add-on back on the shelf.
private struct HoldToPullOut: View {
    let action: () -> Void
    @State private var progress: CGFloat = 0

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 6, style: .continuous)
        Text("Hold to pull out")
            .font(.callout.weight(.medium))
            .foregroundStyle(Color.red)
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .background(alignment: .leading) {
                GeometryReader { g in
                    Rectangle().fill(Color.red.opacity(0.22)).frame(width: g.size.width * progress)
                }
            }
            .background(Color.red.opacity(0.07))
            .clipShape(shape)
            .overlay(shape.strokeBorder(Color.red.opacity(0.55)))
            .contentShape(shape)
            .onLongPressGesture(minimumDuration: 0.8, maximumDistance: 40) {
                progress = 0
                action()
            } onPressingChanged: { pressing in
                if pressing {
                    withAnimation(.linear(duration: 0.8)) { progress = 1 }
                } else {
                    withAnimation(.easeOut(duration: 0.15)) { progress = 0 }
                }
            }
            .help("Hold for a moment to put this add-on back on the shelf.")
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Pull out")
            .accessibilityHint("Puts this add-on back on the shelf.")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { action() }
    }
}

// MARK: - a page whose module is lifted out

/// Shown in place of a page whose module is switched off (God's Eye View, Bluetooth).
struct ModuleOffPage: View {
    let id: ModuleID
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation

    var body: some View {
        let m = Modules.info(id)
        VStack(spacing: 12) {
            ModuleGlyph(id: id, on: false).frame(width: 84, height: 84)
            Text("\(m.name) is lifted out").font(.title3.weight(.semibold))
            Text("It reads nothing while it is out of its slot. Slide it in here, or in Settings \u{203A} Modules.")
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .frame(maxWidth: 420)
            HStack(spacing: 10) {
                Button("Slide It In") { model.settings.setModule(id, on: true) }
                    .buttonStyle(.borderedProminent)
                Button("Open Modules") { nav.page = .modules }
            }
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
