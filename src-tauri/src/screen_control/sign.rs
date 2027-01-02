//! What the user sees during a session (P026 SCN-12, T306 DC-35): a bar with its state
//! and its buttons, and the assistant's own pointer with its name on it. Drawn by
//! `src/sign`. The main window talks to the server; stopping starts here, so it works
//! without a network.

use super::{
    guard::Kind,
    input::{Area, Input, Point},
    is_enabled,
    touch::Event,
    view::Screen,
    Control,
};
use crate::work;
use serde::Deserialize;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
    thread::sleep,
    time::{Duration, Instant},
};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Position, Runtime, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};

pub const BAR: &str = "sign";
pub const POINTER: &str = "pointer";
const MAIN: &str = "main";
/// Tells the main window what happened here: `touched`, or a button.
const HAPPENED: &str = "sign:happened";

/// The room the island grows in. Only the island itself takes clicks: `sign_covers`.
/// Elsewhere than on Linux the whole window takes them, so there it stays small, and a long
/// list scrolls.
const BAR_SIZE: LogicalSize<f64> = LogicalSize::new(
    500.0,
    if cfg!(target_os = "linux") {
        440.0
    } else {
        250.0
    },
);
/// Tells the page which edge of the screen the island hangs from.
const EDGE: &str = "sign:edge";
const POINTER_SIZE: LogicalSize<f64> = LogicalSize::new(290.0, 150.0);
/// Tells the pointer's page which way it goes, and then that it is there.
const WAY: &str = "sign:way";
/// Where the tip of the drawn pointer is in its window, the same as in `sign.css`, with room
/// for the trail behind it on every side. Never in the corner: on Linux the one pixel there
/// takes clicks, even of a window that lets them through.
const TIP: f64 = 64.0;
const LONGEST_DRAWING: Duration = Duration::from_secs(10);
const LONGEST_WAY: Duration = Duration::from_millis(400);
const CHECK: Duration = Duration::from_millis(20);

#[derive(Default)]
pub struct Sign {
    /// The windows whose page is ready to be seen.
    drawn: Mutex<HashSet<String>>,
    /// Where the island is in its window.
    island: Mutex<Option<Island>>,
}

/// In the page's units.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Island {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Sign {
    fn has_drawn(&self, label: &str) -> bool {
        self.drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(label)
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Pause,
    Resume,
    Control,
    Stop,
    Chat,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Control => "control",
            Self::Stop => "stop",
            Self::Chat => "chat",
        }
    }
}

fn build<R: Runtime>(app: &AppHandle<R>, label: &str, size: LogicalSize<f64>) -> tauri::Result<()> {
    if app.get_webview_window(label).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App("sign.html".into()))
        .title("Agento")
        .inner_size(size.width, size.height)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // The keyboard stays with the program being used.
        .focusable(false)
        .focused(false)
        .accept_first_mouse(true)
        // Windows and macOS leave it out of every picture. For Linux: `hide_from_picture`.
        .content_protected(true)
        .visible(false);
    let window = window.build()?;
    #[cfg(target_os = "linux")]
    if label == POINTER {
        let pointer = window.clone();
        window.run_on_main_thread(move || let_past_the_edge(&pointer))?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    Ok(())
}

/// The desktop keeps a window whole on the screen, and then the tip would not be where the
/// mouse is near an edge. Only some kinds may go past it. It has to be told before it shows.
#[cfg(target_os = "linux")]
fn let_past_the_edge<R: Runtime>(pointer: &WebviewWindow<R>) {
    use gtk::prelude::GtkWindowExt;

    if let Ok(window) = pointer.gtk_window() {
        window.set_type_hint(gtk::gdk::WindowTypeHint::Notification);
    }
}

/// Two windows can't be made and shown at once inside a command that blocks, so this waits
/// for their pages on a thread of its own.
fn wait_for_drawing(control: &Control, windows: &[&str]) -> Result<(), String> {
    let start = Instant::now();
    while !windows.iter().all(|label| control.sign.has_drawn(label)) {
        if start.elapsed() > LONGEST_DRAWING {
            return Err("the sign was not drawn".to_owned());
        }
        sleep(CHECK);
    }
    Ok(())
}

