import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Every device page goes through here: one identity per page (so opening another device page runs
/// its own appear / disappear), and the store learns which pages are on screen.
struct DevicePage: View {
    let page: Page
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation

    var body: some View {
        DevicePageBody(page: page, model: model, nav: nav, store: DeviceStore.shared)
            .id(page)
    }
}

private struct DevicePageBody: View {
    let page: Page
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    @ObservedObject var store: DeviceStore

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                content
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .onAppear { store.open(page, model: model) }
        .onDisappear { store.close(page) }
    }

    @ViewBuilder private var content: some View {
        switch page {
        case .chip: ChipPage(model: model, store: store)
        case .memory: MemoryPage(model: model, store: store)
        case .drives: DrivesPage(model: model, store: store)
        case .displays: DisplaysPage(store: store)
        case .power: PowerPage(model: model, store: store)
        case .bluetooth: BluetoothPage(store: store)
        case .network: NetworkPage(model: model, store: store)
        case .speed: SpeedPage(model: model, store: store, nav: nav)
        default: EmptyView()
        }
    }
}

/// Shown while a page's first read is on its way.
struct DevLoading: View {
    var text = "Reading…"
    var body: some View {
        HStack(spacing: 8) {
            ProgressView().controlSize(.small)
            Text(text).foregroundStyle(.secondary)
        }
        .padding(.vertical, 8)
    }
}

/// A page with nothing to show.
struct DevEmpty: View {
    var symbol: String
    var title: String
    var detail: String

    var body: some View {
        VStack(spacing: 10) {
            Image(systemName: symbol).font(.system(size: 40, weight: .light)).foregroundStyle(.secondary)
            Text(title).font(.title3.weight(.semibold))
            Text(detail).foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 420)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 40)
    }
}

// MARK: - Chip

