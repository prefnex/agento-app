//! Screen control on this device (P026, T306): carries out one command of a session and
//! answers with a picture. Only the app's own window can ask for it (DC-43).

pub mod apps;
mod capture;
pub mod guard;
mod input;
#[cfg(target_os = "linux")]
mod menu;
mod motion;
pub mod sign;
pub mod support;
mod touch;
mod view;
#[cfg(target_os = "linux")]
mod x11_text;

use crate::{tray, work};
use base64::{engine::general_purpose::STANDARD, Engine};
pub use capture::encode;
use guard::{Guard, Kind};
use image::RgbImage;
use input::{Area, Input, MouseButton, Reins, Way};
use serde::{Deserialize, Serialize};
use sign::Sign;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
use touch::Hands;
pub use view::fit;
use view::{Screen, View};

/// What a click opened is drawn by then, most of the time.
const BEFORE_PICTURE: Duration = Duration::from_millis(350);
/// A program's first window takes longer, and then a moment to draw what is in it.
/// macOS doesn't say which window is in front, so there it is just this long.
const LONGEST_OPENING: Duration =
    Duration::from_secs(if cfg!(target_os = "macos") { 2 } else { 5 });
const AFTER_OPENING: Duration = Duration::from_millis(1200);
const CHECK_OPENING: Duration = Duration::from_millis(100);
const LONGEST_WAIT: f64 = 10.0;
const LONGEST_TEXT: usize = 2000;

type Work = Result<Arc<work::Session>, &'static str>;

#[derive(Default)]
pub struct Control {
    guard: Mutex<Guard>,
    hands: Arc<Hands>,
    sign: Sign,
    /// The session that works with files and commands, if that is what is shown.
    /// Or why it could not be started here.
    work: Mutex<Option<Work>>,
}

