import AppKit
import RMCore
import RMSensors
import SwiftUI

/// Bluetooth devices and their batteries (AirPods per bud and case). Read when the page opens, then at
/// most once a minute while it stays open.
struct BluetoothPage: View {
    @ObservedObject var store: DeviceStore

    var body: some View {
        let devices = store.bluetooth
        VStack(alignment: .leading, spacing: 16) {
            if devices.isEmpty && !store.loaded.contains(.bluetooth) {
                DevLoading(text: "Looking for Bluetooth devices…")
            } else {
                header(devices)
                if devices.isEmpty {
                    DevEmpty(symbol: "dot.radiowaves.left.and.right", title: "No Bluetooth batteries",
                             detail: "Connect AirPods, a Magic Mouse, Keyboard or Trackpad to see their charge here.")
                } else {
                    DevGrid(minWidth: 240) {
                        ForEach(devices) { d in card(d) }
                    }
                }
            }
        }
    }

    private func header(_ devices: [BTDevice]) -> some View {
        let low = devices.filter { ($0.lowest ?? 100) <= 20 }.sorted { ($0.lowest ?? 0) < ($1.lowest ?? 0) }
        let connected = devices.filter(\.connected).count
        let title: String
        if let l = low.first, let pct = l.lowest {
            title = "\(l.name) is at \(pct)%"
        } else if devices.isEmpty {
            title = "Nothing connected"
        } else {
            title = connected == 1 ? "1 device connected" : "\(connected) devices connected"
        }
        return HStack(alignment: .center) {
            DevVerdict(symbol: low.isEmpty ? "dot.radiowaves.left.and.right" : "battery.25",
                       tint: !low.isEmpty ? DevTone.warn : (devices.isEmpty ? DevTone.muted : DevTone.good),
                       title: title, detail: low.isEmpty ? (devices.isEmpty ? nil : "Batteries look fine") : "Charge it soon")
            VStack(alignment: .trailing, spacing: 4) {
                Button {
                    store.refresh(.bluetooth)
                } label: {
                    if store.bluetoothBusy {
                        ProgressView().controlSize(.small)
                    } else {
                        Label("Refresh", systemImage: "arrow.clockwise")
                    }
                }
                .disabled(store.bluetoothBusy)
                if let u = store.bluetoothUpdated {
                    Text("Updated \(devClock(u))").font(.caption).foregroundStyle(.secondary)
                }
            }
        }
    }

    private func symbol(_ kind: String) -> String {
        switch kind {
        case "Headphones": return "airpodspro"
        case "Keyboard": return "keyboard"
        case "Mouse": return "magicmouse"
        case "Trackpad": return "hand.point.up.left"
        case "Gamepad": return "gamecontroller"
        case "Speaker": return "hifispeaker"
        default: return "dot.radiowaves.left.and.right"
        }
    }

    private func card(_ d: BTDevice) -> some View {
        let low = (d.lowest ?? 100) <= 20
        return DeviceCard(title: d.name, subtitle: d.connected ? d.kind : "\(d.kind) · not connected", symbol: symbol(d.kind),
                          tint: d.connected ? .blue : .secondary, badge: low ? "Low" : nil, badgeTint: DevTone.warn) {
            if d.batteries.isEmpty {
                Text("Shares no battery level.").font(.callout).foregroundStyle(.secondary)
            } else {
                HStack(alignment: .top, spacing: 10) {
                    ForEach(Array(d.batteries.enumerated()), id: \.offset) { _, b in
                        let tint = DevTone.level(Double(b.percent) / 100)
                        VStack(spacing: 4) {
                            Ring(fraction: Double(b.percent) / 100, color: tint, value: "\(b.percent)", size: d.batteries.count > 1 ? 56 : 78)
                            if !b.label.isEmpty {
                                Text(b.label).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                    Spacer(minLength: 0)
                }
                .opacity(d.connected ? 1 : 0.55)
            }
        }
    }
}