fn place_bar<R: Runtime>(window: &WebviewWindow<R>, at_top: bool) {
    let Some(monitor) = window.primary_monitor().ok().flatten() else {
        return;
    };
    let size = BAR_SIZE.to_physical::<f64>(monitor.scale_factor());
    let area = monitor.work_area();
    let left = f64::from(area.position.x) + (f64::from(area.size.width) - size.width) / 2.0;
    let top = f64::from(area.position.y);
    let down = if at_top {
        0.0
    } else {
        f64::from(area.size.height) - size.height
    };
    let _ = window.set_position(PhysicalPosition::new(left, top + down));
    let _ = window.emit_to(BAR, EDGE, if at_top { "top" } else { "bottom" });
}

/// The island changed its size. What is around it in its window belongs to the programs
/// below.
#[tauri::command]
pub fn sign_covers<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, island: Island) {
    if window.label() != BAR {
        return;
    }
    *app.state::<Control>()
        .sign
        .island
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(island);
    #[cfg(target_os = "linux")]
    {
        let shown = window.clone();
        let _ = window.run_on_main_thread(move || {
            use gtk::{cairo, prelude::WidgetExt};
            if let Ok(window) = shown.gtk_window() {
                let area = cairo::RectangleInt::new(
                    island.x.floor() as i32,
                    island.y.floor() as i32,
                    island.width.ceil() as i32,
                    island.height.ceil() as i32,
                );
                window.input_shape_combine_region(Some(&cairo::Region::create_rectangle(&area)));
            }
        });
    }
}

/// The island on the screen, in the mouse's units.
pub fn island_area<R: Runtime>(app: &AppHandle<R>) -> Option<Area> {
    let window = app.get_webview_window(BAR)?;
    let whole = super::OwnWindows::area(&window)?;
    let island = *app
        .state::<Control>()
        .sign
        .island
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(island) = island else {
        return Some(whole);
    };
    let scale = if cfg!(target_os = "macos") {
        1.0
    } else {
        window.scale_factor().ok()?
    };
    let (left, top) = (
        whole.0 + (island.x * scale) as i32,
        whole.1 + (island.y * scale) as i32,
    );
    Some((
        left,
        top,
        left + (island.width * scale) as i32,
        top + (island.height * scale) as i32,
    ))
}

/// Puts the assistant's pointer where its mouse is. `point` is in the mouse's units.
pub fn move_pointer<R: Runtime>(app: &AppHandle<R>, (x, y): Point) {
    let Some(window) = app.get_webview_window(POINTER) else {
        return;
    };
    let (x, y) = (f64::from(x), f64::from(y));
    let place = if cfg!(target_os = "macos") {
        Position::Logical((x - TIP, y - TIP).into())
    } else {
        let tip = TIP * window.scale_factor().unwrap_or(1.0);
        Position::Physical(((x - tip) as i32, (y - tip) as i32).into())
    };
    let _ = window.set_position(place);
}

/// The way it goes, across and down, for the trail behind it. Nothing once it is there.
pub fn point_sets_off<R: Runtime>(app: &AppHandle<R>, way: Option<(Point, Point)>) {
    let way = way.map(|(from, to)| (to.0 - from.0, to.1 - from.1));
    let _ = app.emit_to(POINTER, WAY, way);
}

/// Where the mouse is from the island's window, in the page's units: the face looks at it.
#[tauri::command]
pub fn mouse_from_sign<R: Runtime>(window: WebviewWindow<R>) -> Option<(f64, f64)> {
    if window.label() != BAR {
        return None;
    }
    let (mouse, at) = (
        window.cursor_position().ok()?,
        window.outer_position().ok()?,
    );
    let scale = window.scale_factor().ok()?;
    Some((
        (mouse.x - f64::from(at.x)) / scale,
        (mouse.y - f64::from(at.y)) / scale,
    ))
}

/// What the server says about a session.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Told {
    session: String,
    #[serde(default)]
    kind: Kind,
    /// Where a work session works. Without one it gets a new folder called `name`.
    folder: Option<String>,
    #[serde(default)]
    name: String,
    seconds: f64,
    is_running: bool,
}