impl Control {
    fn guard(&self) -> MutexGuard<'_, Guard> {
        self.guard.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn work(&self) -> MutexGuard<'_, Option<Work>> {
        self.work.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends every program a work session started. Does nothing for the screen.
    pub fn end_work(&self) {
        let session = self.work().take();
        if let Some(Ok(session)) = session {
            session.end();
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Command {
    id: String,
    session_id: String,
    action: AnyAction,
    view: Option<View>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum AnyAction {
    Screen(Action),
    Work(work::Action),
}

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
enum Action {
    Screenshot {
        screen: Option<u32>,
    },
    Zoom {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    Move {
        x: u32,
        y: u32,
    },
    Click {
        x: u32,
        y: u32,
        button: MouseButton,
        count: u32,
    },
    Drag {
        x: u32,
        y: u32,
        to_x: u32,
        to_y: u32,
    },
    Scroll {
        x: u32,
        y: u32,
        direction: Way,
        amount: i32,
    },
    Type {
        text: String,
    },
    Press {
        keys: Vec<String>,
    },
    Wait {
        seconds: f64,
    },
    #[serde(rename = "open_app")]
    OpenApp {
        name: String,
        window: Option<String>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Picture {
    #[serde(flatten)]
    view: View,
    mime_type: &'static str,
    data: String,
}

/// `refused`: nothing was done. `failed`: it was tried, and a part may have happened.
#[derive(Serialize)]
pub struct Outcome {
    status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    /// What a step of work found or did.
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sandboxed: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<String>,
    /// The titles to choose from, when the program has several windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    windows: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    screens: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    image: Option<Picture>,
}

impl Outcome {
    fn without_picture(status: &'static str, reason: &'static str) -> Self {
        Self {
            status,
            reason: Some(reason),
            text: None,
            folder: None,
            sandboxed: None,
            window: None,
            windows: None,
            screens: None,
            image: None,
        }
    }
}

/// A command understood and checked against the screens, with nothing done yet.
enum Plan {
    Look(Screen),
    Zoom(Screen, (u32, u32, u32, u32)),
    Wait(Screen, Duration),
    Use(Screen, Input),
    Open(Screen, apps::Asked),
}

fn plan(action: Action, view: Option<View>, screens: &[Screen]) -> Result<Plan, &'static str> {
    let main = *screens.first().ok_or("no_screen")?;
    if let Action::Screenshot { screen } = action {
        let number = screen.or(view.map(|view| view.screen)).unwrap_or(1);
        // A screen that was unplugged since is not worth stopping for.
        let found = screens.iter().find(|each| each.number == number);
        return Ok(Plan::Look(*found.unwrap_or(&main)));
    }
    if let Action::OpenApp { name, window } = action {
        let shown = view.and_then(|view| screens.iter().find(|each| each.number == view.screen));
        let asked = apps::Asked {
            name,
            window,
            is_watched: true,
            file: None,
        };
        return Ok(Plan::Open(*shown.unwrap_or(&main), asked));
    }

    // The rest belongs to the picture the model saw: the same screen, in the same size.
    let seen = view.ok_or("no_picture_yet")?;
    let screen = *screens
        .iter()
        .find(|each| each.view() == seen)
        .ok_or("screen_changed")?;
    let point = |x, y| screen.point(x, y).ok_or("outside_the_screen");
    let input = match action {
        Action::Screenshot { .. } | Action::OpenApp { .. } => unreachable!("answered above"),
        Action::Zoom {
            x,
            y,
            width,
            height,
        } => {
            point(x, y)?;
            let area = (
                x,
                y,
                width.clamp(1, seen.width - x),
                height.clamp(1, seen.height - y),
            );
            return Ok(Plan::Zoom(screen, area));
        }
        Action::Wait { seconds } => {
            let seconds = Duration::from_secs_f64(seconds.clamp(0.0, LONGEST_WAIT));
            return Ok(Plan::Wait(screen, seconds));
        }
        Action::Move { x, y } => Input::Move(point(x, y)?),
        Action::Click {
            x,
            y,
            button,
            count,
        } => Input::Click(point(x, y)?, button, count.clamp(1, 3)),
        Action::Drag { x, y, to_x, to_y } => Input::Drag(point(x, y)?, point(to_x, to_y)?),
        Action::Scroll {
            x,
            y,
            direction,
            amount,
        } => Input::Scroll(point(x, y)?, direction, amount.clamp(1, 20)),
        Action::Type { text } => {
            if text.chars().count() > LONGEST_TEXT {
                return Err("text_too_long");
            }
            Input::Type(text)
        }
        Action::Press { keys } => Input::Press(
            keys.iter()
                .map(|name| input::key(name).ok_or("unknown_key"))
                .collect::<Result<_, _>>()?,
        ),
    };
    Ok(Plan::Use(screen, input))
}

/// The parts of the screen Agento's own windows cover, and whether one has the keyboard.
struct OwnWindows {
    areas: Vec<Area>,
    has_keyboard: bool,
}

impl OwnWindows {
    fn of<R: Runtime>(app: &AppHandle<R>) -> Self {
        let windows: Vec<WebviewWindow<R>> = app
            .webview_windows()
            .into_iter()
            // Clicks go through the assistant's own pointer.
            .filter(|(label, _)| label != sign::POINTER)
            .map(|(_, window)| window)
            // One we can't ask about counts as visible.
            .filter(|window| {
                window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
            })
            .collect();
        Self {
            has_keyboard: windows
                .iter()
                .any(|window| window.is_focused().unwrap_or(true)),
            areas: windows
                .iter()
                .filter_map(|window| {
                    if window.label() == sign::BAR {
                        sign::island_area(app)
                    } else {
                        Self::area(window)
                    }
                })
                .collect(),
        }
    }

    fn area<R: Runtime>(window: &WebviewWindow<R>) -> Option<Area> {
        let (at, size) = (window.outer_position().ok()?, window.outer_size().ok()?);
        // The mouse moves in points on macOS, and in pixels elsewhere.
        let scale = if cfg!(target_os = "macos") {
            window.scale_factor().ok()?
        } else {
            1.0
        };
        let unit = |pixels: f64| (pixels / scale) as i32;
        Some((
            unit(at.x.into()),
            unit(at.y.into()),
            unit(f64::from(at.x) + f64::from(size.width)),
            unit(f64::from(at.y) + f64::from(size.height)),
        ))
    }

    /// The assistant never uses the app that approves for it (DC-33, SCN-21).
    fn refuse(&self, input: &Input) -> bool {
        match input {
            Input::Click(..) | Input::Drag(..) => {
                self.areas.iter().any(|area| input.touches(*area))
            }
            Input::Type(_) | Input::Press(_) => self.has_keyboard,
            Input::Move(_) | Input::Scroll(..) => false,
        }
    }
}

/// The screen without what this app adds to it.
fn photograph<R: Runtime>(app: &AppHandle<R>, screen: &Screen) -> Result<RgbImage, &'static str> {
    #[cfg(target_os = "linux")]
    if let Ok(picture) = capture::capture_without(screen, &sign::windows(app)) {
        return Ok(picture);
    }
    let _hidden = sign::hide_from_picture(app);
    capture::capture(screen)
}

fn whole<R: Runtime>(app: &AppHandle<R>, screen: &Screen) -> Result<Picture, &'static str> {
    let view = screen.view();
    let bytes = capture::encode(photograph(app, screen)?, (view.width, view.height))?;
    Ok(picture(view, &bytes))
}

/// One area in all the detail the screen has. `area` is in pixels of the view.
fn zoomed<R: Runtime>(
    app: &AppHandle<R>,
    screen: &Screen,
    (x, y, width, height): (u32, u32, u32, u32),
) -> Result<Picture, &'static str> {
    let full = photograph(app, screen)?;
    let seen = screen.view();
    let across = |at: u32| (u64::from(at) * u64::from(full.width()) / u64::from(seen.width)) as u32;
    let down = |at: u32| (u64::from(at) * u64::from(full.height()) / u64::from(seen.height)) as u32;
    let area = image::imageops::crop_imm(
        &full,
        across(x),
        down(y),
        across(width).max(1),
        down(height).max(1),
    )
    .to_image();
    let (width, height) = view::fit(area.width(), area.height());
    let bytes = capture::encode(area, (width, height))?;
    let view = View {
        screen: screen.number,
        width,
        height,
    };
    Ok(picture(view, &bytes))
}

fn picture(view: View, bytes: &[u8]) -> Picture {
    Picture {
        view,
        mime_type: "image/jpeg",
        data: STANDARD.encode(bytes),
    }
}

fn use_input<R: Runtime>(
    app: &AppHandle<R>,
    hands: &Arc<Hands>,
    input: Input,
) -> Result<(), &'static str> {
    if input::needs_main_thread(&input) {
        let (tell, told) = std::sync::mpsc::channel();
        let hands = Arc::clone(hands);
        app.run_on_main_thread(move || {
            let reins = Reins {
                hands: &hands,
                follow: &|_| {},
                set_off: &|_| {},
            };
            let _ = tell.send(input::perform(&input, &reins));
        })
        .map_err(|_| "input_failed")?;
        told.recv().map_err(|_| "input_failed")?
    } else {
        let reins = Reins {
            hands,
            follow: &|point| sign::move_pointer(app, point),
            set_off: &|way| sign::point_sets_off(app, way),
        };
        input::perform(&input, &reins)
    }
}

fn wait_for_hands<R: Runtime>(app: &AppHandle<R>, hands: &Hands) -> Result<(), &'static str> {
    match hands.wait_until_still()? {
        None => Ok(()),
        Some(event) => {
            sign::on_hands(app, event);
            Err(hands.check().err().unwrap_or("app_error"))
        }
    }
}

/// From the system's menu, as a person would and the user can follow. By the system itself
/// where there is no menu this app knows.
fn open<R: Runtime>(
    app: &AppHandle<R>,
    hands: &Hands,
    asked: apps::Asked,
) -> Result<apps::Opened, &'static str> {
    let opened = apps::open(app, asked.clone())?;
    #[cfg(target_os = "linux")]
    if let apps::Opened::InMenu(name) = &opened {
        if menu::start(name, hands)? {
            return Ok(apps::Opened::Started);
        }
    }
    match opened {
        apps::Opened::InMenu(_) => apps::open(
            app,
            apps::Asked {
                is_watched: false,
                ..asked
            },
        ),
        opened => Ok(opened),
    }
}

