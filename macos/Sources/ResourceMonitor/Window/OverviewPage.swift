import RMCore
import RMSensors
import SwiftUI

/// At a glance: the three gauges, the network and disk over the last minutes, today's
/// data, battery and this Mac.
struct OverviewPage: View {
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    @State private var span: Span = .fiveMinutes

    var body: some View {
        let s = model.snap
        let dk = model.dark
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(spacing: 16) {
                    gauge("CPU", s.cpu.total, .cpu, s.thermals.cpu.map(Fmt.temperature) ?? "\(model.machine.logicalCores) cores", dk)
                    gauge("Memory", s.memory.percent, .ram, "\(Fmt.bytes(s.memory.used)) of \(Fmt.bytes(s.memory.total))", dk)
                    if let gpu = s.gpu {
                        gauge("GPU", gpu.utilization, .gpu, gpu.name.replacingOccurrences(of: "Apple ", with: ""), dk)
                    }
                }
                Picker("Span", selection: $span) {
                    ForEach(Span.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(maxWidth: 300)

                LazyVGrid(columns: [GridItem(.adaptive(minimum: 320), spacing: 16, alignment: .top)], spacing: 16) {
                    Card(title: "Network", trailing: "▲ \(Fmt.speed(s.net.upBps, model.settings.unit))  ▼ \(Fmt.speed(s.net.downBps, model.settings.unit))") {
                        Chart(lines: [
                            .init(values: model.history[.down].points(span), color: model.settings.color(.down, dark: dk).color),
                            .init(values: model.history[.up].points(span), color: model.settings.color(.up, dark: dk).color, fill: false),
                        ], slots: slots).frame(height: 110)
                    }
                    Card(title: "Disk", trailing: "R \(Fmt.rate(s.disk.readBps))  W \(Fmt.rate(s.disk.writeBps))") {
                        Chart(lines: [
                            .init(values: model.history[.diskRead].points(span), color: model.settings.color(.diskRead, dark: dk).color),
                            .init(values: model.history[.diskWrite].points(span), color: model.settings.color(.diskWrite, dark: dk).color.opacity(0.7), fill: false),
                        ], slots: slots).frame(height: 110)
                    }
                    Card(title: "Data used") {
                        let t = model.usage.get(Day.today())
                        Fact(label: "Today", value: "▼ \(Fmt.bytes(t.recv))   ▲ \(Fmt.bytes(t.sent))")
                        let y = model.usage.get(Day.prev(Day.today()))
                        Fact(label: "Yesterday", value: "▼ \(Fmt.bytes(y.recv))   ▲ \(Fmt.bytes(y.sent))")
                        if let c = model.cycle() {
                            Fact(label: "This billing cycle", value: "\(Fmt.bytes(c.used)) · \(Fmt.percent(c.percent)) of cap")
                            ProgressView(value: min(c.percent, 100), total: 100)
                        }
                        Button("Open Data page") { nav.page = .data }.buttonStyle(.link)
                    }
                    Card(title: "This Mac") {
                        Fact(label: "Model", value: model.machine.model)
                        Fact(label: "Chip", value: model.machine.cpuName)
                        Fact(label: "Memory", value: Fmt.bytes(model.machine.memoryTotal))
                        Fact(label: "macOS", value: model.machine.osVersion)
                        Fact(label: "Up for", value: Fmt.duration(UInt64(s.uptime)))
                        if let b = s.battery {
                            Fact(label: "Battery", value: "\(b.percent)%" + (b.charging ? " · charging" : b.onAC ? " · on power" : ""))
                        }
                    }
                }
            }
            .padding(20)
        }
    }

    private var slots: Int { span == .hour ? 360 : span.rawValue }

    private func gauge(_ title: String, _ v: Double, _ m: Metric, _ sub: String, _ dk: Bool) -> some View {
        Button {
            nav.page = .monitor
        } label: {
            VStack(spacing: 8) {
                Ring(fraction: v / 100, color: Heat.mark(model.settings.color(m, dark: dk), pct: v, warn: model.settings.warnPct, crit: model.settings.critPct).color,
                     value: "\(Int(v.rounded()))", size: 104)
                Text(title).font(.headline)
                Text(sub).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            .padding(16)
            .frame(maxWidth: .infinity)
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(title) \(Int(v.rounded())) percent, \(sub)")
    }
}
