// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod device;
mod notifications;
mod screen_control;
mod store;
mod token;
mod tray;
mod work;

use tauri::{
    plugin::{Builder as PluginBuilder, TauriPlugin},
    webview::{PermissionKind, PermissionResponse},
    Manager, RunEvent, Runtime, Url,
};
use tauri_plugin_deep_link::DeepLinkExt;

/// The window shows the app and nothing else: any other address belongs in the browser.
fn is_own_page(url: &Url) -> bool {
    let is_dev_server =
        cfg!(debug_assertions) && url.host_str() == Some("localhost") && url.port() == Some(1420);
    url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost") || is_dev_server
}

fn stay_in_app<R: Runtime>() -> TauriPlugin<R> {
    PluginBuilder::new("stay-in-app")
        .on_navigation(|_, url| is_own_page(url))
        .build()
}

/// How WebKitGTK plays the character's clips. A value the user set stays.
///
/// - It decodes on the graphics card when it can, and on some cards the clips then
///   turn green. They are small, so the CPU decodes them; the card stays as the last
///   resort, for a system with nothing else.
/// - It pauses a video it takes for invisible. The clips are drawn from hidden
///   videos, so without this the next clip never starts while one is playing.
#[cfg(target_os = "linux")]
fn set_up_video() {
    for (name, value) in [
        (
            "GST_PLUGIN_FEATURE_RANK",
            "vah264dec:1,vah264lpdec:1,vaapih264dec:1",
        ),
        ("WEBKIT_GST_ALLOW_PLAYBACK_OF_INVISIBLE_VIDEOS", "1"),
    ] {
        if std::env::var_os(name).is_none() {
            std::env::set_var(name, value);
        }
    }
}

fn main() {
    // Before any thread or web view starts, since both read the environment.
    #[cfg(target_os = "linux")]
    set_up_video();

    tauri::Builder::default()
        // First, as its documentation asks. A second launch, such as the browser
        // opening an `agento://` link, hands its link to the running app.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_window(app);
        }))
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_os::init())
        .plugin(stay_in_app())
        .manage(token::Session::default())
        .manage(device::ThisDevice::default())
        .manage(store::Store::default())
        .manage(tray::Tray::default())
        .manage(screen_control::Control::default())
        .on_window_event(tray::on_window_event)
        // The app asks for it only when the user presses the voice button. The
        // system still asks for its own permission where it has one.
        .on_permission_request(|webview, kind| match kind {
            PermissionKind::Microphone if webview.label() == "main" => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .invoke_handler(tauri::generate_handler![
            token::read_token,
            token::write_token,
            token::remove_token,
            device::read_device,
            notifications::notify,
            screen_control::support::screen_control_support,
            screen_control::support::open_screen_control_permissions,
            screen_control::is_screen_control_enabled,
            screen_control::set_screen_control_enabled,
            screen_control::perform_device_command,
            screen_control::sign::show_screen_control,
            screen_control::sign::end_screen_control,
            screen_control::sign::close_sign,
            screen_control::sign::give_mouse_back,
            screen_control::sign::mouse_from_sign,
            screen_control::sign::press_sign,
            screen_control::sign::sign_covers,
            screen_control::sign::sign_is_drawn,
            tray::set_tray_texts,
            tray::open_from_tray,
            tray::show_tray_panel,
            tray::hide_tray_panel,
            tray::quit
        ])
        .setup(|app| {
            // The installers of macOS and Windows register the link. An AppImage has
            // no installer, and neither has a development build.
            #[cfg(any(target_os = "linux", all(debug_assertions, windows)))]
            if let Err(error) = app.deep_link().register_all() {
                eprintln!("Could not register agento:// links: {error}");
            }
            #[cfg(not(any(target_os = "linux", all(debug_assertions, windows))))]
            let _ = app.deep_link();
            device::learn(app.handle());
            tray::create(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the app")
        .run(|app, event| {
            // Nothing a session started outlives the app.
            if let RunEvent::Exit = event {
                app.state::<screen_control::Control>().end_work();
            }
            // A click on the icon in the Dock, with the window closed.
            #[cfg(target_os = "macos")]
            if let RunEvent::Reopen { .. } = event {
                tray::show_window(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _: (_, RunEvent) = (app, event);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_opens_only_the_app() {
        let is_own = |url: &str| is_own_page(&Url::parse(url).unwrap());
        assert!(is_own("tauri://localhost/chats"));
        assert!(is_own("http://tauri.localhost/chats"));
        assert!(!is_own("https://example.com/tauri.localhost"));
        assert!(!is_own("https://tauri.localhost.example.com"));
        assert!(!is_own("file:///etc/passwd"));
    }
}
