import AppKit
import RMCore
import RMSensors
import SwiftUI

/// One card per physical drive (internal SSD, USB and Thunderbolt externals): what it is, how it is
/// connected, its volumes, live read / write, health. Click a card for its details below.
struct DrivesPage: View {
    @ObservedObject var model: Model
    @ObservedObject var store: DeviceStore
    @State private var selected: String?

    var body: some View {
        let drives = store.drives
        VStack(alignment: .leading, spacing: 16) {
            if drives.isEmpty {
                if store.loaded.contains(.drives) {
                    DevEmpty(symbol: "internaldrive", title: "No drives found", detail: "macOS lists no physical drives to this app.")
                } else {
                    DevLoading(text: "Reading drives…")
                }
            } else {
                let v = verdict(drives)
                DevVerdict(symbol: v.symbol, tint: v.tint, title: v.title, detail: v.detail)
                DevGrid(minWidth: 320) {
                    ForEach(drives) { d in
                        driveCard(d, selected: d.id == current?.id)
                            .contentShape(Rectangle())
                            .onTapGesture { selected = d.id }
                    }
                }
                if let d = current {
                    DevSectionTitle(text: d.name)
                    DevGrid(minWidth: 280) {
                        healthCard(d)
                        connectionCard(d)
                        activityCard(d)
                    }
                }
            }
        }
    }

    private var current: DriveInfo? {
        store.drives.first { $0.id == selected } ?? store.drives.first
    }

    // MARK: verdict

    private func verdict(_ drives: [DriveInfo]) -> (symbol: String, tint: Color, title: String, detail: String) {
        let count = drives.count == 1 ? "1 drive" : "\(drives.count) drives"
        let failing = drives.filter { DrivesPage.health($0).state == .slow }
        if let f = failing.first {
            return ("exclamationmark.triangle.fill", DevTone.bad, "\(f.name) reports a problem", "Back it up now. \(count) in all.")
        }
        let slowUSB = drives.filter { d in
            guard let u = d.usb, let link = u.linkBps else { return false }
            return link <= 480_000_000 && (u.bcdUSB ?? 0) >= 0x0210
        }
        if let s = slowUSB.first {
            return ("tortoise.fill", DevTone.warn, "\(s.name) runs at USB 2 speed", "A USB 3 port and cable make it up to 10× faster.")
        }
        let reported = drives.filter { $0.nvme != nil || $0.smartStatus == "Verified" }.count
        let detail = reported == drives.count ? "All report good health." : (reported == 0 ? "Health not reported by these drives." : "\(reported) of \(drives.count) report their health; all good.")
        return ("internaldrive.fill", DevTone.good, "\(count), all working", detail)
    }

    /// A drive's health in one word.
    static func health(_ d: DriveInfo) -> (state: CheckState, word: String) {
        if let n = d.nvme { return n.healthy ? (.fine, "Healthy") : (.slow, "Check now") }
        switch d.smartStatus {
        case "Verified": return (.fine, "Healthy")
        case "Failing": return (.slow, "Failing")
        default: return (.unknown, "Not reported")
        }
    }

    private func symbol(_ d: DriveInfo) -> String {
        if d.isInternal { return "internaldrive.fill" }
        return "externaldrive.fill"
    }

    private func connection(_ d: DriveInfo) -> String {
        var parts: [String] = [d.interconnect == "PCI-Express" ? "NVMe" : d.interconnect]
        parts.append(d.isInternal ? "Internal" : "External")
        if let link = d.usb?.linkBps { parts.append(DevFmt.usbName(linkBps: link)) }
        return parts.joined(separator: " · ")
    }

    // MARK: cards

