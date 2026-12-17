import AppKit
import Combine
import RMCore
import RMSensors
import SwiftUI
import WebKit

/// God's Eye View: the 3D world of the computer (the same self-contained WebGL page the Windows
/// app ships, three.js and fonts inlined, works offline), in its own window.
///
/// The page is copied to Application Support/ResourceMonitor/gods-eye/ (it loads its theme and
/// data scripts from beside itself). While the window is open every sample is pushed straight
/// into the page (`gevFeed({...})`) and also written to `gods-eye-data.js`, which the page polls.
/// Closed, nothing runs: the web view is torn down.
@MainActor
final class GodsEye: NSObject, NSWindowDelegate {
    static let shared = GodsEye()

    private var window: NSWindow?
    private var web: WKWebView?
    private var sub: AnyCancellable?
    private weak var model: Model?

    var isOpen: Bool { window != nil }

    static var dir: URL { Paths.support.appendingPathComponent("gods-eye", isDirectory: true) }

    func open(model: Model) {
        self.model = model
        if let w = window {
            w.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            return
        }
        let dir = Self.dir
        guard let src = Bundle.main.url(forResource: "gods-eye-view", withExtension: "html") else {
            Log.write("God's Eye View: page missing from the app bundle")
            return
        }
        let fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let page = dir.appendingPathComponent("gods-eye-view.html")
        if !fm.contentsEqual(atPath: src.path, andPath: page.path) {
            try? fm.removeItem(at: page)
            try? fm.copyItem(at: src, to: page)
        }
        try? Data("gevTheme({id:\"flash\",flash:1});\n".utf8).write(to: dir.appendingPathComponent("gods-eye-theme.js"), options: .atomic)
        writeFeed()

        let cfg = WKWebViewConfiguration()
        cfg.preferences.setValue(true, forKey: "allowFileAccessFromFileURLs")
        cfg.mediaTypesRequiringUserActionForPlayback = []
        let web = WKWebView(frame: .zero, configuration: cfg)
        web.setValue(false, forKey: "drawsBackground")
        web.loadFileURL(page, allowingReadAccessTo: dir)
        self.web = web

        let screen = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let w = NSWindow(contentRect: screen.insetBy(dx: screen.width * 0.06, dy: screen.height * 0.06),
                         styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                         backing: .buffered, defer: false)
        w.title = "God's Eye View"
        w.titlebarAppearsTransparent = true
        w.backgroundColor = .black
        w.contentView = web
        w.collectionBehavior.insert(.fullScreenPrimary)
        w.isReleasedWhenClosed = false
        w.delegate = self
        w.setFrameAutosaveName("GodsEyeView")
        window = w
        model.godsEyeOpen = true
        sub = model.ticked.sink { [weak self] in
            MainActor.assumeIsolated { self?.push() }
        }
        NSApp.setActivationPolicy(.regular)
        w.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// Close the window (its module was switched off in Settings › Modules).
    func close() { window?.close() }

    func windowWillClose(_ notification: Notification) {
        sub = nil
        model?.godsEyeOpen = false
        web?.stopLoading()
        DispatchQueue.main.async { [weak self] in
            self?.window?.contentView = nil
            self?.web = nil
            self?.window = nil
            if NSApp.windows.allSatisfy({ !$0.isVisible || $0 is NSPanel }) {
                NSApp.setActivationPolicy(.accessory)
            }
        }
    }

    /// Capture the page as it is now (CI checks the 3D scene loads in WebKit), then close.
    func snapshot(to url: URL, done: @escaping () -> Void) {
        guard let web else { done(); return }
        web.evaluateJavaScript("[typeof THREE, !!document.querySelector('canvas'), document.title].join(' | ')") { r, e in
            print("God's Eye View page: \(r.map { "\($0)" } ?? "?") \(e.map { "error \($0)" } ?? "")")
        }
        web.takeSnapshot(with: nil) { img, err in
            if let img, let tiff = img.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
               let png = rep.representation(using: .png, properties: [:]) {
                try? png.write(to: url)
            } else {
                print("God's Eye View snapshot failed: \(err.map { "\($0)" } ?? "no image")")
            }
            MainActor.assumeIsolated {
                self.window?.close()
                done()
            }
        }
    }

    private func push() {
        guard let js = feedJS() else { return }
        web?.evaluateJavaScript(js, completionHandler: nil)
        writeFeed(js)
    }

    private func writeFeed(_ js: String? = nil) {
        guard let line = js ?? feedJS() else { return }
        let dir = Self.dir
        try? Data((line + "\n").utf8).write(to: dir.appendingPathComponent("gods-eye-data.js"), options: .atomic)
    }

    /// One line of JavaScript, the same `gevFeed` call the Windows app writes.
    private func feedJS() -> String? {
        guard let m = model else { return nil }
        let s = m.snap
        let today = m.usage.get(Day.today())
        var j = String(format: "gevFeed({down:%.0f,up_now:%.0f,today:%llu,up:%llu,ram:%.1f",
                       s.net.downBps, s.net.upBps, today.recv, today.sent, s.memory.percent)
        var seen: [String] = []
        for p in (s.topIO.isEmpty ? s.topCPU : s.topIO) {
            let n = p.name.lowercased()
            if !n.isEmpty && !seen.contains(n) { seen.append(n) }
            if seen.count == 6 { break }
        }
        if !seen.isEmpty {
            j += ",apps:[" + seen.enumerated().map { "[\(Self.jsString($1)),\(6 - $0)]" }.joined(separator: ",") + "]"
        }
        if let best = m.usage.days.max(by: { $0.value.total < $1.value.total }), best.value.total > 0 {
            let (y, mo, d) = Day.ymd(best.key)
            j += ",peak:[\(best.value.total),\(Self.jsString(String(format: "%04d-%02d-%02d", y, mo, d)))]"
        }
        return j + "});"
    }

    static func jsString(_ s: String) -> String {
        var o = "\""
        for c in s.unicodeScalars {
            switch c {
            case "\"": o += "\\\""
            case "\\": o += "\\\\"
            case "<": o += "\\u003c"
            default: if c.value >= 0x20 { o.unicodeScalars.append(c) }
            }
        }
        return o + "\""
    }
}

/// Sidebar page: what God's Eye View is, live readings it shows, and the button that opens it.
struct GodsEyePage: View {
    @ObservedObject var model: Model

