import Foundation
import SystemConfiguration
import CDarwin

/// Pure: is this a physical interface whose traffic counts as "the network"? Wi-Fi and Ethernet are
/// `en<N>`. Everything that rides on top of them (VPN tunnels, bridges, AirDrop, Personal Hotspot,
/// virtual machine NICs, loopback) is left out so no byte is counted twice.
func isPhysicalInterface(_ name: String) -> Bool {
    let excluded = ["utun", "ipsec", "ppp", "awdl", "llw", "bridge", "lo", "gif", "stf", "anpi", "ap", "vmenet", "vnic", "pdp_ip", "XHC"]
    for prefix in excluded where name.hasPrefix(prefix) { return false }
    guard name.hasPrefix("en"), name.utf8.count > 2 else { return false }
    for b in name.utf8.dropFirst(2) where b < 0x30 || b > 0x39 { return false }
    return true
}

private let ifFlagUp: UInt32 = 0x1
private let ifFlagRunning: UInt32 = 0x40

/// Display names, the Wi-Fi flag and IPv4 addresses of the interfaces. Looking these up is the
/// expensive part of the network path, so it is cached and refreshed every 30 s.
final class InterfaceNames {
    private(set) var display: [String: String] = [:]
    private(set) var wifi: Set<String> = []
    private(set) var ipv4: [String: String] = [:]
    private var loaded = false
    private var lastNs: UInt64 = 0

    func refreshIfNeeded(nowNs: UInt64) {
        if loaded, nowNs &- lastNs < 30_000_000_000 { return }
        loaded = true
        lastNs = nowNs
        loadConfiguration()
        loadAddresses()
    }

    private func loadConfiguration() {
        var names: [String: String] = [:]
        var wifiSet = Set<String>()
        let all: CFArray = SCNetworkInterfaceCopyAll()
        for i in 0..<CFArrayGetCount(all) {
            guard let raw = CFArrayGetValueAtIndex(all, i) else { continue }
            let iface = unsafeBitCast(raw, to: SCNetworkInterface.self)
            guard let bsdName = SCNetworkInterfaceGetBSDName(iface) else { continue }
            let bsd = bsdName as String
            if let shown = SCNetworkInterfaceGetLocalizedDisplayName(iface) {
                names[bsd] = shown as String
            }
            if let kind = SCNetworkInterfaceGetInterfaceType(iface), (kind as String) == "IEEE80211" {
                wifiSet.insert(bsd)
            }
        }
        display = names
        wifi = wifiSet
    }

    private func loadAddresses() {
        var buf = [rm_ipv4_t](repeating: rm_ipv4_t(), count: 32)
        let cap = Int32(buf.count)
        let n = Int(rm_ipv4_list(&buf, cap))
        var map: [String: String] = [:]
        if n > 0 {
            for i in 0..<min(n, buf.count) {
                map[cString(fromTuple: buf[i].name)] = cString(fromTuple: buf[i].addr)
            }
        }
        ipv4 = map
    }
}

/// Network throughput from sysctl NET_RT_IFLIST2: 64-bit byte counters per interface, no wrap at 4 GB.
final class NetworkSampler {
    private struct Counters {
        var rx: UInt64
        var tx: UInt64
    }

    private var list = [rm_netif_t](repeating: rm_netif_t(), count: 48)
    private var prev: [String: Counters] = [:]
    private var next: [String: Counters] = [:]
    private var lastNs: UInt64 = 0
    private let names = InterfaceNames()

    func sample(nowNs: UInt64, options: SampleOptions, net: inout NetIO, rows: inout [NetInterface]) {
        var cap = Int32(list.count)
        var n = Int(rm_netif_list(&list, cap))
        if n > list.count {
            list = [rm_netif_t](repeating: rm_netif_t(), count: n + 16)
            cap = Int32(list.count)
            n = Int(rm_netif_list(&list, cap))
        }
        guard n >= 0 else { return }
        n = min(n, list.count)

        let elapsed = lastNs == 0 ? 0 : nowNs &- lastNs
        let wantRows = options.interfaces
        if wantRows { names.refreshIfNeeded(nowNs: nowNs) }

        var sent: UInt64 = 0
        var recv: UInt64 = 0
        next.removeAll(keepingCapacity: true)
        for i in 0..<n {
            // Cheap pre-filter on the raw bytes ("en"): most entries are lo0, utun*, awdl0, ...
            guard list[i].name.0 == 0x65, list[i].name.1 == 0x6e else { continue }
            let name = cString(fromTuple: list[i].name)
            guard isPhysicalInterface(name) else { continue }

            let flags = list[i].flags
            let isUp = (flags & ifFlagUp) != 0 && (flags & ifFlagRunning) != 0
            let now = Counters(rx: list[i].ibytes, tx: list[i].obytes)
            next[name] = now

            var dRx: UInt64 = 0
            var dTx: UInt64 = 0
            if elapsed > 0, let p = prev[name] {
                dRx = counterDelta(now.rx, p.rx)
                dTx = counterDelta(now.tx, p.tx)
            }
            if isUp, options.interface == nil || options.interface == name {
                recv &+= dRx
                sent &+= dTx
            }

            if wantRows, (flags & ifFlagUp) != 0 {
                let known = names.display[name]
                let address = names.ipv4[name]
                // Thunderbolt bridge member ports and the like have neither a service name nor an address.
                if known != nil || address != nil {
                    let baud = list[i].baudrate
                    rows.append(NetInterface(
                        bsdName: name,
                        displayName: known ?? name,
                        isWiFi: names.wifi.contains(name),
                        isUp: isUp,
                        upBps: perSecond(dTx, overNs: elapsed),
                        downBps: perSecond(dRx, overNs: elapsed),
                        ipv4: address,
                        // 0 and UInt32.max both mean "the driver does not say".
                        linkBps: (baud > 0 && baud < UInt64(UInt32.max)) ? baud : nil
                    ))
                }
            }
        }
        swap(&prev, &next)
        lastNs = nowNs

        net.sentDelta = sent
        net.recvDelta = recv
        net.upBps = perSecond(sent, overNs: elapsed)
        net.downBps = perSecond(recv, overNs: elapsed)
        if wantRows { rows.sort { $0.bsdName < $1.bsdName } }
    }

    func diagnostics() -> [String] {
        let cap = Int32(list.count)
        let count = Int(rm_netif_list(&list, cap))
        guard count >= 0 else { return ["net: sysctl NET_RT_IFLIST2 failed"] }
        var lines = ["net: \(count) interface(s) in the routing table"]
        for i in 0..<min(count, list.count) {
            let name = cString(fromTuple: list[i].name)
            guard name.hasPrefix("en") else { continue }
            let flags = list[i].flags
            lines.append("net:   \(name) flags=0x\(String(flags, radix: 16)) physical=\(isPhysicalInterface(name)) rx=\(list[i].ibytes) tx=\(list[i].obytes) baud=\(list[i].baudrate)")
        }
        return lines
    }
}
