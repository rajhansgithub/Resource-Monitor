import AppKit
import RMCore
import RMSensors
import SwiftUI

/// One card per screen: resolution, scale, refresh now against the best it offers, ProMotion, HDR
/// headroom, built-in or external and the link. Click a card for its details below.
struct DisplaysPage: View {
    @ObservedObject var store: DeviceStore
    @State private var selected: UInt32?

    var body: some View {
        let screens = store.screens
        VStack(alignment: .leading, spacing: 16) {
            if screens.isEmpty {
                if store.loaded.contains(.displays) {
                    DevEmpty(symbol: "display", title: "No screens found", detail: "macOS lists no active display.")
                } else {
                    DevLoading(text: "Reading displays…")
                }
            } else {
                let slow = screens.filter { below($0) }
                DevVerdict(symbol: slow.isEmpty ? "display" : "display.trianglebadge.exclamationmark",
                           tint: slow.isEmpty ? DevTone.good : DevTone.warn,
                           title: slow.isEmpty ? (screens.count == 1 ? "Your screen runs at its best rate" : "All \(screens.count) screens run at their best rate")
                                               : "\(slow[0].name) runs below its best refresh rate",
                           detail: slow.isEmpty ? nil : "Pick \(DevFmt.hz(slow[0].bestHz ?? 0)) in Displays settings for smoother motion.")
                DevGrid(minWidth: 320) {
                    ForEach(screens) { s in
                        screenCard(s, selected: s.id == current?.id)
                            .contentShape(Rectangle())
                            .onTapGesture { selected = s.id }
                    }
                }
                if let s = current {
                    DevSectionTitle(text: s.name)
                    DevGrid(minWidth: 280) {
                        ratesCard(s)
                        panelCard(s)
                        hdrCard(s)
                    }
                }
            }
        }
    }

    private var current: ScreenFacts? {
        store.screens.first { $0.id == selected } ?? store.screens.first
    }

    private func below(_ s: ScreenFacts) -> Bool {
        guard let now = s.currentHz, let best = s.bestHz else { return false }
        return best > now + 1.5
    }

    private func subtitle(_ s: ScreenFacts) -> String {
        var parts = [s.info.builtIn ? "Built-in" : "External"]
        if let t = s.info.transport { parts.append(t) }
        if s.info.main { parts.append("Main") }
        if s.info.mirrored { parts.append("Mirrored") }
        return parts.joined(separator: " · ")
    }

