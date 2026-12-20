import Foundation
import UserNotifications

private typealias AchievementCallback = @convention(c) (
    UnsafePointer<UInt16>, Int, UnsafePointer<UInt16>, Int
) -> Void

@_silgen_name("siglus_set_achievement_callback")
private func installAchievementCallback(_ callback: AchievementCallback)

final class AchievementNotifications: NSObject, UNUserNotificationCenterDelegate {
    private static let shared = AchievementNotifications()

    static func install() {
        UNUserNotificationCenter.current().delegate = shared
        installAchievementCallback { title, titleLength, body, bodyLength in
            let game = String(utf16CodeUnits: title, count: titleLength)
            let message = String(utf16CodeUnits: body, count: bodyLength)
            DispatchQueue.main.async {
                AchievementNotifications.shared.post(game: game, message: message)
            }
        }
    }

    private func post(game: String, message: String) {
        let center = UNUserNotificationCenter.current()
        // Ask only when a game first earns an achievement. The OS remembers the decision.
        center.requestAuthorization(options: [.alert]) { granted, error in
            guard granted, error == nil else { return }
            let content = UNMutableNotificationContent()
            content.title = game
            content.body = message
            let request = UNNotificationRequest(
                identifier: UUID().uuidString, content: content, trigger: nil
            )
            center.add(request) { error in
                if let error = error {
                    NSLog("Achievement notification unavailable: %@", error.localizedDescription)
                }
            }
        }
    }

    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler([.banner, .list])
    }
}
