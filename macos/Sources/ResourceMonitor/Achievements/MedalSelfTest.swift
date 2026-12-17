import AppKit
import Metal
import RMCore

/// Medals in `--self-test` and `--render`: the Metal shaders compile on this Mac, every tier draws a coin of the
/// right size, and how long a frame of the live medal takes.
enum MedalSelfTest {
    static func run(fail: (String) -> Void, warn: (String) -> Void) {
        print("\n== medals (Metal)")
        let r = MedalRenderer.shared
        guard let device = r.device, r.available else {
            print("no Metal device: medals are drawn flat")
            warn("no Metal device")
            return
        }
        print("device       \(device.name)")
        let ok = r.waitReady(timeout: 240)
        if let e = r.compileError {
            print(e)
            fail("medal shaders did not compile: \(e.split(separator: "\n").first ?? "")")
            return
        }
        guard ok else {
            fail("medal shaders: compile timed out")
            return
        }
        print(String(format: "compile      %.0f ms (7 pipelines, run time)", r.compileMs))
        let specs: [MedalSpec] = (1...7).map { t in
            var s = MedalSpec(tier: UInt8(t), size: 160, time: AchievementLook.stillTime(tier: UInt8(t)))
            s.icon = "clock"
            s.dust = t <= 3 ? 0.45 : 0
            s.web = t == 2 ? 0.6 : 0
            s.webSeed = 0.3
            s.back = t == 3 ? MedalBack(title: "Data Mover", sub: "GOLD \u{B7} 5 DEC 2026") : nil
            return s
        }
        let t0 = DispatchTime.now().uptimeNanoseconds
        let imgs = r.images(specs)
        print(String(format: "stills       %.1f ms for 7 coins at 160 px (masks and age layers included)",
                     Double(DispatchTime.now().uptimeNanoseconds - t0) / 1e6))
        for (s, img) in zip(specs, imgs) {
            guard let img, let c = coverage(img) else {
                fail("the \(Achievements.tierNames[Int(s.tier) - 1]) medal did not draw")
                continue
            }
            let name = Achievements.tierNames[Int(s.tier) - 1].padding(toLength: 9, withPad: " ", startingAt: 0)
            print("  " + name + String(format: " cover %.2f  rgb %.2f %.2f %.2f", c.cover, c.r, c.g, c.b))
            // the coin fills about pi / (2 * 1.14)^2 of the square at the tile angle
            check(c.cover > 0.35 && c.cover < 0.85, "the \(Achievements.tierNames[Int(s.tier) - 1]) medal covers \(c.cover) of its square", fail)
            check(c.r + c.g + c.b > 0.05, "the \(Achievements.tierNames[Int(s.tier) - 1]) medal is black", fail)
        }
        frameTimes()
    }

    private static func check(_ ok: Bool, _ what: String, _ fail: (String) -> Void) { if !ok { fail(what) } }

    /// Fraction of pixels more than half covered, and the mean colour where covered (un-premultiplied).
    static func coverage(_ img: CGImage) -> (cover: Double, r: Double, g: Double, b: Double)? {
        guard let data = img.dataProvider?.data, let p = CFDataGetBytePtr(data) else { return nil }
        let n = img.width * img.height
        var cov = 0, r = 0.0, g = 0.0, b = 0.0
        for i in 0..<n {
            let a = Double(p[i * 4 + 3])
            if a > 128 {
                cov += 1
                b += Double(p[i * 4]) / a
                g += Double(p[i * 4 + 1]) / a
                r += Double(p[i * 4 + 2]) / a
            }
        }
        let k = Double(max(cov, 1))
        return (Double(cov) / Double(max(n, 1)), r / k, g / k, b / k)
    }

    /// The live medal's frame time: 120 frames each at the sizes the page uses (a 150 pt tray coin and a 400 pt
    /// inspector coin on a Retina display), turning, with dust.
    static func frameTimes() {
        let r = MedalRenderer.shared
        let cases: [(String, Int, Int, UInt8)] = [
            ("tray 300 px, 4 samples (at rest)", 300, 4, 3),
            ("inspector 800 px, 4 samples (at rest)", 800, 4, 3),
            ("inspector 800 px, 2 samples (turning)", 800, 2, 3),
            ("inspector 800 px Diamond, 2 samples", 800, 2, 5),
            ("inspector 800 px Emulsion, 2 samples", 800, 2, 7),
        ]
        for (label, px, ss, tier) in cases {
            var s = MedalSpec(tier: tier, size: px, time: AchievementLook.stillTime(tier: tier))
            s.yaw = -24
            s.pitch = 10
            s.ext = 1.24
            s.ss = ss
            s.icon = "disk"
            if tier < 7 {
                s.dust = 0.4
                s.web = 0.3
                s.webSeed = 0.61
                s.back = MedalBack(title: "Data Mover", sub: "GOLD \u{B7} 5 DEC 2026")
            }
            guard let t = r.benchmark(s, frames: 120, budget: 12) else {
                print("frame time   \(label): not measured")
                continue
            }
            print(String(format: "frame time   %@: %.2f ms GPU, %.2f ms wall per frame (%d frames)", label as NSString, t.gpuMs, t.wallMs, t.frames))
        }
    }
}
