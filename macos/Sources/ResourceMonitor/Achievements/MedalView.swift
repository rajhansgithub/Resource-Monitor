import AppKit
import Metal
import MetalKit
import QuartzCore
import RMCore
import SwiftUI

// MARK: - stills

/// Medal stills for the page (tiles, the tier row, the room), drawn offscreen in batches and kept. A view asks for an
/// image; a miss is queued and the queue drawn in one command buffer on the next turn of the run loop (or once the
/// shaders are compiled), then `rev` bumps and the views redraw. Main thread only.
final class MedalStills: ObservableObject {
    static let shared = MedalStills()
    @Published private(set) var rev = 0
    private var cache: [MedalSpec: NSImage] = [:]
    private var order: [MedalSpec] = []
    private var queued: [MedalSpec] = []
    /// Drawn and came back empty: not asked for again.
    private var dud = Set<MedalSpec>()
    private var scheduled = false
    private var flushing = false
    /// The renderer could not start (no Metal, or the shaders failed): views draw a flat stand-in.
    var failed: Bool { !MedalRenderer.shared.available || MedalRenderer.shared.compileError != nil }

    func image(_ s: MedalSpec) -> NSImage? {
        if let i = cache[s] { return i }
        if failed || dud.contains(s) { return nil }
        if !queued.contains(s) { queued.append(s) }
        schedule()
        return nil
    }

    private func schedule() {
        guard !scheduled else { return }
        scheduled = true
        MedalRenderer.shared.warm { [weak self] in
            self?.flush()
        }
    }

    /// The masks are worked out off the main thread first; then one command buffer draws the batch.
    private func flush() {
        scheduled = false
        guard !flushing, !queued.isEmpty else { return }
        flushing = true
        let batch = queued
        queued = []
        MedalRenderer.shared.preloadMasks(batch) { [weak self] in
            guard let self else { return }
            self.store(batch, MedalRenderer.shared.images(batch))
            self.flushing = false
            self.rev &+= 1
            if !self.queued.isEmpty { self.schedule() }
        }
    }

    private func store(_ specs: [MedalSpec], _ imgs: [CGImage?]) {
        for (s, i) in zip(specs, imgs) {
            guard let i else { dud.insert(s); continue }
            cache[s] = NSImage(cgImage: i, size: NSSize(width: CGFloat(s.size) / 2, height: CGFloat(s.size) / 2))
            order.append(s)
        }
        if order.count > 400 {
            for s in order.prefix(order.count - 300) { cache[s] = nil }
            order.removeFirst(order.count - 300)
        }
    }

    /// Draw everything asked for so far now, waiting for the shaders (CI snapshots).
    func drain() {
        guard MedalRenderer.shared.waitReady(timeout: 240) else { return }
        let deadline = Date().addingTimeInterval(60)
        while flushing && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
        let batch = queued
        queued = []
        if !batch.isEmpty { store(batch, MedalRenderer.shared.images(batch)) }
        rev &+= 1
    }

    /// Draw these now and wait (CI snapshots: the page must show its medals in the first frame).
    func preload(_ specs: [MedalSpec]) {
        guard MedalRenderer.shared.waitReady(timeout: 120) else { return }
        let missing = Array(Set(specs.filter { cache[$0] == nil }))
        if missing.isEmpty { return }
        store(missing, MedalRenderer.shared.images(missing))
        rev &+= 1
    }
}

/// A medal still at `pt` points (drawn at 2x), or a flat stand-in in the tier colour while it is not ready.
struct MedalStill: View {
    var spec: MedalSpec
    var pt: CGFloat
    var dim = false
    @ObservedObject private var stills = MedalStills.shared

    var body: some View {
        let _ = stills.rev
        Group {
            if let img = stills.image(spec) {
                Image(nsImage: img).resizable().interpolation(.high).antialiased(true)
            } else {
                Circle()
                    .fill(AchievementColors.tier(spec.tier).opacity(stills.failed ? 0.55 : 0.18))
                    .padding(pt * 0.12)
            }
        }
        .frame(width: pt, height: pt)
        .saturation(dim ? 0 : 1)
        .opacity(dim ? 0.45 : 1)
        .accessibilityHidden(true)
    }
}

// MARK: - live

