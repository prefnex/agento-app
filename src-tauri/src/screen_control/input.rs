//! The mouse and the keyboard.

use enigo::{
    Axis, Button, Coordinate, Direction, Enigo, InputResult, Key, Keyboard, Mouse, Settings,
};
use serde::Deserialize;
use std::time::{Duration, Instant};

use super::{motion, touch::Hands};

/// A window that appears under the mouse needs a moment before the click.
const BEFORE_CLICK: Duration = Duration::from_millis(60);
const FOLLOW_EVERY: u32 = 2;
const BETWEEN_SCROLLS: Duration = Duration::from_millis(30);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    Up,
    Down,
    Left,
    Right,
}

pub type Point = (i32, i32);
/// Left, top, right and bottom.
pub type Area = (i32, i32, i32, i32);

/// One thing to do, with points of the desktop.
pub enum Input {
    Move(Point),
    Click(Point, MouseButton, u32),
    Drag(Point, Point),
    Scroll(Point, Way, i32),
    Type(String),
    Press(Vec<Key>),
}

impl Input {
    /// Where it uses the mouse.
    pub fn points(&self) -> Vec<Point> {
        match self {
            Self::Move(at) | Self::Click(at, ..) | Self::Scroll(at, ..) => vec![*at],
            Self::Drag(from, to) => vec![*from, *to],
            Self::Type(_) | Self::Press(_) => vec![],
        }
    }

    pub fn touches(&self, (left, top, right, bottom): Area) -> bool {
        self.points()
            .iter()
            .any(|(x, y)| (left..right).contains(x) && (top..bottom).contains(y))
    }
}

/// The server's names of keys. Any other single character is itself.
pub fn key(name: &str) -> Option<Key> {
    let mut characters = name.chars();
    if let (Some(character), None) = (characters.next(), characters.next()) {
        return Some(Key::Unicode(character));
    }
    Some(match name {
        "ctrl" => Key::Control,
        "alt" => Key::Alt,
        "shift" => Key::Shift,
        "meta" => Key::Meta,
        "enter" => Key::Return,
        "tab" => Key::Tab,
        "escape" => Key::Escape,
        "space" => Key::Space,
        "backspace" => Key::Backspace,
        "delete" => Key::Delete,
        "up" => Key::UpArrow,
        "down" => Key::DownArrow,
        "left" => Key::LeftArrow,
        "right" => Key::RightArrow,
        "home" => Key::Home,
        "end" => Key::End,
        "page_up" => Key::PageUp,
        "page_down" => Key::PageDown,
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        _ => return None,
    })
}

/// What the assistant's hand is told while it works.
pub struct Reins<'a> {
    pub hands: &'a Hands,
    /// Its own pointer, which the user sees, goes along.
    pub follow: &'a dyn Fn(Point),
    /// It sets off from one point to another, and then it is there: `None`.
    pub set_off: &'a dyn Fn(Option<(Point, Point)>),
}

/// macOS answers what a key is on the main thread only.
pub fn needs_main_thread(input: &Input) -> bool {
    cfg!(target_os = "macos") && matches!(input, Input::Type(_) | Input::Press(_))
}

/// Does it, and stops halfway when the user takes over. Whatever is still held then is
/// released.
pub fn perform(input: &Input, reins: &Reins) -> Result<(), &'static str> {
    reins.hands.check()?;
    #[cfg(target_os = "linux")]
    if let Input::Type(text) = input {
        let done = super::x11_text::write(text, reins.hands);
        reins.hands.check()?;
        return done.map_err(|_| "input_failed");
    }
    let settings = Settings {
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    };
    let mut enigo = Enigo::new(&settings).map_err(|_| "input_not_allowed")?;
    act(&mut enigo, input, reins)
}

/// The error itself could hold what was typed.
fn done<T>(result: InputResult<T>) -> Result<T, &'static str> {
    result.map_err(|_| "input_failed")
}

fn go(enigo: &mut Enigo, to: Point, reins: &Reins) -> Result<(), &'static str> {
    let from = done(enigo.location())?;
    let start = Instant::now();
    let path = motion::path(from, to);
    let last = path.len();
    if last > 0 {
        (reins.set_off)(Some((from, to)));
    }
    for (point, at) in path.into_iter().zip(1..) {
        reins
            .hands
            .wait((motion::STEP * at).saturating_sub(start.elapsed()))?;
        done(enigo.move_mouse(point.0, point.1, Coordinate::Abs))?;
        // A window moves once in a frame. Asked for more, the desktop falls behind, and the
        // drawn pointer trails after the mouse.
        if at as usize == last || at % FOLLOW_EVERY == 0 {
            (reins.follow)(point);
        }
    }
    (reins.set_off)(None);
    Ok(())
}

fn act(enigo: &mut Enigo, input: &Input, reins: &Reins) -> Result<(), &'static str> {
    let hands = reins.hands;
    match input {
        Input::Move(point) => go(enigo, *point, reins),
        Input::Click(point, button, count) => {
            go(enigo, *point, reins)?;
            hands.wait(BEFORE_CLICK)?;
            let button = match button {
                MouseButton::Left => Button::Left,
                MouseButton::Middle => Button::Middle,
                MouseButton::Right => Button::Right,
            };
            (0..*count).try_for_each(|_| done(enigo.button(button, Direction::Click)))
        }
        Input::Drag(from, to) => {
            go(enigo, *from, reins)?;
            hands.wait(BEFORE_CLICK)?;
            done(enigo.button(Button::Left, Direction::Press))?;
            let moved = hands
                .wait(BEFORE_CLICK)
                .and_then(|()| go(enigo, *to, reins))
                .and_then(|()| hands.wait(BEFORE_CLICK));
            // `enigo` releases keys by itself, and not the button.
            done(enigo.button(Button::Left, Direction::Release))?;
            moved
        }
        Input::Scroll(point, way, amount) => {
            go(enigo, *point, reins)?;
            let (step, axis) = match way {
                Way::Up => (-1, Axis::Vertical),
                Way::Down => (1, Axis::Vertical),
                Way::Left => (-1, Axis::Horizontal),
                Way::Right => (1, Axis::Horizontal),
            };
            (0..*amount).try_for_each(|_| {
                hands.wait(BETWEEN_SCROLLS)?;
                done(enigo.scroll(step, axis))
            })
        }
        Input::Type(text) => text.chars().try_for_each(|character| {
            hands.check()?;
            done(enigo.text(character.encode_utf8(&mut [0; 4])))
        }),
        Input::Press(keys) => {
            for key in keys {
                done(enigo.key(*key, Direction::Press))?;
            }
            keys.iter()
                .rev()
                .try_for_each(|key| done(enigo.key(*key, Direction::Release)))
        }
    }
}
