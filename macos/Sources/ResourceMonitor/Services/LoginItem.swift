import Foundation
import ServiceManagement

/// "Open at login" through SMAppService (macOS 13+): the app shows up in System Settings ›
/// General › Login Items under its own name, and the user can switch it off there too.
enum LoginItem {
    static var enabled: Bool {
        SMAppService.mainApp.status == .enabled
    }

    /// True when the user must approve it in System Settings first.
    static var needsApproval: Bool {
        SMAppService.mainApp.status == .requiresApproval
    }

    @discardableResult
    static func set(_ on: Bool) -> Bool {
        do {
            if on { try SMAppService.mainApp.register() } else { try SMAppService.mainApp.unregister() }
            return true
        } catch {
            Log.write("login item \(on ? "on" : "off") failed: \(error.localizedDescription)")
            return false
        }
    }

    static func openSettings() {
        SMAppService.openSystemSettingsLoginItems()
    }
}
