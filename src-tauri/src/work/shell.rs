//! Commands of a work session, and everything it started (T307 CW-11, CW-13).

use super::{cut, places::Places};
use std::{
    collections::HashMap,
    env,
    ffi::OsString,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{ChildStderr, ChildStdout, Command, Stdio},
    sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

const CHECK: Duration = Duration::from_millis(40);
/// What a process may leave unread. The oldest goes first.
const MOST_KEPT: usize = 2_000_000;
const MOST_RUNNING: usize = 12;
/// A program that went to the background can hold the output open after its parent ended.
const LAST_WORDS: Duration = Duration::from_millis(400);

/// Where programs are that a desktop session does not know of.
const PROGRAMS: &[&str] = &[
    ".local/bin",
    "bin",
    ".cargo/bin",
    "go/bin",
    ".bun/bin",
    ".deno/bin",
    ".npm-global/bin",
    ".local/share/pnpm",
    ".local/share/mise/shims",
    ".opencode/bin",
];
#[cfg(target_os = "linux")]
/// What build tools keep between projects. Nothing in them is run by itself.
const CACHES: &[&str] = &[
    ".cache",
    ".npm",
    ".local/share/pnpm/store",
    ".local/share/uv",
    ".cargo/registry",
    ".cargo/git",
    "go/pkg",
    ".gradle/caches",
    ".m2/repository",
    ".bun/install/cache",
];

/// Where programs keep their settings and their state. A command sees them, and what it
/// changes there is thrown away with it: many programs do not start otherwise.
#[cfg(target_os = "linux")]
const SETTINGS: &[&str] = &[".config", ".local/share", ".local/state"];

#[cfg(target_os = "linux")]
const OFFICE: &str = ".config/libreoffice";

/// The PATH a terminal would have.
pub fn search_path(home: &Path) -> OsString {
    let mut folders: Vec<PathBuf> = env::var_os("PATH")
        .map(|path| env::split_paths(&path).collect())
        .unwrap_or_default();
    let more = PROGRAMS.iter().map(|folder| home.join(folder)).chain(
        ["/usr/local/bin", "/opt/homebrew/bin", "/snap/bin"]
            .iter()
            .map(PathBuf::from),
    );
    let node = newest_node(home);
    for folder in more.chain(node) {
        if folder.is_dir() && !folders.contains(&folder) {
            folders.push(folder);
        }
    }
    env::join_paths(folders).unwrap_or_default()
}

/// `nvm` changes the PATH only inside a terminal.
fn newest_node(home: &Path) -> Option<PathBuf> {
    let versions = std::fs::read_dir(home.join(".nvm/versions/node")).ok()?;
    versions
        .flatten()
        .max_by_key(|version| {
            let name = version.file_name().to_string_lossy().into_owned();
            name.trim_start_matches('v')
                .split('.')
                .map(|part| part.parse().unwrap_or(0))
                .collect::<Vec<u32>>()
        })
        .map(|version| version.path().join("bin"))
}

pub fn which(name: &str, path: &OsString) -> Option<PathBuf> {
    let ends: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };
    env::split_paths(path)
        .flat_map(|folder| {
            ends.iter()
                .map(move |end| folder.join(format!("{name}{end}")))
        })
        .find(|file| is_program(file))
}

fn is_program(file: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.metadata()
            .is_ok_and(|data| data.is_file() && data.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    file.is_file()
}

/// What one command may reach. Only a sandbox can hold it to that.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Reach<'a> {
    pub places: &'a Places,
    /// Becomes `/tmp`, so commands can leave files there for each other.
    pub scratch: &'a Path,
    /// Secrets that belong to the program itself: an AI worker's own sign-in.
    pub own: &'a [PathBuf],
    /// Parts of those it may only read: what would run by itself later, outside.
    pub fixed: &'a [PathBuf],
    /// Names of variables it may see although they look like secrets.
    pub own_variables: &'a [&'a str],
}

/// Whether this system can keep a command inside the folder.
pub fn can_contain() -> bool {
    #[cfg(target_os = "linux")]
    {
        static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *CAN.get_or_init(|| starts(&[]))
    }
    #[cfg(not(target_os = "linux"))]
    false
}

