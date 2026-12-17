import AppKit
import RMCore
import RMSensors
import SwiftUI

// Devices › Add-ons: one panel per add-on module that is slotted in and on (USB, Mic and camera, Earbuds
// nearby, Updates waiting, Thermal), in the device pages' card style; an empty state that leads to
// Settings › Modules when none is. Readers arm while the page is open (ModuleStore).

struct AddonsPage: View {
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    @ObservedObject var store: ModuleStore

    init(model: Model, nav: Navigation) {
        self.model = model
        self.nav = nav
        store = ModuleStore.shared
    }

    var body: some View {
        let on = model.settings.addOnsOn
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if on.isEmpty {
                    AddonsEmpty(nav: nav)
                } else {
                    verdict(on)
                    DevGrid(minWidth: 330, maxColumns: 3) {
                        ForEach(on) { id in panel(id) }
                    }
                    HStack(spacing: 4) {
                        Text("Add-ons come and go in")
                        Button("Settings \u{203A} Modules") { nav.page = .modules }.buttonStyle(.link)
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .onAppear { store.open(model) }
        .onDisappear { store.close() }
    }

    @ViewBuilder private func panel(_ id: ModuleID) -> some View {
        switch id {
        case .usb: USBPanel(store: store)
        case .micCamera: MicCameraPanel(store: store)
        case .earbuds: EarbudsPanel(store: store, nav: nav)
        case .updates: UpdatesPanel(store: store, uptime: store.demo ? ModuleDemo.uptime : model.snap.uptime)
        case .thermal: ThermalPanel(model: model, nav: nav, demo: store.demo)
        default: EmptyView()
        }
    }

    /// The page's one line: the first add-on with news, else "Nothing needs you".
    private func verdict(_ on: [ModuleID]) -> some View {
        var lines: [(String, String)] = []
        if on.contains(.usb), let d = store.usb.first(where: { $0.verdict == .slow }) {
            lines.append(("\(d.name) is on a slow USB port", "It runs at \(d.linkBps.map(DevFmt.bitrate) ?? "?") and can do \(d.canBps.map(DevFmt.bitrate) ?? "more")."))
        }
        if on.contains(.micCamera) {
            let open = store.avLog.uses.filter(\.now)
            if !open.isEmpty {
                let kinds = Set(open.map(\.kind))
                let what = kinds.count == 2 ? "The microphone and a camera are" : (kinds.contains(.camera) ? "A camera is" : "The microphone is")
                let apps = AVLog.names(open.flatMap(\.apps))
                lines.append(("\(what) in use", apps.isEmpty ? "Since \(devClock(open.map(\.start).min() ?? Date()))." : "By \(apps)."))
            }
        }
        if on.contains(.updates), let u = store.updates, u.waiting > 0 {
            lines.append(("\(u.waiting) update\(u.waiting == 1 ? "" : "s") waiting", u.needsRestart ? "Installing needs a restart." : "Install them in System Settings."))
        }
        if on.contains(.earbuds), let p = store.pods.first(where: { ($0.lowest ?? 100) <= 20 }), let l = p.lowest {
            lines.append(("\(p.name) is at \(l)%", "Charge it soon."))
        }
        let first = lines.first
        let more = lines.count > 1 ? " \u{00B7} \(lines.count - 1) more below" : ""
        return DevVerdict(symbol: first == nil ? "checkmark.circle" : "exclamationmark.circle", tint: first == nil ? DevTone.good : DevTone.warn,
                          title: first?.0 ?? "Nothing needs you",
                          detail: first.map { $0.1 + more } ?? "\(on.count) add-on\(on.count == 1 ? " is" : "s are") watching.")
    }
}

/// No add-on is in: what they are, and the way to the rack.
private struct AddonsEmpty: View {
    @ObservedObject var nav: Navigation

    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "puzzlepiece.extension").font(.system(size: 40, weight: .light)).foregroundStyle(.secondary)
            Text("No add-ons slotted in").font(.title3.weight(.semibold))
            Text("USB speeds, the microphone and camera in use, AirPods and Beats nearby, macOS updates waiting and heat each come as an add-on. Slot one in and its panel shows here.")
                .foregroundStyle(.secondary).multilineTextAlignment(.center).frame(maxWidth: 460)
            Button("Open Settings \u{203A} Modules") { nav.page = .modules }
                .buttonStyle(.borderedProminent)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 48)
    }
}

