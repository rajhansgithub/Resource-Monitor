import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Full speed: one plain-language check per part that can hold this Mac back. Green when fine, grey
/// "Unknown" when the Mac does not say (never red for missing data), each with "Does it matter?" and
/// what to do.
struct SpeedPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore
    @ObservedObject var nav: Navigation

    var body: some View {
        let checks = store.checks
        VStack(alignment: .leading, spacing: 16) {
            header(checks)
            if checks.isEmpty {
                DevLoading(text: "Checking displays, drives, network and power…")
            } else {
                DevGrid(minWidth: 280) {
                    ForEach(checks) { c in card(c) }
                }
                legend
            }
        }
    }

    private func header(_ checks: [SpeedCheck]) -> some View {
        let slow = checks.contains { $0.state == .slow }
        let allUnknown = !checks.isEmpty && checks.allSatisfy { $0.state == .unknown }
        let tint: Color = slow ? DevTone.warn : (allUnknown || checks.isEmpty ? DevTone.muted : DevTone.good)
        let fine = checks.filter { $0.state == .fine || $0.state == .info }.count
        let detail: String? = checks.isEmpty ? nil : "\(fine) of \(checks.count) checks at full speed"
        return HStack(alignment: .center) {
            DevVerdict(symbol: slow ? "speedometer" : (allUnknown ? "questionmark.circle" : "checkmark.seal.fill"), tint: tint,
                       title: SpeedChecks.summary(checks), detail: detail)
            VStack(alignment: .trailing, spacing: 4) {
                Button {
                    store.refresh(.speed)
                    store.rebuildChecks()
                } label: {
                    Label("Check again", systemImage: "arrow.clockwise")
                }
                if let at = store.checkedAt {
                    Text("Checked \(devClock(at))").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }

    private func symbol(_ k: CheckKind) -> String {
        switch k {
        case .display: return "display"
        case .usb: return "externaldrive.fill"
        case .ethernet: return "cable.connector"
        case .wifi: return "wifi"
        case .lowPower: return "tortoise.fill"
        case .charger: return "powerplug.fill"
        case .battery: return "battery.75"
        case .thermal: return "thermometer.medium"
        case .memory: return "memorychip"
        case .disk: return "internaldrive.fill"
        }
    }

    private func page(_ k: CheckKind) -> Page? {
        switch k {
        case .display: return .displays
        case .usb, .disk: return .drives
        case .ethernet, .wifi: return .network
        case .lowPower, .charger, .battery: return store.hasPowerPage || store.demo ? .power : nil
        case .thermal: return .chip
        case .memory: return .memory
        }
    }

    private func card(_ c: SpeedCheck) -> some View {
        let tint = DevTone.of(c.state)
        return DeviceCard(title: c.title, subtitle: nil, symbol: symbol(c.kind), tint: tint, badge: c.state.word, badgeTint: tint) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: DevTone.symbol(c.state)).foregroundStyle(tint)
                Text(c.headline).font(.callout.weight(.semibold)).fixedSize(horizontal: false, vertical: true)
            }
            if let f = c.fraction {
                VStack(alignment: .leading, spacing: 3) {
                    DevMeter(fraction: f, tint: tint)
                    HStack {
                        Text(c.now.map { "Now \($0)" } ?? "").font(.caption).monospacedDigit()
                        Spacer()
                        if let b = c.best { Text("Best \(b)").font(.caption).monospacedDigit().foregroundStyle(.secondary) }
                    }
                }
            }
            VStack(alignment: .leading, spacing: 2) {
                Text("Does it matter?").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                Text(c.matters).font(.callout).fixedSize(horizontal: false, vertical: true)
            }
            if let fix = c.fix {
                Label(fix, systemImage: "wrench.and.screwdriver").font(.callout).foregroundStyle(DevTone.warn)
                    .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            HStack {
                if let s = c.settings, c.state == .slow {
                    Button(s.label) { devOpenSettings(s) }
                }
                Spacer()
                if let p = page(c.kind) {
                    Button {
                        nav.page = p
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

    private var legend: some View {
        HStack(spacing: 16) {
            ForEach([CheckState.fine, .info, .slow, .unknown], id: \.self) { s in
                HStack(spacing: 4) {
                    Image(systemName: DevTone.symbol(s)).foregroundStyle(DevTone.of(s))
                    Text(legendWord(s))
                }
            }
            Spacer()
        }
        .font(.caption)
        .foregroundStyle(.secondary)
    }

    private func legendWord(_ s: CheckState) -> String {
        switch s {
        case .fine: return "Full speed"
        case .info: return "OK, could be faster"
        case .slow: return "Holds this Mac back"
        case .unknown: return "macOS doesn't say"
        }
    }
}