/// `program` inside the folder's limits, or as it is where the system has none.
pub fn contained(reach: &Reach, folder: &Path, program: &Path, args: &[OsString]) -> Command {
    #[cfg(target_os = "linux")]
    if can_contain() {
        let mut command = Command::new("bwrap");
        command.args(limits(reach));
        command.arg("--chdir").arg(folder).arg("--").arg(program);
        command.args(args);
        clean(&mut command, reach);
        return command;
    }
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    clean(&mut command, reach);
    command
}

/// For an AI worker that brings its own sandbox and signs in through the password store.
pub fn with_sign_ins(reach: &Reach, folder: &Path, program: &Path, args: &[OsString]) -> Command {
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    clean(&mut command, reach);
    if let Some(bus) = env::var_os("DBUS_SESSION_BUS_ADDRESS") {
        command.env("DBUS_SESSION_BUS_ADDRESS", bus);
    }
    if cfg!(target_os = "linux") {
        command.env_remove("TMPDIR");
    }
    command
}

#[cfg(target_os = "linux")]
fn starts(more: &[&std::ffi::OsStr]) -> bool {
    Command::new("bwrap")
        .args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"])
        .args(["--unshare-pid", "--unshare-ipc"])
        .args(more)
        .arg("true")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// `bwrap` learned it in 0.11, and the kernel has to allow it too.
#[cfg(target_os = "linux")]
fn can_overlay(home: &Path) -> bool {
    static CAN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let settings = home.join(SETTINGS[0]);
    if !settings.is_dir() {
        return false;
    }
    *CAN.get_or_init(|| {
        let [source, over] = ["--overlay-src", "--tmp-overlay"].map(std::ffi::OsStr::new);
        starts(&[source, settings.as_os_str(), over, settings.as_os_str()])
    })
}

#[cfg(target_os = "linux")]
fn limits(reach: &Reach) -> Vec<OsString> {
    let Places { home, folder, .. } = reach.places;
    let mut args: Vec<OsString> = Vec::new();
    let mut add = |parts: &[&std::ffi::OsStr]| args.extend(parts.iter().map(|&part| part.into()));
    let text = std::ffi::OsStr::new;
    add(&["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"].map(text));
    // The password store, the desktop and Docker are all reached through `/run`.
    add(&["--tmpfs", "/run"].map(text));
    for names in [
        "/run/systemd/resolve",
        "/run/NetworkManager/resolv.conf",
        "/run/resolvconf",
    ] {
        add(&["--ro-bind-try", names, names].map(text));
    }
    add(&[text("--bind"), reach.scratch.as_os_str(), text("/tmp")]);
    if can_overlay(home) {
        for settings in SETTINGS.iter().map(|name| home.join(name)) {
            if settings.is_dir() {
                let settings = settings.as_os_str();
                add(&[text("--overlay-src"), settings]);
                add(&[text("--tmp-overlay"), settings]);
            }
        }
    }
    // Not the user's own: it is locked while they have LibreOffice open.
    let office = reach.scratch.join(".office");
    if std::fs::create_dir_all(&office).is_ok() && home.join(OFFICE).is_dir() {
        let theirs = home.join(OFFICE);
        add(&[text("--bind"), office.as_os_str(), theirs.as_os_str()]);
    }
    for cache in CACHES {
        let cache = home.join(cache);
        add(&[text("--bind-try"), cache.as_os_str(), cache.as_os_str()]);
    }
    for own in reach.own {
        add(&[text("--bind-try"), own.as_os_str(), own.as_os_str()]);
    }
    for fixed in reach.fixed {
        add(&[text("--ro-bind-try"), fixed.as_os_str(), fixed.as_os_str()]);
    }
    add(&[text("--bind"), folder.as_os_str(), folder.as_os_str()]);
    // Git runs hooks later, outside.
    let hooks = folder.join(".git/hooks");
    add(&[text("--ro-bind-try"), hooks.as_os_str(), hooks.as_os_str()]);
    for secret in reach.places.secrets() {
        if reach.own.iter().any(|own| secret.starts_with(own)) {
            continue;
        }
        if secret.is_dir() {
            add(&[text("--tmpfs"), secret.as_os_str()]);
        } else if secret.exists() {
            add(&[text("--ro-bind"), text("/dev/null"), secret.as_os_str()]);
        }
    }
    add(&[
        "--unshare-pid",
        "--unshare-ipc",
        "--die-with-parent",
        "--new-session",
    ]
    .map(text));
    args
}

/// No keys from the environment, and nothing that leads to the desktop.
fn clean(command: &mut Command, reach: &Reach) {
    const DESKTOP: &[&str] = &[
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "SSH_AUTH_SOCK",
    ];
    for (name, _) in env::vars_os() {
        let name = name.to_string_lossy().into_owned();
        let upper = name.to_uppercase();
        let is_secret = ["KEY", "TOKEN", "SECRET", "PASSW", "CREDENTIAL"]
            .iter()
            .any(|word| upper.contains(word));
        // Set by an AI program for what it starts, and it confuses another one.
        let is_nested = upper == "CLAUDECODE" || upper.starts_with("CLAUDE_CODE_");
        let is_own = reach
            .own_variables
            .iter()
            .any(|start| upper.starts_with(start));
        if DESKTOP.contains(&upper.as_str()) || (is_secret || is_nested) && !is_own {
            command.env_remove(&name);
        }
    }
    common(command, &reach.places.home);
}

/// For every command: nobody is there to answer, and nothing should be coloured.
fn common(command: &mut Command, home: &Path) {
    command
        .env("PATH", search_path(home))
        .env("NO_COLOR", "1")
        .env("PAGER", "cat")
        .env("GIT_PAGER", "cat")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("DEBIAN_FRONTEND", "noninteractive");
    if cfg!(target_os = "linux") {
        command.env("TMPDIR", "/tmp");
    }
}

/// The system's own shell and what it is given for `line`.
pub fn shell(line: &str) -> (PathBuf, Vec<OsString>) {
    if cfg!(windows) {
        let args = ["-NoProfile", "-NonInteractive", "-Command", line];
        ("powershell".into(), args.map(OsString::from).to_vec())
    } else {
        let shell = ["/bin/bash", "/usr/bin/bash", "/bin/sh"]
            .iter()
            .map(PathBuf::from)
            .find(|shell| shell.exists())
            .unwrap_or_else(|| "sh".into());
        (shell, vec!["-c".into(), line.into()])
    }
}

/// Without limits, once the user approved exactly this (CW-14).
pub fn outside(home: &Path, folder: &Path, line: &str) -> Command {
    let (program, args) = shell(line);
    let mut command = Command::new(program);
    command.args(args).current_dir(folder);
    common(&mut command, home);
    if cfg!(target_os = "linux") {
        command.env_remove("TMPDIR");
    }
    command
}

#[derive(Default)]
struct Written {
    text: String,
    /// Open ends: standard output and errors.
    open: usize,
    exit: Option<(Option<i32>, Instant)>,
}

/// Turns one line of a program into what is worth reading. Nothing: it is left out.
pub type Reader = fn(&str) -> Option<String>;

pub struct Process {
    pub what: String,
    written: Arc<Mutex<Written>>,
    group: u32,
}

fn lock(written: &Mutex<Written>) -> MutexGuard<'_, Written> {
    written.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Process {
    fn start(mut command: Command, what: String, reader: Reader) -> Result<Self, &'static str> {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let written = Arc::new(Mutex::new(Written {
            open: 2,
            ..Written::default()
        }));
        let mut child = spawn(command, Arc::clone(&written))?;
        if let Some(out) = child.stdout.take() {
            follow(out, Arc::clone(&written), reader);
        }
        if let Some(errors) = child.stderr.take() {
            follow(errors, Arc::clone(&written), |line| Some(line.to_owned()));
        }
        Ok(Self {
            what,
            written,
            group: child.group,
        })
    }

    fn is_over(&self) -> bool {
        let written = lock(&self.written);
        written
            .exit
            .is_some_and(|(_, at)| written.open == 0 || at.elapsed() > LAST_WORDS)
    }

    fn stop(&self) {
        if lock(&self.written).exit.is_some() {
            return;
        }
        #[cfg(unix)]
        // SAFETY: only sends a signal, to the group this process was started as.
        unsafe {
            libc::kill(-(self.group as libc::pid_t), libc::SIGKILL);
        }
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &self.group.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    /// What it wrote since the last look, and how it is.
    fn news(&self, id: &str) -> String {
        let is_over = self.is_over();
        let mut written = lock(&self.written);
        let text = std::mem::take(&mut written.text);
        let state = match written.exit {
            Some((code, _)) if is_over => match code {
                Some(0) => "It ended well (exit code 0).".to_owned(),
                Some(code) => format!("It failed (exit code {code})."),
                None => "It was stopped.".to_owned(),
            },
            _ => format!("It is still running, as {id}. Follow it with check_process."),
        };
        let text = if text.trim().is_empty() {
            "[no output]\n".to_owned()
        } else {
            cut(&text)
        };
        format!("{state}\n{text}")
    }
}

