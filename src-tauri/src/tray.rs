//! The icon beside the clock. Closing the window leaves the app running there.
//!
//! A left click opens a small panel, drawn by `src/tray` like the rest of the app. A
//! right click opens the system's own menu, which is there on every desktop. macOS has
//! the menu for both, as its other apps do.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread::sleep,
    time::{Duration, Instant},
};

use tauri::{
    menu::{IconMenuItem, Menu, NativeIcon, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Runtime, State, Window, WindowEvent, Wry,
};

const MAIN: &str = "main";
/// Tells the main window which screen was asked for.
const OPEN: &str = "tray:go";
/// Tells the main window whether anybody can see it.
const SHOWN: &str = "window:shown";
/// Tells the main window that the user closed it to the tray.
const CLOSED: &str = "window:closed";
const LONGEST_MINIMIZING: Duration = Duration::from_secs(1);
/// Until the desktop has drawn what was behind it.
const REDRAWN: Duration = Duration::from_millis(400);

struct Items {
    open: IconMenuItem<Wry>,
    settings: IconMenuItem<Wry>,
    quit: IconMenuItem<Wry>,
}

#[derive(Default)]
pub struct Tray {
    items: Mutex<Option<Items>>,
    /// Minimized by `step_aside`, and not back yet.
    is_aside: AtomicBool,
    #[cfg(target_os = "linux")]
    last_place: Mutex<Option<tauri::PhysicalPosition<i32>>>,
    #[cfg(not(target_os = "macos"))]
    panel: panel::Place,
}

/// Brings the window back from the tray, the taskbar, or behind another one.
pub fn show_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MAIN) else {
        return;
    };
    let was_hidden = !window.is_visible().unwrap_or(true);
    let _ = window.show();
    if was_hidden {
        let _ = app.emit_to(MAIN, SHOWN, true);
    }
    // A window manager on X11 places a window that was hidden as if it were new.
    #[cfg(target_os = "linux")]
    if was_hidden && !window.is_maximized().unwrap_or(false) {
        if let Some(place) = app.state::<Tray>().last_place.lock().unwrap().take() {
            let _ = window.set_position(place);
        }
    }
    let _ = window.unminimize();
    let _ = window.set_focus();
}

/// Gives the screen to the program the assistant is about to use, which this window would
/// cover, and keep the keyboard from. Says whether it was in the way.
pub fn step_aside<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(window) = app.get_webview_window(MAIN) else {
        return false;
    };
    let is_away = || !window.is_visible().unwrap_or(true) || window.is_minimized().unwrap_or(false);
    if is_away() || window.minimize().is_err() {
        return false;
    }
    let start = Instant::now();
    while !is_away() && start.elapsed() < LONGEST_MINIMIZING {
        sleep(Duration::from_millis(20));
    }
    sleep(REDRAWN);
    app.state::<Tray>().is_aside.store(true, Ordering::Relaxed);
    let _ = app.emit_to(MAIN, SHOWN, false);
    true
}

pub fn go(app: &AppHandle, to: Option<&str>) {
    show_window(app);
    if let Some(to) = to {
        let _ = app.emit_to(MAIN, OPEN, to);
    }
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    match (window.label(), event) {
        (MAIN, WindowEvent::CloseRequested { api, .. }) => {
            api.prevent_close();
            #[cfg(target_os = "linux")]
            {
                *window.state::<Tray>().last_place.lock().unwrap() = window.outer_position().ok();
            }
            let _ = window.hide();
            let _ = window.emit_to(MAIN, SHOWN, false);
            let _ = window.emit_to(MAIN, CLOSED, ());
        }
        (MAIN, WindowEvent::Focused(true)) => {
            let tray = window.state::<Tray>();
            if tray.is_aside.swap(false, Ordering::Relaxed) {
                let _ = window.emit_to(MAIN, SHOWN, true);
            }
        }
        #[cfg(not(target_os = "macos"))]
        (panel::LABEL, WindowEvent::Focused(false)) => panel::hide(window.app_handle()),
        _ => {}
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, icon| {
        IconMenuItem::with_id_and_native_icon(app, id, text, true, Some(icon), None::<&str>)
    };
    // In English until the window has read the language, a moment later.
    let items = Items {
        open: IconMenuItem::with_id(
            app,
            "open",
            "Open Agento",
            true,
            app.default_window_icon().cloned(),
            None::<&str>,
        )?,
        settings: item("settings", "Settings", NativeIcon::PreferencesGeneral)?,
        quit: item("quit", "Quit Agento", NativeIcon::StopProgress)?,
    };
    let menu = Menu::with_items(
        app,
        &[
            &items.open,
            &items.settings,
            &PredefinedMenuItem::separator(app)?,
            &items.quit,
        ],
    )?;
    *app.state::<Tray>().items.lock().unwrap() = Some(items);

    let mut tray = TrayIconBuilder::with_id("agento")
        .title("Agento")
        .tooltip("Agento")
        .menu(&menu)
        .show_menu_on_left_click(cfg!(target_os = "macos"))
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => go(app, None),
            "settings" => go(app, Some("settings")),
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    #[cfg(not(target_os = "macos"))]
    {
        tray = tray.on_tray_icon_event(panel::on_tray_event);
    }
    tray.build(app)?;
    Ok(())
}

/// The menu in the language of the app.
#[tauri::command]
pub fn set_tray_texts(
    tray: State<'_, Tray>,
    open: String,
    settings: String,
    quit: String,
) -> tauri::Result<()> {
    if let Some(items) = tray.items.lock().unwrap().as_ref() {
        items.open.set_text(open)?;
        items.settings.set_text(settings)?;
        items.quit.set_text(quit)?;
    }
    Ok(())
}

/// Shows the window, at a screen when one is named.
#[tauri::command]
pub fn open_from_tray(app: AppHandle, to: Option<String>) {
    #[cfg(not(target_os = "macos"))]
    panel::hide(&app);
    go(&app, to.as_deref());
}

/// The panel has drawn itself for the first time. Answers with its edge.
#[tauri::command]
pub fn show_tray_panel(app: AppHandle) -> &'static str {
    #[cfg(not(target_os = "macos"))]
    return panel::show(&app);
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        "top"
    }
}