/// Shows the session, and lets its commands through from then on. Called again whenever the
/// server says something new about it.
#[tauri::command]
pub async fn show_screen_control<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    told: Told,
) -> Result<(), String> {
    if window.label() != MAIN || !is_enabled(&app, told.kind) {
        return Err("not allowed".to_owned());
    }
    build(&app, BAR, BAR_SIZE).map_err(|error| error.to_string())?;
    if told.kind == Kind::Screen {
        build(&app, POINTER, POINTER_SIZE).map_err(|error| error.to_string())?;
    }
    tauri::async_runtime::spawn_blocking(move || match told.kind {
        Kind::Screen => show(&app, told),
        Kind::Work => show_work(&app, told),
    })
    .await
    .map_err(|error| error.to_string())?
}

/// A work session has the island alone: its commands never touch the mouse.
fn show_work<R: Runtime>(app: &AppHandle<R>, told: Told) -> Result<(), String> {
    let control = app.state::<Control>();
    wait_for_drawing(&control, &[BAR])?;
    let bar = app.get_webview_window(BAR).ok_or("no bar")?;
    let left = Duration::try_from_secs_f64(told.seconds).unwrap_or_default();
    if !control.guard().is_showing(&told.session) {
        control.end_work();
        let session = work::Session::new(app, &told.session, told.folder.as_deref(), &told.name);
        *control.work() = Some(session.map(Arc::new));
        bar.show().map_err(|error| error.to_string())?;
        place_bar(&bar, true);
        let teller = app.clone();
        control
            .hands
            .begin_work(move |event| on_hands(&teller, event));
    }
    control.hands.server_says(told.is_running);
    control.guard().show(Some((told.session, Kind::Work, left)));
    Ok(())
}

fn show<R: Runtime>(app: &AppHandle<R>, told: Told) -> Result<(), String> {
    let Told {
        session,
        seconds,
        is_running,
        ..
    } = told;
    let control = app.state::<Control>();
    wait_for_drawing(&control, &[BAR, POINTER])?;
    control.end_work();
    let bar = app.get_webview_window(BAR).ok_or("no bar")?;
    let pointer = app.get_webview_window(POINTER).ok_or("no pointer")?;

    let left = Duration::try_from_secs_f64(seconds).unwrap_or_default();
    let is_new = !control.guard().is_showing(&session);
    if is_new {
        let place = app.cursor_position().unwrap_or_default();
        let scale = if cfg!(target_os = "macos") {
            pointer.scale_factor().unwrap_or(1.0)
        } else {
            1.0
        };
        for window in [&bar, &pointer] {
            window.show().map_err(|error| error.to_string())?;
        }
        // Only a window that is there can let clicks through, or keep its place on X11.
        pointer
            .set_ignore_cursor_events(true)
            .map_err(|error| error.to_string())?;
        place_bar(&bar, true);
        move_pointer(app, ((place.x / scale) as i32, (place.y / scale) as i32));
        let teller = app.clone();
        control.hands.begin(move |event| on_hands(&teller, event))?;
    }
    control.hands.server_says(is_running);
    control.guard().show(Some((session, Kind::Screen, left)));
    Ok(())
}

/// The user's own hands, or the shortcut.
pub fn on_hands<R: Runtime>(app: &AppHandle<R>, event: Event) {
    match event {
        Event::Touched => {
            let _ = app.emit_to(MAIN, HAPPENED, "touched");
        }
        Event::Stop => stop(app),
    }
}

/// Nothing runs from here on. The main window then tells the server.
fn stop<R: Runtime>(app: &AppHandle<R>) {
    let control = app.state::<Control>();
    // First: a command that is running stops for this, and then lets go of the guard.
    control.hands.end();
    let _ = app.emit_to(MAIN, HAPPENED, Button::Stop.name());
    control.end_work();
    control.guard().show(None);
}

