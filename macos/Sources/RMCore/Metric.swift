import Foundation

/// Everything the menu bar can show. Keys match the Windows app's `show.<key>` settings.
public enum Metric: String, CaseIterable, Codable, Sendable, Identifiable {
    case cpu
    case ram
    case gpu
    case vram
    case gpuTemp = "gpu_temp"
    case cpuTemp = "cpu_temp"
    case diskRead = "disk_read"
    case diskWrite = "disk_write"
    case diskActive = "disk_active"
    case diskFree = "disk_free"
    case up = "net_up"
    case down = "net_down"
    case todayUp = "today_up"
    case todayDown = "today_down"
    case topProcess = "top_process"
    case battery
    case fan

    public var id: String { rawValue }

    /// Settings list label.
    public var title: String {
        switch self {
        case .cpu: return "CPU"
        case .ram: return "Memory"
        case .gpu: return "GPU"
        case .vram: return "GPU memory"
        case .gpuTemp: return "GPU temperature"
        case .cpuTemp: return "CPU temperature"
        case .diskRead: return "Disk read"
        case .diskWrite: return "Disk write"
        case .diskActive: return "Disk active time"
        case .diskFree: return "Disk space used"
        case .up: return "Upload speed"
        case .down: return "Download speed"
        case .todayUp: return "Uploaded today"
        case .todayDown: return "Downloaded today"
        case .topProcess: return "Top process"
        case .battery: return "Battery"
        case .fan: return "Fan speed"
        }
    }

    /// Menu bar label.
    public var short: String {
        switch self {
        case .cpu: return "CPU"
        case .ram: return "MEM"
        case .gpu: return "GPU"
        case .vram: return "VRAM"
        case .gpuTemp: return "GPU°"
        case .cpuTemp: return "CPU°"
        case .diskRead: return "DR"
        case .diskWrite: return "DW"
        case .diskActive: return "DISK"
        case .diskFree: return "SSD"
        case .up: return "\u{25B2}"
        case .down: return "\u{25BC}"
        case .todayUp: return "T\u{25B2}"
        case .todayDown: return "T\u{25BC}"
        case .topProcess: return "TOP"
        case .battery: return "BAT"
        case .fan: return "FAN"
        }
    }

    /// Width template: the widest value this metric can show, so the menu bar item
    /// never jitters as numbers change.
    public var template: String {
        switch self {
        case .cpu, .ram, .gpu, .diskActive, .diskFree, .battery: return "100%"
        case .vram, .todayUp, .todayDown: return "8.88 MB"
        case .gpuTemp, .cpuTemp: return "188°C"
        case .diskRead, .diskWrite, .up, .down: return "8.88 KB/s"
        case .topProcess: return "WindowServer"
        case .fan: return "8888 rpm"
        }
    }

    public var defaultOn: Bool {
        switch self {
        case .cpu, .ram, .gpu, .up, .down: return true
        default: return false
        }
    }

    /// The metric that shares a stacked menu bar column with this one (CPU over Memory,
    /// upload over download, ...). Others stand alone with their sparkline underneath.
    public var partner: Metric? {
        switch self {
        case .cpu: return .ram
        case .ram: return .cpu
        case .up: return .down
        case .down: return .up
        case .diskRead: return .diskWrite
        case .diskWrite: return .diskRead
        case .todayUp: return .todayDown
        case .todayDown: return .todayUp
        case .cpuTemp: return .gpuTemp
        case .gpuTemp: return .cpuTemp
        case .gpu: return .vram
        case .vram: return .gpu
        default: return nil
        }
    }

    /// Stacked menu bar columns: neighbours that are partners share a column, in order.
    public static func stackedColumns(_ ms: [Metric]) -> [[Metric]] {
        var out: [[Metric]] = []
        var i = 0
        while i < ms.count {
            if i + 1 < ms.count, ms[i].partner == ms[i + 1] {
                out.append([ms[i], ms[i + 1]])
                i += 2
            } else {
                out.append([ms[i]])
                i += 1
            }
        }
        return out
    }

    /// Built-in colours: the Windows app's Default look, metric by metric.
    public var defaultColor: RGBA {
        switch self {
        case .cpu: return RGBA(79, 195, 247)
        case .ram: return RGBA(179, 157, 219)
        case .gpu, .gpuTemp: return RGBA(255, 138, 101)
        case .cpuTemp: return RGBA(240, 98, 146)
        case .vram: return RGBA(255, 171, 145)
        case .diskRead, .diskWrite, .diskActive, .diskFree: return RGBA(255, 213, 79)
        case .up: return RGBA(255, 145, 0)
        case .down: return RGBA(38, 198, 218)
        case .todayUp, .todayDown: return RGBA(165, 214, 167)
        case .topProcess: return RGBA(176, 190, 197)
        case .battery: return RGBA(129, 199, 132)
        case .fan: return RGBA(144, 202, 249)
        }
    }

    /// On light backgrounds the Windows app darkens metric colours by 38 %.
    public func color(dark: Bool, override: RGBA? = nil) -> RGBA {
        let c = override ?? defaultColor
        return dark ? c : c.mix(RGBA(0, 0, 0), 0.38)
    }

    /// Metrics that hide themselves when this Mac lacks the sensor.
    public var needsSensor: Bool {
        switch self {
        case .gpu, .vram, .gpuTemp, .cpuTemp, .diskActive, .battery, .fan: return true
        default: return false
        }
    }
}
