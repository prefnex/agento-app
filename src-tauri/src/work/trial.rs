//! Carries out commands from a file, without the app's windows: `scripts/work_trial.mjs`
//! plays the app's part towards a server, to try real sessions with a real model.
//!
//! `AGENTO_TRIAL=<folder> cargo test work::trial -- --ignored --nocapture`

use super::*;
use crate::screen_control::apps;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    io::{BufRead, Write},
    sync::Mutex,
};

#[derive(Default)]
struct Kept(Mutex<Vec<(i64, String)>>);

impl App for Kept {
    fn system(&self) -> String {
        "A trial on Linux".into()
    }

    fn notes(&self, _: &str) -> Vec<(i64, String)> {
        self.0.lock().unwrap().clone()
    }

    fn remember(&self, _: &str, note: &str, _: Option<i64>) -> Option<i64> {
        let mut notes = self.0.lock().unwrap();
        let number = notes.len() as i64 + 1;
        notes.push((number, note.to_owned()));
        Some(number)
    }
}

/// One line in, `{"folder","action"}`, and one line out, for each step.
#[test]
#[ignore = "needs a server and a model"]
fn carries_out_what_it_reads() {
    let folder = PathBuf::from(env::var("AGENTO_TRIAL").expect("AGENTO_TRIAL"));
    let home = PathBuf::from(env::var("HOME").unwrap());
    let kept = Kept::default();
    let mut session: Option<Session> = None;
    let steps = fs::File::open(folder.join("steps")).unwrap();
    let mut answers = fs::File::create(folder.join("answers")).unwrap();
    for line in std::io::BufReader::new(steps).lines() {
        let step: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let session = session.get_or_insert_with(|| {
            let folder = PathBuf::from(step["folder"].as_str().unwrap());
            Session::at("trial", Places::new(&home, folder, &[])).unwrap()
        });
        let place = session.places.folder.to_string_lossy().into_owned();
        let done = json!({ "status": "done", "folder": place, "sandboxed": is_contained() });
        let action = serde_json::from_value(step["action"].clone()).unwrap();
        let answer = match session.carry_out(&kept, action, || true) {
            Ok(Done::Text(text)) => with(done, "text", json!(text)),
            Ok(Done::Picture(seen)) => with(
                done,
                "image",
                json!({
                    "screen": 1, "width": seen.width, "height": seen.height,
                    "mimeType": "image/jpeg", "data": STANDARD.encode(seen.bytes),
                }),
            ),
            Ok(Done::Open(name, file)) => match apps::system::open(&apps::Asked {
                name: name.clone(),
                file,
                ..apps::Asked::default()
            }) {
                Ok(_) => with(
                    done,
                    "text",
                    json!(format!("The system was told to open {name}.")),
                ),
                Err(reason) => json!({ "status": "failed", "reason": reason }),
            },
            Err(Failure { reason, text }) => {
                json!({ "status": "failed", "reason": reason, "text": text })
            }
        };
        writeln!(answers, "{answer}").unwrap();
    }
}

fn with(mut answer: Value, name: &str, value: Value) -> Value {
    answer[name] = value;
    answer
}
