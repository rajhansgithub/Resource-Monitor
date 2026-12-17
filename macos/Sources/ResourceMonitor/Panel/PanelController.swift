import AppKit
import Combine
import RMCore
import RMSensors

/// Borderless panel on the system's popover material that hangs under the status item.
/// Peek: opens on hover, closes when the pointer leaves the item and the panel.
/// Pinned: a click opens it until a click elsewhere, Esc, or another click on the item.
@MainActor
final class PanelController: NSObject {
    private let model: Model
    private let bar: StatusBarController
    private let panel: NSPanel
    private let effect = NSVisualEffectView()
    let view: PanelView
    private var subs = Set<AnyCancellable>()
    private var outsideMonitor: Any?
    private var keyMonitor: Any?
    private var leaveTimer: Timer?
    private(set) var pinned = false
    var isOpen: Bool { panel.isVisible }
    var onOpenWindow: ((String) -> Void)?
    var onOpened: (() -> Void)?

    init(model: Model, bar: StatusBarController) {
        self.model = model
        self.bar = bar
        view = PanelView(model: model)
        panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: PanelView.width, height: 500),
                        styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        super.init()
        panel.isFloatingPanel = true
        panel.level = .popUpMenu
        panel.hasShadow = true
        panel.backgroundColor = .clear
        panel.isOpaque = false
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .transient, .ignoresCycle, .fullScreenAuxiliary]
        panel.animationBehavior = .utilityWindow
        panel.isReleasedWhenClosed = false

        effect.material = .popover
        effect.state = .active
        effect.blendingMode = .behindWindow
        effect.wantsLayer = true
        effect.layer?.cornerRadius = 12
        effect.layer?.masksToBounds = true
        effect.maskImage = Self.mask(radius: 12)
        panel.contentView = effect
        view.frame = effect.bounds
        view.autoresizingMask = [.width, .height]
        effect.addSubview(view)
        view.onOpenWindow = { [weak self] page in
            self?.close()
            self?.onOpenWindow?(page)
        }
        view.onProcessMenu = { [weak self] p, e in self?.processMenu(p, e) }

        bar.onClick = { [weak self] in self?.clickToggle() }
        bar.onHover = { [weak self] inside in self?.hover(inside) }
        model.ticked.sink { [weak self] in
            guard let self, self.panel.isVisible else { return }
            self.resize()
            self.view.needsDisplay = true
        }.store(in: &subs)
    }

    /// Rounded mask that keeps the vibrancy inside the corners.
    private static func mask(radius r: CGFloat) -> NSImage {
        let d = r * 2 + 1
        let img = NSImage(size: NSSize(width: d, height: d), flipped: false) { rect in
            NSColor.black.setFill()
            NSBezierPath(roundedRect: rect, xRadius: r, yRadius: r).fill()
            return true
        }
        img.capInsets = NSEdgeInsets(top: r, left: r, bottom: r, right: r)
        img.resizingMode = .stretch
        return img
    }

    private func clickToggle() {
        if panel.isVisible && pinned {
            close()
        } else {
            open(pinned: true)
        }
    }

    private func hover(_ inside: Bool) {
        if inside {
            leaveTimer?.invalidate()
            if !panel.isVisible { open(pinned: false) }
        } else if !pinned {
            scheduleLeaveCheck()
        }
    }

    /// Peek mode: close once the pointer is in neither the item nor the panel.
    private func scheduleLeaveCheck() {
        leaveTimer?.invalidate()
        leaveTimer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.pinned, self.panel.isVisible else { self?.leaveTimer?.invalidate(); return }
                let p = NSEvent.mouseLocation
                let inItem = self.bar.screenFrame?.insetBy(dx: -2, dy: -2).contains(p) ?? false
                let inPanel = self.panel.frame.insetBy(dx: -6, dy: -6).contains(p)
                if !inItem && !inPanel {
                    self.leaveTimer?.invalidate()
                    self.close()
                }
            }
        }
    }

    func open(pinned: Bool) {
        self.pinned = pinned
        model.panelOpen = true
        resize()
        view.needsDisplay = true
        if !panel.isVisible {
            panel.alphaValue = 0
            panel.orderFrontRegardless()
            NSAnimationContext.runAnimationGroup { c in
                c.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.12
                panel.animator().alphaValue = 1
            }
            onOpened?()
        }
        bar.highlighted = pinned
        if pinned { installMonitors() } else { scheduleLeaveCheck() }
    }

    func close() {
        leaveTimer?.invalidate()
        removeMonitors()
        pinned = false
        model.panelOpen = false
        bar.highlighted = false
        panel.orderOut(nil)
    }

    private func resize() {
        guard let item = bar.screenFrame else { return }
        let h = view.idealHeight
        let screen = NSScreen.screens.first { $0.frame.contains(CGPoint(x: item.midX, y: item.midY)) } ?? NSScreen.main
        let vis = screen?.visibleFrame ?? item
        var x = item.maxX - PanelView.width + 8
        x = min(max(x, vis.minX + 8), vis.maxX - PanelView.width - 8)
        let y = item.minY - 6 - h
        let f = NSRect(x: x, y: y, width: PanelView.width, height: h)
        if panel.frame != f { panel.setFrame(f, display: true) }
    }

    private func installMonitors() {
        removeMonitors()
        outsideMonitor = NSEvent.addGlobalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown]) { [weak self] _ in
            MainActor.assumeIsolated { self?.close() }
        }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] e in
            if e.keyCode == 53 { MainActor.assumeIsolated { self?.close() }; return nil }
            return e
        }
    }

    private func removeMonitors() {
        if let m = outsideMonitor { NSEvent.removeMonitor(m) }
        if let m = keyMonitor { NSEvent.removeMonitor(m) }
        outsideMonitor = nil
        keyMonitor = nil
    }

    /// Right-click (or click) on an app row: quit, force quit, show in Finder.
    private func processMenu(_ p: ProcStat, _ e: NSEvent) {
        let m = NSMenu()
        let app = NSRunningApplication(processIdentifier: p.pid)
        let quit = NSMenuItem(title: "Quit \(app?.localizedName ?? p.name)", action: #selector(quitApp(_:)), keyEquivalent: "")
        quit.target = self
        quit.representedObject = p.pid
        m.addItem(quit)
        let force = NSMenuItem(title: "Force Quit", action: #selector(forceQuit(_:)), keyEquivalent: "")
        force.target = self
        force.representedObject = p.pid
        m.addItem(force)
        if let path = p.path {
            m.addItem(.separator())
            let show = NSMenuItem(title: "Show in Finder", action: #selector(showInFinder(_:)), keyEquivalent: "")
            show.target = self
            show.representedObject = path
            m.addItem(show)
        }
        NSMenu.popUpContextMenu(m, with: e, for: view)
    }

    @objc private func quitApp(_ sender: NSMenuItem) {
        guard let pid = sender.representedObject as? Int32 else { return }
        let ok = NSRunningApplication(processIdentifier: pid).map { $0.terminate() } ?? (kill(pid, SIGTERM) == 0)
        AchievementHub.current?.taskEnded(ok: ok)
    }

    @objc private func forceQuit(_ sender: NSMenuItem) {
        guard let pid = sender.representedObject as? Int32 else { return }
        let ok = NSRunningApplication(processIdentifier: pid).map { $0.forceTerminate() } ?? (kill(pid, SIGKILL) == 0)
        AchievementHub.current?.taskEnded(ok: ok)
    }

    @objc private func showInFinder(_ sender: NSMenuItem) {
        guard let path = sender.representedObject as? String else { return }
        let url = URL(fileURLWithPath: path)
        if let r = path.range(of: ".app/", options: .backwards) {
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: String(path[..<r.lowerBound]) + ".app")])
        } else {
            NSWorkspace.shared.activateFileViewerSelecting([url])
        }
    }
}