/// Until another window is in front. The one asked for can be there already.
fn wait_for_window(hands: &Hands, before: Option<&str>) -> Result<(), &'static str> {
    let start = Instant::now();
    while start.elapsed() < LONGEST_OPENING {
        hands.wait(CHECK_OPENING)?;
        let now = capture::front_window();
        if now.is_some() && now.as_deref() != before {
            break;
        }
    }
    hands.wait(AFTER_OPENING)
}

fn carry_out<R: Runtime>(app: &AppHandle<R>, command: Command) -> Outcome {
    let Command {
        id,
        session_id,
        action,
        view,
    } = command;
    match action {
        AnyAction::Screen(action) => use_screen(app, (&session_id, &id), action, view),
        AnyAction::Work(action) => do_work(app, (&session_id, &id), action),
    }
}

/// A step of a work session (P027). The guard is let go before it starts, so ending the
/// session never waits for a program.
fn do_work<R: Runtime>(
    app: &AppHandle<R>,
    (session, command): (&str, &str),
    action: work::Action,
) -> Outcome {
    let refuse = |reason| Outcome::without_picture("refused", reason);
    let control = app.state::<Control>();
    let hands = &control.hands;
    let is_enabled = is_enabled(app, Kind::Work);
    let admitted = control
        .guard()
        .admit(is_enabled, Kind::Work, session, command)
        .and_then(|()| hands.check());
    if let Err(reason) = admitted {
        return refuse(reason);
    }
    let session = match control.work().clone() {
        Some(Ok(work)) if work.id == session => work,
        Some(Err(reason)) => return refuse(reason),
        _ => return refuse("no_visible_session"),
    };
    let done = Outcome {
        status: "done",
        reason: None,
        folder: Some(session.places.folder.to_string_lossy().into_owned()),
        sandboxed: Some(work::is_contained()),
        ..Outcome::without_picture("done", "")
    };
    match session.carry_out(app, action, || hands.check().is_ok()) {
        Ok(work::Done::Text(text)) => Outcome {
            text: Some(text),
            ..done
        },
        Ok(work::Done::Picture(seen)) => {
            let view = View {
                screen: 1,
                width: seen.width,
                height: seen.height,
            };
            Outcome {
                image: Some(picture(view, &seen.bytes)),
                ..done
            }
        }
        Ok(work::Done::Open(name, file)) => {
            let asked = apps::Asked {
                name: name.clone(),
                file,
                ..apps::Asked::default()
            };
            match apps::open(app, asked) {
                Ok(_) => Outcome {
                    text: Some(format!("The system was told to open {name}.")),
                    ..done
                },
                Err(reason) => refuse(reason),
            }
        }
        Err(work::Failure { reason, text }) => Outcome {
            text,
            ..Outcome::without_picture("failed", reason)
        },
    }
}

