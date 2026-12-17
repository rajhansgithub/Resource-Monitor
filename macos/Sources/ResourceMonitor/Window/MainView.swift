import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Pages of the main window, in sidebar order.
enum Page: String, CaseIterable, Identifiable, Hashable {
    case overview, achievements, godsEye, monitor
    case incidents, sleep, heldBack, beforeAfter, ghost
    case general, modules, metrics, colours, alerts, data, about
    // Devices section (DevicePages.swift).
    case chip, memory, drives, displays, power, bluetooth, network, speed
    // Devices › Add-ons (Modules/AddonsPage.swift).
    case addons
    var id: String { rawValue }

    var title: String {
        switch self {
        case .overview: return "Overview"
        case .achievements: return "Achievements"
        case .godsEye: return "God's Eye View"
        case .monitor: return "Monitor"
        case .incidents: return "Incident Cards"
        case .sleep: return "Sleep Verdict"
        case .heldBack: return "Held Back"
        case .beforeAfter: return "Before / After"
        case .ghost: return "Ghost Memory"
        case .general: return "General"
        case .modules: return "Modules"
        case .metrics: return "Menu bar"
        case .colours: return "Colours"
        case .alerts: return "Alerts"
        case .data: return "Data"
        case .about: return "About"
        case .chip: return "Chip"
        case .memory: return "Memory"
        case .drives: return "Drives"
        case .displays: return "Displays"
        case .power: return "Battery & power"
        case .bluetooth: return "Bluetooth"
        case .network: return "Network"
        case .speed: return "Full speed"
        case .addons: return "Add-ons"
        }
    }

    var symbol: String {
        switch self {
        case .overview: return "house"
        case .achievements: return "medal"
        case .godsEye: return "cube.transparent"
        case .monitor: return "waveform.path.ecg.rectangle"
        case .incidents: return "exclamationmark.bubble"
        case .sleep: return "moon.zzz"
        case .heldBack: return "tortoise"
        case .beforeAfter: return "arrow.left.arrow.right"
        case .ghost: return "questionmark.square.dashed"
        case .general: return "gearshape"
        case .modules: return "rectangle.3.group"
        case .metrics: return "menubar.rectangle"
        case .colours: return "paintpalette"
        case .alerts: return "bell.badge"
        case .data: return "arrow.up.arrow.down.circle"
        case .about: return "info.circle"
        case .chip: return "cpu"
        case .memory: return "memorychip"
        case .drives: return "internaldrive"
        case .displays: return "display"
        case .power: return "battery.75"
        case .bluetooth: return "dot.radiowaves.left.and.right"
        case .network: return "network"
        case .speed: return "speedometer"
        case .addons: return "puzzlepiece.extension"
        }
    }

    static let main: [Page] = [.overview, .achievements, .godsEye, .monitor]
    static let insights: [Page] = [.incidents, .sleep, .heldBack, .beforeAfter, .ghost]
    static let settings: [Page] = [.general, .modules, .metrics, .colours, .alerts, .data]
}

/// Navigation state shared with the window controller (tray menu, panel links).
final class Navigation: ObservableObject {
    @Published var page: Page? = .overview
}

struct MainView: View {
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    let updater: Updater

