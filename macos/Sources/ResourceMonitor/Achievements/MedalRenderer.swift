import AppKit
import Metal
import RMCore

/// The name, tier and date engraved on a coin's reverse.
struct MedalBack: Hashable {
    var title: String
    var sub: String
}

/// One medal to draw: the Dial family coin (Bronze to Platinum hold a CPU die with the badge's icon etched on it,
/// Diamond and Ruby a stone in a raised collet, Emulsion the bubble in an open ring). Mirrors `gpu::Params` +
/// `gpu::Coin` of the Windows app.
struct MedalSpec: Hashable {
    /// 1...7: Bronze, Silver, Gold, Platinum, Diamond, Ruby, Emulsion.
    var tier: UInt8
    /// Side of the square in pixels.
    var size: Int
    var time: Float
    var seed: Float = 0
    /// Orientation in degrees: yaw about the screen's vertical axis, then pitch about the horizontal.
    var yaw: Float = 28
    var pitch: Float = -16
    /// Camera half-size in coin radii.
    var ext: Float = 1.14
    /// Samples per pixel: 1, 2 or 4.
    var ss: Int = 4
    /// Age (0...1 each, already through `AchievementLook.liveWear`), and the medal's own cobweb seed.
    var dust: Float = 0
    var webSeed: Float = 0
    var web: Float = 0
    /// Icon etched on the die (metals only).
    var icon: String?
    /// Tier text round the front.
    var ring = true
    /// Name on the reverse.
    var back: MedalBack?
    /// The size the dust and cobweb are drawn for (0 = `size`): the live view keeps it while it drops pixels.
    var agePx = 0

    var stone: Int { tier == 5 ? 1 : tier == 6 ? 2 : tier >= 7 ? 3 : 0 }
    var aged: Bool { tier < 7 && dust + web * 1.3 >= 0.002 }
}

/// Mirrors `struct Uni` in the shader: nine float4 rows.
private struct MedalUni {
    var a = SIMD4<Float>(repeating: 0)
    var b = SIMD4<Float>(repeating: 0)
    var c = SIMD4<Float>(repeating: 0)
    var d = SIMD4<Float>(repeating: 0)
    var e = SIMD4<Float>(repeating: 0)
    var r0 = SIMD4<Float>(repeating: 0)
    var r1 = SIMD4<Float>(repeating: 0)
    var r2 = SIMD4<Float>(repeating: 0)
    var m2 = SIMD4<Float>(repeating: 0)
}

/// The Metal side of the medals: one device and queue for the app, the shader library compiled once at run time
/// (off the main thread), seven pipelines (the coin's four stones and its two age-layer programs as function
/// constants, plus the bubble), the engraving masks as mipmapped textures, and the age layers kept per medal.
///
/// Draws either into a view's drawable (`encode`, the live medal) or offscreen into images (`images`, the stills of
/// the page and the CI snapshots). Nothing runs unless something asks for a frame.
final class MedalRenderer: @unchecked Sendable {
    static let shared = MedalRenderer()

    let device: MTLDevice?
    let queue: MTLCommandQueue?
    let format: MTLPixelFormat = .bgra8Unorm

    private let lock = NSLock()
    private var coinPipes: [Int: MTLRenderPipelineState] = [:]
    private var bubblePipe: MTLRenderPipelineState?
    private var started = false
    private var done = false
    private let doneSema = DispatchSemaphore(value: 0)
    private(set) var compileError: String?
    private(set) var compileMs: Double = 0
    private var waiters: [() -> Void] = []

    // Main thread only from here.
    private var dummy: MTLTexture?
    private var icons: [String: MTLTexture] = [:]
    private var rings: [UInt8: MTLTexture] = [:]
    private var backs: [MedalBack: (tex: MTLTexture, stamp: UInt64)] = [:]
    private var ages: [AgeKey: (tex: MTLTexture, stamp: UInt64)] = [:]
    private var frame: UInt64 = 0
    /// Engraving masks worked out off the main thread, waiting to become textures (guarded by `lock`).
    private var bytes: [MaskKey: [UInt8]] = [:]

    /// An engraving mask: the icon etched on the die, the tier text round the front, the words on the reverse.
    enum MaskKey: Hashable {
        case icon(String)
        case ring(UInt8)
        case back(MedalBack)
    }

    private struct AgeKey: Hashable {
        let geo: Int
        let n: Int
        let dust: Float
        let seed: Float
        let web: Float
        let ringTier: UInt8
    }

