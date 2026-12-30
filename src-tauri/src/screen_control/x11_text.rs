//! Typing on X11, the same whatever keyboard layout the user has on.
//!
//! `enigo` presses the key a character has on the first layout, so with Arabic on,
//! `hello` comes out as Arabic letters. Here every character gets a key of its own for a
//! moment, one that no layout uses.

use super::touch::Hands;
use std::{collections::HashMap, process::Command, thread::sleep, time::Duration};
use x11rb::{
    connection::Connection,
    protocol::{
        xproto::{ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT},
        xtest::ConnectionExt as _,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const NO_SYMBOL: u32 = 0;
/// The most keys used at once, so the layout changes seldom and stays small.
const KEYS: usize = 32;
const BETWEEN_KEYS: Duration = Duration::from_millis(4);
const FOR_FCITX: Duration = Duration::from_millis(50);
/// A program reads the layout when it handles the key, not when the key is pressed.
const FOR_PROGRAMS: Duration = Duration::from_millis(250);

/// The X11 name of a character.
fn symbol(character: char) -> u32 {
    match u32::from(character) {
        0x0A | 0x0D => 0xFF0D,
        0x09 => 0xFF09,
        code @ (0x20..=0x7E | 0xA0..=0xFF) => code,
        code => 0x0100_0000 | code,
    }
}

/// Parts with no more different characters than there are keys.
fn parts(text: &str, keys: usize) -> Vec<Vec<u32>> {
    let mut parts: Vec<Vec<u32>> = vec![];
    let mut different: Vec<u32> = vec![];
    for symbol in text.chars().map(symbol) {
        if !different.contains(&symbol) {
            if different.len() == keys {
                different.clear();
            }
            if different.is_empty() {
                parts.push(vec![]);
            }
            different.push(symbol);
        }
        if let Some(part) = parts.last_mut() {
            part.push(symbol);
        }
    }
    parts
}

/// Fcitx with a second layout on swallows a key that layout doesn't have. It is closed
/// for the window being typed in, and opened again when this is dropped.
struct ClosedFcitx(&'static str);

impl ClosedFcitx {
    /// None when it isn't there, or already lets keys through.
    fn close() -> Option<Self> {
        ["fcitx5-remote", "fcitx-remote"]
            .into_iter()
            .find(|name| Self::ask(name, None).as_deref() == Some("2"))
            .map(|name| {
                Self::ask(name, Some("-c"));
                sleep(FOR_FCITX);
                Self(name)
            })
    }

    fn ask(name: &str, option: Option<&str>) -> Option<String> {
        let answer = Command::new(name)
            .args(option)
            // An AppImage's own libraries are not for the system's programs.
            .env_remove("LD_LIBRARY_PATH")
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&answer.stdout).trim().to_owned())
    }
}

impl Drop for ClosedFcitx {
    fn drop(&mut self) {
        Self::ask(self.0, Some("-o"));
    }
}

struct Keyboard {
    connection: RustConnection,
    root: u32,
    free: Vec<u8>,
}

impl Keyboard {
    fn open() -> Result<Self> {
        let (connection, screen) = x11rb::connect(None)?;
        let setup = connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let root = setup.roots[screen].root;
        let layout = connection
            .get_keyboard_mapping(first, last - first + 1)?
            .reply()?;
        let free: Vec<u8> = layout
            .keysyms
            .chunks(layout.keysyms_per_keycode.into())
            .zip(first..=last)
            // The kernel has no key 0, which is 8 here.
            .filter(|(symbols, key)| *key != 8 && symbols.iter().all(|each| *each == NO_SYMBOL))
            .map(|(_, key)| key)
            .take(KEYS)
            .collect();
        if free.is_empty() {
            return Err("no free key".into());
        }
        Ok(Self {
            connection,
            root,
            free,
        })
    }

    fn set(&self, key: u8, symbol: u32) -> Result<()> {
        // Twice, so it is the same with Shift or Caps Lock on.
        self.connection
            .change_keyboard_mapping(1, key, 2, &[symbol, symbol])?;
        Ok(())
    }

    fn press(&self, key: u8) -> Result<()> {
        for event in [KEY_PRESS_EVENT, KEY_RELEASE_EVENT] {
            self.connection
                .xtest_fake_input(event, key, 0, self.root, 0, 0, 0)?;
            self.connection.sync()?;
            sleep(BETWEEN_KEYS);
        }
        Ok(())
    }

    fn write(&self, part: &[u32], hands: &Hands) -> Result<()> {
        let mut keys = HashMap::new();
        for symbol in part {
            if !keys.contains_key(symbol) {
                let key = self.free[keys.len()];
                self.set(key, *symbol)?;
                keys.insert(*symbol, key);
            }
        }
        self.connection.sync()?;
        sleep(BETWEEN_KEYS);
        for symbol in part {
            hands.check()?;
            self.press(keys[symbol])?;
        }
        sleep(FOR_PROGRAMS);
        Ok(())
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        for key in &self.free {
            let _ = self.set(*key, NO_SYMBOL);
        }
        let _ = self.connection.sync();
    }
}

/// Stops halfway when the user takes over.
pub fn write(text: &str, hands: &Hands) -> Result<()> {
    let _fcitx = ClosedFcitx::close();
    let keyboard = Keyboard::open()?;
    parts(text, keyboard.free.len())
        .iter()
        .try_for_each(|part| keyboard.write(part, hands))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_never_needs_more_keys_than_there_are() {
        assert_eq!(symbol('H'), 0x48);
        assert_eq!(symbol('أ'), 0x0100_0623);
        let text = "Hello أهلاً\n";
        let split = parts(text, 4);
        assert_eq!(split.concat(), text.chars().map(symbol).collect::<Vec<_>>());
        for mut part in split {
            part.sort_unstable();
            part.dedup();
            assert!(part.len() <= 4);
        }
    }
}
