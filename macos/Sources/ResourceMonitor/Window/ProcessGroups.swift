import RMSensors

/// Folds helper processes into the app they belong to (Chrome's renderers into "Google
/// Chrome"), like the Windows app's grouping. The app is the outermost `.app` bundle in a
/// process's path; processes outside any bundle stay on their own.
enum ProcessGroups {
    static func appKey(_ path: String?) -> (key: String, name: String)? {
        guard let path, let r = path.range(of: ".app/") else { return nil }
        let bundle = path[..<r.lowerBound]
        let name = bundle.split(separator: "/").last.map(String.init) ?? String(bundle)
        return (String(bundle) + ".app", name)
    }

    /// One row per app: CPU, memory, disk and threads summed; the row's PID is the app's
    /// main process (the one whose name matches the app), so Quit quits the app.
    static func group(_ procs: [ProcStat]) -> [ProcStat] {
        var order: [String] = []
        var rows: [String: (row: ProcStat, count: Int, leaderFound: Bool)] = [:]
        for p in procs {
            guard let k = appKey(p.path) else {
                let key = "pid:\(p.pid)"
                order.append(key)
                rows[key] = (p, 1, true)
                continue
            }
            if var g = rows[k.key] {
                g.row.cpu += p.cpu
                g.row.mem += p.mem
                g.row.ioBps += p.ioBps
                g.row.threads += p.threads
                g.count += 1
                if !g.leaderFound && p.name == k.name {
                    g.row.pid = p.pid
                    g.row.path = p.path
                    g.leaderFound = true
                }
                rows[k.key] = g
            } else {
                var row = p
                row.name = k.name
                order.append(k.key)
                rows[k.key] = (row, 1, p.name == k.name)
            }
        }
        return order.compactMap { key in
            guard var g = rows[key] else { return nil }
            if g.count > 1 { g.row.name += " (\(g.count))" }
            return g.row
        }
    }
}
