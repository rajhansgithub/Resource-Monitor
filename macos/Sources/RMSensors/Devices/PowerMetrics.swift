import Foundation

/// Pure: a number from a plist value.
private func pmNumber(_ v: Any?) -> Double? {
    (v as? NSNumber)?.doubleValue
}

/// Pure: one sample from a parsed `powermetrics -f plist` document (Apple silicon keys as written by
/// macOS 13-15: processor.{cpu,gpu,ane,combined}_power in mW or *_energy in mJ, processor.clusters[]
/// with freq_hz / idle_ratio, gpu.{freq_hz,idle_ratio}, thermal_pressure; Intel: package / cpu watts).
func powerMetricsSample(_ root: [String: Any]) -> PowerMetricsSample {
    var s = PowerMetricsSample()
    let proc = root["processor"] as? [String: Any] ?? [:]
    let seconds = (pmNumber(root["elapsed_ns"]) ?? 1e9) / 1e9
    func watts(_ power: String, _ energy: String) -> Double? {
        if let mw = pmNumber(proc[power]), mw >= 0 { return mw / 1000 }
        if let mj = pmNumber(proc[energy]), mj >= 0, seconds > 0 { return mj / 1000 / seconds }
        return nil
    }
    s.cpuWatts = watts("cpu_power", "cpu_energy") ?? pmNumber(proc["cpu_watts"])
    s.gpuWatts = watts("gpu_power", "gpu_energy") ?? pmNumber(proc["igpu_watts"])
    s.aneWatts = watts("ane_power", "ane_energy")
    s.packageWatts = watts("combined_power", "package_energy") ?? pmNumber(proc["package_watts"])
    if s.packageWatts == nil, let c = s.cpuWatts {
        s.packageWatts = c + (s.gpuWatts ?? 0) + (s.aneWatts ?? 0)
    }
    for c in proc["clusters"] as? [[String: Any]] ?? [] {
        guard let name = c["name"] as? String else { continue }
        let f = pmNumber(c["freq_hz"]) ?? 0
        let idle = pmNumber(c["idle_ratio"]) ?? 1
        s.clusters.append(PMCluster(name: name, freqMHz: f > 100_000 ? f / 1e6 : f, active: min(max((1 - idle) * 100, 0), 100)))
    }
    if let gpu = root["gpu"] as? [String: Any] {
        // Apple silicon writes the GPU clock in MHz under "freq_hz".
        if let f = pmNumber(gpu["freq_hz"]), f > 0 { s.gpuFreqMHz = f > 100_000 ? f / 1e6 : f }
        if let idle = pmNumber(gpu["idle_ratio"]) { s.gpuActive = min(max((1 - idle) * 100, 0), 100) }
        if s.gpuWatts == nil, let mj = pmNumber(gpu["gpu_energy"]), seconds > 0 { s.gpuWatts = mj / 1000 / seconds }
    }
    s.thermalPressure = root["thermal_pressure"] as? String
    return s
}

/// Pure: the newest complete sample in `powermetrics -f plist` output (documents separated by NUL bytes;
/// the last one may still be half written).
func latestPowerMetrics(_ data: Data) -> PowerMetricsSample? {
    let chunks = data.split(separator: 0, omittingEmptySubsequences: true)
    for chunk in chunks.reversed() {
        guard let start = chunk.firstIndex(of: UInt8(ascii: "<")) else { continue }
        let doc = Data(chunk[start...])
        guard let root = try? PropertyListSerialization.propertyList(from: doc, format: nil) as? [String: Any] else { continue }
        let s = powerMetricsSample(root)
        if !s.isEmpty { return s }
    }
    return nil
}

public enum PowerMetricsStart: Sendable, Equatable {
    case started
    /// The person closed the password dialog.
    case cancelled
    case failed(String)
}

/// `powermetrics` needs root. The app asks for the password with the standard macOS dialog
/// (`do shell script … with administrator privileges` through osascript), starts one bounded run in the
/// background writing samples to a file in the user's own temporary folder, and reads the newest sample
/// from that file while a page shows it. Nothing stays installed; the run ends on its own.
public enum PowerMetricsRunner {
    /// Blocks until the dialog is answered: call from a background queue.
    public static func start(output: URL, seconds: Int, intervalMs: Int) -> PowerMetricsStart {
        let path = output.path
        guard !path.contains("'"), !path.contains("\""), !path.contains("\\") else { return .failed("unsafe path") }
        let count = max(1, seconds * 1000 / max(intervalMs, 250))
        let shell = "/usr/bin/nohup /usr/bin/powermetrics -i \(intervalMs) -n \(count) --samplers cpu_power,gpu_power,thermal -f plist -o '\(path)' >/dev/null 2>&1 &"
        let prompt = "Resource Monitor wants to read CPU and GPU clocks and power with powermetrics."
        let script = "do shell script \"\(shell)\" with prompt \"\(prompt)\" with administrator privileges"
        let r = runToolResult("/usr/bin/osascript", ["-e", script], timeout: 300)
        if r.status == 0 { return .started }
        if r.stderr.contains("-128") || r.stderr.lowercased().contains("cancel") { return .cancelled }
        return .failed(r.stderr.isEmpty ? "osascript exit \(r.status)" : r.stderr.trimmingCharacters(in: .whitespacesAndNewlines))
    }

    /// Newest sample in the run's output file (reads at most the last 512 KB).
    public static func latest(output: URL) -> PowerMetricsSample? {
        guard let fh = try? FileHandle(forReadingFrom: output) else { return nil }
        defer { try? fh.close() }
        guard let size = try? fh.seekToEnd() else { return nil }
        let window: UInt64 = 512 * 1024
        try? fh.seek(toOffset: size > window ? size - window : 0)
        guard let data = try? fh.readToEnd(), !data.isEmpty else { return nil }
        return latestPowerMetrics(data)
    }
}

/// Runs a tool and returns its exit status, standard output and standard error (as text).
func runToolResult(_ path: String, _ args: [String], timeout: TimeInterval) -> (status: Int32, stdout: Data, stderr: String) {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    let out = Pipe()
    let err = Pipe()
    p.standardOutput = out
    p.standardError = err
    p.standardInput = FileHandle.nullDevice
    do { try p.run() } catch { return (-1, Data(), "\(error)") }
    let killer = DispatchWorkItem { if p.isRunning { p.terminate() } }
    DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + timeout, execute: killer)
    let errBox = DataBox()
    let group = DispatchGroup()
    group.enter()
    let errHandle = err.fileHandleForReading
    DispatchQueue.global(qos: .utility).async {
        errBox.data = errHandle.readDataToEndOfFile()
        group.leave()
    }
    let data = out.fileHandleForReading.readDataToEndOfFile()
    group.wait()
    p.waitUntilExit()
    killer.cancel()
    return (p.terminationStatus, data, String(decoding: errBox.data, as: UTF8.self))
}

/// Holds bytes read on another thread (handed over through a DispatchGroup wait).
private final class DataBox: @unchecked Sendable {
    var data = Data()
}
