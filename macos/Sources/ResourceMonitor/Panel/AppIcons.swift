import AppKit
import RMSensors
import UniformTypeIdentifiers

/// App icons for process rows: the owning .app's icon when the executable lives in a
/// bundle, else a generic executable glyph. Cached per path.
@MainActor
final class AppIcons {
    static let shared = AppIcons()
    private var cache: [String: NSImage] = [:]
    private lazy var generic: NSImage = NSWorkspace.shared.icon(for: .unixExecutable)

    func image(for p: ProcStat) -> NSImage {
        guard let path = p.path, !path.isEmpty else { return generic }
        if let i = cache[path] { return i }
        var img = generic
        if let r = path.range(of: ".app/", options: .backwards) {
            let bundle = String(path[..<r.lowerBound]) + ".app"
            img = NSWorkspace.shared.icon(forFile: bundle)
        }
        img.size = NSSize(width: 32, height: 32)
        if cache.count > 400 { cache.removeAll() }
        cache[path] = img
        return img
    }

    func draw(_ p: ProcStat, in r: CGRect, g: CGContext) {
        let img = image(for: p)
        guard let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return }
        g.saveGState()
        g.translateBy(x: r.minX, y: r.maxY)
        g.scaleBy(x: 1, y: -1)
        g.interpolationQuality = .high
        g.draw(cg, in: CGRect(origin: .zero, size: r.size))
        g.restoreGState()
    }
}
