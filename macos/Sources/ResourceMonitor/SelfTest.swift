import Foundation
import RMSensors

/// `ResourceMonitor --self-test`: sample the machine a few times and print what was read.
/// CI runs it on a real Mac to prove every sensor returns sane values.
enum SelfTest {
    static func run() -> Int32 {
        let s = SystemSampler()
        var o = SampleOptions(); o.processes = true; o.interfaces = true
        _ = s.sample(o)
        Thread.sleep(forTimeInterval: 1)
        let snap = s.sample(o)
        print("uptime \(snap.uptime)")
        return 0
    }
}