fn use_screen<R: Runtime>(
    app: &AppHandle<R>,
    (session, command): (&str, &str),
    action: Action,
    view: Option<View>,
) -> Outcome {
    let refuse = |reason| Outcome::without_picture("refused", reason);
    // Held to the end: one command at a time.
    let control = app.state::<Control>();
    let hands = &control.hands;
    let mut guard = control.guard();
    if let Err(reason) = guard.admit(
        is_enabled(app, Kind::Screen),
        Kind::Screen,
        session,
        command,
    ) {
        return refuse(reason);
    }
    // While it is paused nothing runs, not even a picture (DC-32).
    if let Err(reason) = hands.check() {
        return refuse(reason);
    }

    // The user asks from Agento's own window, so it is what covers the screen at first, and
    // again after an approval in it.
    let was_in_the_way = tray::step_aside(app);
    if was_in_the_way && !matches!(action, Action::Screenshot { .. } | Action::OpenApp { .. }) {
        return refuse("screen_changed");
    }

    let screens = match capture::screens() {
        Ok(screens) => screens,
        Err(reason) => return refuse(reason),
    };
    let taken = match plan(action, view, &screens) {
        Err(reason) => return refuse(reason),
        Ok(Plan::Look(screen)) => whole(app, &screen),
        Ok(Plan::Zoom(screen, area)) => zoomed(app, &screen, area),
        Ok(Plan::Wait(screen, time)) => {
            if let Err(reason) = hands.wait(time) {
                return refuse(reason);
            }
            whole(app, &screen)
        }
        Ok(Plan::Open(screen, asked)) => {
            if let Err(reason) = wait_for_hands(app, hands) {
                return refuse(reason);
            }
            let before = capture::front_window();
            let shown = match open(app, hands, asked) {
                Ok(apps::Opened::Several(windows)) => {
                    return Outcome {
                        windows: Some(windows),
                        ..refuse("several_windows")
                    }
                }
                Ok(apps::Opened::Front) => hands.wait(AFTER_OPENING),
                Ok(_) => wait_for_window(hands, before.as_deref()),
                Err(reason) => return refuse(reason),
            };
            if let Err(reason) = shown {
                return Outcome::without_picture("failed", reason);
            }
            whole(app, &screen)
        }
        Ok(Plan::Use(screen, input)) => {
            if let Err(reason) = wait_for_hands(app, hands) {
                return refuse(reason);
            }
            sign::make_way(app, &input, &screen);
            if OwnWindows::of(app).refuse(&input) {
                return refuse("agento_window");
            }
            let used = use_input(app, hands, input).and_then(|()| hands.wait(BEFORE_PICTURE));
            if let Err(reason) = used {
                return Outcome::without_picture("failed", reason);
            }
            whole(app, &screen)
        }
    };
    match taken {
        Ok(image) => Outcome {
            status: "done",
            reason: None,
            window: capture::front_window(),
            screens: Some(screens.len()),
            image: Some(image),
            ..Outcome::without_picture("done", "")
        },
        Err(reason) => Outcome::without_picture("failed", reason),
    }
}

