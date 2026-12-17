import Foundation
import CoreWLAN
import SystemConfiguration
import CDarwin

/// Pure: link speed of an Ethernet media word (net/if_media.h: type 0x20 = Ethernet, subtype in the low
/// five bits, extended subtypes in bits 12-14), bits per second. nil for "auto", "none" and unknown media.
func ethernetMediaBps(_ word: Int32) -> UInt64? {
    let w = Int(word)
    guard w & 0xe0 == 0x20 else { return nil }
    let sub = (w & 0x1f) | ((w & 0x7000) >> 8)
    switch sub {
    case 3, 4, 5, 12, 13: return 10_000_000
    case 6, 7, 8, 9, 10: return 100_000_000
    case 11, 14, 15, 16, 24, 25: return 1_000_000_000
    case 22, 32: return 2_500_000_000
    case 23: return 5_000_000_000
    case 18, 19, 20, 21, 26, 27, 28, 29: return 10_000_000_000
    case 30: return 20_000_000_000
    default: return nil
    }
}

/// Wi-Fi (CoreWLAN: signal, noise, rate, channel, standard, security; the network name only when macOS
/// shares it, which needs location access this app never asks for) and the wired ports with the speeds
/// they can do (SIOCGIFMEDIA). About a millisecond; read when the Network page opens and every few
/// seconds while it is open (Wi-Fi only).
public final class NetworkPortReader: @unchecked Sendable {
    public private(set) var notes: [String] = []

    public init() {}

    public func wifi() -> WiFiInfo? {
        guard let iface = CWWiFiClient.shared().interface() else { return nil }
        var w = WiFiInfo(interface: iface.interfaceName ?? "en0")
        w.poweredOn = iface.powerOn()
        let rssi = iface.rssiValue()
        let noise = iface.noiseMeasurement()
        let tx = iface.transmitRate()
        if let ch = iface.wlanChannel() {
            w.channel = ch.channelNumber
            w.bandGHz = bandGHz(code: ch.channelBand.rawValue, channel: ch.channelNumber)
            w.channelWidthMHz = widthMHz(ch.channelWidth.rawValue)
        }
        w.connected = w.poweredOn && rssi < 0 && w.channel != nil
        if w.connected {
            w.rssi = rssi
            w.noise = noise < 0 ? noise : nil
            w.txRateMbps = tx > 0 ? tx : nil
            w.phy = phyName(iface.activePHYMode().rawValue)
            w.security = securityName(iface.security().rawValue)
            w.ssid = iface.ssid()
        }
        w.countryCode = iface.countryCode()
        let power = iface.transmitPower()
        w.transmitPowerMW = power > 0 ? power : nil
        return w
    }

    /// Every network port the Mac has (Ethernet, Wi-Fi, bridges), with link and top speeds.
    public func ports() -> [PortInfo] {
        notes.removeAll()
        var out: [PortInfo] = []
        let all: CFArray = SCNetworkInterfaceCopyAll()
        for i in 0..<CFArrayGetCount(all) {
            guard let raw = CFArrayGetValueAtIndex(all, i) else { continue }
            let iface = unsafeBitCast(raw, to: SCNetworkInterface.self)
            guard let bsdRef = SCNetworkInterfaceGetBSDName(iface) else { continue }
            let bsd = bsdRef as String
            let shown = (SCNetworkInterfaceGetLocalizedDisplayName(iface) as String?) ?? bsd
            let type = (SCNetworkInterfaceGetInterfaceType(iface) as String?) ?? ""
            let kind: String
            switch type {
            case "Ethernet": kind = "Ethernet"
            case "IEEE80211": kind = "Wi-Fi"
            case "Bridge": kind = "Bridge"
            default: kind = "Other"
            }
            var current: Int32 = 0, active: Int32 = 0, status: Int32 = 0
            var list = [Int32](repeating: 0, count: 64)
            let n = rm_ifmedia(bsd, &current, &active, &status, &list, Int32(list.count))
            var port = PortInfo(id: bsd, name: shown, kind: kind, active: false)
            if n >= 0 {
                let speeds = Set(list.prefix(Int(min(n, Int32(list.count)))).compactMap(ethernetMediaBps)).sorted()
                port.speeds = speeds
                port.maxBps = speeds.last
                let valid = status & 0x1 != 0
                port.active = valid ? status & 0x2 != 0 : false
                if port.active { port.linkBps = ethernetMediaBps(active) }
                notes.append("ports: \(bsd) '\(shown)' \(type) media=\(n) status=0x\(String(status, radix: 16)) active=0x\(String(UInt32(bitPattern: active), radix: 16)) speeds=\(speeds.map { $0 / 1_000_000 }) Mb/s")
            } else {
                notes.append("ports: \(bsd) '\(shown)' \(type) no media ioctl")
            }
            out.append(port)
        }
        out.sort { a, b in
            if a.active != b.active { return a.active }
            return a.id.localizedStandardCompare(b.id) == .orderedAscending
        }
        return out
    }

    // CoreWLAN raw values to words (kept here so RMSensors does not depend on RMCore).
    private func bandGHz(code: Int, channel: Int) -> Int? {
        switch code {
        case 1: return 2
        case 2: return 5
        case 3: return 6
        default: return channel > 0 && channel <= 14 ? 2 : (channel >= 32 ? 5 : nil)
        }
    }

    private func widthMHz(_ raw: Int) -> Int? {
        switch raw {
        case 1: return 20
        case 2: return 40
        case 3: return 80
        case 4: return 160
        default: return nil
        }
    }

    private func phyName(_ raw: Int) -> String? {
        switch raw {
        case 1: return "802.11a"
        case 2: return "802.11b"
        case 3: return "802.11g"
        case 4: return "Wi-Fi 4 (802.11n)"
        case 5: return "Wi-Fi 5 (802.11ac)"
        case 6: return "Wi-Fi 6 (802.11ax)"
        case 7: return "Wi-Fi 7 (802.11be)"
        default: return nil
        }
    }

    private func securityName(_ raw: Int) -> String? {
        let names = ["None", "WEP", "WPA Personal", "WPA/WPA2 Personal", "WPA2 Personal", "Personal", "Dynamic WEP",
                     "WPA Enterprise", "WPA/WPA2 Enterprise", "WPA2 Enterprise", "Enterprise", "WPA3 Personal",
                     "WPA3 Enterprise", "WPA2/WPA3 Personal", "Enhanced Open", "Enhanced Open"]
        return raw >= 0 && raw < names.count ? names[raw] : nil
    }
}