/// The live medal: a Metal view that draws the coin at the display's frame rate while it moves and stops drawing
/// when it is still. Drag to turn it (it keeps turning a little after you let go), click to flip it over, pinch or
/// scroll to zoom, Option-drag back and forth to rub the dust off.
final class MedalMTKView: MTKView {
    var spec: MedalSpec { didSet { if spec != oldValue { wake() } } }
    /// One rub stroke finished (Option-drag reversed direction three times).
    var onRub: (() -> Void)?

    private let renderer = MedalRenderer.shared
    private var yaw: Float = -24
    private var pitch: Float = 10
    private var vYaw: Float = 0
    private var vPitch: Float = 0
    private var ext: Float = 1.24
    private var flipTo: Float?
    private var dragging = false
    private var moved: CGFloat = 0
    private var rubbing = false
    private var rubDir: CGFloat = 0
    private var rubTurns = 0
    private var lastFrame = CACurrentMediaTime()
    private var idleSince = CACurrentMediaTime()
    private let born = CACurrentMediaTime()
    private var agePx = 0
    private var frameMs = 0.0
    private var preloading = false
    private var occlusion: NSObjectProtocol?

    init(spec: MedalSpec) {
        self.spec = spec
        super.init(frame: .zero, device: MedalRenderer.shared.device)
        colorPixelFormat = renderer.format
        framebufferOnly = true
        clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        layer?.isOpaque = false
        (layer as? CAMetalLayer)?.colorspace = CGColorSpace(name: CGColorSpace.sRGB)
        preferredFramesPerSecond = 120
        enableSetNeedsDisplay = false
        isPaused = true
        autoResizeDrawable = true
        renderer.warm { [weak self] in MainActor.assumeIsolated { self?.wake() } }
    }

