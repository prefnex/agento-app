//! Work on this computer for an approved session (P027, T307): files, commands, other AI
//! programs, skills, MCP servers and notes. The server decides each step, and this module
//! keeps the limits by itself: where to write, what is never read, and that everything a
//! session started ends with it.

mod files;
mod mcp;
mod pictures;
mod places;
mod project;
mod shell;
mod skills;
mod workers;

use crate::{device, store};
use places::Places;
use rmcp::model::JsonObject;
use serde::Deserialize;
use std::{
    collections::HashSet,
    env, fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard, PoisonError,
    },
    time::Duration,
};
use tauri::{AppHandle, Manager, Runtime};

pub use pictures::Seen;

const LONGEST_WAIT: u64 = 40;
/// The most the model reads of one step (CW-10).
const MOST_TEXT: usize = 30_000;
const LONGEST_NOTE: usize = 500;

/// Why something was not done, and what there is to read about it.
#[derive(Debug)]
pub struct Failure {
    pub reason: &'static str,
    pub text: Option<String>,
}

impl Failure {
    fn told(reason: &'static str, error: impl std::fmt::Display) -> Self {
        Self {
            reason,
            text: Some(error.to_string().chars().take(600).collect()),
        }
    }
}

impl From<&'static str> for Failure {
    fn from(reason: &'static str) -> Self {
        Self { reason, text: None }
    }
}

impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self {
            reason: "not_possible",
            text: Some(text),
        }
    }
}

pub type Reply = Result<String, Failure>;

#[derive(Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Action {
    LookAround,
    ListFiles {
        path: String,
        depth: usize,
    },
    SearchFiles {
        path: String,
        query: String,
        in_names: bool,
    },
    ReadFile {
        path: String,
        from: usize,
        lines: usize,
    },
    WriteFile {
        path: String,
        content: String,
    },
    EditFile {
        path: String,
        find: String,
        replace: String,
        all: bool,
    },
    Run {
        command: String,
        folder: Option<String>,
        wait: u64,
        outside: bool,
    },
    CheckProcess {
        process: String,
        wait: u64,
    },
    StopProcess {
        process: String,
    },
    StartWorker {
        worker: String,
        task: String,
        folder: Option<String>,
        conversation: Option<String>,
        model: Option<String>,
    },
    ReadSkill {
        name: String,
    },
    McpTools {
        server: String,
        #[serde(default)]
        is_approved: bool,
    },
    McpCall {
        server: String,
        tool: String,
        args: JsonObject,
        #[serde(default)]
        is_approved: bool,
    },
    Remember {
        note: String,
        instead_of: Option<i64>,
    },
    LookAtImage {
        path: String,
    },
    OpenProgram {
        name: String,
        file: Option<String>,
    },
}

/// What a session needs from the app around it.
pub trait App {
    /// This computer, in a few lines.
    fn system(&self) -> String;
    fn notes(&self, project: &str) -> Vec<(i64, String)>;
    /// The number of the note, or nothing when there is no place for it.
    fn remember(&self, project: &str, note: &str, instead_of: Option<i64>) -> Option<i64>;
}

impl<R: Runtime> App for AppHandle<R> {
    fn system(&self) -> String {
        self.state::<device::ThisDevice>().in_words()
    }

    fn notes(&self, project: &str) -> Vec<(i64, String)> {
        store::notes(self, project)
    }

    fn remember(&self, project: &str, note: &str, instead_of: Option<i64>) -> Option<i64> {
        store::remember(self, project, note, instead_of)
    }
}

