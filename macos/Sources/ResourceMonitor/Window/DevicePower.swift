import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Battery & power: charge, health and cycles, what the Mac draws now, the charger against the one
/// Apple ships, Low Power Mode and paused charging, and the admin-only chip power reading.
struct PowerPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if let p = store.power, p.hasBattery || p.adapter != nil {
                DevVerdict(symbol: verdictSymbol(p), tint: verdictTint(p), title: verdictTitle(p), detail: verdictDetail(p))
                DevGrid(minWidth: 280) {
                    if p.hasBattery {
                        chargeCard(p)
                        healthCard(p)
                    }
                    flowCard(p)
                    chargerCard(p)
                }
                DevGrid(minWidth: 520, maxColumns: 1) {
                    modesCard(p)
                    if model.settings.moduleOn(.admin) { MetricsCard(store: store) }
                }
            } else if store.loaded.contains(.power) {
                DevEmpty(symbol: "powerplug", title: "No battery", detail: "This Mac runs from the wall and shares no charger details.")
                if model.settings.moduleOn(.admin) {
                    DevGrid(minWidth: 520, maxColumns: 1) {
                        MetricsCard(store: store)
                    }
                }
            } else {
                DevLoading(text: "Reading battery…")
            }
        }
    }

    private var typicalWatts: Int? {
        ChargerGuide.typicalWatts(product: store.chip?.productName ?? model.machine.model, chip: model.machine.cpuName)
    }

    // MARK: verdict

    private func batterySymbol(_ p: PowerSupplyInfo) -> String {
        if p.charging { return "battery.100.bolt" }
        let pct = p.percent ?? 100
        switch pct {
        case ..<13: return "battery.0"
        case ..<38: return "battery.25"
        case ..<63: return "battery.50"
        case ..<88: return "battery.75"
        default: return "battery.100"
        }
    }

    private func chargeTint(_ p: PowerSupplyInfo) -> Color {
        if p.charging || p.onAC { return DevTone.good }
        return DevTone.level(Double(p.percent ?? 100) / 100)
    }

    private func verdictSymbol(_ p: PowerSupplyInfo) -> String {
        p.hasBattery ? batterySymbol(p) : "powerplug.fill"
    }

    private func verdictTint(_ p: PowerSupplyInfo) -> Color {
        p.hasBattery ? chargeTint(p) : DevTone.good
    }

    private func verdictTitle(_ p: PowerSupplyInfo) -> String {
        guard p.hasBattery else { return p.adapter?.name ?? "Powered by an adapter" }
        let pct = p.percent.map { " · \($0)%" } ?? ""
        if p.charging { return "Charging" + pct }
        if p.onAC {
            if p.chargingOnHold == true { return "Plugged in, charging paused" + pct }
            if p.fullyCharged || (p.percent ?? 0) >= 100 { return "Fully charged" }
            return "Plugged in, not charging" + pct
        }
        return "On battery" + pct
    }

    private func verdictDetail(_ p: PowerSupplyInfo) -> String? {
        guard p.hasBattery else { return p.adapter?.watts.map { "\($0) W" } }
        if p.charging, let m = p.minutesToFull, m > 0 { return "Full in about \(DevFmt.minutes(m))" }
        if p.onAC, p.chargingOnHold == true { return "macOS holds the charge to protect the battery." }
        if !p.onAC, let m = p.minutesToEmpty, m > 0 { return "About \(DevFmt.minutes(m)) left" }
        return nil
    }

    // MARK: cards

    private func chargeCard(_ p: PowerSupplyInfo) -> some View {
        let pct = p.percent ?? 0
        let tint = chargeTint(p)
        let state = p.charging ? "Charging" : (p.onAC ? "Plugged in" : "On battery")
        return DeviceCard(title: "Charge", subtitle: state, symbol: batterySymbol(p), tint: tint,
                          badge: p.charging ? "Charging" : nil, badgeTint: DevTone.good) {
            HStack(alignment: .center, spacing: 16) {
                Ring(fraction: Double(pct) / 100, color: tint, value: "\(pct)", size: 84)
                VStack(alignment: .leading, spacing: 6) {
                    if p.charging, let m = p.minutesToFull, m > 0 { Fact(label: "Full in", value: DevFmt.minutes(m)) }
                    if !p.onAC, let m = p.minutesToEmpty, m > 0 { Fact(label: "Time left", value: DevFmt.minutes(m)) }
                    if let t = p.temperatureC { Fact(label: "Temperature", value: Fmt.temperature(t)) }
                    if let v = p.volts { Fact(label: "Voltage", value: String(format: "%.2f V", v)) }
                }
            }
        }
    }

    private func healthTint(_ h: Double?, _ condition: String?) -> Color {
        if condition == "Service recommended" { return DevTone.warn }
        guard let h = h else { return DevTone.muted }
        return h >= 80 ? DevTone.good : DevTone.warn
    }

    private func healthCard(_ p: PowerSupplyInfo) -> some View {
        let condition = BatteryWords.condition(health: p.healthWord, condition: p.condition, maxCapacity: p.health)
        let tint = healthTint(p.health, condition)
        return DeviceCard(title: "Health", subtitle: "Capacity against new", symbol: "heart.fill", tint: tint,
                          badge: condition, badgeTint: tint) {
            HStack(alignment: .center, spacing: 16) {
                if let h = p.health {
                    Ring(fraction: h / 100, color: tint, value: "\(Int(h.rounded()))", size: 84)
                }
                VStack(alignment: .leading, spacing: 8) {
                    if let c = p.cycleCount {
                        let design = p.designCycles ?? 1000
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text("Cycles").font(.callout).foregroundStyle(.secondary)
                                Spacer()
                                Text("\(c) of \(design)").font(.callout).monospacedDigit()
                            }
                            DevMeter(fraction: Double(c) / Double(max(design, 1)), tint: .teal, height: 6)
                        }
                    }
                    if let full = p.fullChargeCapacity, let design = p.designCapacity, design > 0 {
                        Fact(label: "Holds", value: "\(DevFmt.count(Double(full))) of \(DevFmt.count(Double(design))) mAh")
                    }
                    if p.health == nil && p.cycleCount == nil {
                        Text("This battery shares no health data.").font(.callout).foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    private func flowCard(_ p: PowerSupplyInfo) -> some View {
        let main = p.systemWatts ?? p.batteryWatts.map { abs($0) }
        return DeviceCard(title: "Power now", subtitle: p.systemWatts != nil ? "What the whole Mac draws" : "Into or out of the battery",
                          symbol: "bolt.fill", tint: .orange) {
            if let w = main {
                DevBigValue(value: DevFmt.watts(w).replacingOccurrences(of: " W", with: ""), unit: "W")
                if store.wattsHistory.count > 1 {
                    Chart(lines: [.init(values: store.wattsHistory, color: .orange)], slots: DeviceStore.sparkLength)
                        .frame(height: 48)
                }
                if let a = p.adapterInWatts, p.onAC { Fact(label: "From charger", value: DevFmt.watts(a)) }
                if let b = p.batteryWatts, abs(b) >= 0.05 {
                    Fact(label: b > 0 ? "Into battery" : "From battery", value: DevFmt.watts(b))
                }
            } else {
                Text("This Mac doesn't report live watts.").font(.callout).foregroundStyle(.secondary)
            }
        }
    }

    private func chargerCard(_ p: PowerSupplyInfo) -> some View {
        let typical = typicalWatts
        let watts = p.adapter?.watts
        let weak = watts.flatMap { w in typical.map { Double(w) < Double($0) * ChargerGuide.weakShare } } ?? false
        let tint: Color = !p.onAC ? DevTone.muted : (weak ? DevTone.warn : DevTone.good)
        return DeviceCard(title: p.onAC ? (p.adapter?.name ?? "Charger") : "Charger",
                          subtitle: p.onAC ? (p.adapter?.manufacturer ?? "Plugged in") : "Not plugged in",
                          symbol: "powerplug.fill", tint: tint,
                          badge: p.onAC ? (weak ? "Too weak" : nil) : nil, badgeTint: DevTone.warn) {
            if p.onAC {
                if let w = watts {
                    let va: String? = {
                        guard let v = p.adapter?.volts, let a = p.adapter?.amps, v > 0, a > 0 else { return nil }
                        return String(format: "%.0f V × %.2g A", v, a)
                    }()
                    DevBigValue(value: "\(w)", unit: "W", caption: va)
                    if let t = typical, t > 0 {
                        VStack(alignment: .leading, spacing: 3) {
                            DevMeter(fraction: Double(w) / Double(t), tint: tint)
                            Text(weak ? "This Mac comes with a \(t) W charger." : "Apple ships a \(t) W charger with this Mac.")
                                .font(.caption).foregroundStyle(weak ? DevTone.warn : .secondary)
                        }
                    }
                } else {
                    Text("The charger doesn't say how strong it is.").font(.callout).foregroundStyle(.secondary)
                }
                if p.adapter?.wireless == true { Fact(label: "Type", value: "Wireless") }
                if let k = p.adapter?.kind, !k.isEmpty, p.adapter?.wireless != true {
                    Fact(label: "Type", value: k.lowercased().contains("magsafe") ? "MagSafe" : (k.lowercased().contains("pd") ? "USB-C" : k))
                }
            } else {
                Text(typical.map { "Plug in to see the charger's watts. This Mac comes with a \($0) W charger." } ?? "Plug in to see the charger's watts.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func modesCard(_ p: PowerSupplyInfo) -> some View {
        let low = p.lowPowerMode ?? ProcessInfo.processInfo.isLowPowerModeEnabled
        let onHold = p.chargingOnHold == true
        let charging = onHold ? "Paused to protect battery" : (p.charging ? "On" : (p.onAC ? "Not needed" : "Off"))
        return DeviceCard(title: "Modes", subtitle: "Battery settings", symbol: "gearshape.fill", tint: .gray) {
            HStack(alignment: .center, spacing: 28) {
                mode(low ? "tortoise.fill" : "hare.fill", low ? DevTone.warn : DevTone.good, "Low Power Mode", low ? "On" : "Off")
                if p.hasBattery {
                    mode(onHold ? "pause.circle.fill" : "bolt.circle.fill", onHold ? DevTone.info : DevTone.good, "Charging", charging)
                }
                Spacer(minLength: 8)
                Button(SettingsPane.battery.label) { devOpenSettings(.battery) }
            }
            if low, p.onAC {
                Text("Low Power Mode slows this Mac even while plugged in.").font(.caption).foregroundStyle(DevTone.warn)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func mode(_ symbol: String, _ tint: Color, _ label: String, _ value: String) -> some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).font(.title3).foregroundStyle(tint)
            VStack(alignment: .leading, spacing: 1) {
                Text(label).font(.caption).foregroundStyle(.secondary)
                Text(value).font(.callout.weight(.semibold))
            }
        }
    }
}
