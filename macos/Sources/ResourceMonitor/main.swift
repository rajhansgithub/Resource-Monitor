import AppKit
import RMCore
import RMSensors

let args = CommandLine.arguments
if args.contains("--self-test") {
    exit(SelfTest.run())
}
// `--smoke N`: run normally for N seconds, then quit with 0 (CI: the app starts and stays up).
if let i = args.firstIndex(of: "--smoke"), i + 1 < args.count, let secs = Double(args[i + 1]) {
    DispatchQueue.main.asyncAfter(deadline: .now() + secs) {
        print("smoke: still running after \(secs) s")
        exit(0)
    }
}
let app = NSApplication.shared
let delegate = AppDelegate()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