/// What a step gives back.
pub enum Done {
    Text(String),
    Picture(Seen),
    /// Carried out by the part that knows the programs of the system.
    Open(String, Option<PathBuf>),
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One approved session on this computer.
pub struct Session {
    pub id: String,
    pub places: Places,
    /// The project its notes belong to.
    project: PathBuf,
    /// `/tmp` of its commands.
    scratch: PathBuf,
    /// Files whose content the model knows.
    seen: Mutex<HashSet<PathBuf>>,
    processes: Mutex<shell::Processes>,
    servers: mcp::Connections,
    /// One step at a time.
    turn: Mutex<()>,
    is_over: AtomicBool,
}

impl Session {
    pub fn new<R: Runtime>(
        app: &AppHandle<R>,
        id: &str,
        folder: Option<&str>,
        name: &str,
    ) -> Result<Self, &'static str> {
        const FAILED: &str = "no_place_to_work";
        let paths = app.path();
        let home = paths.home_dir().map_err(|_| FAILED)?;
        let documents = paths
            .document_dir()
            .unwrap_or_else(|_| home.join("Documents"));
        let own: Vec<PathBuf> = [
            paths.app_local_data_dir(),
            paths.app_data_dir(),
            paths.app_config_dir(),
        ]
        .into_iter()
        .flatten()
        .collect();
        let name: String = name
            .chars()
            .filter(|letter| letter.is_alphanumeric() || "-_ ".contains(*letter))
            .take(60)
            .collect();
        let name = if name.trim().is_empty() {
            "work"
        } else {
            name.trim()
        };
        let home = places::plain(&fs::canonicalize(home).map_err(|_| FAILED)?);
        let folder = places::open_folder(folder, &home, &documents, name)?;
        Self::at(id, Places::new(&home, folder, &own))
    }

