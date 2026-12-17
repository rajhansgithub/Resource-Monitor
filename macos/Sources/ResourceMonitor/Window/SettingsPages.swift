import AppKit
import RMCore
import RMSensors
import SwiftUI

struct GeneralPage: View {
    @ObservedObject var model: Model
    @State private var login = LoginItem.enabled

    var body: some View {
        Form {
            Section {
                Toggle("Open at login", isOn: Binding(get: { login }, set: { v in
                    LoginItem.set(v)
                    login = LoginItem.enabled
                }))
                if LoginItem.needsApproval {
                    HStack {
                        Text("macOS needs your OK in Login Items.").foregroundStyle(.secondary)
                        Button("Open Login Items") { LoginItem.openSettings() }
                    }
                }
                Toggle("Update automatically", isOn: $model.settings.autoUpdate)
            }
            Section("Look") {
                Picker("Appearance", selection: $model.settings.theme) {
                    ForEach(Theme.allCases, id: \.self) { Text($0.label).tag($0) }
                }
            }
            Section("Sampling") {
                Picker("Update every", selection: $model.settings.intervalMs) {
                    ForEach([500, 1000, 2000, 3000, 5000], id: \.self) { ms in
                        Text(ms < 1000 ? "½ second" : ms == 1000 ? "1 second" : "\(ms / 1000) seconds").tag(ms)
                    }
                }
                Text("With the displays asleep it reads every 5 seconds. Data totals stay exact either way.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section("Apps list") {
                Toggle("Group processes by app", isOn: $model.settings.procGroups)
            }
            Section("Insights") {
                Toggle("Insights", isOn: $model.settings.insights)
                Toggle("Notify me about incidents and sleep", isOn: $model.settings.insightToasts)
                    .disabled(!model.settings.insights)
                Text("Bag Guard lives on the Sleep Verdict page.").font(.caption).foregroundStyle(.secondary)
            }
            Section("Achievements") {
                Toggle("Achievements", isOn: $model.settings.achievements)
                Toggle("Notify me when I unlock one", isOn: $model.settings.achievementToasts)
                    .disabled(!model.settings.achievements)
                Text("Counted from what the app already samples, on this Mac only. Off keeps your medals and counts nothing.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .onAppear { login = LoginItem.enabled }
    }
}

struct MetricsPage: View {
    @ObservedObject var model: Model

    var body: some View {
        Form {
            Section("Style") {
                Picker("Layout", selection: $model.settings.style) {
                    ForEach(MenuBarStyle.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                Toggle("Labels", isOn: $model.settings.labels).disabled(model.settings.style == .compact)
                Toggle("Sparklines", isOn: $model.settings.sparklines)
            }
            Section {
                List {
                    ForEach(model.settings.order) { m in
                        HStack {
                            Image(systemName: "line.3.horizontal").foregroundStyle(.tertiary)
                            Toggle(isOn: Binding(get: { model.settings.shown.contains(m) }, set: { on in
                                if on { model.settings.shown.insert(m) } else { model.settings.shown.remove(m) }
                            })) {
                                HStack {
                                    Text(m.short).font(.system(.caption, design: .monospaced).weight(.semibold))
                                        .foregroundStyle(model.settings.color(m, dark: model.dark).color).frame(width: 40, alignment: .leading)
                                    Text(m.title)
                                    if m.needsSensor && model.samples > 4 && !model.menuBarMetrics.contains(m) && model.settings.shown.contains(m) {
                                        Text("not on this Mac").font(.caption).foregroundStyle(.secondary)
                                    }
                                }
                            }
                            .toggleStyle(.checkbox)
                        }
                    }
                    .onMove { from, to in model.settings.order.move(fromOffsets: from, toOffset: to) }
                }
                .frame(minHeight: 420)
            } header: {
                Text("Shown in the menu bar")
            } footer: {
                Text("Drag to reorder. In stacked layout, metrics pair up in this order: first over second, third over fourth.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

struct ColoursPage: View {
    @ObservedObject var model: Model

    var body: some View {
        Form {
            Section("Metric colours") {
                ForEach(Metric.allCases) { m in
                    HStack {
                        ColorPicker(m.title, selection: Binding(get: {
                            (model.settings.colors[m] ?? m.defaultColor).color
                        }, set: { c in
                            model.settings.colors[m] = RGBA(NSColor(c))
                        }), supportsOpacity: false)
                        if model.settings.colors[m] != nil {
                            Button("Reset") { model.settings.colors[m] = nil }.buttonStyle(.link)
                        }
                    }
                }
            }
            Section("Usage colours") {
                Stepper(value: $model.settings.warnPct, in: 1...100, step: 5) {
                    LabeledContent("Amber from", value: Fmt.percent(model.settings.warnPct))
                }
                Stepper(value: $model.settings.critPct, in: model.settings.warnPct...100, step: 5) {
                    LabeledContent("Red from", value: Fmt.percent(model.settings.critPct))
                }
                Text("Values look muted while idle, grow stronger as use rises, turn amber, then red.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }
}

struct AlertsPage: View {
    @ObservedObject var model: Model

    var body: some View {
        Form {
            Section {
                Toggle("Show alerts as notifications", isOn: $model.settings.alerts.enabled)
            }
            Section("When") {
                Stepper(value: $model.settings.alerts.cpuPercent, in: 50...100, step: 5) {
                    LabeledContent("CPU stays above", value: Fmt.percent(model.settings.alerts.cpuPercent))
                }
                Stepper(value: $model.settings.alerts.ramPercent, in: 50...100, step: 5) {
                    LabeledContent("Memory stays above", value: Fmt.percent(model.settings.alerts.ramPercent))
                }
                Picker("For", selection: $model.settings.alerts.seconds) {
                    ForEach([30, 60, 120, 300, 600], id: \.self) { Text(Fmt.spoken(seconds: $0)).tag($0) }
                }
                Stepper(value: $model.settings.alerts.diskFreePercent, in: 0...50, step: 1) {
                    LabeledContent("Startup disk free below", value: model.settings.alerts.diskFreePercent == 0 ? "Off" : Fmt.percent(model.settings.alerts.diskFreePercent))
                }
                Stepper(value: $model.settings.alerts.batteryPercent, in: 0...50, step: 5) {
                    LabeledContent("Battery below", value: model.settings.alerts.batteryPercent == 0 ? "Off" : "\(model.settings.alerts.batteryPercent)%")
                }
                Toggle("Data cap at 90% and 100%", isOn: $model.settings.alerts.cap)
            }
            .disabled(!model.settings.alerts.enabled)
        }
        .formStyle(.grouped)
    }
}

struct DataPage: View {
    @ObservedObject var model: Model

    var body: some View {
        let u = model.usage
        let today = Day.today()
        let (y, m, _) = Day.ymd(today)
        let pm = m == 1 ? (y - 1, 12) : (y, m - 1)
        Form {
            Section("Data used") {
                row("Today", u.get(today))
                row("Yesterday", u.get(Day.prev(today)))
                row("This month", u.month(y, m))
                row("Last month", u.month(pm.0, pm.1))
                row("This year", u.year(y))
                row("All time", u.all())
            }
            Section("Last 30 days") {
                last30(u, today).frame(height: 140)
            }
            Section("Monthly cap") {
                LabeledContent("Cap") {
                    TextField("", value: $model.settings.dataCapGB, format: .number).labelsHidden().frame(width: 80).multilineTextAlignment(.trailing)
                    Text("GB (0 = off)").foregroundStyle(.secondary)
                }
                Picker("Resets on day", selection: $model.settings.capResetDay) {
                    ForEach(1...28, id: \.self) { Text("\($0)").tag($0) }
                }
                if let c = model.cycle() {
                    ProgressView(value: min(c.percent, 100), total: 100) {
                        Text("\(Fmt.bytes(c.used)) used this cycle (\(Fmt.percent(c.percent)))")
                    }
                }
            }
            Section("Counting") {
                Picker("Speed unit", selection: $model.settings.unit) {
                    ForEach(SpeedUnit.allCases, id: \.self) { Text($0.label).tag($0) }
                }
                Picker("Interface", selection: $model.settings.interface) {
                    Text("All physical interfaces").tag("")
                    ForEach(model.snap.interfaces) { i in Text("\(i.displayName) (\(i.bsdName))").tag(i.bsdName) }
                    if !model.settings.interface.isEmpty && !model.snap.interfaces.contains(where: { $0.bsdName == model.settings.interface }) {
                        Text(model.settings.interface).tag(model.settings.interface)
                    }
                }
                Text("Counted from interface byte counters, so totals are exact. VPN tunnels are not counted twice.")
                    .font(.caption).foregroundStyle(.secondary)
                Button("Show usage file in Finder") { NSWorkspace.shared.activateFileViewerSelecting([Paths.usage]) }
            }
        }
        .formStyle(.grouped)
        .onAppear { model.monitorOpen = true; Engines.current?.sampleNow() }
        .onDisappear { model.monitorOpen = false }
    }

    private func row(_ label: String, _ u: Usage) -> some View {
        LabeledContent(label) {
            Text("▼ \(Fmt.bytes(u.recv))   ▲ \(Fmt.bytes(u.sent))   Σ \(Fmt.bytes(u.total))").monospacedDigit()
        }
    }

    private func last30(_ u: UsageStore, _ today: DayKey) -> some View {
        var days: [DayKey] = []
        var k = today
        for _ in 0..<30 { days.insert(k, at: 0); k = Day.prev(k) }
        let vals = days.map { u.get($0).total }
        let mx = max(vals.max() ?? 1, 1)
        let c = model.settings.color(.todayDown, dark: model.dark).color
        return HStack(alignment: .bottom, spacing: 3) {
            ForEach(Array(zip(days, vals)), id: \.0) { d, v in
                RoundedRectangle(cornerRadius: 2)
                    .fill(d == today ? c : c.opacity(0.55))
                    .frame(height: max(2, 130 * CGFloat(Double(v) / Double(mx))))
                    .help("\(Day.ymd(d).2)/\(Day.ymd(d).1): \(Fmt.bytes(v))")
                    .accessibilityLabel("Day \(Day.ymd(d).2), \(Fmt.bytes(v))")
            }
        }
        .frame(maxWidth: .infinity, alignment: .bottom)
    }
}

struct AboutPage: View {
    @ObservedObject var model: Model
    @ObservedObject var updater: Updater

    var body: some View {
        VStack(spacing: 14) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 96, height: 96)
            Text("Resource Monitor").font(.title.weight(.semibold))
            Text("Version \(AppInfo.version) by \(AppInfo.publisher)").foregroundStyle(.secondary)
            Link("emulsionlabs.in", destination: AppInfo.website)
            HStack {
                Button("Check for updates") { updater.check(install: true) }
                    .disabled(updater.state == .checking || updater.state == .installing)
                Text(status).foregroundStyle(.secondary)
            }
            HStack {
                Button("Show diagnostics log") { NSWorkspace.shared.activateFileViewerSelecting([Paths.logs.appendingPathComponent("diagnostics.log")]) }
                Button("Show data folder") { NSWorkspace.shared.open(Paths.support) }
            }
            .buttonStyle(.link)
            Spacer()
        }
        .padding(40)
        .frame(maxWidth: .infinity)
    }

    private var status: String {
        switch updater.state {
        case .idle: return ""
        case .checking: return "Checking…"
        case .upToDate: return "You have the latest version."
        case .downloading: return "Downloading…"
        case .installing: return "Installing…"
        case .failed(let e): return e
        case .notWritable: return "Can't replace the app in its folder; opened the download page."
        }
    }
}