fn follow(from: impl Read + Send + 'static, written: Arc<Mutex<Written>>, reader: Reader) {
    thread::spawn(move || {
        let mut from = BufReader::new(from);
        let mut bytes = Vec::new();
        while from
            .read_until(b'\n', &mut bytes)
            .is_ok_and(|read| read > 0)
        {
            let line = without_codes(&String::from_utf8_lossy(&bytes));
            bytes.clear();
            let Some(line) = reader(&line) else { continue };
            let mut written = lock(&written);
            written.text.push_str(&line);
            written.text.push('\n');
            if written.text.len() > MOST_KEPT {
                let mut from = written.text.len() - MOST_KEPT / 2;
                while !written.text.is_char_boundary(from) {
                    from += 1;
                }
                written.text.drain(..from);
            }
        }
        lock(&written).open -= 1;
    });
}

struct Started {
    group: u32,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
}

/// On a thread of its own, which lives as long as the program does: Linux ends a sandbox
/// when the thread that started it ends (`--die-with-parent`).
fn spawn(mut command: Command, written: Arc<Mutex<Written>>) -> Result<Started, &'static str> {
    let (tell, told) = mpsc::channel();
    thread::spawn(move || {
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(_) => return,
        };
        let _ = tell.send(Started {
            group: child.id(),
            stdout: child.stdout.take(),
            stderr: child.stderr.take(),
        });
        let code = child.wait().ok().and_then(|status| status.code());
        lock(&written).exit = Some((code, Instant::now()));
    });
    told.recv().map_err(|_| "it_could_not_be_started")
}