    private init() {
        device = MTLCreateSystemDefaultDevice()
        queue = device?.makeCommandQueue()
        queue?.label = "medals"
    }

    var available: Bool { device != nil && queue != nil }

    /// Every pipeline compiled.
    var ready: Bool {
        lock.lock(); defer { lock.unlock() }
        return done && compileError == nil
    }

    /// Start compiling (once). `then` runs on the main thread when it is done (also after a failure).
    func warm(then: (() -> Void)? = nil) {
        lock.lock()
        if done {
            lock.unlock()
            if let then { DispatchQueue.main.async(execute: then) }
            return
        }
        if let then { waiters.append(then) }
        let first = !started
        started = true
        lock.unlock()
        guard first else { return }
        guard let device else {
            finish(error: "no Metal device", ms: 0)
            return
        }
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            let t0 = DispatchTime.now().uptimeNanoseconds
            do {
                let opts = MTLCompileOptions()
                let lib = try device.makeLibrary(source: MedalShaders.source, options: opts)
                guard let vs = lib.makeFunction(name: "medal_vs") else { throw Fail.missing("medal_vs") }
                func pipe(_ fs: MTLFunction, _ label: String) throws -> MTLRenderPipelineState {
                    let d = MTLRenderPipelineDescriptor()
                    d.label = label
                    d.vertexFunction = vs
                    d.fragmentFunction = fs
                    let ca = d.colorAttachments[0]!
                    ca.pixelFormat = self.format
                    ca.isBlendingEnabled = true
                    ca.rgbBlendOperation = .add
                    ca.alphaBlendOperation = .add
                    ca.sourceRGBBlendFactor = .one
                    ca.sourceAlphaBlendFactor = .one
                    ca.destinationRGBBlendFactor = .oneMinusSourceAlpha
                    ca.destinationAlphaBlendFactor = .oneMinusSourceAlpha
                    return try device.makeRenderPipelineState(descriptor: d)
                }
                func consts(_ stone: Int, _ layer: Bool) -> MTLFunctionConstantValues {
                    let cv = MTLFunctionConstantValues()
                    var st = Int32(stone), ly = layer
                    cv.setConstantValue(&st, type: .int, index: 0)
                    cv.setConstantValue(&ly, type: .bool, index: 1)
                    return cv
                }
                // (stone, layer): the coin's programs; key 100 = the bubble. Compiled side by side.
                let variants: [(Int, Bool)] = [(0, false), (1, false), (2, false), (3, false), (0, true), (1, true), (-1, false)]
                var made = [MTLRenderPipelineState?](repeating: nil, count: variants.count)
                var errors = [String?](repeating: nil, count: variants.count)
                let slots = NSLock()
                DispatchQueue.concurrentPerform(iterations: variants.count) { i in
                    let (st, ly) = variants[i]
                    do {
                        let name = st < 0 ? "bubble_fs" : "coin_fs"
                        let fs = try lib.makeFunction(name: name, constantValues: consts(max(st, 0), ly))
                        let p = try pipe(fs, st < 0 ? "bubble" : "coin \(st)\(ly ? " layer" : "")")
                        slots.lock(); made[i] = p; slots.unlock()
                    } catch {
                        slots.lock(); errors[i] = "\(error)"; slots.unlock()
                    }
                }
                if let e = errors.compactMap({ $0 }).first { throw Fail.missing(e) }
                lock.lock()
                for (i, (st, ly)) in variants.enumerated() {
                    if st < 0 { bubblePipe = made[i] } else { coinPipes[st * 2 + (ly ? 1 : 0)] = made[i] }
                }
                lock.unlock()
                finish(error: nil, ms: Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e6)
            } catch {
                finish(error: "\(error)", ms: Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e6)
            }
        }
    }

    private enum Fail: Error, CustomStringConvertible {
        case missing(String)
        var description: String { if case .missing(let s) = self { return s }; return "" }
    }

    private func finish(error: String?, ms: Double) {
        lock.lock()
        compileError = error
        compileMs = ms
        done = true
        let w = waiters
        waiters = []
        lock.unlock()
        doneSema.signal()
        if let error { NSLog("medals: shader compile failed: %@", error) }
        DispatchQueue.main.async { w.forEach { $0() } }
    }

    /// Block until the compile finished (snapshots, self-test). False on a failure or timeout.
    func waitReady(timeout: Double) -> Bool {
        warm()
        lock.lock()
        let d = done
        lock.unlock()
        if !d {
            if doneSema.wait(timeout: .now() + timeout) == .timedOut { return false }
            doneSema.signal()
        }
        return ready
    }

    private func coinPipe(stone: Int, layer: Bool) -> MTLRenderPipelineState? {
        lock.lock(); defer { lock.unlock() }
        return coinPipes[stone * 2 + (layer ? 1 : 0)]
    }

    private var bubble: MTLRenderPipelineState? {
        lock.lock(); defer { lock.unlock() }
        return bubblePipe
    }

    // MARK: - masks

    private func keys(_ s: MedalSpec) -> [MaskKey] {
        var k: [MaskKey] = []
        if s.tier <= 4, let i = s.icon { k.append(.icon(i)) }
        if s.ring { k.append(.ring(s.tier)) }
        if let b = s.back { k.append(.back(b)) }
        return k
    }

    private static func make(_ k: MaskKey) -> [UInt8] {
        switch k {
        case .icon(let n): return AchievementIcons.mask(n)
        case .ring(let t): return MedalMasks.ring(tier: t)
        case .back(let b): return MedalMasks.back(title: b.title, sub: b.sub)
        }
    }

    /// Main thread: is this mask a texture already, or worked out and waiting?
    private func have(_ k: MaskKey) -> Bool {
        switch k {
        case .icon(let n): if icons[n] != nil { return true }
        case .ring(let t): if rings[t] != nil { return true }
        case .back(let b): if backs[b] != nil { return true }
        }
        lock.lock(); defer { lock.unlock() }
        return bytes[k] != nil
    }

    private func takeBytes(_ k: MaskKey) -> [UInt8] {
        lock.lock()
        let b = bytes.removeValue(forKey: k)
        lock.unlock()
        return b ?? Self.make(k)
    }

    /// Main thread: every mask this medal needs is ready (drawing it costs no CPU work).
    func masksReady(_ s: MedalSpec) -> Bool { keys(s).allSatisfy(have) }

    /// Work out the masks these medals still need on other threads (text and distance fields are CPU work), then
    /// run `then` on the main thread.
    func preloadMasks(_ specs: [MedalSpec], then: @escaping () -> Void) {
        let need = Array(Set(specs.flatMap(keys).filter { !have($0) }))
        if need.isEmpty { then(); return }
        DispatchQueue.global(qos: .userInitiated).async { [self] in
            DispatchQueue.concurrentPerform(iterations: need.count) { i in
                let m = Self.make(need[i])
                lock.lock()
                bytes[need[i]] = m
                lock.unlock()
            }
            DispatchQueue.main.async(execute: then)
        }
    }

    // MARK: - textures

    private func alphaTexture(_ px: [UInt8], n: Int, mips: Bool, cmd: MTLCommandBuffer?) -> MTLTexture? {
        guard let device else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .r8Unorm, width: n, height: n, mipmapped: mips)
        d.usage = [.shaderRead, .renderTarget]
        guard let t = device.makeTexture(descriptor: d) else { return nil }
        px.withUnsafeBytes { b in
            t.replace(region: MTLRegionMake2D(0, 0, n, n), mipmapLevel: 0, withBytes: b.baseAddress!, bytesPerRow: n)
        }
        if mips, let cmd, let blit = cmd.makeBlitCommandEncoder() {
            blit.generateMipmaps(for: t)
            blit.endEncoding()
        }
        return t
    }

    private func dummyTexture() -> MTLTexture? {
        if let dummy { return dummy }
        guard let device else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: .rgba8Unorm, width: 1, height: 1, mipmapped: false)
        d.usage = [.shaderRead]
        let t = device.makeTexture(descriptor: d)
        var z: UInt32 = 0
        t?.replace(region: MTLRegionMake2D(0, 0, 1, 1), mipmapLevel: 0, withBytes: &z, bytesPerRow: 4)
        dummy = t
        return t
    }

    private func iconTexture(_ name: String, cmd: MTLCommandBuffer) -> MTLTexture? {
        if let t = icons[name] { return t }
        let t = alphaTexture(takeBytes(.icon(name)), n: AchievementIcons.maskN, mips: true, cmd: cmd)
        icons[name] = t
        return t
    }

    private func ringTexture(_ tier: UInt8, cmd: MTLCommandBuffer) -> MTLTexture? {
        if let t = rings[tier] { return t }
        let t = alphaTexture(takeBytes(.ring(tier)), n: MedalMasks.n, mips: true, cmd: cmd)
        rings[tier] = t
        return t
    }

    private func backTexture(_ b: MedalBack, cmd: MTLCommandBuffer) -> MTLTexture? {
        if let t = backs[b] {
            backs[b] = (t.tex, frame)
            return t.tex
        }
        guard let t = alphaTexture(takeBytes(.back(b)), n: MedalMasks.n, mips: true, cmd: cmd) else { return nil }
        if backs.count >= 8, let old = backs.min(by: { $0.value.stamp < $1.value.stamp }) { backs[old.key] = nil }
        backs[b] = (t, frame)
        return t
    }

    /// Side of a coin's age layer: one texel per screen pixel of the face, in steps of 16 so near sizes share it.
    static func ageN(_ sizePx: Int, ext: Float) -> Int {
        let n = Int((Float(sizePx) / max(ext, 0.5)).rounded())
        return min(max((n + 15) / 16 * 16, 32), 1024)
    }

    /// The age layer of a medal (front | back, 2n x n, premultiplied dust, fibres and cobweb), made once and kept.
    private func ageTexture(_ s: MedalSpec, cmd: MTLCommandBuffer) -> MTLTexture? {
        guard s.aged, let device else { return nil }
        let geo = s.stone == 0 ? 0 : 1
        let n = Self.ageN(s.agePx > 0 ? s.agePx : s.size, ext: s.ext)
        let key = AgeKey(geo: geo, n: n, dust: s.dust, seed: s.webSeed, web: s.web, ringTier: s.ring ? s.tier : 0)
        if let t = ages[key] {
            ages[key] = (t.tex, frame)
            return t.tex
        }
        guard let pipe = coinPipe(stone: geo, layer: true) else { return nil }
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: 2 * n, height: n, mipmapped: false)
        d.usage = [.renderTarget, .shaderRead]
        d.storageMode = .private
        guard let tex = device.makeTexture(descriptor: d) else { return nil }
        let ring = s.ring ? ringTexture(s.tier, cmd: cmd) : nil
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = tex
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].storeAction = .store
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { return nil }
        enc.label = "age layer"
        enc.setRenderPipelineState(pipe)
        let dm = dummyTexture()
        enc.setFragmentTexture(dm, index: 0)
        enc.setFragmentTexture(ring ?? dm, index: 1)
        enc.setFragmentTexture(dm, index: 2)
        enc.setFragmentTexture(dm, index: 3)
        let m = Self.metal(s.tier)
        for layer in 1...2 {
            var u = MedalUni()
            let x = Float((layer - 1) * n)
            u.a = SIMD4(Float(n), Float(n), x, 0)
            u.b = SIMD4(0, 0, Self.kind(s.tier), 0)
            u.c = SIMD4(m.x, m.y, m.z, Float(n))
            u.d = SIMD4(0, 0, 0, 1)
            u.e = SIMD4(s.dust, s.webSeed, s.web, Float(layer))
            u.r0 = SIMD4(1, 0, 0, 1)
            u.r1 = SIMD4(0, 1, 0, ring != nil ? 1 : 0)
            u.r2 = SIMD4(0, 0, 1, 0)
            u.m2 = SIMD4(m.x, m.y, m.z, 0)
            draw(enc, &u, x: Double(x), y: 0, w: Double(n))
        }
        enc.endEncoding()
        if ages.count >= 48 {
            let keep = frame &- 120
            ages = ages.filter { $0.value.stamp >= keep }
            if ages.count >= 48 { ages.removeAll() }
        }
        ages[key] = (tex, frame)
        return tex
    }

    // MARK: - drawing

    /// Coin metals (preview CMET): the four metal tiers, platinum round the Diamond, rose gold round the Ruby, pearl
    /// for Emulsion.
    static func metal(_ tier: UInt8) -> SIMD3<Float> {
        switch tier {
        case 1: return SIMD3(0.86, 0.52, 0.30)
        case 2: return SIMD3(0.93, 0.94, 0.97)
        case 3: return SIMD3(1.0, 0.77, 0.33)
        case 4, 5: return SIMD3(0.72, 0.93, 0.91)
        case 6: return SIMD3(0.98, 0.62, 0.52)
        default: return SIMD3(0.92, 0.93, 0.95)
        }
    }

    static func kind(_ tier: UInt8) -> Float { tier == 5 ? 0 : tier == 6 ? 1 : 2 }

    /// Row-major coin-to-world rotation (preview `mat(yaw, pitch, 0)` = Ry * Rx).
    static func rotation(yaw: Float, pitch: Float) -> (SIMD3<Float>, SIMD3<Float>, SIMD3<Float>) {
        let a = yaw * .pi / 180, b = pitch * .pi / 180
        let ca = cos(a), sa = sin(a), cb = cos(b), sb = sin(b)
        return (SIMD3(ca, sa * sb, sa * cb), SIMD3(0, cb, -sb), SIMD3(-sa, ca * sb, ca * cb))
    }

    private func draw(_ enc: MTLRenderCommandEncoder, _ u: inout MedalUni, x: Double, y: Double, w: Double) {
        enc.setViewport(MTLViewport(originX: x, originY: y, width: w, height: w, znear: 0, zfar: 1))
        enc.setFragmentBytes(&u, length: MemoryLayout<MedalUni>.stride, index: 0)
        enc.drawPrimitives(type: .triangle, vertexStart: 0, vertexCount: 3)
    }

    /// Everything a medal needs before its pass (masks, the age layer), encoded into `cmd`. Call before `encode`.
    struct Prepared {
        fileprivate let icon: MTLTexture?
        fileprivate let ring: MTLTexture?
        fileprivate let back: MTLTexture?
        fileprivate let age: MTLTexture?
    }

    func prepare(_ s: MedalSpec, cmd: MTLCommandBuffer) -> Prepared {
        frame &+= 1
        let metalTier = s.tier <= 4
        return Prepared(icon: metalTier ? s.icon.flatMap { iconTexture($0, cmd: cmd) } : nil,
                        ring: s.ring ? ringTexture(s.tier, cmd: cmd) : nil,
                        back: s.back.flatMap { backTexture($0, cmd: cmd) },
                        age: ageTexture(s, cmd: cmd))
    }

    /// Draw one medal at (x, y) (px, top left) into an open pass. False when the pipelines are not ready yet.
    @discardableResult
    func encode(_ s: MedalSpec, _ p: Prepared, into enc: MTLRenderCommandEncoder, x: Double, y: Double) -> Bool {
        guard let pipe = coinPipe(stone: s.stone, layer: false) else { return false }
        let size = Float(s.size)
        let m = Self.metal(s.tier)
        let dm = dummyTexture()
        var u = MedalUni()
        u.a = SIMD4(size, size, Float(x), Float(y))
        u.b = SIMD4(s.time, s.seed, Self.kind(s.tier), 0)
        u.c = SIMD4(m.x, m.y, m.z, size)
        u.d = SIMD4(0, 0, p.icon != nil ? 1 : 0, Float(min(max(s.ss, 1), 4)))
        u.e = s.tier >= 7 ? SIMD4<Float>(repeating: 0) : SIMD4<Float>(s.dust, s.webSeed, s.web, 0)
        if s.tier >= 7, let bub = bubble {
            // the bubble first, sized so its outline is the ring sphere's (radius .685 under the same eye)
            let bs = size * 0.55605
            let bx = Float(x) + (size - bs) * 0.5, by = Float(y) + (size - bs) * 0.5
            var ub = u
            ub.a = SIMD4(bs, bs, bx, by)
            ub.c.w = bs
            enc.setRenderPipelineState(bub)
            draw(enc, &ub, x: Double(bx), y: Double(by), w: Double(bs))
        }
        let r = Self.rotation(yaw: s.yaw, pitch: s.pitch)
        u.r0 = SIMD4(r.0, s.ext)
        u.r1 = SIMD4(r.1, p.ring != nil ? 1 : 0)
        u.r2 = SIMD4(r.2, p.back != nil ? 1 : 0)
        u.m2 = SIMD4(m, p.age != nil ? 1 : 0)
        enc.setRenderPipelineState(pipe)
        enc.setFragmentTexture(p.icon ?? dm, index: 0)
        enc.setFragmentTexture(p.ring ?? dm, index: 1)
        enc.setFragmentTexture(p.back ?? dm, index: 2)
        enc.setFragmentTexture(p.age ?? dm, index: 3)
        draw(enc, &u, x: x, y: y, w: Double(s.size))
        return true
    }

    // MARK: - offscreen

    /// Draw medals offscreen and read them back (premultiplied BGRA, sRGB). nil entries: not ready or failed.
    /// One command buffer for the lot; waits for the GPU.
    func images(_ specs: [MedalSpec]) -> [CGImage?] {
        guard ready, let device, let queue, !specs.isEmpty, let cmd = queue.makeCommandBuffer() else {
            return specs.map { _ in nil }
        }
        cmd.label = "medal stills"
        var outs: [(MTLTexture, MTLBuffer)?] = []
        for s in specs {
            let n = max(s.size, 1)
            let p = prepare(s, cmd: cmd)
            let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: n, height: n, mipmapped: false)
            d.usage = [.renderTarget]
            d.storageMode = .private
            guard let tex = device.makeTexture(descriptor: d),
                  let buf = device.makeBuffer(length: n * n * 4, options: .storageModeShared) else { outs.append(nil); continue }
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = tex
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].storeAction = .store
            pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
            guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { outs.append(nil); continue }
            let ok = encode(s, p, into: enc, x: 0, y: 0)
            enc.endEncoding()
            guard ok, let blit = cmd.makeBlitCommandEncoder() else { outs.append(nil); continue }
            blit.copy(from: tex, sourceSlice: 0, sourceLevel: 0, sourceOrigin: MTLOrigin(x: 0, y: 0, z: 0),
                      sourceSize: MTLSize(width: n, height: n, depth: 1), to: buf, destinationOffset: 0,
                      destinationBytesPerRow: n * 4, destinationBytesPerImage: n * n * 4)
            blit.endEncoding()
            outs.append((tex, buf))
        }
        cmd.commit()
        cmd.waitUntilCompleted()
        if cmd.status == .error {
            NSLog("medals: render failed: %@", String(describing: cmd.error))
            return specs.map { _ in nil }
        }
        return zip(specs, outs).map { s, o in
            guard let o else { return nil }
            return Self.image(o.1, n: max(s.size, 1))
        }
    }

    private static let srgb = CGColorSpace(name: CGColorSpace.sRGB)!

    private static func image(_ buf: MTLBuffer, n: Int) -> CGImage? {
        let data = Data(bytes: buf.contents(), count: n * n * 4)
        guard let prov = CGDataProvider(data: data as CFData) else { return nil }
        return CGImage(width: n, height: n, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: n * 4, space: srgb,
                       bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue),
                       provider: prov, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    /// Frame time of the live medal: `frames` frames of `spec` drawn offscreen one command buffer each, as the view
    /// would. Returns (GPU ms per frame, wall ms per frame, frames drawn); stops early past `budget` seconds.
    func benchmark(_ spec: MedalSpec, frames: Int, budget: Double = 20) -> (gpuMs: Double, wallMs: Double, frames: Int)? {
        guard ready, let device, let queue else { return nil }
        let n = spec.size
        let d = MTLTextureDescriptor.texture2DDescriptor(pixelFormat: format, width: n, height: n, mipmapped: false)
        d.usage = [.renderTarget]
        d.storageMode = .private
        guard let tex = device.makeTexture(descriptor: d) else { return nil }
        // warm: masks and the age layer are made once, outside the timing
        if let cmd = queue.makeCommandBuffer() {
            _ = prepare(spec, cmd: cmd)
            cmd.commit()
            cmd.waitUntilCompleted()
        }
        let t0 = DispatchTime.now().uptimeNanoseconds
        var sent: [MTLCommandBuffer] = []
        for i in 0..<frames {
            guard let cmd = queue.makeCommandBuffer() else { break }
            var s = spec
            s.time += Float(i) / 120
            s.yaw += Float(i) * 0.75
            let p = prepare(s, cmd: cmd)
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = tex
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].storeAction = .store
            guard let enc = cmd.makeRenderCommandEncoder(descriptor: pass) else { break }
            encode(s, p, into: enc, x: 0, y: 0)
            enc.endEncoding()
            cmd.commit()
            sent.append(cmd)
            // keep at most a few frames in flight, as a view's drawable pool would
            if i % 3 == 2 { cmd.waitUntilCompleted() }
            if Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e9 > budget { break }
        }
        sent.last?.waitUntilCompleted()
        let wall = Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e6
        let c = sent.count
        let g = sent.reduce(0.0) { $0 + max($1.gpuEndTime - $1.gpuStartTime, 0) * 1000 }
        guard c > 0 else { return nil }
        return (g / Double(c), wall / Double(c), c)
    }
}
