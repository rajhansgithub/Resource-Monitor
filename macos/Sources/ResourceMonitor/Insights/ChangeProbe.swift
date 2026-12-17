import Foundation
import RMSensors

/// What changed on this Mac, for Before / After: the macOS build, app versions, background items.
/// Read a few times a day at background priority (about a hundred small plist reads).
enum ChangeProbe {
    struct Result: Sendable {
        var build: String?
        var version: String
        /// Bundle id → "1.2 (345)".
        var apps: [String: String]
        /// Bundle id → name people know.
        var names: [String: String]
        /// LaunchAgents / LaunchDaemons that are not Apple's, by file name.
        var startup: [String]
    }

    static func read() -> Result {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        let version = v.patchVersion > 0 ? "\(v.majorVersion).\(v.minorVersion).\(v.patchVersion)" : "\(v.majorVersion).\(v.minorVersion)"
        var apps: [String: String] = [:], names: [String: String] = [:]
        let home = NSHomeDirectory()
        for dir in ["/Applications", "/Applications/Utilities", home + "/Applications"] {
            guard let items = try? FileManager.default.contentsOfDirectory(atPath: dir) else { continue }
            for item in items where item.hasSuffix(".app") {
                let plist = dir + "/" + item + "/Contents/Info.plist"
                guard let info = NSDictionary(contentsOfFile: plist) else { continue }
                let id = (info["CFBundleIdentifier"] as? String) ?? item
                let short = (info["CFBundleShortVersionString"] as? String) ?? ""
                let build = (info["CFBundleVersion"] as? String) ?? ""
                apps[id] = build.isEmpty || build == short ? short : "\(short) (\(build))"
                names[id] = (info["CFBundleDisplayName"] as? String) ?? (info["CFBundleName"] as? String) ?? String(item.dropLast(4))
            }
        }
        var startup = Set<String>()
        for dir in [home + "/Library/LaunchAgents", "/Library/LaunchAgents", "/Library/LaunchDaemons"] {
            guard let items = try? FileManager.default.contentsOfDirectory(atPath: dir) else { continue }
            for item in items where item.hasSuffix(".plist") && !item.hasPrefix("com.apple.") {
                startup.insert(String(item.dropLast(6)))
            }
        }
        return Result(build: PowerInfo.osBuild(), version: version, apps: apps, names: names, startup: startup.sorted())
    }
}