#[tauri::command]
pub async fn perform_device_command<R: Runtime>(
    app: AppHandle<R>,
    window: WebviewWindow<R>,
    command: Command,
) -> Outcome {
    if window.label() != "main" {
        return Outcome::without_picture("refused", "not_the_main_window");
    }
    tauri::async_runtime::spawn_blocking(move || carry_out(&app, command))
        .await
        .unwrap_or_else(|_| Outcome::without_picture("failed", "app_error"))
}

/// The switches of this device, kept here too, so the server can't turn one on (DC-33).
fn switch_file<R: Runtime>(app: &AppHandle<R>, kind: Kind) -> Option<PathBuf> {
    let folder = app.path().app_local_data_dir().ok()?;
    Some(folder.join(match kind {
        Kind::Screen => "screen_control_enabled",
        Kind::Work => "computer_work_enabled",
    }))
}

fn is_enabled<R: Runtime>(app: &AppHandle<R>, kind: Kind) -> bool {
    switch_file(app, kind).is_some_and(|file| file.exists())
}

#[tauri::command]
pub fn is_screen_control_enabled<R: Runtime>(app: AppHandle<R>, kind: Option<Kind>) -> bool {
    is_enabled(&app, kind.unwrap_or_default())
}

#[tauri::command]
pub fn set_screen_control_enabled<R: Runtime>(
    app: AppHandle<R>,
    kind: Option<Kind>,
    is_enabled: bool,
) -> Result<(), String> {
    let kind = kind.unwrap_or_default();
    let file = switch_file(&app, kind).ok_or("no folder for the app's data")?;
    let done = if is_enabled {
        fs::create_dir_all(file.parent().unwrap_or(&file)).and_then(|()| fs::write(&file, ""))
    } else if file.exists() {
        fs::remove_file(&file)
    } else {
        Ok(())
    };
    if !is_enabled && kind == Kind::Work {
        app.state::<Control>().end_work();
    }
    done.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Screen = Screen {
        number: 1,
        x: 0,
        y: 0,
        width: 2560,
        height: 1440,
    };

    fn read(json: &str) -> Command {
        serde_json::from_str(json).unwrap()
    }

    fn command(action: &str) -> Command {
        read(&format!(
            r#"{{"id":"1","sessionId":"s","expiresAt":"2026-12-30T00:00:00Z","action":{action},
                "view":{{"screen":1,"width":1280,"height":720}}}}"#
        ))
    }

    fn on_screen(action: &str) -> (Action, Option<View>) {
        let Command { action, view, .. } = command(action);
        match action {
            AnyAction::Screen(action) => (action, view),
            AnyAction::Work(_) => panic!("not for the screen"),
        }
    }

    #[test]
    fn a_step_of_work_is_read_as_one() {
        let is_work = |action| matches!(command(action).action, AnyAction::Work(_));
        assert!(is_work(r#"{"type":"look_around"}"#));
        assert!(is_work(
            r#"{"type":"run","command":"ls","wait":20,"outside":false}"#
        ));
        assert!(is_work(
            r#"{"type":"mcp_call","server":"a","tool":"b","args":{"c":1}}"#
        ));
        assert!(!is_work(r#"{"type":"open_app","name":"Files"}"#));
    }

    fn planned(action: &str) -> Result<Plan, &'static str> {
        let (action, view) = on_screen(action);
        plan(action, view, &[SCREEN])
    }

    #[test]
    fn a_command_becomes_input_on_the_real_screen() {
        assert!(matches!(
            planned(r#"{"type":"click","x":10,"y":20,"button":"left","count":2}"#),
            Ok(Plan::Use(_, Input::Click((21, 41), MouseButton::Left, 2)))
        ));
        assert!(matches!(
            planned(r#"{"type":"drag","x":0,"y":0,"toX":100,"toY":100}"#),
            Ok(Plan::Use(_, Input::Drag((1, 1), (201, 201))))
        ));
        assert!(matches!(
            planned(r#"{"type":"press","keys":["ctrl","l"]}"#),
            Ok(Plan::Use(_, Input::Press(keys))) if keys.len() == 2
        ));
        assert!(matches!(
            planned(r#"{"type":"zoom","x":1270,"y":0,"width":500,"height":10}"#),
            Ok(Plan::Zoom(_, (1270, 0, 10, 10)))
        ));
        assert!(matches!(
            planned(r#"{"type":"screenshot"}"#),
            Ok(Plan::Look(_))
        ));
    }

    #[test]
    fn a_command_that_no_longer_fits_the_screen_is_refused() {
        let refused = |action| planned(action).err();
        assert_eq!(
            refused(r#"{"type":"move","x":1280,"y":0}"#),
            Some("outside_the_screen")
        );
        assert_eq!(
            refused(r#"{"type":"press","keys":["hyper"]}"#),
            Some("unknown_key")
        );
        let (action, view) = on_screen(r#"{"type":"move","x":1,"y":1}"#);
        let smaller = Screen {
            width: 800,
            height: 600,
            ..SCREEN
        };
        assert_eq!(plan(action, view, &[smaller]).err(), Some("screen_changed"));
    }

    #[test]
    fn agento_never_uses_its_own_windows() {
        let windows = OwnWindows {
            areas: vec![(100, 100, 200, 200)],
            has_keyboard: false,
        };
        let click = |point| Input::Click(point, MouseButton::Left, 1);
        assert!(windows.refuse(&click((100, 199))));
        assert!(!windows.refuse(&click((200, 150))));
        assert!(windows.refuse(&Input::Drag((0, 0), (150, 150))));
        assert!(!windows.refuse(&Input::Press(vec![enigo::Key::Return])));

        let focused = OwnWindows {
            areas: vec![],
            has_keyboard: true,
        };
        assert!(focused.refuse(&Input::Press(vec![enigo::Key::Return])));
        assert!(focused.refuse(&Input::Type("a".into())));
    }
}
