//! What the app keeps on this computer: a small SQLite database, encrypted with
//! SQLCipher. Its key is random and stays in the system's password store, next to
//! the sign-in token, so the file alone says nothing.

use std::{fs, path::Path, sync::Mutex};

use keyring::{Entry, Error as KeyError};
use rusqlite::{params, Connection, ErrorCode, OptionalExtension};
use tauri::{AppHandle, Manager, Runtime};

const FILE: &str = "agento.db";
const SERVICE: &str = "Agento";
const KEY_NAME: &str = "local database";
const KEY_BYTES: usize = 32;

type Failure = Box<dyn std::error::Error + Send + Sync>;

#[derive(Default)]
enum State {
    #[default]
    Closed,
    Open(Connection),
    /// No password store, or no disk to write to. Nothing is kept in this run:
    /// without a safe place for the key there is no database.
    Unavailable,
}

#[derive(Default)]
pub struct Store(Mutex<State>);

fn is_key(text: &str) -> bool {
    text.len() == KEY_BYTES * 2 && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn new_key() -> Result<String, Failure> {
    let mut bytes = [0u8; KEY_BYTES];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn key() -> Result<String, Failure> {
    let entry = Entry::new(SERVICE, KEY_NAME)?;
    match entry.get_password() {
        Ok(key) if is_key(&key) => Ok(key),
        Ok(_) | Err(KeyError::NoEntry) => {
            let key = new_key()?;
            entry.set_password(&key)?;
            Ok(key)
        }
        Err(error) => Err(error.into()),
    }
}

fn unlock(file: &Path, key: &str) -> rusqlite::Result<Connection> {
    let database = Connection::open(file)?;
    database.pragma_update(None, "key", format!("x'{key}'"))?;
    database.execute_batch(
        "CREATE TABLE IF NOT EXISTS kept (name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;",
    )?;
    Ok(database)
}

/// A file its key does not open is of no use to anyone, so it starts over. The server
/// has everything that matters.
fn open(file: &Path, key: &str) -> Result<Connection, Failure> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    match unlock(file, key) {
        Err(error) if error.sqlite_error_code() == Some(ErrorCode::NotADatabase) => {
            fs::remove_file(file)?;
            Ok(unlock(file, key)?)
        }
        result => Ok(result?),
    }
}

fn get(database: &Connection, name: &str) -> rusqlite::Result<Option<String>> {
    database
        .query_row("SELECT value FROM kept WHERE name = ?1", [name], |row| {
            row.get(0)
        })
        .optional()
}

/// Written only when it is missing or changed.
fn put(database: &Connection, name: &str, value: &str) -> rusqlite::Result<bool> {
    let changed = database.execute(
        "INSERT INTO kept (name, value) VALUES (?1, ?2)
         ON CONFLICT (name) DO UPDATE SET value = excluded.value WHERE value <> excluded.value",
        params![name, value],
    )?;
    Ok(changed > 0)
}

fn with<R: Runtime, T>(
    app: &AppHandle<R>,
    work: impl FnOnce(&Connection) -> rusqlite::Result<T>,
) -> Option<T> {
    let store = app.state::<Store>();
    let mut state = store.0.lock().unwrap();
    if matches!(*state, State::Closed) {
        let opened = app
            .path()
            .app_local_data_dir()
            .map_err(Failure::from)
            .and_then(|folder| open(&folder.join(FILE), &key()?));
        *state = match opened {
            Ok(database) => State::Open(database),
            Err(error) => {
                eprintln!("Could not open the local database: {error}");
                State::Unavailable
            }
        };
    }
    let State::Open(database) = &*state else {
        return None;
    };
    work(database)
        .inspect_err(|error| eprintln!("Could not use the local database: {error}"))
        .ok()
}

pub fn read<R: Runtime>(app: &AppHandle<R>, name: &str) -> Option<String> {
    with(app, |database| get(database, name)).flatten()
}

pub fn keep<R: Runtime>(app: &AppHandle<R>, name: &str, value: &str) {
    with(app, |database| put(database, name, value));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_values_that_only_its_key_can_read() {
        let folder = std::env::temp_dir().join(format!("agento-store-{}", std::process::id()));
        let file = folder.join(FILE);
        let (mine, other) = (new_key().unwrap(), new_key().unwrap());
        assert!(is_key(&mine) && mine != other);

        let database = open(&file, &mine).unwrap();
        assert!(put(&database, "device", "Deepin 25").unwrap());
        assert!(!put(&database, "device", "Deepin 25").unwrap());
        assert!(put(&database, "device", "Deepin 26").unwrap());
        drop(database);

        let bytes = fs::read(&file).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"));
        assert!(!bytes.windows(6).any(|part| part == b"Deepin"));

        let database = open(&file, &mine).unwrap();
        assert_eq!(get(&database, "device").unwrap().unwrap(), "Deepin 26");
        drop(database);

        // Its key was lost: a new, empty one.
        let database = open(&file, &other).unwrap();
        assert_eq!(get(&database, "device").unwrap(), None);
        drop(database);
        fs::remove_dir_all(folder).unwrap();
    }
}
