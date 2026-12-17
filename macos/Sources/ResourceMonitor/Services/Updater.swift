import AppKit
import CryptoKit
import RMCore

/// Self-update from GitHub Releases, like the Windows app: once at launch (if on) and on
/// demand, ask for the latest release, download `ResourceMonitor-mac.zip`, check its
/// SHA-256 against the digest GitHub publishes for the asset, swap the bundle in place
/// and relaunch. Nothing runs on a timer. If the app's folder is not writable, it opens
/// the release page instead.
@MainActor
final class Updater: ObservableObject {
    enum State: Equatable {
        case idle, checking, upToDate, downloading(Double), installing, failed(String), notWritable(URL)
    }

    @Published private(set) var state: State = .idle
    var onUpdated: ((String) -> Void)?

    private struct Release: Decodable {
        let tag_name: String
        let html_url: String
        let assets: [Asset]
        struct Asset: Decodable {
            let name: String
            let browser_download_url: String
            let digest: String?
            let size: Int
        }
    }

    private var session: URLSession {
        let c = URLSessionConfiguration.ephemeral
        c.timeoutIntervalForRequest = 20
        c.httpAdditionalHeaders = ["User-Agent": "ResourceMonitor-mac/\(AppInfo.version)", "Accept": "application/vnd.github+json"]
        return URLSession(configuration: c)
    }

    /// Semantic version compare: "2.40.1" > "2.40.0".
    nonisolated static func newer(_ a: String, than b: String) -> Bool {
        func parts(_ s: String) -> [Int] {
            s.trimmingCharacters(in: CharacterSet(charactersIn: "vV ")).split(separator: "-")[0]
                .split(separator: ".").map { Int($0) ?? 0 }
        }
        let x = parts(a), y = parts(b)
        for i in 0..<max(x.count, y.count) {
            let p = i < x.count ? x[i] : 0, q = i < y.count ? y[i] : 0
            if p != q { return p > q }
        }
        return false
    }

    func check(install: Bool) {
        if case .checking = state { return }
        if case .downloading = state { return }
        state = .checking
        Task {
            do {
                let url = URL(string: "https://api.github.com/repos/\(AppInfo.repo)/releases/latest")!
                let (data, resp) = try await session.data(from: url)
                guard (resp as? HTTPURLResponse)?.statusCode == 200 else { throw Err("GitHub answered \((resp as? HTTPURLResponse)?.statusCode ?? 0)") }
                let rel = try JSONDecoder().decode(Release.self, from: data)
                guard Self.newer(rel.tag_name, than: AppInfo.version),
                      let asset = rel.assets.first(where: { $0.name == AppInfo.updateAsset }) else {
                    state = .upToDate
                    return
                }
                guard install else { state = .idle; return }
                try await installAsset(asset, version: rel.tag_name, page: URL(string: rel.html_url))
            } catch {
                Log.write("update check failed: \(error)")
                state = .failed(error.localizedDescription)
            }
        }
    }

    private struct Err: LocalizedError {
        let errorDescription: String?
        init(_ s: String) { errorDescription = s }
    }

    private func installAsset(_ a: Release.Asset, version: String, page: URL?) async throws {
        let app = Bundle.main.bundleURL
        let parent = app.deletingLastPathComponent()
        guard app.pathExtension == "app", FileManager.default.isWritableFile(atPath: parent.path) else {
            if let page { state = .notWritable(page); NSWorkspace.shared.open(page) }
            return
        }
        guard let want = a.digest?.lowercased(), want.hasPrefix("sha256:") else { throw Err("Release has no SHA-256 digest") }
        state = .downloading(0)
        let (tmp, resp) = try await session.download(from: URL(string: a.browser_download_url)!)
        guard (resp as? HTTPURLResponse)?.statusCode == 200 else { throw Err("Download failed") }
        let data = try Data(contentsOf: tmp, options: .mappedIfSafe)
        let got = "sha256:" + SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        guard got == want else {
            try? FileManager.default.removeItem(at: tmp)
            throw Err("Downloaded file failed its SHA-256 check; nothing was installed")
        }
        state = .installing
        let work = FileManager.default.temporaryDirectory.appendingPathComponent("rm-update-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        try run("/usr/bin/ditto", ["-x", "-k", tmp.path, work.path])
        guard let newApp = try FileManager.default.contentsOfDirectory(at: work, includingPropertiesForKeys: nil)
            .first(where: { $0.pathExtension == "app" }),
            Bundle(url: newApp)?.bundleIdentifier == Bundle.main.bundleIdentifier else {
            throw Err("Update archive does not hold this app")
        }
        // The new bundle must carry a valid signature before it replaces this one.
        try run("/usr/bin/codesign", ["--verify", "--deep", "--strict", newApp.path])
        // Swap: old bundle aside, new one in, old one to the Trash.
        let aside = parent.appendingPathComponent(".\(app.lastPathComponent).old-\(UUID().uuidString.prefix(6))")
        try FileManager.default.moveItem(at: app, to: aside)
        do {
            try FileManager.default.moveItem(at: newApp, to: app)
        } catch {
            try? FileManager.default.moveItem(at: aside, to: app)
            throw error
        }
        try? FileManager.default.trashItem(at: aside, resultingItemURL: nil)
        try? FileManager.default.removeItem(at: work)
        UserDefaults.standard.set(version, forKey: "updated_to")
        Log.write("updated to \(version), relaunching")
        relaunch(app)
    }

    private func run(_ tool: String, _ args: [String]) throws {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: tool)
        p.arguments = args
        try p.run()
        p.waitUntilExit()
        guard p.terminationStatus == 0 else { throw Err("\((tool as NSString).lastPathComponent) failed (\(p.terminationStatus))") }
    }

    private func relaunch(_ app: URL) {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/bin/sh")
        p.arguments = ["-c", "sleep 1; /usr/bin/open \"$0\"", app.path]
        try? p.run()
        NSApp.terminate(nil)
    }

    /// After a relaunch: "Updated to vX" once.
    func announceIfUpdated() {
        if let v = UserDefaults.standard.string(forKey: "updated_to") {
            UserDefaults.standard.removeObject(forKey: "updated_to")
            onUpdated?(v)
        }
    }
}