#[tauri::command]
pub fn hide_tray_panel(app: AppHandle) {
    #[cfg(not(target_os = "macos"))]
    panel::hide(&app);
    #[cfg(target_os = "macos")]
    let _ = app;
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

#[cfg(not(target_os = "macos"))]
mod panel {
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };

    use tauri::{
        tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconEvent},
        AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewUrl,
        WebviewWindowBuilder,
    };

    use super::Tray;

    pub const LABEL: &str = "tray";
    /// Room for the tallest panel and its shadow. What it leaves empty is transparent.
    const SIZE: LogicalSize<f64> = LogicalSize::new(352.0, 560.0);
    /// The click that closes the panel, by taking its focus, is also a click on the icon.
    const SAME_CLICK: Duration = Duration::from_millis(300);

    #[derive(Default)]
    pub struct Place {
        clicked: Mutex<PhysicalPosition<f64>>,
        hidden_at: Mutex<Option<Instant>>,
    }

    pub fn on_tray_event(tray: &TrayIcon, event: TrayIconEvent) {
        let TrayIconEvent::Click {
            position,
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        else {
            return;
        };
        let app = tray.app_handle().clone();
        let state = app.state::<Tray>();
        let was_open = state
            .panel
            .hidden_at
            .lock()
            .unwrap()
            .is_some_and(|at| at.elapsed() < SAME_CLICK);
        if was_open {
            return;
        }
        // Some desktops on Linux don't say where the icon is.
        let clicked = if position.x == 0.0 && position.y == 0.0 {
            app.cursor_position().unwrap_or(position)
        } else {
            position
        };
        *state.panel.clicked.lock().unwrap() = clicked;

        if let Some(window) = app.get_webview_window(LABEL) {
            if window.is_visible().unwrap_or(false) {
                hide(&app);
            } else {
                let edge = show(&app);
                let _ = app.emit_to(LABEL, "tray:open", edge);
            }
            return;
        }
        // Made at the first click, and shown by the page once it is drawn. Not here: on
        // Windows, making a window inside an event handler never ends.
        tauri::async_runtime::spawn(async move {
            let window =
                WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("tray.html".into()))
                    .title("Agento")
                    .inner_size(SIZE.width, SIZE.height)
                    .resizable(false)
                    .decorations(false)
                    .transparent(true)
                    .shadow(false)
                    .always_on_top(true)
                    .skip_taskbar(true)
                    .visible(false)
                    .build();
            if let Err(error) = window {
                eprintln!("Could not open the tray panel: {error}");
            }
        });
    }

    /// Where the panel goes on a line: centered on the click, inside the screen.
    fn beside(clicked: f64, length: f64, start: f64, end: f64) -> f64 {
        (clicked - length / 2.0).min(end - length).max(start)
    }

    /// Puts the panel next to the icon. Answers with the edge of the screen it is at.
    pub fn show(app: &AppHandle) -> &'static str {
        let Some(window) = app.get_webview_window(LABEL) else {
            return "bottom";
        };
        let clicked = *app.state::<Tray>().panel.clicked.lock().unwrap();
        let monitor = app
            .monitor_from_point(clicked.x, clicked.y)
            .ok()
            .flatten()
            .or_else(|| app.primary_monitor().ok().flatten());
        let mut edge = "bottom";
        if let Some(monitor) = monitor {
            let size = SIZE.to_physical::<f64>(monitor.scale_factor());
            let area = monitor.work_area();
            let (left, top) = (f64::from(area.position.x), f64::from(area.position.y));
            let right = left + f64::from(area.size.width);
            let bottom = top + f64::from(area.size.height);
            let y = if clicked.y < (top + bottom) / 2.0 {
                edge = "top";
                top
            } else {
                bottom - size.height
            };
            let x = beside(clicked.x, size.width, left, right);
            let _ = window.set_position(PhysicalPosition::new(x, y));
            let _ = window.show();
            // Hidden windows can forget their place on X11.
            let _ = window.set_position(PhysicalPosition::new(x, y));
        } else {
            let _ = window.show();
        }
        let _ = window.set_focus();
        edge
    }

    pub fn hide(app: &AppHandle) {
        if let Some(window) = app.get_webview_window(LABEL) {
            if window.is_visible().unwrap_or(false) {
                *app.state::<Tray>().panel.hidden_at.lock().unwrap() = Some(Instant::now());
                let _ = window.hide();
                let _ = app.emit_to(LABEL, "tray:close", ());
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::beside;

        #[test]
        fn the_panel_stays_inside_the_screen() {
            assert_eq!(beside(960.0, 352.0, 0.0, 1920.0), 784.0);
            assert_eq!(beside(1900.0, 352.0, 0.0, 1920.0), 1568.0);
            assert_eq!(beside(10.0, 352.0, 0.0, 1920.0), 0.0);
        }
    }
}
