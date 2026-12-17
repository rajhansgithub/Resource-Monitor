import Foundation

/// A notification to show.
public struct Alert: Equatable, Sendable {
    public enum Kind: Sendable { case cpu, ram, disk, battery, cap }
    public var kind: Kind
    public var title: String
    public var body: String
    public init(kind: Kind, title: String, body: String) { self.kind = kind; self.title = title; self.body = body }
}

/// What the alert rules read each sample.
public struct AlertInput: Sendable {
    public var cpu: Double
    public var ram: Double
    /// Boot volume used %, total and available bytes.
    public var diskUsedPercent: Double?
    public var diskTotal: UInt64 = 0
    public var diskAvailable: UInt64 = 0
    public var batteryPercent: Int?
    public var batteryOnAC = true
    public var batteryCharging = false
    /// Data used this billing cycle and percent of the cap.
    public var cap: (used: UInt64, percent: Double)?
    public init(cpu: Double, ram: Double) { self.cpu = cpu; self.ram = ram }
}

public struct AlertRules: Equatable, Sendable {
    public var enabled = true
    public var cpuPercent: Double = 95
    public var ramPercent: Double = 90
    public var seconds: Int = 60
    public var diskFreePercent: Double = 10
    public var batteryPercent: Int = 15
    public var cap = true
    public var capGB: Double = 0
    public init() {}
}

/// The Windows app's alert rules: CPU / memory above a limit for N seconds (re-armed 5
/// points below), boot volume nearly full (2-point hysteresis), battery low while
/// unplugged, data cap at 90 % and 100 %. Pure logic; time is passed in.
public struct AlertEngine: Sendable {
    private var cpuSince: TimeInterval?
    private var cpuDone = false
    private var ramSince: TimeInterval?
    private var ramDone = false
    private var diskDone = false
    private var batteryDone = false
    private var capLevel = 0

    public init() {}

    public mutating func check(_ i: AlertInput, rules r: AlertRules, now: TimeInterval) -> [Alert] {
        guard r.enabled else { return [] }
        var out: [Alert] = []
        func sustained(_ kind: Alert.Kind, _ v: Double, _ lim: Double, _ since: inout TimeInterval?, _ done: inout Bool, _ what: String) {
            guard lim > 0 else { return }
            if v >= lim {
                let t = since ?? now
                since = t
                if !done && now - t >= Double(r.seconds) {
                    done = true
                    out.append(Alert(kind: kind, title: "\(what) is at \(Fmt.percent(v))",
                                     body: "It has stayed above \(Fmt.percent(lim)) for \(Fmt.spoken(seconds: r.seconds))."))
                }
            } else if v < lim - 5 {
                since = nil
                done = false
            }
        }
        sustained(.cpu, i.cpu, r.cpuPercent, &cpuSince, &cpuDone, "CPU")
        sustained(.ram, i.ram, r.ramPercent, &ramSince, &ramDone, "Memory")

        if let used = i.diskUsedPercent {
            let free = 100 - used
            if r.diskFreePercent > 0 && free < r.diskFreePercent {
                if !diskDone {
                    diskDone = true
                    out.append(Alert(kind: .disk, title: "Startup disk almost full (\(Fmt.percent(free)) free)",
                                     body: "\(Fmt.bytes(i.diskAvailable)) free of \(Fmt.bytes(i.diskTotal))."))
                }
            } else if free > r.diskFreePercent + 2 {
                diskDone = false
            }
        }

        if let pct = i.batteryPercent {
            let low = !i.batteryOnAC && !i.batteryCharging && r.batteryPercent > 0 && pct <= r.batteryPercent
            if low && !batteryDone {
                batteryDone = true
                out.append(Alert(kind: .battery, title: "Battery low (\(pct)%)", body: "Plug in your charger."))
            } else if !low {
                batteryDone = false
            }
        }

        if r.cap, let c = i.cap {
            let level = c.percent >= 100 ? 2 : (c.percent >= 90 ? 1 : 0)
            if level > capLevel {
                out.append(Alert(kind: .cap, title: level == 2 ? "Monthly data cap reached" : "90% of your data cap used",
                                 body: "\(Fmt.bytes(c.used)) of \(Fmt.fixed(r.capGB, 0)) GB this billing cycle."))
            }
            capLevel = level
        }
        return out
    }
}
