import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Wi-Fi (signal, rate, band, standard, security) and every network port with its link speed against
/// the best it lists, plus live traffic per interface.
struct NetworkPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if !store.loaded.contains(.network) && store.ports.isEmpty {
                DevLoading(text: "Reading network ports…")
            } else {
                verdict
                DevGrid(minWidth: 300) {
                    if let w = store.wifi { wifiCard(w) }
                    ForEach(shownPorts) { p in portCard(p) }
                }
                if store.wifi == nil && shownPorts.isEmpty {
                    DevEmpty(symbol: "network", title: "No network ports", detail: "macOS lists no Wi-Fi or Ethernet port.")
                }
            }
        }
    }

    /// Ports other than Wi-Fi (its own card): Ethernet always, the rest only while linked.
    private var shownPorts: [PortInfo] {
        store.ports.filter { p in
            if p.kind == "Wi-Fi" || p.id == store.wifi?.interface { return false }
            return p.kind == "Ethernet" || p.active
        }
    }

    private func iface(_ id: String) -> NetInterface? {
        model.snap.interfaces.first { $0.bsdName == id }
    }

    @ViewBuilder private var verdict: some View {
        let eth = shownPorts.filter { $0.kind == "Ethernet" && $0.active }
        if let w = store.wifi, w.connected, let r = w.rssi, r < 0 {
            let bars = WiFiWords.bars(rssi: r)
            let slow = w.bandGHz == 2 || r < -75
            DevVerdict(symbol: slow ? "wifi.exclamationmark" : "wifi", tint: slow ? DevTone.warn : DevTone.good,
                       title: "\(WiFiWords.quality(rssi: r)) Wi-Fi signal" + (w.bandGHz.map { " on \(WiFiWords.bandName($0))" } ?? ""),
                       detail: bars <= 1 ? "Move closer to the router for more speed." : (w.bandGHz == 2 ? "5 GHz is faster near the router." : nil))
        } else if let e = eth.first {
            DevVerdict(symbol: "cable.connector", tint: DevTone.good, title: "Wired" + (e.linkBps.map { " at \(DevFmt.bitrate($0))" } ?? ""), detail: e.name)
        } else if let w = store.wifi, !w.poweredOn {
            DevVerdict(symbol: "wifi.slash", tint: DevTone.muted, title: "Wi-Fi is off", detail: nil)
        } else {
            DevVerdict(symbol: "network", tint: DevTone.muted, title: "Not connected", detail: nil)
        }
    }

    private func traffic(_ id: String, _ tint: Color) -> some View {
        let h = store.ifaceHistory[id]
        // Rates from the spark's newest point (the same sample); the address only for this Mac, not the demo.
        let down = h?.down.last.map { Double($0) } ?? iface(id)?.downBps
        let up = h?.up.last.map { Double($0) } ?? iface(id)?.upBps
        let ip = store.demo ? nil : iface(id)?.ipv4
        return VStack(alignment: .leading, spacing: 4) {
            if let h = h, h.down.count > 1 {
                Chart(lines: [.init(values: h.down, color: tint), .init(values: h.up, color: .orange, fill: false)], slots: DeviceStore.sparkLength)
                    .frame(height: 44)
            }
            if down != nil || ip != nil {
                HStack(spacing: 12) {
                    if let d = down { Label(Fmt.rate(d), systemImage: "arrow.down").foregroundStyle(tint) }
                    if let u = up { Label(Fmt.rate(u), systemImage: "arrow.up").foregroundStyle(.orange) }
                    Spacer()
                    if let ip = ip { Text(ip).foregroundStyle(.secondary).textSelection(.enabled) }
                }
                .font(.caption).monospacedDigit()
            }
        }
    }

    private func wifiCard(_ w: WiFiInfo) -> some View {
        let r = w.rssi ?? 0
        let bars = w.connected ? WiFiWords.bars(rssi: r) : 0
        let slow = w.connected && (w.bandGHz == 2 || (r < 0 && r < -75))
        let tint: Color = !w.connected ? DevTone.muted : (slow ? DevTone.warn : DevTone.good)
        let subtitle: String = {
            if !w.poweredOn { return "Off" }
            if !w.connected { return "Not connected" }
            return w.ssid ?? "Connected"
        }()
        return DeviceCard(title: "Wi-Fi", subtitle: subtitle, symbol: w.poweredOn ? "wifi" : "wifi.slash", tint: .blue,
                          badge: w.bandGHz.map { WiFiWords.bandName($0) }, badgeTint: w.bandGHz == 2 ? DevTone.warn : .blue) {
            if w.connected {
                HStack(alignment: .bottom, spacing: 14) {
                    DevSignalBars(bars: bars, tint: tint)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(r < 0 ? WiFiWords.quality(rssi: r) : "Signal not reported").font(.title3.weight(.semibold))
                        if r < 0 {
                            Text(DevFmt.dBm(r) + (w.noise.map { n in n < 0 ? " · noise \(DevFmt.dBm(n))" : "" } ?? ""))
                                .font(.caption).foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                    Spacer(minLength: 0)
                    if let tx = w.txRateMbps, tx > 0 {
                        DevBigValue(value: DevFmt.mbps(tx).components(separatedBy: " ").first ?? "",
                                    unit: DevFmt.mbps(tx).components(separatedBy: " ").last ?? "", caption: "link rate")
                    }
                }
                if let c = w.channel {
                    Fact(label: "Channel", value: "\(c)" + (w.channelWidthMHz.map { " · \($0) MHz wide" } ?? ""))
                }
                if let p = w.phy { Fact(label: "Standard", value: p) }
                if let s = w.security { Fact(label: "Security", value: s) }
                if w.ssid == nil {
                    Text("Network name hidden: macOS shares it only with apps allowed to see your location.")
                        .font(.caption2).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
                traffic(w.interface, .blue)
            } else {
                Text(w.poweredOn ? "Not joined to a network." : "Turn on Wi-Fi in Control Center.").font(.callout).foregroundStyle(.secondary)
            }
        }
    }

    /// "10M", "2.5G".
    static func short(_ bps: UInt64) -> String {
        let v = Double(bps)
        if v >= 1e9 { return String(format: "%gG", v / 1e9) }
        return String(format: "%gM", v / 1e6)
    }

    private func portSymbol(_ p: PortInfo) -> String {
        switch p.kind {
        case "Ethernet": return "cable.connector"
        case "Bridge": return "bolt.horizontal"
        default: return "network"
        }
    }

    private func portCard(_ p: PortInfo) -> some View {
        let link = p.linkBps ?? iface(p.id)?.linkBps
        let slow: Bool = {
            guard let l = link, let m = p.maxBps else { return false }
            return m >= 1_000_000_000 && l <= 100_000_000
        }()
        let below = link.flatMap { l in p.maxBps.map { l + 1_000_000 < $0 } } ?? false
        let tint: Color = !p.active ? DevTone.muted : (slow ? DevTone.warn : DevTone.good)
        return DeviceCard(title: p.name, subtitle: "\(p.id) · " + (p.active ? "Connected" : "Unplugged"), symbol: portSymbol(p),
                          tint: p.active ? .indigo : .secondary,
                          badge: p.active ? (slow ? "Slow link" : (below ? "Below best" : nil)) : nil,
                          badgeTint: slow ? DevTone.warn : DevTone.info) {
            if p.active, let l = link, l > 0 {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline) {
                        Text("Link").font(.callout)
                        Spacer()
                        Text(p.maxBps.map { $0 > l + 1_000_000 ? "\(DevFmt.bitrate(l)) of \(DevFmt.bitrate($0))" : DevFmt.bitrate(l) } ?? DevFmt.bitrate(l))
                            .font(.callout.weight(.semibold)).monospacedDigit().foregroundStyle(slow ? DevTone.warn : .primary)
                    }
                    if let m = p.maxBps, m > 0 { DevMeter(fraction: Double(l) / Double(m), tint: tint) }
                }
                if slow {
                    Text("A worn cable often drops to 100 Mb/s. Try another.").font(.caption).foregroundStyle(DevTone.warn)
                } else if below {
                    Text("The router or switch sets this speed.").font(.caption).foregroundStyle(.secondary)
                }
            } else if p.active {
                Fact(label: "Link", value: "Not reported")
            } else {
                Text(p.kind == "Ethernet" ? "Plug in a cable to see its speed." : "Not in use.").font(.callout).foregroundStyle(.secondary)
            }
            if !p.speeds.isEmpty {
                Fact(label: "Speeds", value: p.speeds.map(NetworkPage.short).joined(separator: " / "))
            }
            if p.active { traffic(p.id, .indigo) }
        }
    }
}