#[tauri::command]
pub async fn press_sign<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>, button: Button) {
    if window.label() != BAR {
        return;
    }
    match button {
        Button::Stop => {
            let _ = tauri::async_runtime::spawn_blocking(move || stop(&app)).await;
            return;
        }
        Button::Pause | Button::Control => app.state::<Control>().hands.take(),
        // The server has to agree first.
        Button::Resume | Button::Chat => {}
    }
    let _ = app.emit_to(MAIN, HAPPENED, button.name());
}

/// The user gave the mouse back, and the server knows.
#[tauri::command]
pub fn give_mouse_back<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    if window.label() == MAIN {
        app.state::<Control>().hands.give_back();
    }
}

/// The session is over. The bar stays a moment to say so, until `close_sign`.
#[tauri::command]
pub async fn end_screen_control<R: Runtime>(app: AppHandle<R>) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let control = app.state::<Control>();
        control.hands.end();
        control.end_work();
        control.guard().show(None);
    })
    .await;
}

#[tauri::command]
pub async fn close_sign<R: Runtime>(app: AppHandle<R>) {
    let control = app.state::<Control>();
    *control
        .sign
        .island
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    for label in [BAR, POINTER] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.destroy();
        }
        control
            .sign
            .drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(label);
    }
}

#[tauri::command]
pub fn sign_is_drawn<R: Runtime>(app: AppHandle<R>, window: WebviewWindow<R>) {
    if [BAR, POINTER].contains(&window.label()) {
        app.state::<Control>()
            .sign
            .drawn
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(window.label().to_owned());
    }
}

/// The bar goes to the other edge when the assistant needs what is under it. Its buttons
/// are for the user only, so it never gets a click of the assistant's.
pub fn make_way<R: Runtime>(app: &AppHandle<R>, input: &Input, screen: &Screen) {
    let Some(bar) = app.get_webview_window(BAR) else {
        return;
    };
    let covers = || island_area(app).is_some_and(|area| input.touches(area));
    if !covers() {
        return;
    }
    let point = input.points()[0];
    place_bar(&bar, point.1 > screen.y + screen.height as i32 / 2);
    let start = Instant::now();
    while covers() && start.elapsed() < LONGEST_WAY {
        sleep(CHECK);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn hide_from_picture<R: Runtime>(_: &AppHandle<R>) {}

/// The windows of the sign, as X11 knows them.
#[cfg(target_os = "linux")]
pub fn windows<R: Runtime>(app: &AppHandle<R>) -> Vec<u32> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    [BAR, POINTER]
        .into_iter()
        .filter_map(|label| app.get_webview_window(label))
        .filter_map(|window| match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
            _ => None,
        })
        .collect()
}

/// For a desktop that doesn't composite: these turn clear for the moment a picture takes,
/// which can be seen.
#[cfg(target_os = "linux")]
pub fn hide_from_picture<R: Runtime>(app: &AppHandle<R>) -> Option<x11::Hidden> {
    x11::Hidden::new(windows(app))
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::{thread::sleep, time::Duration};
    use x11rb::{
        protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode},
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
    };

    /// Until the desktop has drawn itself again.
    const REDRAWN: Duration = Duration::from_millis(90);

    pub struct Hidden {
        connection: RustConnection,
        opacity: u32,
        windows: Vec<u32>,
    }

    impl Hidden {
        pub fn new(windows: Vec<u32>) -> Option<Self> {
            if windows.is_empty() {
                return None;
            }
            let (connection, _) = x11rb::connect(None).ok()?;
            let opacity = connection
                .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")
                .ok()?
                .reply()
                .ok()?
                .atom;
            let hidden = Self {
                connection,
                opacity,
                windows,
            };
            for window in &hidden.windows {
                hidden
                    .connection
                    .change_property32(
                        PropMode::REPLACE,
                        *window,
                        opacity,
                        AtomEnum::CARDINAL,
                        &[0],
                    )
                    .ok()?;
            }
            hidden.connection.sync().ok()?;
            sleep(REDRAWN);
            Some(hidden)
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            for window in &self.windows {
                let _ = self.connection.delete_property(*window, self.opacity);
            }
            let _ = self.connection.sync();
        }
    }
}
