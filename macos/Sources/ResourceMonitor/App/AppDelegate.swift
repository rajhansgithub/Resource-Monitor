import AppKit
import RMCore

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var model: Model!
    private var engine: Engine!
    private var bar: StatusBarController!
    private var panel: PanelController!
    private var windows: WindowController!
    private let updater = Updater()
    private let notifier = Notifier()
    /// Samples delivered so far and the latest CPU/memory (the CI smoke run checks data flows).
    var smokeReport: String {
        guard let m = model else { return "no model" }
        let bar = m.menuBarMetrics.map(\.rawValue).joined(separator: ",")
        return "samples=\(m.samples) cpu=\(Fmt.percent(m.snap.cpu.total)) mem=\(Fmt.bytes(m.snap.memory.used)) menubar=\(bar) insights=\(m.insights.core.costSummary)"
    }
    var smokeSamples: Int { model?.samples ?? 0 }

    func applicationDidFinishLaunching(_ notification: Notification) {
        Log.write("start v\(AppInfo.version) on \(ProcessInfo.processInfo.operatingSystemVersionString)")
        model = Model()
        engine = Engine(model: model)
        Engines.current = engine
        // A second launch asks this copy to show its window.
        DistributedNotificationCenter.default().addObserver(forName: .init("in.emulsionlabs.ResourceMonitor.show"), object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.windows.show() }
        }
        bar = StatusBarController(model: model)
        panel = PanelController(model: model, bar: bar)
        windows = WindowController(model: model, updater: updater)
        notifier.setUp()
        notifier.onClick = { [weak self] in self?.windows.show(self?.noticePage ?? .overview) }
        engine.onAlert = { [weak self] a in
            Log.write("alert: \(a.title) — \(a.body)")
            self?.noticePage = nil
            self?.notifier.post(a)
        }
        model.insights.onNotice = { [weak self] n in
            self?.noticePage = Page.forInsight(n.key)
            self?.notifier.post(Alert(kind: .cpu, title: n.title, body: n.text))
        }
        model.achievements.onNotice = { [weak self] title, body in
            Log.write("achievement: \(title)")
            self?.noticePage = .achievements
            self?.notifier.post(Alert(kind: .cpu, title: title, body: body))
        }
        panel.onOpenWindow = { [weak self] name in self?.windows.show(named: name) }
        panel.onOpened = { [weak self] in self?.engine.sampleNow() }
        bar.menu = { [weak self] in self?.statusMenu() ?? NSMenu() }
        NSApp.mainMenu = mainMenu()
        updater.onUpdated = { [weak self] v in
            self?.model.achievements.updateInstalled()
            self?.notifier.post(Alert(kind: .cpu, title: "Updated to \(v)", body: "Resource Monitor is up to date."))
        }
        updater.announceIfUpdated()
        engine.start()
        if model.settings.autoUpdate {
            DispatchQueue.main.asyncAfter(deadline: .now() + 20) { [weak self] in self?.updater.check(install: true) }
        }
        if model.settings.firstRun {
            model.settings.firstRun = false
            windows.show(.overview)
        }
        // Interval changes re-arm the timer.
        var lastInterval = model.settings.intervalMs
        subs = model.$settings.sink { [weak self] s in
            if s.intervalMs != lastInterval {
                lastInterval = s.intervalMs
                DispatchQueue.main.async { self?.engine.restart() }
            }
        }
    }

    private var subs: Any?
    /// The Insights page the latest notification points at (nil: an alert, opens Overview).
    private var noticePage: Page?

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        windows.show()
        return true
    }

    func applicationWillTerminate(_ notification: Notification) {
        model?.usage.save()
        model?.insights.flushNow()
        model?.achievements.flush()
        Log.write("exit")
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool { true }

    // MARK: menus

    private func statusMenu() -> NSMenu {
        let m = NSMenu()
        let head = NSMenuItem(title: "Resource Monitor by Emulsion Labs", action: #selector(openWebsite), keyEquivalent: "")
        head.target = self
        m.addItem(head)
        m.addItem(.separator())
        add(m, "Open Resource Monitor…", #selector(openOverview), "o")
        add(m, "Monitor", #selector(openMonitor), "")
        add(m, "God's Eye View", #selector(openGodsEye), "")
        add(m, "Settings…", #selector(openSettings), ",")
        m.addItem(.separator())
        add(m, "Activity Monitor", #selector(openActivityMonitor), "")
        add(m, "Check for Updates…", #selector(checkUpdates), "")
        m.addItem(.separator())
        add(m, "Quit Resource Monitor", #selector(quit), "q")
        return m
    }

    @discardableResult
    private func add(_ m: NSMenu, _ title: String, _ sel: Selector, _ key: String) -> NSMenuItem {
        let i = NSMenuItem(title: title, action: sel, keyEquivalent: key)
        i.target = self
        m.addItem(i)
        return i
    }

    private func mainMenu() -> NSMenu {
        let main = NSMenu()
        let appItem = NSMenuItem()
        main.addItem(appItem)
        let app = NSMenu()
        add(app, "About Resource Monitor", #selector(openAbout), "")
        add(app, "Check for Updates…", #selector(checkUpdates), "")
        app.addItem(.separator())
        add(app, "Settings…", #selector(openSettings), ",")
        app.addItem(.separator())
        app.addItem(withTitle: "Hide Resource Monitor", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        let others = app.addItem(withTitle: "Hide Others", action: #selector(NSApplication.hideOtherApplications(_:)), keyEquivalent: "h")
        others.keyEquivalentModifierMask = [.command, .option]
        app.addItem(withTitle: "Show All", action: #selector(NSApplication.unhideAllApplications(_:)), keyEquivalent: "")
        app.addItem(.separator())
        add(app, "Quit Resource Monitor", #selector(quit), "q")
        appItem.submenu = app

        let editItem = NSMenuItem()
        main.addItem(editItem)
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "Z")
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit

        let viewItem = NSMenuItem()
        main.addItem(viewItem)
        let view = NSMenu(title: "View")
        add(view, "Overview", #selector(openOverview), "1")
        add(view, "Monitor", #selector(openMonitor), "2")
        add(view, "Data", #selector(openData), "3")
        view.addItem(.separator())
        view.addItem(withTitle: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f").keyEquivalentModifierMask = [.command, .control]
        viewItem.submenu = view

        let winItem = NSMenuItem()
        main.addItem(winItem)
        let win = NSMenu(title: "Window")
        win.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        win.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        win.addItem(withTitle: "Zoom", action: #selector(NSWindow.performZoom(_:)), keyEquivalent: "")
        winItem.submenu = win
        NSApp.windowsMenu = win
        return main
    }

    @objc private func openWebsite() { NSWorkspace.shared.open(AppInfo.website) }
    @objc private func openOverview() { windows.show(.overview) }
    @objc private func openMonitor() { windows.show(.monitor) }
    @objc private func openGodsEye() {
        // Lifted out in Settings › Modules: show the page that says so instead of the window.
        if model.settings.moduleOn(.godsEye) { GodsEye.shared.open(model: model) } else { windows.show(.godsEye) }
    }
    @objc private func openData() { windows.show(.data) }
    @objc private func openSettings() { windows.show(.general) }
    @objc private func openAbout() { windows.show(.about) }
    @objc private func checkUpdates() { windows.show(.about); updater.check(install: true) }
    @objc private func quit() { NSApp.terminate(nil) }
    @objc private func openActivityMonitor() {
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.ActivityMonitor") {
            NSWorkspace.shared.openApplication(at: url, configuration: .init())
        }
    }
}