/// A small icon tile for a row.
private struct RowIcon: View {
    let symbol: String
    let tint: Color
    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(tint)
            .frame(width: 26, height: 26)
            .background(tint.opacity(0.12), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
    }
}

// MARK: - USB

private struct USBPanel: View {
    @ObservedObject var store: ModuleStore

    var body: some View {
        let devices = store.usb.filter { $0.kind != .hub }
        let slow = devices.filter { $0.verdict == .slow }
        DeviceCard(title: "USB", subtitle: store.usbRead ? "\(devices.count) device\(devices.count == 1 ? "" : "s")" : "Reading…",
                   symbol: "cable.connector", tint: slow.isEmpty ? .blue : DevTone.warn,
                   badge: store.usbRead ? (slow.isEmpty ? "Full speed" : "\(slow.count) slow") : nil,
                   badgeTint: slow.isEmpty ? DevTone.good : DevTone.warn) {
            if !store.usbRead {
                DevLoading(text: "Reading USB devices…")
            } else if devices.isEmpty {
                Text("Nothing on a USB port. Plug something in and it shows here.").font(.callout).foregroundStyle(.secondary)
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(devices.prefix(8)) { d in USBRow(device: d) }
                    if devices.count > 8 {
                        Text("and \(devices.count - 8) more").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
    }
}

private struct USBRow: View {
    let device: ModuleUSBDevice

    var body: some View {
        let slow = device.verdict == .slow
        let tint: Color = slow ? DevTone.warn : .blue
        HStack(alignment: .top, spacing: 10) {
            RowIcon(symbol: USBRow.symbol(device.kind), tint: tint)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline) {
                    Text(device.name).font(.callout.weight(.medium)).lineLimit(1).truncationMode(.middle)
                    Spacer(minLength: 6)
                    Text(device.linkBps.map(DevFmt.bitrate) ?? "–").font(.callout).monospacedDigit().foregroundStyle(slow ? DevTone.warn : .secondary)
                }
                DevMeter(fraction: ModuleUSB.fraction(device.linkBps), tint: tint, height: 5)
                Text(line).font(.caption).foregroundStyle(slow ? DevTone.warn : .secondary).lineLimit(2)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var line: String {
        var parts: [String] = [device.kind.word]
        if device.verdict == .slow, let c = device.canBps {
            parts.append("can do \(DevFmt.bitrate(c)): move it to a faster port or cable")
        } else if ModuleUSB.mayBeFaster(bcdUSB: device.bcdUSB, linkBps: device.linkBps) {
            parts.append("may do 10 Gb/s on a faster port")
        } else if let l = device.linkBps {
            parts.append(DevFmt.usbName(linkBps: l))
        }
        if let h = device.hub { parts.append("via \(h)") }
        return parts.joined(separator: " \u{00B7} ")
    }

    static func symbol(_ k: USBKind) -> String {
        switch k {
        case .storage: return "externaldrive"
        case .camera: return "web.camera"
        case .audio: return "headphones"
        case .input: return "keyboard"
        case .network: return "network"
        case .hub: return "point.3.connected.trianglepath.dotted"
        case .wireless: return "dot.radiowaves.left.and.right"
        case .phone: return "iphone"
        case .other: return "cable.connector"
        }
    }
}

// MARK: - mic and camera

private struct MicCameraPanel: View {
    @ObservedObject var store: ModuleStore

    var body: some View {
        let mic = store.avLog.open(.microphone)
        let cam = store.avLog.open(.camera)
        let inUse = (mic.isEmpty ? 0 : 1) + (cam.isEmpty ? 0 : 1)
        DeviceCard(title: "Mic and camera", subtitle: inUse == 0 ? "Nothing in use" : "In use now", symbol: "mic.fill",
                   tint: inUse == 0 ? .teal : DevTone.warn, badge: inUse == 0 ? nil : "Live", badgeTint: DevTone.warn) {
            if !store.avRead {
                DevLoading(text: "Reading microphones and cameras…")
            } else {
                // Ticks once a second while something is in use, for the running time.
                TimelineView(.periodic(from: .now, by: inUse > 0 ? 1 : 3600)) { ctx in
                    VStack(alignment: .leading, spacing: 12) {
                        AVRow(kind: .microphone, open: mic, last: store.avLog.last(.microphone),
                              devices: store.av.filter { $0.kind == .microphone }, now: ctx.date)
                        AVRow(kind: .camera, open: cam, last: store.avLog.last(.camera),
                              devices: store.av.filter { $0.kind == .camera }, now: ctx.date)
                        let recent = store.avLog.recent(5).filter { !$0.now }
                        if !recent.isEmpty {
                            Divider()
                            Text("Recently").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                            ForEach(recent) { u in RecentRow(use: u, now: ctx.date) }
                        }
                    }
                }
                Text(footnote).font(.caption2).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private var footnote: String {
        if #available(macOS 14.2, *) {
            return "Which app is known for the microphone. For cameras macOS only says that one runs. Nothing is recorded."
        }
        return "macOS says that a device runs, not which app (that needs macOS 14.2 for the microphone). Nothing is recorded."
    }
}

private struct AVRow: View {
    let kind: AVKind
    let open: [AVUse]
    let last: AVUse?
    let devices: [AVDevice]
    let now: Date

    var body: some View {
        let on = !open.isEmpty
        HStack(alignment: .top, spacing: 10) {
            RowIcon(symbol: kind == .microphone ? (on ? "mic.fill" : "mic") : (on ? "video.fill" : "video"), tint: on ? DevTone.warn : .secondary)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline) {
                    Text(kind.word).font(.callout.weight(.medium))
                    Spacer(minLength: 6)
                    Text(on ? AVLog.clock(now.timeIntervalSince(open.map(\.start).min() ?? now)) : "Idle")
                        .font(.system(.callout, design: .rounded).weight(on ? .semibold : .regular)).monospacedDigit()
                        .foregroundStyle(on ? DevTone.warn : .secondary)
                }
                Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(2)
            }
        }
        .accessibilityElement(children: .combine)
    }

    private var detail: String {
        if let u = open.first {
            let apps = AVLog.names(open.flatMap(\.apps))
            let since = u.approximate ? "seen since \(devClock(u.start))" : "since \(devClock(u.start))"
            return apps.isEmpty ? "\(u.name) \u{00B7} \(since)" : "\(apps) on \(u.name) \u{00B7} \(since)"
        }
        if let l = last, let stop = l.stop {
            let who = AVLog.names(l.apps)
            return "Last used \(AVLog.span(now.timeIntervalSince(stop))) ago\(who.isEmpty ? "" : " by \(who)") \u{00B7} \(l.name)"
        }
        if devices.isEmpty { return kind == .microphone ? "No microphone found." : "No camera found." }
        return devices.map(\.name).joined(separator: ", ")
    }
}

private struct RecentRow: View {
    let use: AVUse
    let now: Date

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: use.kind == .microphone ? "mic" : "video").font(.caption).foregroundStyle(.secondary).frame(width: 16)
            Text(AVLog.names(use.apps).isEmpty ? use.name : "\(AVLog.names(use.apps)) \u{00B7} \(use.name)")
                .font(.caption).lineLimit(1).truncationMode(.middle)
            Spacer(minLength: 6)
            Text("\(AVLog.span(now.timeIntervalSince(use.stop ?? now))) ago").font(.caption).monospacedDigit().foregroundStyle(.secondary)
        }
    }
}

// MARK: - earbuds

private struct EarbudsPanel: View {
    @ObservedObject var store: ModuleStore
    @ObservedObject var nav: Navigation