/// One line as a terminal would leave it: no colours, and only the last of what was
/// written over itself.
fn without_codes(line: &str) -> String {
    let line = line.trim_end_matches(['\n', '\r']);
    let line = line.rsplit('\r').next().unwrap_or(line);
    let mut text = String::with_capacity(line.len());
    let mut letters = line.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter != '\u{1b}' {
            if !letter.is_control() || letter == '\t' {
                text.push(letter);
            }
            continue;
        }
        match letters.next() {
            Some('[') => {
                for code in letters.by_ref() {
                    if ('@'..='~').contains(&code) {
                        break;
                    }
                }
            }
            Some(']') => {
                for code in letters.by_ref() {
                    if code == '\u{7}' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    text
}

/// Everything a session started. Ends with it.
#[derive(Default)]
pub struct Processes {
    all: HashMap<String, Process>,
    last: usize,
    is_closed: bool,
}

impl Processes {
    pub fn start(
        &mut self,
        command: Command,
        what: String,
        reader: Reader,
    ) -> Result<String, &'static str> {
        if self.is_closed {
            return Err("session_stopped");
        }
        let running = self.all.values().filter(|each| !each.is_over()).count();
        if running >= MOST_RUNNING {
            return Err("too_many_are_running_stop_one");
        }
        let process = Process::start(command, what, reader)?;
        self.last += 1;
        let id = format!("p{}", self.last);
        self.all.insert(id.clone(), process);
        Ok(id)
    }

    pub fn stop(&self, id: &str) -> Result<String, &'static str> {
        let process = self.all.get(id).ok_or("no_such_process")?;
        process.stop();
        Ok(format!("Stopped {id}: {}", process.what))
    }

    pub fn is_over(&self, id: &str) -> Result<bool, &'static str> {
        Ok(self.all.get(id).ok_or("no_such_process")?.is_over())
    }

    pub fn news(&self, id: &str) -> Result<String, &'static str> {
        Ok(self.all.get(id).ok_or("no_such_process")?.news(id))
    }
}