struct ChipPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore

    var body: some View {
        let s = model.snap
        let dk = model.dark
        let state = min(max(s.thermals.state, 0), 3)
        VStack(alignment: .leading, spacing: 16) {
            DevVerdict(symbol: state >= 2 ? "thermometer.sun.fill" : "cpu", tint: state >= 2 ? DevTone.warn : DevTone.good,
                       title: verdict(s), detail: model.machine.cpuName)
            DevGrid(minWidth: 280) {
                cpuCard(s, dk)
                if let g = s.gpu { gpuCard(g, dk) }
                chipCard()
                heatCard(s)
            }
            if model.settings.moduleOn(.admin) {
                DevGrid(minWidth: 520, maxColumns: 1) {
                    MetricsCard(store: store)
                }
            }
        }
    }

    private func verdict(_ s: Snapshot) -> String {
        switch s.thermals.state {
        case 2...: return "Slowed down to cool off"
        case 1: return "Warm, running normally"
        default: return s.cpu.total > 80 ? "Working hard, at full speed" : "Running cool and at full speed"
        }
    }

    private func clusterLoads(_ s: Snapshot) -> [(String, Double)] {
        let cores = s.cpu.perCore
        let p = Set(s.cpu.performanceCores)
        guard !cores.isEmpty else { return [] }
        if p.isEmpty { return [("All cores", cores.reduce(0, +) / Double(cores.count))] }
        let pv = cores.enumerated().filter { p.contains($0.offset) }.map(\.element)
        let ev = cores.enumerated().filter { !p.contains($0.offset) }.map(\.element)
        var out: [(String, Double)] = []
        if !pv.isEmpty { out.append(("Performance \u{00D7}\(pv.count)", pv.reduce(0, +) / Double(pv.count))) }
        if !ev.isEmpty { out.append(("Efficiency \u{00D7}\(ev.count)", ev.reduce(0, +) / Double(ev.count))) }
        return out
    }

    private func cpuCard(_ s: Snapshot, _ dk: Bool) -> some View {
        let base = model.settings.color(.cpu, dark: dk)
        let tint = Heat.mark(base, pct: s.cpu.total, warn: model.settings.warnPct, crit: model.settings.critPct).color
        return DeviceCard(title: "CPU", subtitle: "\(model.machine.logicalCores) cores", symbol: "cpu", tint: base.color) {
            HStack(alignment: .center, spacing: 16) {
                Ring(fraction: s.cpu.total / 100, color: tint, value: "\(Int(s.cpu.total.rounded()))", size: 84)
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(clusterLoads(s), id: \.0) { c in
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                Text(c.0).font(.caption).foregroundStyle(.secondary)
                                Spacer()
                                Text(Fmt.percent(c.1)).font(.caption).monospacedDigit()
                            }
                            DevMeter(fraction: c.1 / 100, tint: base.color, height: 6)
                        }
                    }
                }
            }
            Chart(lines: [.init(values: model.history[.cpu].points(.minute), color: base.color)], max: 100, slots: 60)
                .frame(height: 56)
        }
    }

    private func gpuCard(_ g: GPUInfo, _ dk: Bool) -> some View {
        let base = model.settings.color(.gpu, dark: dk)
        let tint = Heat.mark(base, pct: g.utilization, warn: model.settings.warnPct, crit: model.settings.critPct).color
        let cores = store.chip?.gpuCores.map { "\($0) cores" }
        return DeviceCard(title: "GPU", subtitle: cores ?? g.name, symbol: "square.stack.3d.up.fill", tint: base.color) {
            HStack(alignment: .center, spacing: 16) {
                Ring(fraction: g.utilization / 100, color: tint, value: "\(Int(g.utilization.rounded()))", size: 84)
                VStack(alignment: .leading, spacing: 6) {
                    if let r = g.renderer { Fact(label: "Renderer", value: Fmt.percent(r)) }
                    if let t = g.tiler { Fact(label: "Tiler", value: Fmt.percent(t)) }
                    if let m = g.memoryUsed { Fact(label: "Memory", value: Fmt.bytes(m)) }
                }
            }
            Chart(lines: [.init(values: model.history[.gpu].points(.minute), color: base.color)], max: 100, slots: 60)
                .frame(height: 56)
        }
    }

    private func chipCard() -> some View {
        let m = model.machine
        return DeviceCard(title: m.cpuName.isEmpty ? "Chip" : m.cpuName, subtitle: store.chip?.productName ?? m.model,
                          symbol: "memorychip", tint: .purple) {
            if m.performanceCores > 0 {
                Fact(label: "CPU", value: "\(m.performanceCores) performance + \(m.efficiencyCores) efficiency")
            } else {
                Fact(label: "CPU", value: "\(m.physicalCores) cores, \(m.logicalCores) threads")
            }
            if let g = store.chip?.gpuCores { Fact(label: "GPU", value: "\(g) cores") }
            Fact(label: "Memory", value: Fmt.bytes(m.memoryTotal) + (m.appleSilicon ? " unified" : ""))
            if let mhz = store.chip?.maxCPUMHz { Fact(label: "Top clock", value: String(format: "%.1f GHz", mhz / 1000)) }
            Fact(label: "Model", value: m.model)
        }
    }

    private func heatCard(_ s: Snapshot) -> some View {
        let t = s.thermals
        let state = min(max(t.state, 0), 3)
        let words = ["Cool", "Warm", "Hot", "Very hot"]
        let tints: [Color] = [DevTone.good, .yellow, DevTone.warn, DevTone.bad]
        return DeviceCard(title: "Heat", subtitle: state >= 2 ? "Slowing down to cool off" : "No slowdown", symbol: "thermometer.medium",
                          tint: tints[state], badge: words[state], badgeTint: tints[state]) {
            HStack(spacing: 4) {
                ForEach(0..<4, id: \.self) { i in
                    Capsule().fill(i <= state ? tints[state] : Color.secondary.opacity(0.18)).frame(height: 8)
                }
            }
            if let c = t.cpu { Fact(label: "CPU", value: Fmt.temperature(c)) }
            if let g = t.gpu { Fact(label: "GPU", value: Fmt.temperature(g)) }
            ForEach(t.fans, id: \.index) { f in
                Fact(label: "Fan \(f.index + 1)", value: "\(Int(f.rpm)) rpm")
            }
            if t.cpu == nil && t.fans.isEmpty {
                Text("macOS reports the heat level; this Mac shares no temperatures.").font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

/// CPU / GPU clocks and power from powermetrics (admin), shared by the Chip and Battery & power pages.
struct MetricsCard: View {
    @ObservedObject var store: DeviceStore

    var body: some View {
        DeviceCard(title: "Clocks and power", subtitle: subtitle, symbol: "bolt.fill", tint: .orange,
                   badge: badge, badgeTint: .orange) {
            if let m = store.metrics, !m.isEmpty {
                sample(m)
            } else {
                Text("Clock speeds and the watts the CPU, GPU and Neural Engine draw come from macOS's powermetrics tool, which only runs with your password.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            controls
        }
    }

    private var subtitle: String {
        switch store.metricsState {
        case .running: return "Live, every second"
        case .asking: return "Waiting for your password"
        default: return store.metrics == nil ? "Needs your password" : "Last reading"
        }
    }

    private var badge: String? {
        if case .running = store.metricsState { return "Live" }
        return nil
    }

    @ViewBuilder private var controls: some View {
        switch store.metricsState {
        case .asking:
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Waiting for your password…").font(.callout).foregroundStyle(.secondary)
            }
        case .running(let until):
            Text("Live until \(devClock(until)). Nothing stays installed.").font(.caption).foregroundStyle(.secondary)
        default:
            DevAdminButton(title: store.metrics == nil ? "Show more (needs your password)" : "Live again (needs your password)") {
                store.startMetrics()
            }
        }
    }

    private func sample(_ m: PowerMetricsSample) -> some View {
        let parts: [(String, Double?, Color)] = [("CPU", m.cpuWatts, .blue), ("GPU", m.gpuWatts, .purple), ("Neural Engine", m.aneWatts, .teal)]
        let top = max(parts.compactMap(\.1).max() ?? 1, 1)
        return VStack(alignment: .leading, spacing: 12) {
            if let p = m.packageWatts {
                DevBigValue(value: DevFmt.watts(p).replacingOccurrences(of: " W", with: ""), unit: "W", caption: "chip total")
            }
            ForEach(parts.filter { $0.1 != nil }, id: \.0) { part in
                row(part.0, DevFmt.watts(part.1 ?? 0), (part.1 ?? 0) / top, part.2)
            }
            if !m.clusters.isEmpty || m.gpuFreqMHz != nil {
                Divider()
                ForEach(m.clusters, id: \.name) { c in
                    row(c.name.replacingOccurrences(of: "-Cluster", with: " cores"), String(format: "%.2f GHz · %.0f%% busy", c.freqMHz / 1000, c.active), c.active / 100, .blue)
                }
                if let f = m.gpuFreqMHz {
                    row("GPU", String(format: "%.2f GHz", f / 1000) + (m.gpuActive.map { String(format: " · %.0f%% busy", $0) } ?? ""), (m.gpuActive ?? 0) / 100, .purple)
                }
            }
            if let t = m.thermalPressure { Fact(label: "Thermal pressure", value: t) }
        }
    }

    private func row(_ label: String, _ value: String, _ fraction: Double, _ tint: Color) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack {
                Text(label).font(.callout)
                Spacer()
                Text(value).font(.callout).monospacedDigit().foregroundStyle(.secondary)
            }
            DevMeter(fraction: fraction, tint: tint, height: 6)
        }
    }
}

// MARK: - Memory

struct MemoryPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore

    var body: some View {
        let m = model.snap.memory
        let dk = model.dark
        let pressure = min(max(m.pressure, 0), 2)
        let tints: [Color] = [DevTone.good, DevTone.warn, DevTone.bad]
        let words = ["Plenty of memory", "Memory is tight", "Memory is short"]
        VStack(alignment: .leading, spacing: 16) {
            DevVerdict(symbol: "memorychip", tint: tints[pressure], title: words[pressure],
                       detail: "\(Fmt.bytes(m.used)) of \(Fmt.bytes(m.total)) in use")
            DevGrid(minWidth: 280) {
                pressureCard(m, tints[pressure])
                breakdownCard(m, dk)
                swapCard(m)
                historyCard(dk)
            }
        }
    }

    private func pressureCard(_ m: MemoryInfo, _ tint: Color) -> some View {
        let words = ["Normal", "Warning", "Critical"]
        let p = min(max(m.pressure, 0), 2)
        return DeviceCard(title: "Pressure", subtitle: "How hard macOS works to find room", symbol: "gauge.medium", tint: tint,
                          badge: words[p], badgeTint: tint) {
            HStack(spacing: 16) {
                Ring(fraction: m.percent / 100, color: tint, value: "\(Int(m.percent.rounded()))", size: 84)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 4) {
                        ForEach(0..<3, id: \.self) { i in
                            Capsule().fill(i <= p ? tint : Color.secondary.opacity(0.18)).frame(height: 8)
                        }
                    }
                    Text(p == 0 ? "Apps stay in memory." : (p == 1 ? "macOS is compressing and may start swapping." : "Apps wait while macOS swaps to disk."))
                        .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
        }
    }

    private func breakdownCard(_ m: MemoryInfo, _ dk: Bool) -> some View {
        let base = model.settings.color(.ram, dark: dk).color
        let free = m.total > m.used + m.cached ? m.total - m.used - m.cached : 0
        let parts: [(String, UInt64, Double)] = [("App", m.app, 1), ("Wired", m.wired, 0.7), ("Compressed", m.compressed, 0.45), ("Cached files", m.cached, 0.22)]
        return DeviceCard(title: "What uses it", subtitle: "\(Fmt.bytes(m.total)) in all", symbol: "square.stack.3d.down.right", tint: base) {
            GeometryReader { geo in
                HStack(spacing: 1) {
                    ForEach(parts, id: \.0) { part in
                        Rectangle().fill(base.opacity(part.2))
                            .frame(width: max(geo.size.width * CGFloat(Double(part.1) / Double(max(m.total, 1))) - 1, 0))
                    }
                    Spacer(minLength: 0)
                }
                .background(Color.secondary.opacity(0.12))
                .clipShape(RoundedRectangle(cornerRadius: 4))
            }
            .frame(height: 14)
            ForEach(parts, id: \.0) { part in
                HStack {
                    Circle().fill(base.opacity(part.2)).frame(width: 8, height: 8)
                    Fact(label: part.0, value: Fmt.bytes(part.1))
                }
            }
            HStack {
                Circle().strokeBorder(Color.secondary.opacity(0.5)).frame(width: 8, height: 8)
                Fact(label: "Free", value: Fmt.bytes(free))
            }
        }
    }

    private func swapCard(_ m: MemoryInfo) -> some View {
        let growth = store.swapGrowth()
        let growing = (growth ?? 0) > SpeedChecks.swapGrowthLimit
        return DeviceCard(title: "Swap", subtitle: "Memory parked on the SSD", symbol: "arrow.left.arrow.right", tint: growing ? DevTone.warn : .teal,
                          badge: growth == nil ? nil : (growing ? "Growing" : "Steady"), badgeTint: growing ? DevTone.warn : DevTone.good) {
            DevBigValue(value: m.swapUsed > 0 ? Fmt.bytes(m.swapUsed) : "None", caption: m.swapTotal > 0 ? "of \(Fmt.bytes(m.swapTotal)) set aside" : "nothing swapped out")
            if store.swapHistory.count > 1, (store.swapHistory.max() ?? 0) > 0 {
                Chart(lines: [.init(values: store.swapHistory, color: growing ? DevTone.warn : .teal)], slots: 60).frame(height: 48)
                Text("Last \(max(store.swapHistory.count / 6, 1)) min").font(.caption2).foregroundStyle(.secondary)
            }
        }
    }

    private func historyCard(_ dk: Bool) -> some View {
        let base = model.settings.color(.ram, dark: dk).color
        return DeviceCard(title: "Last 5 minutes", subtitle: "Memory in use", symbol: "chart.xyaxis.line", tint: base) {
            Chart(lines: [.init(values: model.history[.ram].points(.fiveMinutes), color: base)], max: 100, slots: 300)
                .frame(minHeight: 90)
        }
    }
}