    var body: some View {
        let low = store.pods.contains { ($0.lowest ?? 100) <= 20 }
        DeviceCard(title: "Earbuds nearby", subtitle: subtitle, symbol: "airpodspro", tint: .blue,
                   badge: low ? "Low" : nil, badgeTint: DevTone.warn) {
            access
            if !store.podsRead {
                DevLoading(text: "Looking for AirPods and Beats…")
            } else if store.pods.isEmpty {
                Text(store.bluetoothAccess == .allowed ? "No AirPods or Beats near this Mac. Open the case nearby and they show." : "No AirPods or Beats connected.")
                    .font(.callout).foregroundStyle(.secondary)
            } else {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(store.pods.prefix(4)) { p in PodsRow(pods: p) }
                }
            }
        }
    }

    private var subtitle: String {
        switch store.bluetoothAccess {
        case .allowed: return store.bluetoothOn ? "Connected and nearby" : "Bluetooth is off"
        case .unsupported: return "Connected only (no Bluetooth LE)"
        default: return "Connected only"
        }
    }

    @ViewBuilder private var access: some View {
        switch store.bluetoothAccess {
        case .notDetermined:
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "hand.raised.fill").foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 6) {
                    Text("To hear earbuds that are not connected, macOS asks once for Bluetooth access. Listens only, never connects.")
                        .font(.callout).fixedSize(horizontal: false, vertical: true)
                    Button("Allow Bluetooth") { store.allowBluetooth() }.buttonStyle(.borderedProminent).controlSize(.small)
                }
            }
            .padding(10)
            .background(Color.orange.opacity(0.08), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        case .denied:
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: "hand.raised.slash.fill").foregroundStyle(.orange)
                VStack(alignment: .leading, spacing: 6) {
                    Text("Bluetooth access is off for Resource Monitor, so only connected earbuds show.")
                        .font(.callout).fixedSize(horizontal: false, vertical: true)
                    Button("Open Privacy & Security") {
                        if let u = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Bluetooth") { NSWorkspace.shared.open(u) }
                    }
                    .controlSize(.small)
                }
            }
            .padding(10)
            .background(Color.orange.opacity(0.08), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        case .allowed, .unsupported:
            EmptyView()
        }
    }
}

