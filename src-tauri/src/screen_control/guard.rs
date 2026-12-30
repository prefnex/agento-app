//! What the app checks by itself before it touches anything (DC-33): the server alone
//! is never enough.

use serde::Deserialize;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// What a session does here. One of a kind never carries out the other's commands.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Screen,
    Work,
}

/// The session whose sign the user sees on this device (SCN-12).
struct Shown {
    session: String,
    kind: Kind,
    ends: Instant,
}

#[derive(Default)]
pub struct Guard {
    shown: Option<Shown>,
    /// Commands of the shown session that were let through, each once (DC-22).
    done: HashSet<String>,
}

impl Guard {
    /// Called by the sign itself: with a session once it is visible, and without one
    /// when it goes. The time is counted here, so a wrong clock changes nothing.
    pub fn show(&mut self, session: Option<(String, Kind, Duration)>) {
        let is_same = |shown: &Shown| {
            session
                .as_ref()
                .is_some_and(|(id, ..)| *id == shown.session)
        };
        if !self.shown.as_ref().is_some_and(is_same) {
            self.done.clear();
        }
        self.shown = session.map(|(session, kind, left)| Shown {
            session,
            kind,
            ends: Instant::now() + left,
        });
    }

    pub fn is_showing(&self, session: &str) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.session == session)
    }

    /// Lets a command through, once.
    pub fn admit(
        &mut self,
        is_enabled: bool,
        kind: Kind,
        session: &str,
        command: &str,
    ) -> Result<(), &'static str> {
        if !is_enabled {
            return Err("disabled_on_device");
        }
        match &self.shown {
            Some(shown) if shown.session == session && shown.kind == kind => {
                if Instant::now() >= shown.ends {
                    return Err("time_is_over");
                }
            }
            _ => return Err("no_visible_session"),
        }
        if self.done.insert(command.to_owned()) {
            Ok(())
        } else {
            Err("already_done")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn only_a_visible_session_with_time_left_runs_a_command_and_once() {
        let mut guard = Guard::default();
        assert_eq!(
            guard.admit(true, Kind::Screen, "s", "1"),
            Err("no_visible_session")
        );

        guard.show(Some(("s".into(), Kind::Screen, MINUTE)));
        assert_eq!(
            guard.admit(false, Kind::Screen, "s", "1"),
            Err("disabled_on_device")
        );
        assert_eq!(
            guard.admit(true, Kind::Screen, "other", "1"),
            Err("no_visible_session")
        );
        assert_eq!(guard.admit(true, Kind::Screen, "s", "1"), Ok(()));
        assert_eq!(
            guard.admit(true, Kind::Screen, "s", "1"),
            Err("already_done")
        );
        assert_eq!(guard.admit(true, Kind::Screen, "s", "2"), Ok(()));
        // Approved for the screen, not for files and commands.
        let as_work = guard.admit(true, Kind::Work, "s", "3");
        assert_eq!(as_work, Err("no_visible_session"));

        // Told again, with the time that is left. What was done stays done.
        guard.show(Some(("s".into(), Kind::Screen, MINUTE)));
        assert_eq!(
            guard.admit(true, Kind::Screen, "s", "2"),
            Err("already_done")
        );

        guard.show(Some(("s".into(), Kind::Screen, Duration::ZERO)));
        assert_eq!(
            guard.admit(true, Kind::Screen, "s", "3"),
            Err("time_is_over")
        );

        guard.show(None);
        assert_eq!(
            guard.admit(true, Kind::Screen, "s", "4"),
            Err("no_visible_session")
        );
    }
}
