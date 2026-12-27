//! Best-effort local presentation of a script achievement. No Steam account is involved.
use super::CommandContext;

pub(super) fn announce(ctx: &mut CommandContext, id: &str) {
    let title =
        super::game_title::resolve_game_title(ctx.tables.gameexe.as_ref(), &ctx.project_dir);
    #[cfg(any(
        test,
        target_os = "macos",
        target_os = "ios",
        target_os = "android",
        target_os = "linux",
        target_os = "windows",
        all(target_arch = "wasm32", target_os = "unknown")
    ))]
    let body = format!("Achievement unlocked · {id}");
    // A successful submission does not guarantee that the OS displayed a banner.
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    web_sys::console::log_1(&format!("[achievement] {title} | {id}").into());
    #[cfg(target_os = "android")]
    if CALLBACK.get().is_none() || cfg!(any(test, feature = "virtual-clock")) {
        log::warn!("[achievement] {title} | {id}");
    }
    #[cfg(not(any(
        target_os = "android",
        all(target_arch = "wasm32", target_os = "unknown")
    )))]
    {
        use std::io::Write;
        let _ = writeln!(std::io::stderr(), "[achievement] {title} | {id}");
    }
    #[cfg(test)]
    EVENTS.with(|events| events.borrow_mut().push((title.clone(), body.clone())));
    if ctx.audio.uses_host_output() || cfg!(any(test, feature = "virtual-clock")) {
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
    if let Some(callback) = CALLBACK.get() {
        let title: Vec<_> = title.encode_utf16().collect();
        let body: Vec<_> = body.encode_utf16().collect();
        callback(title.as_ptr(), title.len(), body.as_ptr(), body.len());
        return;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    desktop_helper(&title, &body);
    #[cfg(all(feature = "desktop", target_os = "windows"))]
    if let Some(window) = ctx.desktop_window {
        ctx.achievement_icon.show(window, &title, &body);
    }
    #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
    {
        use web_sys::{Notification, NotificationOptions, NotificationPermission};
        // Script callbacks have no user gesture to authorize browser notifications.
        if js_sys::Reflect::get(&js_sys::global(), &"Notification".into())
            .is_ok_and(|value| value.is_function())
            && Notification::permission() == NotificationPermission::Granted
        {
            let options = NotificationOptions::new();
            options.set_body(&body);
            options.set_silent(Some(true));
            let _ = Notification::new_with_options(&title, &options);
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static EVENTS: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
type Callback = extern "C" fn(*const u16, usize, *const u16, usize);

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
static CALLBACK: std::sync::OnceLock<Callback> = std::sync::OnceLock::new();

/// Install the launcher's process-lifetime callback. Both UTF-16 slices are
/// borrowed only for the call. The launcher copies them before queuing UI work.
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "android"))]
#[cfg(feature = "ffi")]
#[unsafe(no_mangle)]
pub extern "C" fn siglus_set_achievement_callback(callback: Callback) {
    let _ = CALLBACK.set(callback);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn desktop_helper(title: &str, body: &str) {
    use std::process::Stdio;
    // Never interpolate a game string into shell or AppleScript source.
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut cmd = std::process::Command::new("/usr/bin/osascript");
        cmd.args(["-e", "on run argv\ndisplay notification (item 2 of argv) with title (item 1 of argv)\nend run", "--", title, body]);
        cmd
    };
    #[cfg(target_os = "linux")]
    let mut cmd = linux_command(title, body);
    // A stalled session bus must not block a script frame. Reap the helper.
    let _ = std::thread::Builder::new()
        .name("achievement".into())
        .spawn(move || {
            if !cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
            {
                log::debug!("Desktop notifications unavailable");
            }
        });
}

#[cfg(any(test, target_os = "linux"))]
fn linux_command(title: &str, body: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new("notify-send");
    // Freedesktop allows markup in the body, but the script supplies plain text.
    let plain = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    cmd.args(["--app-name=Siglus", "--", title, &plain]);
    cmd
}

#[cfg(test)]
#[test]
fn linux_achievement_arguments_are_data() {
    let cmd = linux_command("-e", "<a>&\"$(echo test)\"");
    assert_eq!(cmd.get_program(), "notify-send");
    assert_eq!(
        cmd.get_args().collect::<Vec<_>>(),
        [
            "--app-name=Siglus",
            "--",
            "-e",
            "&lt;a&gt;&amp;\"$(echo test)\""
        ]
    );
}

#[cfg(all(feature = "desktop", target_os = "windows"))]
pub(super) use win::Icon;

#[cfg(all(feature = "desktop", target_os = "windows"))]
mod win {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::{
            Shell::*,
            WindowsAndMessaging::{IDI_APPLICATION, LoadIconW},
        },
    };

    #[derive(Default)]
    pub(crate) struct Icon(Option<isize>);

    fn data(hwnd: isize) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(hwnd as *mut _),
            uID: 1,
            ..Default::default()
        }
    }

    impl Icon {
        pub(super) fn show(&mut self, window: &dyn winit::window::Window, title: &str, body: &str) {
            let Ok(handle) = window.window_handle() else {
                return;
            };
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return;
            };
            let hwnd = handle.hwnd.get();
            let mut icon = data(hwnd);
            // Shell buffers include the terminator. Fall back to the full log
            // if the notification cannot be represented without truncation.
            let title: Vec<_> = title.encode_utf16().collect();
            let body: Vec<_> = body.encode_utf16().collect();
            if title.len() >= icon.szInfoTitle.len() || body.len() >= icon.szInfo.len() {
                return;
            }
            icon.szInfoTitle[..title.len()].copy_from_slice(&title);
            icon.szInfo[..body.len()].copy_from_slice(&body);
            icon.uFlags = NIF_INFO | NIF_ICON;
            icon.dwInfoFlags = NIIF_INFO | NIIF_NOSOUND;
            unsafe {
                let Ok(image) = LoadIconW(None, IDI_APPLICATION) else {
                    return;
                };
                icon.hIcon = image;
                if self.0 != Some(hwnd) {
                    self.remove();
                }
                // Explorer can restart while a game is running.
                if self.0.is_some() && Shell_NotifyIconW(NIM_MODIFY, &icon).as_bool() {
                    return;
                }
                self.0 = Shell_NotifyIconW(NIM_ADD, &icon).as_bool().then_some(hwnd);
            }
        }

        fn remove(&mut self) {
            if let Some(hwnd) = self.0.take() {
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                }
            }
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            self.remove();
        }
    }
}
