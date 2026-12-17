import AppKit
import RMCore
import RMSensors
import SwiftUI

/// The whole machine, live: every core, the memory breakdown, GPU, temperatures and fans,
/// disks, every network interface, battery and the full process list.
/// While this page is on screen the sampler also collects every process and interface.
struct MonitorPage: View {
    @ObservedObject var model: Model
    /// Set by the main window: cards link to their device pages.
    var nav: Navigation? = nil
    @State private var span: Span = .minute
    @State private var sort = [KeyPathComparator(\ProcStat.cpu, order: .reverse)]
    @State private var filter = ""
    @State private var selection: ProcStat.ID?

    var body: some View {
        let s = model.snap
        let dk = model.dark
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Picker("Span", selection: $span) {
                    ForEach(Span.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                .pickerStyle(.segmented).labelsHidden().frame(maxWidth: 300)

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 340), spacing: 16, alignment: .top)], spacing: 16) {
                    cpuCard(s, dk)
                    memoryCard(s, dk)
                    if let g = s.gpu { gpuCard(g, dk) }
                    thermalCard(s)
                    diskCard(s, dk)
                    networkCard(s, dk)
                    if let b = s.battery { batteryCard(b) }
                }
                processTable(s)
            }
            .padding(20)
        }
        .onAppear { model.monitorOpen = true; Engines.current?.sampleNow() }
        .onDisappear { model.monitorOpen = false }
    }

    private var slots: Int { span == .hour ? 360 : span.rawValue }

    // MARK: CPU
    private func cpuCard(_ s: Snapshot, _ dk: Bool) -> some View {
        Card(title: "CPU", trailing: Fmt.percent(s.cpu.total)) {
            Chart(lines: [.init(values: model.history[.cpu].points(span), color: model.settings.color(.cpu, dark: dk).color)], max: 100, slots: slots)
                .frame(height: 80)
            let cores = s.cpu.perCore
            let pset = Set(s.cpu.performanceCores)
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 4), count: min(max(cores.count, 1), 12)), spacing: 4) {
                ForEach(Array(cores.enumerated()), id: \.offset) { i, v in
                    VStack(spacing: 2) {
                        GeometryReader { geo in
                            ZStack(alignment: .bottom) {
                                RoundedRectangle(cornerRadius: 2).fill(.secondary.opacity(0.15))
                                RoundedRectangle(cornerRadius: 2)
                                    .fill(Heat.mark(model.settings.color(.cpu, dark: dk), pct: v, warn: model.settings.warnPct, crit: model.settings.critPct).color)
                                    .frame(height: geo.size.height * CGFloat(min(v, 100) / 100))
                            }
                        }
                        .frame(height: 34)
                        Text(pset.isEmpty ? "\(i + 1)" : (pset.contains(i) ? "P" : "E"))
                            .font(.system(size: 9, weight: .medium, design: .monospaced)).foregroundStyle(.secondary)
                    }
                    .accessibilityElement().accessibilityLabel("Core \(i + 1), \(Int(v)) percent")
                }
            }
            Fact(label: "User · System", value: "\(Fmt.percent(s.cpu.user)) · \(Fmt.percent(s.cpu.system))")
            Fact(label: "Load (1, 5, 15 min)", value: String(format: "%.2f  %.2f  %.2f", s.cpu.load.0, s.cpu.load.1, s.cpu.load.2))
            Fact(label: "Processes · Threads", value: "\(s.processCount) · \(s.threadCount)")
            Fact(label: "Chip", value: model.machine.cpuName)
            if model.machine.performanceCores > 0 {
                Fact(label: "Cores", value: "\(model.machine.performanceCores) performance + \(model.machine.efficiencyCores) efficiency")
            } else {
                Fact(label: "Cores", value: "\(model.machine.physicalCores) cores, \(model.machine.logicalCores) threads")
            }
            DevDetailsLink(nav: nav, page: .chip)
        }
    }

    // MARK: Memory
    private func memoryCard(_ s: Snapshot, _ dk: Bool) -> some View {
        let m = s.memory
        let parts: [(String, UInt64, Double)] = [("App", m.app, 1), ("Wired", m.wired, 0.7), ("Compressed", m.compressed, 0.45), ("Cached files", m.cached, 0.2)]
        let base = model.settings.color(.ram, dark: dk).color
        return Card(title: "Memory", trailing: "\(Fmt.bytes(m.used)) of \(Fmt.bytes(m.total))") {
            Chart(lines: [.init(values: model.history[.ram].points(span), color: base)], max: 100, slots: slots).frame(height: 80)
            GeometryReader { geo in
                HStack(spacing: 1) {
                    ForEach(parts, id: \.0) { p in
                        Rectangle().fill(base.opacity(p.2))
                            .frame(width: geo.size.width * CGFloat(Double(p.1) / Double(max(m.total, 1))))
                    }
                    Spacer(minLength: 0)
                }
                .background(.secondary.opacity(0.12))
                .clipShape(RoundedRectangle(cornerRadius: 4))
            }
            .frame(height: 12)
            ForEach(parts, id: \.0) { p in
                HStack {
                    Circle().fill(base.opacity(p.2)).frame(width: 8, height: 8)
                    Fact(label: p.0, value: Fmt.bytes(p.1))
                }
            }
            Fact(label: "Pressure", value: ["Normal", "Warning", "Critical"][min(max(m.pressure, 0), 2)])
            Fact(label: "Swap used", value: m.swapTotal > 0 ? "\(Fmt.bytes(m.swapUsed)) of \(Fmt.bytes(m.swapTotal))" : "None")
            DevDetailsLink(nav: nav, page: .memory)
        }
    }

    // MARK: GPU
    private func gpuCard(_ g: GPUInfo, _ dk: Bool) -> some View {
        Card(title: "GPU", trailing: Fmt.percent(g.utilization)) {
            Chart(lines: [.init(values: model.history[.gpu].points(span), color: model.settings.color(.gpu, dark: dk).color)], max: 100, slots: slots)
                .frame(height: 80)
            Fact(label: "Name", value: g.name)
            if let r = g.renderer { Fact(label: "Renderer", value: Fmt.percent(r)) }
            if let t = g.tiler { Fact(label: "Tiler", value: Fmt.percent(t)) }
            if let m = g.memoryUsed {
                Fact(label: g.memoryTotal == nil ? "Memory in use (shared)" : "Memory in use", value: g.memoryTotal.map { "\(Fmt.bytes(m)) of \(Fmt.bytes($0))" } ?? Fmt.bytes(m))
            }
            DevDetailsLink(nav: nav, page: .chip)
        }
    }

    // MARK: Thermals
    private func thermalCard(_ s: Snapshot) -> some View {
        let t = s.thermals
        return Card(title: "Temperature and fans", trailing: ["Nominal", "Fair", "Serious", "Critical"][min(max(t.state, 0), 3)]) {
            if let c = t.cpu { Fact(label: "CPU", value: Fmt.temperature(c)) }
            if let g = t.gpu { Fact(label: "GPU", value: Fmt.temperature(g)) }
            if let b = t.battery { Fact(label: "Battery", value: Fmt.temperature(b)) }
            ForEach(t.fans, id: \.index) { f in
                Fact(label: "Fan \(f.index + 1)", value: "\(Int(f.rpm)) rpm" + (f.maxRPM.map { " of \(Int($0))" } ?? ""))
            }
            if t.fans.isEmpty && t.cpu == nil { Text("This Mac reports no temperature sensors to apps.").font(.callout).foregroundStyle(.secondary) }
            if let l = t.cpuSpeedLimit, l < 100 { Fact(label: "CPU speed limit", value: Fmt.percent(l)) }
            DevDetailsLink(nav: nav, page: .chip)
        }
    }

    // MARK: Disk
    private func diskCard(_ s: Snapshot, _ dk: Bool) -> some View {
        Card(title: "Disk", trailing: s.disk.active.map { "\(Fmt.percent($0)) active" }) {
            Chart(lines: [
                .init(values: model.history[.diskRead].points(span), color: model.settings.color(.diskRead, dark: dk).color),
                .init(values: model.history[.diskWrite].points(span), color: model.settings.color(.diskWrite, dark: dk).color.opacity(0.7), fill: false),
            ], slots: slots).frame(height: 80)
            Fact(label: "Read · Write", value: "\(Fmt.rate(s.disk.readBps)) · \(Fmt.rate(s.disk.writeBps))")
            if let v = s.bootVolume {
                Fact(label: v.name, value: "\(Fmt.bytes(v.available)) free of \(Fmt.bytes(v.total))")
                ProgressView(value: v.usedPercent, total: 100)
            }
            DevDetailsLink(nav: nav, page: .drives)
        }
    }

    // MARK: Network
    private func networkCard(_ s: Snapshot, _ dk: Bool) -> some View {
        Card(title: "Network", trailing: "▲ \(Fmt.speed(s.net.upBps, model.settings.unit))  ▼ \(Fmt.speed(s.net.downBps, model.settings.unit))") {
            Chart(lines: [
                .init(values: model.history[.down].points(span), color: model.settings.color(.down, dark: dk).color),
                .init(values: model.history[.up].points(span), color: model.settings.color(.up, dark: dk).color, fill: false),
            ], slots: slots).frame(height: 80)
            ForEach(s.interfaces) { i in
                HStack {
                    Image(systemName: i.isWiFi ? "wifi" : "cable.connector").foregroundStyle(.secondary).frame(width: 18)
                    VStack(alignment: .leading, spacing: 0) {
                        Text("\(i.displayName) (\(i.bsdName))")
                        Text(i.ipv4 ?? (i.isUp ? "No IPv4 address" : "Not connected")).font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                    Spacer()
                    Text("▲ \(Fmt.speed(i.upBps, model.settings.unit))\n▼ \(Fmt.speed(i.downBps, model.settings.unit))")
                        .font(.system(.caption, design: .monospaced)).multilineTextAlignment(.trailing)
                }
                .font(.callout)
            }
            DevDetailsLink(nav: nav, page: .network)
        }
    }

    // MARK: Battery
    private func batteryCard(_ b: BatteryInfo) -> some View {
        Card(title: "Battery", trailing: "\(b.percent)%") {
            ProgressView(value: Double(b.percent), total: 100)
            Fact(label: "State", value: b.charging ? "Charging" : (b.onAC ? "On power adapter" : "On battery"))
            if let t = b.secondsLeft { Fact(label: b.charging ? "Until full" : "Time left", value: Fmt.duration(UInt64(t))) }
            if let w = b.watts { Fact(label: "Power", value: String(format: "%.1f W", abs(w))) }
            if let h = b.health { Fact(label: "Maximum capacity", value: Fmt.percent(h)) }
            if let c = b.cycleCount { Fact(label: "Cycle count", value: "\(c)") }
            DevDetailsLink(nav: nav, page: .power)
        }
    }

    // MARK: Processes
    private func processTable(_ s: Snapshot) -> some View {
        let all = model.settings.procGroups ? ProcessGroups.group(s.processes) : s.processes
        let rows = all.filter { filter.isEmpty || $0.name.localizedCaseInsensitiveContains(filter) || String($0.pid) == filter }
            .sorted(using: sort)
        return Card(title: "Processes", trailing: "\(s.processCount)") {
            HStack {
                TextField("Filter by name or PID", text: $filter).textFieldStyle(.roundedBorder).frame(maxWidth: 280)
                Spacer()
                Toggle("Group by app", isOn: $model.settings.procGroups).toggleStyle(.switch).controlSize(.small)
            }
            Table(rows, selection: $selection, sortOrder: $sort) {
                TableColumn("Name", value: \.name) { p in
                    HStack(spacing: 6) {
                        Image(nsImage: AppIcons.shared.image(for: p)).resizable().frame(width: 16, height: 16)
                        Text(p.name).lineLimit(1)
                    }
                }
                .width(min: 160, ideal: 240)
                TableColumn("CPU", value: \.cpu) { p in Text(String(format: "%.1f%%", p.cpu)).monospacedDigit() }.width(70)
                TableColumn("Memory", value: \.mem) { p in Text(Fmt.bytes(p.mem)).monospacedDigit() }.width(90)
                TableColumn("Disk", value: \.ioBps) { p in Text(Fmt.rate(p.ioBps)).monospacedDigit() }.width(90)
                TableColumn("Threads", value: \.threads) { p in Text("\(p.threads)").monospacedDigit() }.width(60)
                TableColumn("PID", value: \.pid) { p in Text("\(p.pid)").monospacedDigit().foregroundStyle(.secondary) }.width(60)
            }
            .frame(minHeight: 360)
            .contextMenu(forSelectionType: ProcStat.ID.self) { ids in
                if let pid = ids.first {
                    Button("Quit") { quit(pid, force: false) }
                    Button("Force Quit") { quit(pid, force: true) }
                    if let path = s.processes.first(where: { $0.pid == pid })?.path {
                        Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)]) }
                    }
                }
            }
        }
    }
}

@MainActor
private func quit(_ pid: pid_t, force: Bool) {
    let ok: Bool
    if let a = NSRunningApplication(processIdentifier: pid) {
        ok = force ? a.forceTerminate() : a.terminate()
    } else {
        ok = kill(pid, force ? SIGKILL : SIGTERM) == 0
    }
    AchievementHub.current?.taskEnded(ok: ok)
}

/// The running engine, for pages that want a fresh sample now.
@MainActor
enum Engines {
    static weak var current: Engine?
}
