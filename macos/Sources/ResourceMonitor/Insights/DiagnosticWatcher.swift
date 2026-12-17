import Foundation
import RMCore

/// Watches the folders where macOS writes crash, hang, panic and resource reports, and hands each
/// new report to Incident Cards. Event driven (a vnode source per folder), so it costs nothing
/// between reports. At start it reads the last 7 days once, so cards survive a relaunch.
final class DiagnosticWatcher: @unchecked Sendable {
    typealias Handler = @MainActor (IncidentCards.Report, Bool) -> Void

    static var folders: [String] {
        [NSHomeDirectory() + "/Library/Logs/DiagnosticReports", "/Library/Logs/DiagnosticReports"]
    }
    /// A report older than this at the moment it is found is not news (copied in, or written slowly).
    static let freshFor: Double = 600

    private let queue = DispatchQueue(label: "in.emulsionlabs.ResourceMonitor.diagnostics", qos: .utility)
    private var sources: [DispatchSourceFileSystemObject] = []
    private var seen = Set<String>()
    private var scheduled = false
    private var stopped = false
    private let handler: Handler

    init(_ handler: @escaping Handler) { self.handler = handler }

    func start() {
        queue.async {
            self.scan(fresh: false)
            self.watch()
        }
    }

    func stop() {
        queue.async {
            self.stopped = true
            self.sources.forEach { $0.cancel() }
            self.sources.removeAll()
        }
    }

    private func watch() {
        for dir in Self.folders {
            let fd = open(dir, O_EVTONLY)
            guard fd >= 0 else { continue }
            let src = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .extend, .link, .rename], queue: queue)
            src.setEventHandler { [weak self] in self?.changed() }
            src.setCancelHandler { close(fd) }
            src.resume()
            sources.append(src)
        }
    }

    /// Reports arrive in bursts (a crash writes several files): look once, two seconds later.
    private func changed() {
        guard !scheduled, !stopped else { return }
        scheduled = true
        queue.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard let self else { return }
            self.scheduled = false
            if !self.stopped { self.scan(fresh: true) }
        }
    }

    private func scan(fresh: Bool) {
        let fm = FileManager.default
        let now = Date()
        let cutoff = now.addingTimeInterval(-7 * 86_400)
        var found: [(IncidentCards.Report, Bool)] = []
        for dir in Self.folders {
            guard let names = try? fm.contentsOfDirectory(atPath: dir) else { continue }
            for name in names {
                let path = dir + "/" + name
                guard seen.insert(path).inserted else { continue }
                guard let attrs = try? fm.attributesOfItem(atPath: path),
                      (attrs[.type] as? FileAttributeType) == .typeRegular,
                      let date = (attrs[.creationDate] as? Date) ?? (attrs[.modificationDate] as? Date),
                      date >= cutoff else { continue }
                let header = name.lowercased().hasSuffix(".ips") ? Self.firstLine(path) : nil
                guard let hit = DiagnosticReport.classify(fileName: name, header: header) else { continue }
                let (kind, app) = hit
                let isFresh = fresh && now.timeIntervalSince(date) < Self.freshFor
                found.append((IncidentCards.Report(kind: kind, app: app, t: date.timeIntervalSince1970), isFresh))
            }
        }
        guard !found.isEmpty else { return }
        found.sort { $0.0.t < $1.0.t }
        let handler = self.handler
        let reports = found
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                for (r, f) in reports { handler(r, f) }
            }
        }
    }

    /// The JSON header on the first line of an .ips file; "" when it cannot be read (the report is
    /// then skipped rather than guessed).
    static func firstLine(_ path: String) -> String {
        guard let h = FileHandle(forReadingAtPath: path) else { return "" }
        defer { try? h.close() }
        guard let data = try? h.read(upToCount: 4096), !data.isEmpty else { return "" }
        let line = data.split(separator: UInt8(ascii: "\n"), maxSplits: 1, omittingEmptySubsequences: false).first ?? data[...]
        return String(decoding: line, as: UTF8.self)
    }
}
