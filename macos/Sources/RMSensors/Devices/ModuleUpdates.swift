import Foundation

/// What Software Update knows, cheaply: its settings file, which macOS rewrites after every check it makes
/// on its own (world-readable, a few KB). `softwareupdate -l` asks Apple's servers (5 to 60 s, network):
/// only ever run it when the person presses Check now, never on a timer.
public enum DeviceUpdatesReader {
    public static let path = "/Library/Preferences/com.apple.SoftwareUpdate.plist"

    /// The settings file's bytes (nil when it is missing or unreadable).
    public static func settingsFile() -> Data? {
        FileManager.default.contents(atPath: path)
    }

    /// Blocks until `softwareupdate -l` ends: call from a background queue, on request only. The tool
    /// writes "No new software available." to standard error, so both streams come back.
    public static func list(timeout: TimeInterval = 180) -> (ok: Bool, text: String) {
        let r = runToolResult("/usr/sbin/softwareupdate", ["-l"], timeout: timeout)
        let out = String(decoding: r.stdout, as: UTF8.self)
        return (r.status == 0, out + "\n" + r.stderr)
    }
}
