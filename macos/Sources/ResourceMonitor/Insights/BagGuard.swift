import Foundation
import RMCore

/// Bag Guard, off by default. Two parts:
///
/// * Every night on battery, Sleep Verdict watches for a Mac that is awake with the lid closed and
///   draining fast (8 %/h or more over 10 min) and puts it back to sleep with `pmset sleepnow`.
///   No password needed.
/// * Deep sleep on battery: `pmset -b hibernatemode 25`, so a sleeping Mac writes memory to disk
///   and powers down instead of sipping the battery. Changing it needs an administrator, so macOS
///   asks for the password once, when Bag Guard is switched on; the old value is put back when it
///   is switched off. If the user cancels, the page shows a "Needs your password" button.
@MainActor
final class BagGuard: ObservableObject {
    enum Deep: Equatable { case unknown, on, off, unsupported }
    @Published private(set) var deep: Deep = .unknown
    @Published private(set) var asking = false

    nonisolated static let wasKey = "bag_guard_hibernate_was"
    nonisolated static let deepMode = 25
    nonisolated static let onPrompt = "Resource Monitor wants your Mac to hibernate when it sleeps on battery, so it can't drain in a bag."
    nonisolated static let offPrompt = "Resource Monitor wants to put battery sleep back the way it was before Bag Guard."

    /// Put the Mac to sleep now (no password needed). Called from Sleep Verdict.
    nonisolated static func sleepNow() -> Bool {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/pmset")
        p.arguments = ["sleepnow"]
        do {
            try p.run()
            Log.write("bag guard: awake with the lid closed and draining, sleeping now")
            return true
        } catch {
            return false
        }
    }

    /// Read the battery hibernate mode.
    func refresh() {
        DispatchQueue.global(qos: .utility).async {
            let mode = Self.batteryMode()
            DispatchQueue.main.async { MainActor.assumeIsolated { self.show(mode) } }
        }
    }

    /// Bag Guard was switched on: ask once for deep sleep on battery.
    func turnedOn() { askDeep() }

    /// The "Needs your password" button, and switching Bag Guard on.
    func askDeep() {
        guard !asking else { return }
        asking = true
        DispatchQueue.global(qos: .userInitiated).async {
            var mode = Self.batteryMode()
            if let m = mode, m != Self.deepMode {
                if Self.admin("/usr/bin/pmset -b hibernatemode \(Self.deepMode)", prompt: Self.onPrompt) {
                    if UserDefaults.standard.object(forKey: Self.wasKey) == nil { UserDefaults.standard.set(m, forKey: Self.wasKey) }
                    Log.write("bag guard: deep sleep on battery on (was hibernatemode \(m))")
                    mode = Self.batteryMode()
                } else {
                    Log.write("bag guard: deep sleep on battery not set (password not given)")
                }
            }
            let now = mode
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.asking = false
                    self.show(now)
                }
            }
        }
    }

    /// Bag Guard was switched off: put the old hibernate mode back if Bag Guard changed it.
    func turnedOff() {
        guard let was = UserDefaults.standard.object(forKey: Self.wasKey) as? Int else { return }
        asking = true
        DispatchQueue.global(qos: .userInitiated).async {
            if Self.admin("/usr/bin/pmset -b hibernatemode \(was)", prompt: Self.offPrompt) {
                UserDefaults.standard.removeObject(forKey: Self.wasKey)
                Log.write("bag guard: battery hibernatemode back to \(was)")
            }
            let mode = Self.batteryMode()
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    self.asking = false
                    self.show(mode)
                }
            }
        }
    }

    /// Snapshots: the state after the password prompt was cancelled.
    func showDemoDeclined() { deep = .off }

    private func show(_ mode: Int?) {
        deep = mode.map { $0 == Self.deepMode ? .on : .off } ?? .unsupported
    }

    nonisolated static func batteryMode() -> Int? {
        run("/usr/bin/pmset", ["-g", "custom"]).flatMap { PMSet.value("hibernatemode", section: "Battery Power", in: $0) }
    }

    /// One command as root through the standard macOS password prompt. False when cancelled.
    nonisolated static func admin(_ command: String, prompt: String) -> Bool {
        let script = "do shell script \"\(command)\" with prompt \"\(prompt)\" with administrator privileges"
        return run("/usr/bin/osascript", ["-e", script]) != nil
    }

    /// Output of a tool, nil when it fails.
    nonisolated static func run(_ tool: String, _ args: [String]) -> String? {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: tool)
        p.arguments = args
        let out = Pipe()
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        do { try p.run() } catch { return nil }
        let data = out.fileHandleForReading.readDataToEndOfFile()
        p.waitUntilExit()
        return p.terminationStatus == 0 ? String(decoding: data, as: UTF8.self) : nil
    }
}
