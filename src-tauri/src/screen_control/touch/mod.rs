//! Notices the user's own hands on the mouse and the keyboard during a session (P026
//! SCN-13, T306 DC-34). The system says which input is made by a program, so what the
//! assistant does is never taken for the user.

#[cfg(target_os = "linux")]
#[path = "x11.rs"]
mod system;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::sleep,
    time::{Duration, Instant},
};

/// The server's name for it too.
const USER_TOOK_OVER: &str = "user_took_over";
const STOPPED: &str = "session_stopped";
/// A hand that just pressed "Continue" is still on the mouse. It counts again once it rested.
const STILL: Duration = Duration::from_millis(700);
const LONGEST_WAIT_FOR_STILL: Duration = Duration::from_secs(5);
/// A bumped desk is not a hand: this far, in this time.
const FAR: f64 = 12.0;
const TOGETHER: Duration = Duration::from_millis(400);
const CHECK: Duration = Duration::from_millis(10);

/// What the user did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Moved(f64),
    Pressed,
    Key(Key, bool),
}

/// The keys of the shortcut that ends the session: Ctrl + Alt + X.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Ctrl,
    Alt,
    X,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// The assistant had the mouse, and the user took it.
    Touched,
    /// The shortcut.
    Stop,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Turn {
    #[default]
    NoSession,
    Assistant,
    /// Until the server says it goes on: a question is open, or the user has a step to do.
    Server,
    /// Until the user gives it back.
    User,
}

struct State {
    turn: Turn,
    /// Each session watches with a thread of its own, which ends with it.
    session: u64,
    /// Not for a work session, which leaves the mouse to the user.
    watches_hands: bool,
    is_armed: bool,
    last_act: Instant,
    moved: f64,
    moving_since: Instant,
    ctrl: bool,
    alt: bool,
}

/// Whose turn it is with the mouse and the keyboard.
pub struct Hands(Mutex<State>);

impl Default for Hands {
    fn default() -> Self {
        let now = Instant::now();
        Self(Mutex::new(State {
            turn: Turn::NoSession,
            session: 0,
            watches_hands: true,
            is_armed: false,
            last_act: now,
            moved: 0.0,
            moving_since: now,
            ctrl: false,
            alt: false,
        }))
    }
}

impl Hands {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A session starts, and with it the watch.
    pub fn begin(self: &Arc<Self>, tell: impl Fn(Event) + Send + 'static) -> Result<(), String> {
        self.watch(true, tell)?;
        self.hand_over(Turn::Assistant);
        Ok(())
    }

    /// For a session that uses no mouse: only the shortcut counts, where the system lets
    /// an app hear it. The button on the island works everywhere.
    pub fn begin_work(self: &Arc<Self>, tell: impl Fn(Event) + Send + 'static) {
        if let Err(error) = self.watch(false, tell) {
            eprintln!("The shortcut does not work here: {error}");
        }
        self.hand_over(Turn::Assistant);
    }

    fn watch(
        self: &Arc<Self>,
        watches_hands: bool,
        tell: impl Fn(Event) + Send + 'static,
    ) -> Result<(), String> {
        let session = {
            let mut state = self.state();
            state.watches_hands = watches_hands;
            state.session += 1;
            state.turn = Turn::NoSession;
            (state.ctrl, state.alt) = (false, false);
            state.session
        };
        let (watched, acted) = (Arc::clone(self), Arc::clone(self));
        system::watch(
            move || watched.state().session == session,
            move |act| {
                if let Some(event) = acted.user_did(act, Instant::now()) {
                    tell(event);
                }
            },
        )
    }

    fn hand_over(&self, turn: Turn) {
        let mut state = self.state();
        state.turn = turn;
        state.is_armed = false;
        state.moved = 0.0;
        state.last_act = Instant::now();
    }

    pub fn end(&self) {
        let mut state = self.state();
        state.session += 1;
        state.turn = Turn::NoSession;
    }

    /// The user takes the mouse with a button.
    pub fn take(&self) {
        if self.state().turn != Turn::NoSession {
            self.hand_over(Turn::User);
        }
    }

    /// The user gives it back.
    pub fn give_back(&self) {
        if self.state().turn == Turn::User {
            self.hand_over(Turn::Assistant);
        }
    }

    /// What the server says never takes the mouse back from the user.
    pub fn server_says(&self, is_running: bool) {
        let turn = self.state().turn;
        match (turn, is_running) {
            (Turn::Assistant, false) => self.hand_over(Turn::Server),
            (Turn::Server, true) => self.hand_over(Turn::Assistant),
            _ => {}
        }
    }