    private func driveCard(_ d: DriveInfo, selected: Bool) -> some View {
        let h = DrivesPage.health(d)
        let rate = store.driveRates[d.id]
        let hist = store.driveHistory[d.id]
        let dk = model.dark
        let readColor = model.settings.color(.diskRead, dark: dk).color
        let writeColor = model.settings.color(.diskWrite, dark: dk).color
        return DeviceCard(title: d.name, subtitle: connection(d), symbol: symbol(d), tint: d.isInternal ? .accentColor : .indigo,
                          badge: h.word, badgeTint: DevTone.of(h.state), selected: selected) {
            HStack(alignment: .firstTextBaseline) {
                DevBigValue(value: DevFmt.capacity(d.capacity), caption: d.solidState == false ? "hard disk" : (d.solidState == true ? "SSD" : nil))
                Spacer()
                if let t = d.nvme?.temperatureC {
                    Label(Fmt.temperature(t), systemImage: "thermometer.medium").font(.callout).foregroundStyle(.secondary)
                }
            }
            ForEach(d.volumes) { v in
                VStack(alignment: .leading, spacing: 3) {
                    HStack {
                        Text(v.name).font(.callout).lineLimit(1)
                        Spacer()
                        Text("\(DevFmt.capacity(v.available)) free of \(DevFmt.capacity(v.total))").font(.caption).foregroundStyle(.secondary).monospacedDigit()
                    }
                    DevMeter(fraction: v.usedFraction, tint: DevTone.fullness(v.usedFraction), height: 7)
                }
            }
            if d.volumes.isEmpty {
                Text("No volume mounted").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Chart(lines: [
                .init(values: hist?.read ?? [], color: readColor),
                .init(values: hist?.write ?? [], color: writeColor.opacity(0.8), fill: false),
            ], slots: DeviceStore.sparkLength)
            .frame(height: 40)
            HStack(spacing: 14) {
                Label(Fmt.rate(rate?.read ?? 0), systemImage: "arrow.down").foregroundStyle(readColor)
                Label(Fmt.rate(rate?.write ?? 0), systemImage: "arrow.up").foregroundStyle(writeColor)
                Spacer()
            }
            .font(.caption.monospacedDigit())
            if let link = d.usb?.linkBps, link <= 480_000_000, (d.usb?.bcdUSB ?? 0) >= 0x0210 {
                Label("USB 2 speed: try a USB 3 port and cable", systemImage: "exclamationmark.triangle.fill")
                    .font(.caption).foregroundStyle(DevTone.warn)
            }
        }
    }

    private func healthCard(_ d: DriveInfo) -> some View {
        let h = DrivesPage.health(d)
        return DeviceCard(title: "Health", subtitle: d.nvme != nil ? "From the drive's own SMART log" : "SMART status",
                          symbol: "heart.text.square.fill", tint: DevTone.of(h.state), badge: h.word, badgeTint: DevTone.of(h.state)) {
            if let n = d.nvme {
                VStack(alignment: .leading, spacing: 3) {
                    HStack {
                        Text("Wear").font(.callout)
                        Spacer()
                        Text("\(n.percentUsed)% of rated life used").font(.caption).foregroundStyle(.secondary)
                    }
                    DevMeter(fraction: Double(n.percentUsed) / 100, tint: n.percentUsed >= 90 ? DevTone.bad : (n.percentUsed >= 70 ? DevTone.warn : DevTone.good))
                }
                Fact(label: "Spare blocks", value: "\(n.availableSpare)%")
                Fact(label: "Written", value: DevFmt.decimal(n.bytesWritten))
                Fact(label: "Read", value: DevFmt.decimal(n.bytesRead))
                Fact(label: "Powered on", value: "\(DevFmt.count(n.powerOnHours)) h")
                Fact(label: "Unsafe shutdowns", value: DevFmt.count(n.unsafeShutdowns))
                if n.mediaErrors > 0 { Fact(label: "Media errors", value: DevFmt.count(n.mediaErrors)) }
                if let t = n.temperatureC { Fact(label: "Temperature", value: Fmt.temperature(t)) }
            } else if let s = d.smartStatus {
                Fact(label: "SMART status", value: s)
                Text(s == "Verified" ? "The drive's self-check passes." : "This drive does not share detailed health with macOS.")
                    .font(.caption).foregroundStyle(.secondary)
            } else {
                Text("This drive does not report its health to macOS. USB enclosures rarely pass SMART through.")
                    .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func connectionCard(_ d: DriveInfo) -> some View {
        DeviceCard(title: "Connection", subtitle: d.isInternal ? "Built in" : "Plugged in", symbol: "cable.connector", tint: .indigo) {
            Fact(label: "Interface", value: d.interconnect == "PCI-Express" ? "NVMe (PCIe)" : d.interconnect)
            if let u = d.usb {
                if let link = u.linkBps { Fact(label: "Link", value: "\(DevFmt.usbName(linkBps: link)) · \(DevFmt.bitrate(link))") }
                if let bcd = u.bcdUSB, bcd > 0 { Fact(label: "Device reports", value: String(format: "USB %ld.%ld", bcd >> 8, (bcd >> 4) & 0xf)) }
            }
            if let v = d.vendor { Fact(label: "Maker", value: v) }
            if let r = d.revision { Fact(label: "Firmware", value: r) }
            Fact(label: "Removable", value: d.removable ? "Yes" : "No")
            Fact(label: "BSD name", value: d.id)
        }
    }

    private func activityCard(_ d: DriveInfo) -> some View {
        let rate = store.driveRates[d.id]
        let hist = store.driveHistory[d.id]
        let dk = model.dark
        let readColor = model.settings.color(.diskRead, dark: dk).color
        let writeColor = model.settings.color(.diskWrite, dark: dk).color
        return DeviceCard(title: "Activity", subtitle: "Last minute", symbol: "chart.xyaxis.line", tint: readColor) {
            Chart(lines: [
                .init(values: hist?.read ?? [], color: readColor),
                .init(values: hist?.write ?? [], color: writeColor.opacity(0.8), fill: false),
            ], slots: DeviceStore.sparkLength)
            .frame(minHeight: 90)
            Fact(label: "Read", value: Fmt.rate(rate?.read ?? 0))
            Fact(label: "Write", value: Fmt.rate(rate?.write ?? 0))
        }
    }
}
