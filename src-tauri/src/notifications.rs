//! The system's notifications. Tauri's own plugin does not report a click on a computer.

use notify_rust::{Notification, NotificationResponse};
use tauri::AppHandle;

use crate::tray;

/// The body is markup on Linux, and the text is a message.
#[cfg(target_os = "linux")]
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn build(app: &AppHandle, title: &str, body: &str) -> Notification {
    let mut notification = Notification::new();
    notification.appname("Agento").summary(title);

    #[cfg(target_os = "linux")]
    {
        notification
            .body(&escape(body))
            // The name of a click on the notification itself.
            .action("default", "Agento");
        let icon = app.default_window_icon().and_then(|icon| {
            let (width, height) = (icon.width() as i32, icon.height() as i32);
            notify_rust::Image::from_rgba(width, height, icon.rgba().to_vec()).ok()
        });
        if let Some(icon) = icon {
            // The library asks the desktop for this while it sends an image, which its
            // own runtime refuses. Asked for before, the answer is already there.
            let _ = *notify_rust::SPEC_VERSION;
            notification.image_data(icon);
        }
    }
    #[cfg(not(target_os = "linux"))]
    notification.body(body);

    // Only an installed app has a name of its own there.
    #[cfg(target_os = "windows")]
    if !tauri::is_dev() {
        notification.app_id(&app.config().identifier);
    }
    #[cfg(target_os = "macos")]
    if !tauri::is_dev() {
        let _ = notify_rust::set_application(&app.config().identifier);
    }
    notification
}

/// Shows a notification. A click on it opens the window at `to`.
#[tauri::command]
pub fn notify(app: AppHandle, title: String, body: String, to: String) {
    // It waits for the click, for as long as the notification is there.
    std::thread::spawn(move || {
        let shown = build(&app, &title, &body).show().and_then(|notification| {
            notification.wait_for_response(|response: &NotificationResponse| {
                if response.is_default_action() {
                    tray::go(&app, Some(&to));
                }
            })
        });
        if let Err(error) = shown {
            eprintln!("Could not show a notification: {error}");
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_message_is_never_markup() {
        assert_eq!(
            super::escape("a < b && <b>"),
            "a &lt; b &amp;&amp; &lt;b&gt;"
        );
    }
}
