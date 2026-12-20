# ADR 0002 — Local notifications for script achievements

- Status: Accepted
- Date: 2026-12-20
- Scope: Siglus script commands, the scene VM and platform launchers
- Implementation: Command dispatch, platform adapters and console fallback implemented. Native banner delivery depends on the host session and permissions.

## Context

Siglus scripts call `steam.set_achievement(id)` with an identifier. The original
engine passes that identifier to Steamworks. The script supplies no localized
description, artwork or account identity. A game can run in this runtime
without a Steam client, an account or a network connection.

The compiler defines global element 166 with two void commands. Opcode 0 sets
an achievement and opcode 1 resets status. Treating zero as a disabled opcode
previously prevented ordinary unlocks from reaching the achievement handler.

## Decision

Treat each nonblank unlock as a local presentation event. Use the existing game
title resolver and show the exact script identifier in the notification body.
Write an achievement line to the platform console even when a notification is
submitted. The OS can suppress a banner after accepting a request.

Keep the VM independent of Steamworks and remote push services. Notification
failure, user denial and missing desktop services leave script execution and
the return stack unchanged. No game save format changes are needed.

| Host | Delivery |
| --- | --- |
| macOS and iOS apps | The launcher copies UTF-16 text from the VM callback, requests alert authorization on the first unlock and uses UserNotifications, including foreground presentation. |
| macOS command line | Run the system `osascript` helper with a fixed script and separate text arguments. |
| Windows | Use the game window and a notification area icon through `Shell_NotifyIconW`. Remove the icon when the VM is dropped. If text exceeds the shell fields, keep the full console record. |
| Linux | Run `notify-send` on the desktop session. Pass text as arguments and escape body markup. Missing libnotify tools or a notification daemon leave the console record available. |
| Android | Route the event through JNI to the active game activity and its Achievements channel. Request notification permission on Android 13 or later when needed. Keep events in memory while the permission dialog is open. Log to Logcat. |
| Web | Use the Notifications API when available and already authorized. A script event cannot provide the user gesture needed to ask for permission. Otherwise use the browser console. |
| Switch, Vita and other hosts | Print the achievement to the console. |

The desktop helpers run outside the VM thread. Unit tests and virtual-clock
replays do not request OS notifications. Platform permission and focus settings
remain under the user's control.

## Consequences

- The displayed ID may be an internal name. The runtime never claims that a
  Steam account earned the achievement.
- The engine keeps the last local achievement properties. It does not maintain
  an unlock database or deduplicate repeated calls. Replaying a scene can
  display the achievement again.
- `steam.reset_all_status()` clears the local Steam form properties without
  posting a banner, clearing notification history or changing a Steam account.
- Game titles and IDs may appear in system notification history and logs.
  No remote service receives them from this feature.

## Implementation references

- [Script dispatch and opcode regression test](../../crates/siglus_scene_vm/src/runtime/forms/steam.rs)
- [Platform routing and Linux argument test](../../crates/siglus_scene_vm/src/runtime/achievement.rs)
- [Apple launcher delegate](../../platform/apple/AchievementNotifications.swift)
- [Android activity](../../platform/android/app/src/main/java/com/chino/siglus/SiglusGameActivity.java)

The Linux adapter follows the [freedesktop notification specification](https://specifications.freedesktop.org/notification/latest/).
Permission handling follows the [Apple authorization guidance](https://developer.apple.com/documentation/usernotifications/asking-permission-to-use-notifications)
and [Android notification permission guidance](https://developer.android.com/develop/ui/views/notifications/notification-permission).