    required init(coder: NSCoder) { fatalError() }

    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let occlusion { NotificationCenter.default.removeObserver(occlusion) }
        occlusion = nil
        guard let w = window else { isPaused = true; return }
        occlusion = NotificationCenter.default.addObserver(forName: NSWindow.didChangeOcclusionStateNotification, object: w, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                if self.window?.occlusionState.contains(.visible) == true { self.wake() } else { self.isPaused = true }
            }
        }
        wake()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        agePx = 0
        wake()
    }

    /// Draw again for a while (the idle sway fades out over 6 s, then the view stops).
    func wake() {
        guard window != nil, renderer.available else { return }
        idleSince = CACurrentMediaTime()
        lastFrame = idleSince
        if isPaused { isPaused = false }
    }

    private func noteFrame(_ ms: Double) { frameMs = frameMs * 0.8 + ms * 0.2 }

    // MARK: input

    override func mouseDown(with e: NSEvent) {
        dragging = true
        moved = 0
        rubbing = e.modifierFlags.contains(.option)
        rubDir = 0
        rubTurns = 0
        vYaw = 0
        vPitch = 0
        flipTo = nil
        wake()
    }

    override func mouseDragged(with e: NSEvent) {
        moved += abs(e.deltaX) + abs(e.deltaY)
        if rubbing || e.modifierFlags.contains(.option) {
            rubbing = true
            let d = e.deltaX
            if abs(d) > 1.5 {
                let dir: CGFloat = d > 0 ? 1 : -1
                if rubDir != 0 && dir != rubDir {
                    rubTurns += 1
                    if rubTurns % 3 == 0 { onRub?() }
                }
                rubDir = dir
            }
            wake()
            return
        }
        let dy = Float(e.deltaX) * 0.5, dp = Float(e.deltaY) * 0.4
        yaw += dy
        pitch = min(max(pitch + dp, -70), 70)
        vYaw = dy * 60
        vPitch = dp * 60
        wake()
    }

    override func mouseUp(with e: NSEvent) {
        dragging = false
        if moved < 4 && !rubbing {
            // a click: turn it over
            let half = (yaw / 180).rounded(.down) * 180
            flipTo = half + 180 + (yaw - half > 90 ? 180 : 0)
            vYaw = 0
            vPitch = 0
        }
        rubbing = false
        wake()
    }

    override func scrollWheel(with e: NSEvent) {
        let d = Float(e.hasPreciseScrollingDeltas ? e.scrollingDeltaY : e.scrollingDeltaY * 8)
        ext = min(max(ext * exp(-d * 0.004), 0.7), 1.9)
        wake()
    }

    override func magnify(with e: NSEvent) {
        ext = min(max(ext / Float(1 + e.magnification), 0.7), 1.9)
        wake()
    }

    // MARK: frames

    override func draw(_ dirtyRect: NSRect) {
        let now = CACurrentMediaTime()
        let dt = Float(min(max(now - lastFrame, 0), 0.1))
        lastFrame = now
        let idle = now - idleSince
        // motion: inertia, the flip, then the idle sway
        if !dragging {
            if let to = flipTo {
                yaw += (to - yaw) * (1 - exp(-6.5 * dt))
                if abs(to - yaw) < 0.05 { yaw = to; flipTo = nil }
            } else {
                yaw += vYaw * dt
                pitch = min(max(pitch + vPitch * dt, -70), 70)
                let k = exp(-4 * dt)
                vYaw *= k
                vPitch *= k
                if abs(vYaw) < 0.5 { vYaw = 0 }
                if abs(vPitch) < 0.5 { vPitch = 0 }
            }
        }
        let moving = dragging || flipTo != nil || vYaw != 0 || vPitch != 0
        if moving { idleSince = now }
        let fade = Float(max(0, 1 - idle / 6))
        let st = Float(now - idleSince)
        let swayY = 5 * sin(0.4 * st) * fade, swayP = 2 * sin(0.29 * st) * fade

        let scale = window?.backingScaleFactor ?? 2
        let px = Int(min(bounds.width, bounds.height) * scale)
        guard px >= 8, renderer.ready, let queue = renderer.queue, let cmd = queue.makeCommandBuffer() else {
            if idle > 6 && !moving { isPaused = true }
            return
        }
        if !renderer.masksReady(spec) {
            // the engraving is worked out off the main thread; draw once it is there
            if !preloading {
                preloading = true
                renderer.preloadMasks([spec]) { [weak self] in
                    MainActor.assumeIsolated {
                        self?.preloading = false
                        self?.wake()
                    }
                }
            }
            return
        }
        if agePx == 0 { agePx = px }
        var s = spec
        s.size = px
        s.agePx = agePx
        s.yaw = yaw + swayY
        s.pitch = pitch + swayP
        s.ext = ext
        s.time = spec.time + Float(now - born)
        // full quality at rest; fewer samples while it moves if frames are slow
        s.ss = !moving ? 4 : (frameMs > 9 ? 1 : 2)
        guard let pass = currentRenderPassDescriptor, let drawable = currentDrawable else { return }
        // masks and the age layer first (their passes go ahead of the medal's in this command buffer)
        let prepared = renderer.prepare(s, cmd: cmd)
        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else {
            cmd.commit()
            return
        }
        let x = (Double(drawableSize.width) - Double(px)) / 2, y = (Double(drawableSize.height) - Double(px)) / 2
        renderer.encode(s, prepared, into: enc, x: x.rounded(), y: y.rounded())
        enc.endEncoding()
        cmd.present(drawable)
        cmd.addCompletedHandler { [weak self] c in
            let ms = (c.gpuEndTime - c.gpuStartTime) * 1000
            DispatchQueue.main.async { MainActor.assumeIsolated { self?.noteFrame(ms) } }
        }
        cmd.commit()
        if idle > 6 && !moving {
            isPaused = true
        }
    }
}

/// SwiftUI wrapper of the live medal. In CI snapshots (`stillOnly`) it shows a still of the same view instead (a
/// window snapshot cannot read a Metal layer).
struct MedalLive: View {
    var spec: MedalSpec
    var pt: CGFloat
    var onRub: () -> Void = {}
    static var stillOnly = false

    var body: some View {
        if Self.stillOnly || !MedalRenderer.shared.available {
            var s = spec
            s.size = Int(pt * 2)
            s.yaw = -24
            s.pitch = 10
            return AnyView(MedalStill(spec: s, pt: pt))
        }
        return AnyView(MedalLiveRep(spec: spec, onRub: onRub).frame(width: pt, height: pt))
    }
}

private struct MedalLiveRep: NSViewRepresentable {
    var spec: MedalSpec
    var onRub: () -> Void

    func makeNSView(context: Context) -> MedalMTKView {
        let v = MedalMTKView(spec: spec)
        v.onRub = onRub
        return v
    }

    func updateNSView(_ v: MedalMTKView, context: Context) {
        var s = spec
        s.size = v.spec.size
        v.spec = s
        v.onRub = onRub
    }
}
