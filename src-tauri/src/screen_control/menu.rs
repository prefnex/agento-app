//! Starts a program from the desktop's own menu: opens it, types the name, and presses
//! Enter (P026 SCN-15). The name is the one the system shows, never the server's.

use super::{
    capture,
    input::{self, Input, Reins},
    touch::Hands,
};
use enigo::Key;
use std::time::{Duration, Instant};

/// Parts of the names menus give their own window. Nothing is typed into another one.
const MENUS: [&str; 7] = [
    "launchpad",
    "launcher",
    "krunner",
    "plasmashell",
    "appfinder",
    "rofi",
    "ulauncher",
];
const LONGEST_OPENING: Duration = Duration::from_millis(1200);
const CHECK: Duration = Duration::from_millis(40);
const BEFORE_TYPING: Duration = Duration::from_millis(250);
/// The menu searches, and the user sees what it found.
const BEFORE_ENTER: Duration = Duration::from_millis(800);
const AFTER_ENTER: Duration = Duration::from_millis(500);

/// `front` is a title, and the program in brackets.
fn is_menu(front: &str) -> bool {
    let program = front
        .rsplit_once('(')
        .map_or("", |(_, program)| program)
        .to_lowercase();
    // Deepin's menu, dock and desktop are one program, so there the title tells.
    let name = if program.contains("dde-shell") {
        front.to_lowercase()
    } else {
        program
    };
    MENUS.iter().any(|menu| name.contains(menu))
}

fn is_open() -> bool {
    capture::front_window().is_some_and(|front| is_menu(&front))
}

/// False when there is no such menu, or it did not start anything.
pub fn start(name: &str, hands: &Hands) -> Result<bool, &'static str> {
    let reins = Reins {
        hands,
        follow: &|_| {},
        set_off: &|_| {},
    };
    let press = |key| input::perform(&Input::Press(vec![key]), &reins);
    if !is_open() {
        press(Key::Meta)?;
    }
    let start = Instant::now();
    while !is_open() {
        if start.elapsed() > LONGEST_OPENING {
            return Ok(false);
        }
        hands.wait(CHECK)?;
    }
    hands.wait(BEFORE_TYPING)?;
    if !is_open() {
        return Ok(false);
    }
    input::perform(&Input::Type(name.to_owned()), &reins)?;
    hands.wait(BEFORE_ENTER)?;
    // Enter in any other window could send or accept something.
    if !is_open() {
        return Ok(false);
    }
    press(Key::Return)?;
    hands.wait(AFTER_ENTER)?;
    if is_open() {
        press(Key::Escape)?;
        return Ok(false);
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_menu_is_typed_into() {
        assert!(is_menu("dde-shell/launchpad (org.deepin.dde-shell)"));
        assert!(is_menu("KRunner (krunner)"));
        assert!(!is_menu("dde-shell/dock (org.deepin.dde-shell)"));
        assert!(!is_menu("launcher.ts - site - Visual Studio Code (code)"));
        assert!(!is_menu("launchpad"));
    }

    /// Needs Deepin's desktop, and opens its font manager or another program on it.
    #[test]
    #[ignore = "needs a desktop and uses its keyboard"]
    fn it_opens_a_program_from_the_menu() {
        let name = std::env::var("AGENTO_TEST_PROGRAM").unwrap();
        let hands = std::sync::Arc::new(Hands::default());
        hands.begin(|_| {}).unwrap();
        assert_eq!(start(&name, &hands), Ok(true));
        std::thread::sleep(Duration::from_secs(3));
        println!("in front: {:?}", capture::front_window());
    }
}