    fn user_did(&self, act: Act, now: Instant) -> Option<Event> {
        let mut state = self.state();
        if state.turn == Turn::NoSession {
            return None;
        }
        match act {
            Act::Key(Key::Ctrl, is_down) => state.ctrl = is_down,
            Act::Key(Key::Alt, is_down) => state.alt = is_down,
            Act::Key(Key::X, true) if state.ctrl && state.alt => return Some(Event::Stop),
            _ => {}
        }
        if !state.watches_hands
            || matches!(act, Act::Key(_, false))
            || state.turn != Turn::Assistant
        {
            return None;
        }
        state.is_armed |= now.duration_since(state.last_act) >= STILL;
        state.last_act = now;
        if !state.is_armed {
            return None;
        }
        if let Act::Moved(distance) = act {
            if now.duration_since(state.moving_since) > TOGETHER {
                state.moving_since = now;
                state.moved = 0.0;
            }
            state.moved += distance;
            if state.moved < FAR {
                // Still again by the next move, unless it goes on.
                return None;
            }
        }
        state.turn = Turn::User;
        Some(Event::Touched)
    }

    /// Why the assistant may not go on, if so. Asked between any two small steps.
    pub fn check(&self) -> Result<(), &'static str> {
        match self.state().turn {
            Turn::Assistant => Ok(()),
            Turn::NoSession => Err(STOPPED),
            Turn::Server | Turn::User => Err(USER_TOOK_OVER),
        }
    }

    /// Sleeps, unless the user takes over meanwhile.
    pub fn wait(&self, time: Duration) -> Result<(), &'static str> {
        let until = Instant::now() + time;
        loop {
            self.check()?;
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(());
            }
            sleep(left.min(CHECK));
        }
    }

    /// Waits for a hand that just gave the mouse back to leave it. One that doesn't, has it.
    pub fn wait_until_still(&self) -> Result<Option<Event>, &'static str> {
        let start = Instant::now();
        loop {
            self.check()?;
            {
                let mut state = self.state();
                if state.is_armed || state.last_act.elapsed() >= STILL {
                    state.is_armed = true;
                    return Ok(None);
                }
                if start.elapsed() > LONGEST_WAIT_FOR_STILL {
                    state.turn = Turn::User;
                    return Ok(Some(Event::Touched));
                }
            }
            sleep(CHECK);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hands(turn: Turn) -> (Hands, Instant) {
        let hands = Hands::default();
        hands.hand_over(turn);
        let now = hands.state().last_act;
        (hands, now)
    }

    #[test]
    fn a_hand_on_the_mouse_takes_it_and_a_bump_or_a_leaving_hand_does_not() {
        let (hands, start) = hands(Turn::Assistant);
        let at = |ms| start + Duration::from_millis(ms);
        // The hand that pressed "Continue" goes away.
        assert_eq!(hands.user_did(Act::Moved(90.0), at(100)), None);
        assert_eq!(hands.user_did(Act::Moved(90.0), at(500)), None);
        // A bump, later.
        assert_eq!(hands.user_did(Act::Moved(3.0), at(3000)), None);
        assert_eq!(hands.check(), Ok(()));
        // A hand.
        assert_eq!(hands.user_did(Act::Moved(8.0), at(5000)), None);
        assert_eq!(
            hands.user_did(Act::Moved(8.0), at(5020)),
            Some(Event::Touched)
        );
        assert_eq!(hands.check(), Err(USER_TOOK_OVER));
        // Told once, and the server alone doesn't give it back.
        assert_eq!(hands.user_did(Act::Pressed, at(6000)), None);
        hands.server_says(true);
        assert_eq!(hands.check(), Err(USER_TOOK_OVER));
        hands.give_back();
        assert_eq!(hands.check(), Ok(()));
    }

    #[test]
    fn a_key_takes_it_and_the_shortcut_stops_even_when_paused() {
        let (hands, start) = hands(Turn::Assistant);
        let later = start + Duration::from_secs(2);
        let key = |key, is_down| hands.user_did(Act::Key(key, is_down), later);
        assert_eq!(key(Key::Other, false), None);
        assert_eq!(key(Key::Ctrl, true), Some(Event::Touched));
        assert_eq!(key(Key::X, true), None);
        assert_eq!(key(Key::Alt, true), None);
        assert_eq!(key(Key::X, true), Some(Event::Stop));
        hands.end();
        assert_eq!(key(Key::X, true), None);
        assert_eq!(hands.check(), Err(STOPPED));

        // A work session leaves the hands alone, and keeps the shortcut.
        hands.hand_over(Turn::Assistant);
        hands.state().watches_hands = false;
        assert_eq!(key(Key::Ctrl, true), None);
        assert_eq!(hands.check(), Ok(()));
        assert_eq!(key(Key::X, true), Some(Event::Stop));
    }
}