    fn at(id: &str, places: Places) -> Result<Self, &'static str> {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|_| "no_place_to_work")?;
        let name: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let scratch = env::temp_dir().join(format!("agento-work-{name}"));
        fs::create_dir(&scratch).map_err(|_| "no_place_to_work")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&scratch, fs::Permissions::from_mode(0o700));
        }
        Ok(Self {
            id: id.to_owned(),
            project: project::root(&places.folder),
            places,
            scratch,
            seen: Mutex::default(),
            processes: Mutex::default(),
            servers: mcp::Connections::default(),
            turn: Mutex::default(),
            is_over: AtomicBool::new(false),
        })
    }

    /// Ends everything it started. Nothing starts after it.
    pub fn end(&self) {
        if self.is_over.swap(true, Ordering::SeqCst) {
            return;
        }
        lock(&self.processes).stop_all();
        self.servers.close();
        let _ = fs::remove_dir_all(&self.scratch);
    }

    /// Paths in `/tmp` as commands see them, which is somewhere else here.
    fn path(&self, text: &str) -> String {
        match text.strip_prefix("/tmp/") {
            Some(rest) if shell::can_contain() && !rest.contains("..") => {
                self.scratch.join(rest).to_string_lossy().into_owned()
            }
            _ => text.to_owned(),
        }
    }

    /// `may_go_on` turns false when the user stops or pauses it.
    pub fn carry_out(
        &self,
        app: &impl App,
        action: Action,
        may_go_on: impl Fn() -> bool,
    ) -> Result<Done, Failure> {
        let _turn = self
            .turn
            .try_lock()
            .map_err(|_| "another_step_is_still_running")?;
        let text = match action {
            Action::LookAround => self.look_around(app),
            Action::ListFiles { path, depth } => {
                files::list(&self.places, &self.path(&path), depth.clamp(1, 5))?
            }
            Action::SearchFiles {
                path,
                query,
                in_names,
            } => cut(&files::search(
                &self.places,
                &self.path(&path),
                &query,
                in_names,
            )?),
            Action::ReadFile { path, from, lines } => files::read(
                &self.places,
                &mut lock(&self.seen),
                &self.path(&path),
                from,
                lines,
            )?,
            Action::WriteFile { path, content } => {
                files::write(&self.places, &mut lock(&self.seen), &path, &content)?
            }
            Action::EditFile {
                path,
                find,
                replace,
                all,
            } => files::edit(
                &self.places,
                &mut lock(&self.seen),
                &path,
                &find,
                &replace,
                all,
            )?,
            Action::Run {
                command,
                folder,
                wait,
                outside,
            } => {
                let folder = self.places.to_run_in(folder.as_deref())?;
                let made = if outside {
                    shell::outside(&self.places.home, &folder, &command)
                } else {
                    let reach = shell::Reach {
                        places: &self.places,
                        scratch: &self.scratch,
                        own: &[],
                        fixed: &[],
                        own_variables: &[],
                    };
                    let (program, args) = shell::shell(&command);
                    shell::contained(&reach, &folder, &program, &args)
                };
                let id =
                    lock(&self.processes).start(made, command, |line| Some(line.to_owned()))?;
                self.follow(&id, wait, may_go_on)?
            }
            Action::CheckProcess { process, wait } => self.follow(&process, wait, may_go_on)?,
            Action::StopProcess { process } => lock(&self.processes).stop(&process)?,
            Action::StartWorker {
                worker,
                task,
                folder,
                conversation,
                model,
            } => {
                let folder = self.places.to_run_in(folder.as_deref())?;
                let asked = workers::Task {
                    task: &task,
                    folder: &folder,
                    conversation: conversation.as_deref(),
                    model: model.as_deref(),
                    is_contained: shell::can_contain(),
                };
                let made = workers::command(&worker, &asked, &self.places, &self.scratch)?;
                let id = lock(&self.processes).start(
                    made,
                    format!("{worker}: {task}"),
                    workers::read_line,
                )?;
                format!(
                    "{worker} started, as {id}. Follow it with check_process.\n{}",
                    self.follow(&id, 3, may_go_on)?
                )
            }
            Action::ReadSkill { name } => skills::read(&self.places, &name)?,
            Action::McpTools {
                server,
                is_approved,
            } => self.servers.tools(&self.places, &server, is_approved)?,
            Action::McpCall {
                server,
                tool,
                args,
                is_approved,
            } => self.servers.call(
                &self.places,
                &self.scratch,
                (&server, &tool),
                args,
                is_approved,
            )?,
            Action::Remember { note, instead_of } => {
                let note: String = note.chars().take(LONGEST_NOTE).collect();
                let project = self.project.to_string_lossy();
                let number = app
                    .remember(&project, note.trim(), instead_of)
                    .ok_or("there_is_no_place_to_keep_notes_here")?;
                format!("Kept as note {number} of this project.")
            }
            Action::LookAtImage { path } => {
                let seen = pictures::look(&self.places, &self.scratch, &self.path(&path))?;
                return Ok(Done::Picture(seen));
            }
            Action::OpenProgram { name, file } => {
                let file = file.map(|file| self.places.to_read(&self.path(&file)));
                return Ok(Done::Open(name, file.transpose()?));
            }
        };
        Ok(Done::Text(text))
    }

    fn follow(&self, id: &str, wait: u64, may_go_on: impl Fn() -> bool) -> Reply {
        lock(&self.processes).is_over(id)?;
        shell::wait_until(Duration::from_secs(wait.min(LONGEST_WAIT)), || {
            !may_go_on() || lock(&self.processes).is_over(id).unwrap_or(true)
        });
        Ok(lock(&self.processes).news(id)?)
    }

    fn look_around(&self, app: &impl App) -> String {
        project::describe(&project::Around {
            places: &self.places,
            is_contained: shell::can_contain(),
            system: app.system(),
            notes: app.notes(&self.project.to_string_lossy()),
            skills: skills::describe(&self.places),
            workers: workers::describe(&self.places, &self.scratch),
            servers: mcp::describe(&self.places),
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

pub fn is_contained() -> bool {
    shell::can_contain()
}

/// The beginning and the end, where the cause of a failure usually is.
fn cut(text: &str) -> String {
    let count = text.chars().count();
    if count <= MOST_TEXT {
        return text.to_owned();
    }
    let half = MOST_TEXT / 2;
    let head: String = text.chars().take(half).collect();
    let tail: String = text.chars().skip(count - half).collect();
    format!(
        "{head}\n[… {} characters left out …]\n{tail}",
        count - 2 * half
    )
}

#[cfg(test)]
mod trial;

/// Used by the tests of the parts.
#[cfg(test)]
mod testing {
    use std::{env, fs, path::Path, path::PathBuf};

    pub struct Scratch(pub PathBuf);

    impl Scratch {
        pub fn new(name: &str) -> Self {
            // Not in `/tmp`, which a contained command sees as something else.
            let base = option_env!("CARGO_TARGET_TMPDIR")
                .map(PathBuf::from)
                .or_else(|| env::current_exe().ok()?.parent().map(Path::to_owned))
                .unwrap();
            let folder = base.join(format!("work-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(fs::canonicalize(folder).unwrap())
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
