import AppKit
import Combine
import RMCore

/// Owns the status item: meters drawn in its button, click to pin the panel, hover to
/// peek, right-click for the menu.
@MainActor
final class StatusBarController: NSObject, NSMenuDelegate {
    let item: NSStatusItem
    private let model: Model
    private let meters: MeterView
    private var subs = Set<AnyCancellable>()
    private var hoverTimer: Timer?
    var onClick: (() -> Void)?
    var onHover: ((Bool) -> Void)?
    var menu: () -> NSMenu = { NSMenu() }

    init(model: Model) {
        self.model = model
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        meters = MeterView(model: model)
        super.init()
        item.autosaveName = "ResourceMonitorMeters"
        item.behavior = [.removalAllowed]
        if let b = item.button {
            b.title = ""
            b.target = self
            b.action = #selector(clicked(_:))
            b.sendAction(on: [.leftMouseUp, .rightMouseUp])
            b.setAccessibilityLabel("Resource Monitor")
            meters.frame = b.bounds
            meters.autoresizingMask = [.width, .height]
            b.addSubview(meters)
            let area = NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self, userInfo: nil)
            b.addTrackingArea(area)
        }
        relayout()
        model.ticked.sink { [weak self] in self?.tick() }.store(in: &subs)
        model.$settings.dropFirst().sink { [weak self] _ in
            DispatchQueue.main.async { self?.relayout() }
        }.store(in: &subs)
    }

    private var lastCount = -1

    func relayout() {
        item.length = meters.measure()
        lastCount = model.menuBarMetrics.count
        meters.needsDisplay = true
        updateAccessibility()
    }

    private func tick() {
        // A sensor appeared or vanished after launch: columns change.
        if model.menuBarMetrics.count != lastCount { relayout() }
        meters.refresh()
        if model.samples % 5 == 0 { updateAccessibility() }
    }

    private func updateAccessibility() {
        let text = model.menuBarMetrics.map { "\($0.title) \(model.value($0))" }.joined(separator: ", ")
        item.button?.setAccessibilityValue(text)
        item.button?.toolTip = nil
    }

    var highlighted: Bool {
        get { meters.highlighted }
        set {
            meters.highlighted = newValue
            item.button?.highlight(newValue)
        }
    }

    /// Screen rect of the status item (the panel hangs under it).
    var screenFrame: NSRect? {
        guard let b = item.button, let w = b.window else { return nil }
        return w.convertToScreen(b.convert(b.bounds, to: nil))
    }

    @objc private func clicked(_ sender: NSStatusBarButton) {
        hoverTimer?.invalidate()
        let ev = NSApp.currentEvent
        if ev?.type == .rightMouseUp || ev?.modifierFlags.contains(.control) == true {
            let m = menu()
            m.delegate = self
            item.menu = m
            item.button?.performClick(nil)
            return
        }
        onClick?()
    }

    func menuDidClose(_ menu: NSMenu) {
        // Detach so the next left click reaches `clicked` again.
        item.menu = nil
    }

    @objc func mouseEntered(with event: NSEvent) {
        hoverTimer?.invalidate()
        hoverTimer = Timer.scheduledTimer(withTimeInterval: 0.35, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated { self?.onHover?(true) }
        }
    }

    @objc func mouseExited(with event: NSEvent) {
        hoverTimer?.invalidate()
        onHover?(false)
    }
}
