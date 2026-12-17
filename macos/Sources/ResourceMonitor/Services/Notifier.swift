import AppKit
import RMCore
import UserNotifications

/// Alerts as macOS notifications. Asks for permission the first time one fires.
@MainActor
final class Notifier: NSObject, UNUserNotificationCenterDelegate {
    private var center: UNUserNotificationCenter? {
        // UNUserNotificationCenter needs a bundle; `swift run` from the build folder has none.
        Bundle.main.bundleIdentifier == nil ? nil : UNUserNotificationCenter.current()
    }
    private var asked = false
    var onClick: (() -> Void)?

    func setUp() {
        center?.delegate = self
    }

    func post(_ a: Alert) {
        guard let c = center else { return }
        let send = {
            let n = UNMutableNotificationContent()
            n.title = a.title
            n.body = a.body
            n.sound = nil
            n.threadIdentifier = "alerts"
            c.add(UNNotificationRequest(identifier: "\(a.kind)-\(Date().timeIntervalSince1970)", content: n, trigger: nil))
        }
        if asked { send(); return }
        c.requestAuthorization(options: [.alert, .sound]) { ok, _ in
            DispatchQueue.main.async {
                self.asked = true
                if ok { send() }
            }
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                            withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .list])
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                            withCompletionHandler completionHandler: @escaping () -> Void) {
        DispatchQueue.main.async { MainActor.assumeIsolated { self.onClick?() } }
        completionHandler()
    }
}