private struct PodsRow: View {
    let pods: PodsReading

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(pods.name).font(.callout.weight(.medium)).lineLimit(1)
                DevPill(text: pods.source == .connected ? "Connected" : "Nearby", tint: pods.source == .connected ? .blue : .secondary)
                Spacer(minLength: 0)
                if let r = pods.rssi, pods.source == .nearby {
                    Text(r > -60 ? "Close" : (r > -75 ? "In the room" : "Further off")).font(.caption).foregroundStyle(.secondary)
                }
            }
            HStack(alignment: .top, spacing: 14) {
                if let s = pods.single {
                    PodLevel(label: "Battery", value: s, charging: pods.chargingLeft)
                } else {
                    PodLevel(label: "Left", value: pods.left, charging: pods.chargingLeft)
                    PodLevel(label: "Right", value: pods.right, charging: pods.chargingRight)
                    PodLevel(label: "Case", value: pods.caseLevel, charging: pods.chargingCase)
                }
                Spacer(minLength: 0)
            }
        }
    }
}

private struct PodLevel: View {
    let label: String
    let value: Int?
    let charging: Bool

    var body: some View {
        let tint = value.map { DevTone.level(Double($0) / 100) } ?? .secondary
        VStack(spacing: 4) {
            ZStack(alignment: .topTrailing) {
                Ring(fraction: Double(value ?? 0) / 100, color: tint, value: value.map { "\($0)" } ?? "–", unit: value == nil ? "" : "%", size: 54)
                if charging {
                    Image(systemName: "bolt.fill").font(.system(size: 10, weight: .bold)).foregroundStyle(.green)
                        .padding(3).background(Circle().fill(Color(nsColor: .controlBackgroundColor)))
                        .offset(x: 4, y: -2)
                }
            }
            Text(label).font(.caption).foregroundStyle(.secondary)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(label) \(value.map { "\($0) percent" } ?? "not reported")\(charging ? ", charging" : "")")
    }
}

// MARK: - updates

private struct UpdatesPanel: View {
    @ObservedObject var store: ModuleStore
    let uptime: TimeInterval

