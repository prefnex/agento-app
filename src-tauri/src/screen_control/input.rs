//! The mouse and the keyboard.

use enigo::{
    Axis, Button, Coordinate, Direction, Enigo, InputResult, Key, Keyboard, Mouse, Settings,
};
use serde::Deserialize;
use std::{thread::sleep, time::Duration};

/// Programs take a drag for a click when the mouse jumps.
const DRAG_STEPS: i32 = 12;
const DRAG_PAUSE: Duration = Duration::from_millis(12);
/// A window that appears under the mouse needs a moment before the click.
const BEFORE_CLICK: Duration = Duration::from_millis(40);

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

type Point = (i32, i32);

/// One thing to do, with points of the desktop.
pub enum Input {
    Move(Point),
    Click(Point, MouseButton, u32),
    Drag(Point, Point),
    Scroll(Point, Way, i32),
    Type(String),
    Press(Vec<Key>),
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

/// Does it. Whatever is still held when it fails is released with `enigo`.
pub fn perform(input: &Input) -> Result<(), &'static str> {
    #[cfg(target_os = "linux")]
    if let Input::Type(text) = input {
        return super::x11_text::write(text).map_err(|_| "input_failed");
    }
    let settings = Settings {
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    };
    let mut enigo = Enigo::new(&settings).map_err(|_| "input_not_allowed")?;
    // The error itself could hold what was typed.
    act(&mut enigo, input).map_err(|_| "input_failed")
}

fn act(enigo: &mut Enigo, input: &Input) -> InputResult<()> {
    let go = |enigo: &mut Enigo, (x, y): Point| enigo.move_mouse(x, y, Coordinate::Abs);
    match input {
        Input::Move(point) => go(enigo, *point),
        Input::Click(point, button, count) => {
            go(enigo, *point)?;
            sleep(BEFORE_CLICK);
            let button = match button {
                MouseButton::Left => Button::Left,
                MouseButton::Middle => Button::Middle,
                MouseButton::Right => Button::Right,
            };
            (0..*count).try_for_each(|_| enigo.button(button, Direction::Click))
        }
        Input::Drag(from, to) => {
            go(enigo, *from)?;
            sleep(BEFORE_CLICK);
            enigo.button(Button::Left, Direction::Press)?;
            let moved = (1..=DRAG_STEPS).try_for_each(|step| {
                sleep(DRAG_PAUSE);
                let along = |start: i32, end: i32| start + (end - start) * step / DRAG_STEPS;
                go(enigo, (along(from.0, to.0), along(from.1, to.1)))
            });
            sleep(BEFORE_CLICK);
            // `enigo` releases keys by itself, and not the button.
            enigo.button(Button::Left, Direction::Release)?;
            moved
        }
        Input::Scroll(point, way, amount) => {
            go(enigo, *point)?;
            match way {
                Way::Up => enigo.scroll(-amount, Axis::Vertical),
                Way::Down => enigo.scroll(*amount, Axis::Vertical),
                Way::Left => enigo.scroll(-amount, Axis::Horizontal),
                Way::Right => enigo.scroll(*amount, Axis::Horizontal),
            }
        }
        Input::Type(text) => enigo.text(text),
        Input::Press(keys) => {
            for key in keys {
                enigo.key(*key, Direction::Press)?;
            }
            keys.iter()
                .rev()
                .try_for_each(|key| enigo.key(*key, Direction::Release))
        }
    }
}