impl Processes {
    pub fn stop_all(&mut self) {
        self.is_closed = true;
        for process in self.all.values() {
            process.stop();
        }
    }
}

impl Drop for Processes {
    fn drop(&mut self) {
        self.stop_all();
    }
}

/// Waits for `is_ready`, or until the time is over.
pub fn wait_until(time: Duration, mut is_ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !is_ready() && start.elapsed() < time {
        thread::sleep(CHECK);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;
    use std::fs;

    fn run(processes: &mut Processes, command: Command) -> String {
        let id = processes
            .start(command, "test".into(), |line| Some(line.to_owned()))
            .unwrap();
        wait_until(Duration::from_secs(10), || processes.is_over(&id).unwrap());
        processes.news(&id).unwrap()
    }

    #[test]
    fn output_is_read_once_and_everything_ends_with_the_session() {
        let scratch = Scratch::new("shell");
        let mut processes = Processes::default();
        let command = |line: &str| outside(&scratch.0, &scratch.0, line);
        let seen = run(
            &mut processes,
            command(r"printf '\033[31mred\033[0m\n'; exit 3"),
        );
        assert!(
            seen.contains("exit code 3") && seen.contains("\nred\n"),
            "{seen}"
        );

        let line = "echo first; (sleep 60; touch late) & sleep 60";
        let id = processes
            .start(command(line), line.into(), |line| Some(line.to_owned()))
            .unwrap();
        wait_until(Duration::from_millis(500), || false);
        let seen = processes.news(&id).unwrap();
        assert!(seen.contains("still running") && seen.contains("first"));
        assert!(processes.news(&id).unwrap().contains("[no output]"));
        let group = processes.all[&id].group as libc::pid_t;
        drop(processes);
        wait_until(Duration::from_secs(2), || unsafe {
            libc::kill(-group, 0) != 0
        });
        assert_ne!(unsafe { libc::kill(-group, 0) }, 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_contained_command_writes_only_in_its_folder_and_sees_no_secret() {
        if !can_contain() {
            return;
        }
        let scratch = Scratch::new("contained");
        let home = scratch.0.join("home");
        for folder in ["work", ".ssh", "other", ".config/gh", ".config/libreoffice"] {
            fs::create_dir_all(home.join(folder)).unwrap();
        }
        fs::create_dir_all(scratch.0.join("tmp")).unwrap();
        fs::write(home.join(".ssh/id"), "private").unwrap();
        fs::write(home.join(".netrc"), "private").unwrap();
        fs::write(home.join(".config/gh/hosts.yml"), "private").unwrap();
        let places = Places::new(&home, home.join("work"), &[]);
        let reach = Reach {
            places: &places,
            scratch: &scratch.0.join("tmp"),
            own: &[],
            fixed: &[],
            own_variables: &[],
        };
        let line = "echo in > in.txt; echo out > ../other/out.txt; echo t > /tmp/t; \
                    echo set > ../.config/some.conf; echo p > ../.config/libreoffice/p; \
                    cat ../.ssh/id ../.netrc ../.config/gh/hosts.yml; ls /run/user; echo end";
        let (program, args) = shell(line);
        let command = contained(&reach, &places.folder, &program, &args);
        let seen = run(&mut Processes::default(), command);
        assert!(seen.contains("\nend"), "{seen}");
        assert!(!seen.contains("private"), "{seen}");
        assert!(home.join("work/in.txt").exists());
        assert!(scratch.0.join("tmp/t").exists());
        assert!(!home.join("other/out.txt").exists());
        assert!(!home.join(".config/some.conf").exists());
        assert!(!home.join(".config/libreoffice/p").exists());
        assert!(scratch.0.join("tmp/.office/p").exists());
    }
}