    var body: some View {
        let u = store.updates
        let waiting = u?.waiting ?? 0
        DeviceCard(title: "Updates waiting", subtitle: subtitle(u), symbol: "arrow.triangle.2.circlepath",
                   tint: waiting > 0 ? DevTone.warn : DevTone.good,
                   badge: u == nil ? nil : (u?.needsRestart == true ? "Restart needed" : (waiting > 0 ? "\(waiting) waiting" : "Up to date")),
                   badgeTint: waiting > 0 ? DevTone.warn : DevTone.good) {
            HStack(alignment: .top, spacing: 24) {
                DevBigValue(value: u == nil ? "…" : "\(waiting)", unit: waiting == 1 ? "update" : "updates",
                            caption: u?.lastCheck.map { "macOS checked \(AVLog.span(Date().timeIntervalSince($0))) ago" } ?? "macOS's last check")
                DevBigValue(value: "\(Int(uptime / 86_400))", unit: Int(uptime / 86_400) == 1 ? "day" : "days", caption: "since the last restart")
            }
            if let items = u?.items, !items.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(items) { item in UpdateRow(item: item) }
                }
            }
            HStack(spacing: 10) {
                Button {
                    store.checkUpdates()
                } label: {
                    if store.checking {
                        HStack(spacing: 6) { ProgressView().controlSize(.small); Text("Checking…") }
                    } else {
                        Label("Check now", systemImage: "arrow.clockwise")
                    }
                }
                .disabled(store.checking || store.demo)
                Button("Software Update") {
                    if let url = URL(string: "x-apple.systempreferences:com.apple.Software-Update-Settings.extension") { NSWorkspace.shared.open(url) }
                }
                .buttonStyle(.link)
            }
            Text(store.checkNote ?? u?.checked.map { "Checked with Software Update at \(devClock($0))." } ?? "Check now asks Software Update; it never runs on its own.")
                .font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
    }

    private func subtitle(_ u: UpdatesInfo?) -> String {
        guard let u else { return "Reading…" }
        if u.automaticCheck == false { return "macOS checks are off" }
        return u.automaticDownload == true ? "macOS checks and downloads" : "macOS checks on its own"
    }
}

private struct UpdateRow: View {
    let item: UpdateItem

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            RowIcon(symbol: item.title.lowercased().hasPrefix("macos") ? "apple.logo" : "shippingbox", tint: DevTone.warn)
            VStack(alignment: .leading, spacing: 2) {
                Text(item.title).font(.callout.weight(.medium)).lineLimit(1)
                Text([item.version.map { "Version \($0)" }, item.bytes.map { DevFmt.decimal(Double($0)) }].compactMap { $0 }.joined(separator: " \u{00B7} "))
                    .font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 6)
            if item.needsRestart { DevPill(text: "Restart", tint: DevTone.warn) }
        }
    }
}

// MARK: - thermal

private struct ThermalPanel: View {
    @ObservedObject var model: Model
    @ObservedObject var nav: Navigation
    let demo: Bool

    var body: some View {
        let t = model.snap.thermals
        let state = demo ? 1 : min(max(t.state, 0), 3)
        let cpu = demo ? 71.0 : t.cpu
        let words = ["Cool", "Warm", "Hot", "Very hot"]
        let tints: [Color] = [DevTone.good, .yellow, DevTone.warn, DevTone.bad]
        let reason = HeldBack.reason(HeldBack.Inputs(thermal: state, lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled,
                                                     limit: demo ? nil : t.cpuSpeedLimit, onBattery: model.snap.battery.map { !$0.onAC } ?? false))
        let week = Date().timeIntervalSince1970 - 7 * 86_400
        let slowdowns = model.insights.core.held.episodes.done.filter { $0.start >= week && $0.thermal >= 2 }.count
        DeviceCard(title: "Thermal", subtitle: "macOS says \(ThermalWords.word(state).lowercased())", symbol: "thermometer.medium",
                   tint: tints[state], badge: words[state], badgeTint: tints[state]) {
            HStack(spacing: 4) {
                ForEach(0..<4, id: \.self) { i in
                    Capsule().fill(i <= state ? tints[state] : Color.secondary.opacity(0.18)).frame(height: 8)
                }
            }
            if let c = cpu { Fact(label: "CPU", value: Fmt.temperature(c)) }
            if !demo, let g = t.gpu { Fact(label: "GPU", value: Fmt.temperature(g)) }
            if let l = demo ? nil : t.cpuSpeedLimit { Fact(label: "CPU speed allowed", value: Fmt.percent(l)) }
            Fact(label: "Held back", value: reason == .none ? "No" : reason.text)
            Fact(label: "Heat slowdowns this week", value: "\(slowdowns)")
            HStack {
                Spacer()
                Button {
                    nav.page = .heldBack
                } label: {
                    HStack(spacing: 2) {
                        Text("Held Back")
                        Image(systemName: "chevron.right").font(.caption2.weight(.semibold))
                    }
                }
                .buttonStyle(.link)
                .font(.callout)
            }
        }
    }
}