    var body: some View {
        let s = model.snap
        let today = model.usage.get(Day.today())
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Card(title: "God's Eye View", trailing: model.godsEyeOpen ? "OPEN" : "") {
                    HStack(alignment: .center, spacing: 20) {
                        Image(systemName: "cube.transparent")
                            .font(.system(size: 54, weight: .thin))
                            .foregroundStyle(.secondary)
                        VStack(alignment: .leading, spacing: 6) {
                            Text("A 3D world of your computer. Data flows along the real lanes, downloads and uploads apart. Zoom all the way into the chip.")
                                .fixedSize(horizontal: false, vertical: true)
                            Text("Double-click or press F to focus a part. X-ray is one button.")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 12)
                        Button(model.godsEyeOpen ? "Show Window" : "Open God's Eye View") {
                            GodsEye.shared.open(model: model)
                        }
                        .controlSize(.large)
                        .keyboardShortcut("g", modifiers: [.command, .shift])
                    }
                }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 200), spacing: 16, alignment: .top)], spacing: 16) {
                    Card(title: "Download now") { big(Fmt.speed(s.net.downBps, model.settings.unit)) }
                    Card(title: "Upload now") { big(Fmt.speed(s.net.upBps, model.settings.unit)) }
                    Card(title: "Today") { big("▼ \(Fmt.bytes(today.recv))  ▲ \(Fmt.bytes(today.sent))") }
                    Card(title: "Memory") { big(Fmt.percent(s.memory.percent)) }
                }
                Text("These readings feed the 3D view live while it is open. Nothing leaves this Mac.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            .padding(20)
        }
    }

    private func big(_ t: String) -> some View {
        Text(t).font(.system(size: 22, weight: .light, design: .rounded)).monospacedDigit()
            .lineLimit(1).minimumScaleFactor(0.6)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}
