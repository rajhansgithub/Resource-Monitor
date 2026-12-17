import AppKit
import SwiftUI

/// The one main window. Every entry point (panel links, menu, a second launch, a
/// notification click) navigates it instead of opening another. While it is open the
/// app shows in the Dock and the app switcher; closed, it is a menu bar app again.
@MainActor
final class WindowController: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    private let model: Model
    private let updater: Updater
    let nav = Navigation()

    init(model: Model, updater: Updater) {
        self.model = model
        self.updater = updater
    }

    func show(_ page: Page? = nil) {
        if let p = page { nav.page = p }
        if window == nil {
            let host = NSHostingController(rootView: MainView(model: model, nav: nav, updater: updater))
            let w = NSWindow(contentViewController: host)
            w.title = "Resource Monitor"
            w.styleMask = [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView]
            w.titlebarAppearsTransparent = false
            w.toolbarStyle = .unified
            w.setContentSize(NSSize(width: 1040, height: 720))
            w.minSize = NSSize(width: 760, height: 520)
            w.isReleasedWhenClosed = false
            w.delegate = self
            w.setFrameAutosaveName("ResourceMonitorMain")
            if !w.setFrameUsingName("ResourceMonitorMain") { w.center() }
            window = w
        }
        NSApp.setActivationPolicy(.regular)
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// Open a page by the panel's name for it.
    func show(named name: String) {
        switch name {
        case "cpu", "memory", "gpu", "network", "disk": show(.monitor)
        case "data": show(.data)
        default: show(.overview)
        }
    }

    func windowWillClose(_ notification: Notification) {
        model.monitorOpen = false
        // Back to a menu bar app; free the SwiftUI tree so nothing ticks while hidden.
        NSApp.setActivationPolicy(.accessory)
        DispatchQueue.main.async { [weak self] in
            self?.window?.contentViewController = nil
            self?.window = nil
        }
    }
}