    private func screenCard(_ s: ScreenFacts, selected: Bool) -> some View {
        let m = s.info.current
        let slow = below(s)
        let tint: Color = slow ? DevTone.warn : DevTone.good
        let badge: String? = s.extras?.variable == true ? "ProMotion" : (s.hdr ? "HDR" : nil)
        return DeviceCard(title: s.name, subtitle: subtitle(s), symbol: s.info.builtIn ? "laptopcomputer" : "display", tint: .accentColor,
                          badge: badge, badgeTint: .purple, selected: selected) {
            DevScreenGlyph(width: m?.pixelWidth ?? 16, height: m?.pixelHeight ?? 10,
                           label: m.map { "\($0.pixelWidth) × \($0.pixelHeight)" } ?? "—", builtIn: s.info.builtIn, tint: .accentColor)
                .padding(.horizontal, 24)
            if let now = s.currentHz {
                let best = max(s.bestHz ?? now, now)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        Text("Refresh").font(.callout)
                        Spacer()
                        Text(best > now + 1.5 ? "\(DevFmt.hz(now)) of \(DevFmt.hz(best))" : DevFmt.hz(now))
                            .font(.callout.weight(.semibold)).monospacedDigit().foregroundStyle(slow ? DevTone.warn : .primary)
                    }
                    DevMeter(fraction: now / best, tint: tint)
                }
            } else {
                Fact(label: "Refresh", value: "Not reported")
            }
            if let m = m { Fact(label: "Looks like", value: "\(m.width) × \(m.height)") }
            if let e = s.extras { Fact(label: "Scale", value: e.scale >= 2 ? "Retina \(Int(e.scale))×" : "\(Int(e.scale))×") }
            Fact(label: "HDR", value: s.hdr ? String(format: "Up to %.0f× brightness", s.extras?.edrMax ?? 1) : "No (SDR)")
            if let d = DevFmt.diagonalInches(widthMM: s.info.widthMM, heightMM: s.info.heightMM) {
                Fact(label: "Size", value: DevFmt.inches(d))
            }
        }
    }

    private func ratesCard(_ s: ScreenFacts) -> some View {
        let now = s.currentHz ?? 0
        let rates = s.info.ratesHere.isEmpty ? (now > 0 ? [now] : []) : s.info.ratesHere
        let slow = below(s)
        return DeviceCard(title: "Refresh rates", subtitle: "At this resolution", symbol: "arrow.triangle.2.circlepath", tint: slow ? DevTone.warn : DevTone.good,
                          badge: slow ? "Below best" : "Best rate", badgeTint: slow ? DevTone.warn : DevTone.good) {
            if rates.isEmpty {
                Text("This screen does not list its refresh rates.").font(.callout).foregroundStyle(.secondary)
            } else {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 62), spacing: 6)], alignment: .leading, spacing: 6) {
                    ForEach(rates, id: \.self) { r in
                        let on = abs(r - now) < 0.05
                        Text(DevFmt.hz(r) + (r.rounded() != r ? "*" : ""))
                            .font(.callout.weight(on ? .semibold : .regular)).monospacedDigit()
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 5)
                            .foregroundStyle(on ? Color.white : Color.primary)
                            .background(on ? Color.accentColor : Color.secondary.opacity(0.12), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                    }
                }
            }
            if let e = s.extras, e.variable, e.maxInterval > 0, e.minInterval > 0 {
                Text("ProMotion: adjusts between \(Int((1 / e.maxInterval).rounded())) and \(Int((1 / e.minInterval).rounded())) Hz to what's on screen.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let any = s.info.bestHzAny, let here = s.bestHz, any > here + 1.5 {
                Text("Up to \(DevFmt.hz(any)) at a lower resolution.").font(.caption).foregroundStyle(.secondary)
            }
            if let panel = s.info.panelMaxHz, let here = s.bestHz, !s.info.builtIn, panel > here + 5 {
                Label("The screen can do \(DevFmt.hz(panel)); the cable or port carries \(DevFmt.hz(here)).", systemImage: "cable.connector")
                    .font(.caption).foregroundStyle(DevTone.warn)
            }
            if slow {
                Button("Open Displays settings") { devOpenSettings(.displays) }
            }
        }
    }

    private func panelCard(_ s: ScreenFacts) -> some View {
        DeviceCard(title: "Panel", subtitle: s.info.builtIn ? "Built-in" : (s.info.transport ?? "External"), symbol: "rectangle.on.rectangle", tint: .indigo) {
            if let w = s.info.nativeWidth, let h = s.info.nativeHeight { Fact(label: "Native pixels", value: "\(w) × \(h)") }
            if let d = DevFmt.diagonalInches(widthMM: s.info.widthMM, heightMM: s.info.heightMM) {
                Fact(label: "Size", value: DevFmt.inches(d))
                if let w = s.info.nativeWidth, s.info.widthMM > 0 {
                    Fact(label: "Sharpness", value: "\(Int((Double(w) / (s.info.widthMM / 25.4)).rounded())) pixels per inch")
                }
            }
            if let c = s.extras?.colorSpace { Fact(label: "Colour profile", value: c) }
            if s.info.rotation != 0 { Fact(label: "Rotation", value: "\(Int(s.info.rotation))°") }
            Fact(label: "Main display", value: s.info.main ? "Yes" : "No")
            if s.info.mirrored { Fact(label: "Mirroring", value: "On") }
        }
    }

    private func hdrCard(_ s: ScreenFacts) -> some View {
        let e = s.extras
        return DeviceCard(title: "Brightness headroom", subtitle: s.hdr ? "HDR / EDR" : "Standard range", symbol: "sun.max.fill",
                          tint: s.hdr ? .orange : .secondary, badge: s.hdr ? "HDR" : "SDR", badgeTint: s.hdr ? .orange : .secondary) {
            if let e = e, s.hdr {
                DevBigValue(value: String(format: "%.1f", e.edrNow), unit: "×", caption: "headroom now, of up to \(String(format: "%.0f", e.edrMax))×")
                DevMeter(fraction: e.edrMax > 1 ? (e.edrNow - 1) / (e.edrMax - 1) : 0, tint: .orange)
                Text("HDR highlights can be this much brighter than white. Headroom shrinks as you turn brightness up.")
                    .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                if e.edrReference > 1 { Fact(label: "Reference mode", value: String(format: "%.0f×", e.edrReference)) }
            } else {
                Text("This screen shows standard dynamic range: HDR video plays, without extra-bright highlights.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