    var body: some View {
        NavigationSplitView {
            List(selection: $nav.page) {
                ForEach(Page.main.filter { $0 != .godsEye || model.settings.moduleOn(.godsEye) }) { p in
                    Label(p.title, systemImage: p.symbol).tag(p)
                }
                Section("Insights") {
                    ForEach(Page.insights) { p in Label(p.title, systemImage: p.symbol).tag(p) }
                }
                Section("Devices") {
                    ForEach(Page.devices.filter { $0 != .bluetooth || model.settings.moduleOn(.bluetooth) }) { p in
                        Label(p.title, systemImage: p.symbol).tag(p)
                    }
                    Label(Page.addons.title, systemImage: Page.addons.symbol).tag(Page.addons)
                }
                Section("Settings") {
                    ForEach(Page.settings) { p in Label(p.title, systemImage: p.symbol).tag(p) }
                }
                Section {
                    Label(Page.about.title, systemImage: Page.about.symbol).tag(Page.about)
                }
            }
            .navigationSplitViewColumnWidth(min: 180, ideal: 210, max: 260)
        } detail: {
            Group {
                switch nav.page ?? .overview {
                case .overview: OverviewPage(model: model, nav: nav)
                case .achievements: AchievementsPage(model: model, hub: model.achievements)
                case .godsEye:
                    if model.settings.moduleOn(.godsEye) { GodsEyePage(model: model) } else { ModuleOffPage(id: .godsEye, model: model, nav: nav) }
                case .monitor: MonitorPage(model: model, nav: nav)
                case .incidents, .sleep, .heldBack, .beforeAfter, .ghost:
                    InsightsPage(model: model, hub: model.insights, page: nav.page ?? .incidents).id(nav.page)
                case .general: GeneralPage(model: model)
                case .modules: ModulesPage(model: model, nav: nav)
                case .metrics: MetricsPage(model: model)
                case .colours: ColoursPage(model: model)
                case .alerts: AlertsPage(model: model)
                case .data: DataPage(model: model)
                case .about: AboutPage(model: model, updater: updater)
                case .bluetooth where !model.settings.moduleOn(.bluetooth):
                    ModuleOffPage(id: .bluetooth, model: model, nav: nav)
                case .chip, .memory, .drives, .displays, .power, .bluetooth, .network, .speed:
                    DevicePage(page: nav.page ?? .overview, model: model, nav: nav)
                case .addons: AddonsPage(model: model, nav: nav)
                }
            }
            .frame(minWidth: 560, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .navigationTitle((nav.page ?? .overview).title)
        }
        .frame(minWidth: 760, minHeight: 520)
    }
}

// MARK: - shared pieces

extension RGBA {
    var color: Color { Color(.sRGB, red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255, opacity: Double(a) / 255) }
}

/// Line chart drawn with Canvas: one or more series, newest on the right.
struct Chart: View {
    struct Line { var values: [Float]; var color: Color; var fill: Bool = true }
    var lines: [Line]
    var max: Float? = nil
    var slots: Int

    var body: some View {
        Canvas { ctx, size in
            let top = max ?? Swift.max(lines.flatMap(\.values).max() ?? 1, 1) * 1.1
            // grid
            for i in 1..<4 {
                let y = size.height * CGFloat(i) / 4
                ctx.stroke(Path { $0.move(to: CGPoint(x: 0, y: y)); $0.addLine(to: CGPoint(x: size.width, y: y)) },
                           with: .color(.secondary.opacity(0.12)), lineWidth: 1)
            }
            for l in lines where l.values.count > 1 {
                let step = size.width / CGFloat(Swift.max(slots - 1, 1))
                let x0 = size.width - step * CGFloat(l.values.count - 1)
                var p = Path()
                for (i, v) in l.values.enumerated() {
                    let pt = CGPoint(x: x0 + step * CGFloat(i), y: size.height - CGFloat(Swift.min(v / top, 1)) * size.height)
                    i == 0 ? p.move(to: pt) : p.addLine(to: pt)
                }
                if l.fill {
                    var a = p
                    a.addLine(to: CGPoint(x: size.width, y: size.height))
                    a.addLine(to: CGPoint(x: x0, y: size.height))
                    a.closeSubpath()
                    ctx.fill(a, with: .color(l.color.opacity(0.18)))
                }
                ctx.stroke(p, with: .color(l.color), style: StrokeStyle(lineWidth: 1.5, lineCap: .round, lineJoin: .round))
            }
        }
        .accessibilityHidden(true)
    }
}

/// Ring gauge with the value in the middle.
struct Ring: View {
    var fraction: Double
    var color: Color
    var value: String
    var unit: String = "%"
    var size: CGFloat = 92

    var body: some View {
        ZStack {
            Circle().stroke(.secondary.opacity(0.15), lineWidth: size * 0.09)
            Circle().trim(from: 0, to: CGFloat(min(max(fraction, 0), 1)))
                .stroke(color, style: StrokeStyle(lineWidth: size * 0.09, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .animation(.easeOut(duration: 0.4), value: fraction)
            HStack(alignment: .firstTextBaseline, spacing: 1) {
                Text(value).font(.system(size: size * 0.27, weight: .light)).monospacedDigit()
                Text(unit).font(.system(size: size * 0.12)).foregroundStyle(.secondary)
            }
        }
        .frame(width: size, height: size)
    }
}

/// A rounded card with a title row.
struct Card<Content: View>: View {
    var title: String
    var trailing: String? = nil
    @ViewBuilder var content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Text(title).font(.headline)
                Spacer()
                if let t = trailing { Text(t).font(.system(.callout, design: .monospaced)).foregroundStyle(.secondary) }
            }
            content
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .topLeading)
        .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(Color(nsColor: .separatorColor).opacity(0.6)))
    }
}

/// Label / value row.
struct Fact: View {
    var label: String
    var value: String
    var body: some View {
        HStack {
            Text(label).foregroundStyle(.secondary)
            Spacer()
            Text(value).monospacedDigit().textSelection(.enabled)
        }
        .font(.callout)
    }
}
