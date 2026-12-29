//! The sign-in token, kept in the system's password store: Keychain,
//! Credential Manager, or the Secret Service on Linux.

use std::{collections::HashMap, sync::Mutex};

use keyring::{Entry, Error};
use tauri::State;

const SERVICE: &str = "Agento";

/// What this run of the app knows. It lets the app work on a Linux desktop without
/// a password store, where the user signs in again after closing it. The token is
/// never written to a plain file instead.
#[derive(Default)]
pub struct Session(Mutex<HashMap<String, String>>);

fn log_failure(action: &str, error: &Error) {
    eprintln!("Could not {action} the password store: {error}");
}

#[tauri::command(async)]
pub fn read_token(instance: String, session: State<'_, Session>) -> Option<String> {
    if let Some(token) = session.0.lock().unwrap().get(&instance) {
        return Some(token.clone());
    }
    match Entry::new(SERVICE, &instance).and_then(|entry| entry.get_password()) {
        Ok(token) => {
            session.0.lock().unwrap().insert(instance, token.clone());
            Some(token)
        }
        Err(Error::NoEntry) => None,
        Err(error) => {
            log_failure("read from", &error);
            None
        }
    }
}

#[tauri::command(async)]
pub fn write_token(instance: String, token: String, session: State<'_, Session>) {
    if let Err(error) = Entry::new(SERVICE, &instance).and_then(|entry| entry.set_password(&token))
    {
        log_failure("write to", &error);
    }
    session.0.lock().unwrap().insert(instance, token);
}

#[tauri::command(async)]
pub fn remove_token(instance: String, session: State<'_, Session>) {
    session.0.lock().unwrap().remove(&instance);
    match Entry::new(SERVICE, &instance).and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(Error::NoEntry) => {}
        Err(error) => log_failure("remove from", &error),
    }
}
