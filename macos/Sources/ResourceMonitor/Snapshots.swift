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
        // Achievements: the mid-game demo (Diamond, Ruby and Emulsion ladders, aged medals); medals as offscreen stills.
        if ProcessInfo.processInfo.environment["RESMON_ACHIEVEMENTS_DEMO"] == nil { setenv("RESMON_ACHIEVEMENTS_DEMO", "1", 1) }
        MedalLive.stillOnly = true
        // Module LEDs hold still (a blink would be caught mid-fade).
        ModuleLEDView.still = true
        MedalRenderer.shared.warm()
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
        // God's Eye View: open the 3D page so its WebGL scene can be captured too.
        GodsEye.shared.open(model: model)
        DispatchQueue.main.asyncAfter(deadline: .now() + 15) {
            MainActor.assumeIsolated {
                var done = false
                @MainActor func finish() {
                    guard !done else { return }
                    done = true
                    render(model: model, updater: updater, out: out)
                    model.settings = saved
                    exit(0)
                }
                GodsEye.shared.snapshot(to: out.appendingPathComponent("godseye-3d.png")) { finish() }
                DispatchQueue.main.asyncAfter(deadline: .now() + 10) { MainActor.assumeIsolated { finish() } }
            }
        }
    }

    private static func render(model: Model, updater: Updater, out: URL) {
        primeMedals(model: model, updater: updater)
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
        renderModules(model: model, updater: updater, out: out)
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
        renderAchievements(model: model, updater: updater, out: out)
        let bench = InsightsBench.run()
        print(String(format: "insights: %.2f us average, %.1f us worst per sample (bench, 7200 samples)", bench.avg / 1000, Double(bench.max) / 1000))
        print("render: wrote PNGs to \(out.path)")
    }

    // MARK: modules

    private static func window(_ model: Model, _ updater: Updater, _ page: Page) -> NSView {
        let nav = Navigation()
        nav.page = page
        return NSHostingView(rootView: MainView(model: model, nav: nav, updater: updater).background(Color(nsColor: .windowBackgroundColor)))
    }

    /// Settings › Modules with the demo rack (some on, one add-on still on the shelf, Earbuds nearby asking for
    /// Bluetooth), the Admin readings nameplate, and Devices › Add-ons with every add-on's demo panel.
    private static func renderModules(model: Model, updater: Updater, out: URL) {
        let before = model.settings
        ModuleStore.shared.setDemo(true)
        model.settings = ModuleDemo.rack(before)
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            save(window(model, updater, .modules), appearance: ap, scale: 1, size: NSSize(width: 1040, height: 1560),
                 to: out.appendingPathComponent("window-modules-demo-\(name).png"))
            let admin = NSHostingView(rootView: ModulesPage(model: model, nav: Navigation(), selected: .admin)
                .background(Color(nsColor: .windowBackgroundColor)))
            save(admin, appearance: ap, scale: 1, size: NSSize(width: 830, height: 1500),
                 to: out.appendingPathComponent("modules-admin-demo-\(name).png"))
        }
        model.settings.theme = .light
        save(window(model, updater, .modules), appearance: NSAppearance(named: .aqua)!, scale: 1, size: NSSize(width: 1600, height: 1000),
             to: out.appendingPathComponent("window-modules-demo-wide-light.png"))
        // God's Eye View lifted out: its page says so and offers to slide it back in.
        save(window(model, updater, .godsEye), appearance: NSAppearance(named: .aqua)!, scale: 1, size: NSSize(width: 1040, height: 720),
             to: out.appendingPathComponent("window-godseye-off-light.png"))
        model.settings = ModuleDemo.addOns(before)
        ModuleStore.shared.setDemoAccess(.allowed)
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            save(window(model, updater, .addons), appearance: ap, scale: 1, size: NSSize(width: 1040, height: 1400),
                 to: out.appendingPathComponent("window-addons-demo-\(name).png"))
        }
        model.settings.theme = .light
        save(window(model, updater, .addons), appearance: NSAppearance(named: .aqua)!, scale: 1, size: NSSize(width: 1600, height: 1000),
             to: out.appendingPathComponent("window-addons-demo-wide-light.png"))
        model.settings = before
    }

    // MARK: achievements

    private static func achievementsWindow(_ model: Model, _ updater: Updater) -> NSView {
        let nav = Navigation()
        nav.page = .achievements
        return NSHostingView(rootView: MainView(model: model, nav: nav, updater: updater).background(Color(nsColor: .windowBackgroundColor)))
    }

    private static func achievementsPage(_ model: Model, inspect: String? = nil, selected: Int = 0) -> NSView {
        NSHostingView(rootView: AchievementsPage(model: model, hub: model.achievements, inspect: inspect, selected: selected)
            .background(Color(nsColor: .windowBackgroundColor)))
    }

    /// Lay the Achievements views out once so they ask for their medals, then draw every medal asked for (and wait):
    /// the shots below show them in their first frame.
    private static func primeMedals(model: Model, updater: Updater) {
        let t0 = Date()
        let views: [(NSView, NSSize)] = [
            (achievementsWindow(model, updater), NSSize(width: 1040, height: 2600)),
            (achievementsWindow(model, updater), NSSize(width: 1600, height: 1800)),
            (achievementsPage(model, inspect: "render"), NSSize(width: 900, height: 720)),
            (achievementsPage(model, inspect: "watch"), NSSize(width: 900, height: 720)),
            (achievementsPage(model, selected: 19), NSSize(width: 830, height: 2600)),
        ]
        for (v, sz) in views { lay(v, appearance: NSAppearance(named: .aqua)!, size: sz) }
        MedalStills.shared.drain()
        let r = MedalRenderer.shared
        print(String(format: "medals: shaders %@ in %.0f ms; stills ready after %.1f s", r.compileError == nil ? "compiled" : "FAILED",
                     r.compileMs, Date().timeIntervalSince(t0)))
        if let e = r.compileError { print(e) }
    }

    private static func renderAchievements(model: Model, updater: Updater, out: URL) {
        for (theme, name) in [(Theme.light, "light"), (Theme.dark, "dark")] {
            let ap = NSAppearance(named: theme == .dark ? .darkAqua : .aqua)!
            model.settings.theme = theme
            save(achievementsWindow(model, updater), appearance: ap, scale: 1, size: NSSize(width: 1040, height: 2600),
                 to: out.appendingPathComponent("achievements-tall-\(name).png"))
            save(achievementsPage(model, inspect: "render"), appearance: ap, scale: 1, size: NSSize(width: 900, height: 720),
                 to: out.appendingPathComponent("achievements-inspector-\(name).png"))
        }
        let light = NSAppearance(named: .aqua)!
        model.settings.theme = .light
        save(achievementsWindow(model, updater), appearance: light, scale: 1, size: NSSize(width: 1600, height: 1800),
             to: out.appendingPathComponent("achievements-wide-light.png"))
        save(achievementsPage(model, inspect: "watch"), appearance: light, scale: 1, size: NSSize(width: 900, height: 720),
             to: out.appendingPathComponent("achievements-inspector-watch-light.png"))
        model.settings.theme = .dark
        save(achievementsPage(model, selected: 19), appearance: NSAppearance(named: .darkAqua)!, scale: 1, size: NSSize(width: 830, height: 1500),
             to: out.appendingPathComponent("achievements-secrets-dark.png"))
        medalSheet(out.appendingPathComponent("medals-sheet.png"))
    }

    /// Every tier straight from the renderer: clean, dusty, old and cobwebbed, the reverse and straight on.
    private static func medalSheet(_ url: URL) {
        let px = 240
        var specs: [MedalSpec] = []
        for row in 0..<3 {
            for t in 1...7 {
                let tier = UInt8(t)
                var s = MedalSpec(tier: tier, size: px, time: AchievementLook.stillTime(tier: tier))
                s.seed = Float(t) * 1.3
                s.icon = ["clock", "flame", "gpu", "disk", "globe", "down", "up"][t - 1]
                s.ss = 4
                if row == 1 && tier < 7 { s.dust = 0.35; s.web = 0.25; s.webSeed = Float(t) / 7 }
                if row == 2 {
                    if tier < 7 { s.dust = 0.9; s.web = 1; s.webSeed = Float(t) / 9 + 0.1 }
                    if t == 3 || t == 6 {
                        s.dust = 0.12
                        s.web = 0.2
                        s.yaw = 200
                        s.pitch = -10
                        s.back = MedalBack(title: t == 3 ? "Data Mover" : "Bandwidth", sub: "\(Achievements.tierNames[t - 1]) \u{B7} 5 DEC 2026".uppercased())
                    }
                    if t == 7 { s.yaw = 0; s.pitch = 0; s.ext = 1.24 }
                }
                specs.append(s)
            }
        }
        let imgs = MedalRenderer.shared.images(specs)
        let pad = 12
        let w = 7 * (px + pad) + pad, h = 2 * (3 * (px + pad) + pad)
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return }
        // top half on a dark window background, bottom half on a light one
        let half = h / 2
        ctx.setFillColor(CGColor(srgbRed: 0.12, green: 0.12, blue: 0.13, alpha: 1))
        ctx.fill(CGRect(x: 0, y: half, width: w, height: half))
        ctx.setFillColor(CGColor(srgbRed: 0.95, green: 0.95, blue: 0.96, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: half))
        for (i, img) in imgs.enumerated() {
            guard let img else { continue }
            let col = i % 7, row = i / 7
            for k in 0..<2 {
                let y = h - (k * half + pad + row * (px + pad) + px)
                ctx.draw(img, in: CGRect(x: pad + col * (px + pad), y: y, width: px, height: px))
            }
        }
        guard let cg = ctx.makeImage() else { return }
        let rep = NSBitmapImageRep(cgImage: cg)
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
    }

    /// Put a view in a window and let SwiftUI lay it out (no image).
    private static func lay(_ v: NSView, appearance: NSAppearance, size: NSSize) {
        let win = NSWindow(contentRect: NSRect(origin: .zero, size: size), styleMask: [.borderless], backing: .buffered, defer: false)
        win.appearance = appearance
        win.contentView = v
        v.frame = NSRect(origin: .zero, size: size)
        for _ in 0..<3 {
            v.layoutSubtreeIfNeeded()
            v.displayIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(0.1))
        }
        win.contentView = nil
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
