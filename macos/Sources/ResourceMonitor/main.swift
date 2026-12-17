import AppKit
import RMCore
import RMSensors

let args = CommandLine.arguments
if args.contains("--self-test") {
    exit(SelfTest.run())
}

// One copy: a second launch brings the running one's window forward and quits.
if let id = Bundle.main.bundleIdentifier {
    let others = NSRunningApplication.runningApplications(withBundleIdentifier: id)
        .filter { $0.processIdentifier != ProcessInfo.processInfo.processIdentifier }
    if let first = others.first {
        DistributedNotificationCenter.default().postNotificationName(.init("in.emulsionlabs.ResourceMonitor.show"), object: nil, userInfo: nil, deliverImmediately: true)
        first.activate()
        exit(0)
    }
}

// `--smoke N`: run normally for N seconds, then quit with 0 (CI: the app starts and stays up).
if let i = args.firstIndex(of: "--smoke"), i + 1 < args.count, let secs = Double(args[i + 1]) {
    DispatchQueue.main.asyncAfter(deadline: .now() + secs) {
        print("smoke: still running after \(secs) s")
        exit(0)
    }
}

let app = NSApplication.shared
let delegate = MainActor.assumeIsolated { AppDelegate() }
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
