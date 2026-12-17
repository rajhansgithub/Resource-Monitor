import AppKit
import RMCore
import SwiftUI

/// `--render DIR`: sample this Mac for a few seconds, then draw the menu bar meters (each
/// style), the drop-down panel and every main window page, light and dark, into PNGs.
/// CI uploads them so the UI can be checked without a Mac at hand.
@MainActor
enum Snapshots {
    private static var engine: Engine?
    static func run(dir: String) {
        let out = URL(fileURLWithPath: dir, isDirectory: true)
        try? FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)
        // Insights pages are drawn with demo data (a laptop; the desktop variants below).
        if ProcessInfo.processInfo.environment["RESMON_INSIGHTS_DEMO"] == nil { setenv("RESMON_INSIGHTS_DEMO", "1", 1) }
        let model = Model()
        let saved = model.settings
        model.panelOpen = true
        model.monitorOpen = true
        let engine = Engine(model: model)
        Self.engine = engine
        engine.start()
        let updater = Updater()
        Engines.current = engine
        // Device pages: read drives, displays, power, network and Bluetooth while the engine samples.
        DeviceStore.shared.loadEverything(model) {}
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) {
            MainActor.assumeIsolated {
                render(model: model, updater: updater, out: out)
                model.settings = saved
                exit(0)
            }
        }
    }

    private static func render(model: Model, updater: Updater, out: URL) {
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            for style in MenuBarStyle.allCases {
                model.settings.style = style
                let m = MeterView(model: model)
                m.appearance = ap
                let w = m.measure()
                m.refresh()
                let bg = Backdrop(color: theme == .dark ? NSColor(white: 0.16, alpha: 1) : NSColor(white: 0.93, alpha: 1))
                bg.frame = NSRect(x: 0, y: 0, width: w + 24, height: 24)
                m.frame = NSRect(x: 12, y: 0, width: w, height: 24)
                bg.addSubview(m)
                save(bg, appearance: ap, scale: 4, to: out.appendingPathComponent("menubar-\(style.rawValue)-\(name).png"))
            }
            model.settings.style = .stacked
            let p = PanelView(model: model)
            let bg = Backdrop(color: theme == .dark ? NSColor(white: 0.17, alpha: 1) : NSColor(white: 0.96, alpha: 1))
            bg.frame = NSRect(x: 0, y: 0, width: PanelView.width, height: p.idealHeight)
            p.frame = bg.bounds
            bg.addSubview(p)
            save(bg, appearance: ap, scale: 2, to: out.appendingPathComponent("panel-\(name).png"))

            for page in Page.allCases {
                let nav = Navigation()
                nav.page = page
                let host = NSHostingView(rootView: MainView(model: model, nav: nav, updater: updater)
                    .background(Color(nsColor: .windowBackgroundColor)))
                save(host, appearance: ap, scale: 1, size: NSSize(width: 1040, height: page.isDevice ? 960 : 720),
                     to: out.appendingPathComponent("window-\(page.rawValue)-\(name).png"))
            }
        }
        // Device pages again with the demo Mac (M3 MacBook Pro, two screens, USB drive, Wi-Fi), plus wide ones
        // for the card reflow.
        DeviceStore.shared.setDemo(true)
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            var shots: [(Page, NSSize, String)] = Page.allCases.filter(\.isDevice).map { ($0, NSSize(width: 1040, height: 960), "demo-\(name)") }
            if theme == .light {
                shots += [Page.drives, .speed].map { ($0, NSSize(width: 1600, height: 900), "demo-wide-light") }
            }
            for (page, size, tag) in shots {
                let nav = Navigation()
                nav.page = page
                let host = NSHostingView(rootView: MainView(model: model, nav: nav, updater: updater)
                    .background(Color(nsColor: .windowBackgroundColor)))
                save(host, appearance: ap, scale: 1, size: size, to: out.appendingPathComponent("window-\(page.rawValue)-\(tag).png"))
            }
        }
        // Bag Guard switched on, deep sleep on battery still waiting for the password.
        model.settings.theme = .light
        model.settings.bagGuard = true
        model.insights.bag.showDemoDeclined()
        let bagNav = Navigation()
        bagNav.page = .sleep
        let bagHost = NSHostingView(rootView: MainView(model: model, nav: bagNav, updater: updater)
            .background(Color(nsColor: .windowBackgroundColor)))
        save(bagHost, appearance: NSAppearance(named: .aqua)!, scale: 1, size: NSSize(width: 1040, height: 1100),
             to: out.appendingPathComponent("window-sleep-bagguard-light.png"))
        model.settings.bagGuard = false
        // A Mac without a battery: Sleep Verdict and Held Back drop the battery wording.
        let laptop = model.insights
        model.insights = InsightsHub(demo: .desktop)
        model.insights.attach(model)
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            for page in [Page.sleep, .heldBack] {
                let nav = Navigation()
                nav.page = page
                let host = NSHostingView(rootView: MainView(model: model, nav: nav, updater: updater)
                    .background(Color(nsColor: .windowBackgroundColor)))
                save(host, appearance: ap, scale: 1, size: NSSize(width: 1040, height: 720),
                     to: out.appendingPathComponent("window-\(page.rawValue)-desktop-\(name).png"))
            }
        }
        model.insights = laptop
        let bench = InsightsBench.run()
        print(String(format: "insights: %.2f us average, %.1f us worst per sample (bench, 7200 samples)", bench.avg / 1000, Double(bench.max) / 1000))
        print("render: wrote PNGs to \(out.path)")
    }

    private static func save(_ v: NSView, appearance: NSAppearance, scale: CGFloat, size: NSSize? = nil, to url: URL) {
        let sz = size ?? v.frame.size
        let win = NSWindow(contentRect: NSRect(origin: .zero, size: sz), styleMask: [.borderless], backing: .buffered, defer: false)
        win.appearance = appearance
        win.contentView = v
        v.frame = NSRect(origin: .zero, size: sz)
        // Let SwiftUI lay out and run its first update passes.
        for _ in 0..<4 {
            v.layoutSubtreeIfNeeded()
            v.displayIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.15))
        }
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(sz.width * scale), pixelsHigh: Int(sz.height * scale),
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return }
        rep.size = sz
        v.cacheDisplay(in: v.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
        win.contentView = nil
    }
}

/// Plain coloured backing for a snapshot (the real menu bar and panel are translucent).
private final class Backdrop: NSView {
    let color: NSColor
    init(color: NSColor) { self.color = color; super.init(frame: .zero) }
    required init?(coder: NSCoder) { fatalError() }
    override func draw(_ dirtyRect: NSRect) { color.setFill(); bounds.fill() }
}
