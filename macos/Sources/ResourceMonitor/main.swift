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

let app = NSApplication.shared

// `--render DIR`: write PNGs of every surface (CI checks the UI with them), then quit.
if let i = args.firstIndex(of: "--render"), i + 1 < args.count {
    app.setActivationPolicy(.accessory)
    MainActor.assumeIsolated { Snapshots.run(dir: args[i + 1]) }
    app.run()
}

let delegate = MainActor.assumeIsolated { AppDelegate() }
app.delegate = delegate

// `--smoke N`: run normally for N seconds, then quit: 0 when samples reached the UI.
if let i = args.firstIndex(of: "--smoke"), i + 1 < args.count, let secs = Double(args[i + 1]) {
    DispatchQueue.main.asyncAfter(deadline: .now() + secs) {
        MainActor.assumeIsolated {
            print("smoke: still running after \(secs) s; \(delegate.smokeReport)")
            exit(delegate.smokeSamples >= Int(secs / 2) ? 0 : 1)
        }
    }
}
app.setActivationPolicy(.accessory)
app.run()
