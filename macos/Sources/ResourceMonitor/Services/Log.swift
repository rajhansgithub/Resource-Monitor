import Foundation
import RMCore
import os

/// Diagnostics: the unified log (Console.app, subsystem in.emulsionlabs.ResourceMonitor)
/// plus a small rolling file in ~/Library/Logs/ResourceMonitor for bug reports.
enum Log {
    private static let logger = Logger(subsystem: "in.emulsionlabs.ResourceMonitor", category: "app")
    private static let q = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.log", qos: .background)

    static func write(_ s: String) {
        logger.log("\(s, privacy: .public)")
        let line = "\(ISO8601DateFormatter().string(from: Date())) \(s)\n"
        q.async {
            let dir = Paths.logs
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("diagnostics.log")
            if let attrs = try? FileManager.default.attributesOfItem(atPath: url.path),
               let size = attrs[.size] as? UInt64, size > 512 * 1024 {
                try? FileManager.default.removeItem(at: dir.appendingPathComponent("diagnostics.old.log"))
                try? FileManager.default.moveItem(at: url, to: dir.appendingPathComponent("diagnostics.old.log"))
            }
            if let h = try? FileHandle(forWritingTo: url) {
                h.seekToEndOfFile()
                h.write(line.data(using: .utf8)!)
                try? h.close()
            } else {
                try? line.write(to: url, atomically: true, encoding: .utf8)
            }
        }
    }
}
