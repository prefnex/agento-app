//! Other AI programs on this computer (T307 CW-30..32): which there are, how each is
//! started safely, and what they say, in short.

use super::{
    places::Places,
    shell::{self, Reach},
};
use serde_json::Value;
use std::{
    ffi::OsString,
    fmt::Write as _,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const LONGEST_ANSWER: Duration = Duration::from_secs(4);
const LONGEST_DETAIL: usize = 220;
const LONGEST_SPEECH: usize = 6000;

/// A program this app knows how to lead. Its options are written here, never by a model:
/// each works alone in its folder, and none skips its permissions.
struct Kind {
    name: &'static str,
    label: &'static str,
    /// From the home folder. What it needs to run and to be signed in.
    own: &'static [&'static str],
    /// Parts of it that it may only read.
    fixed: &'static [&'static str],
    signed_in: Option<&'static str>,
    variables: &'static [&'static str],
    /// Its sign-in is in the system's password store, which the session's sandbox hides
    /// because Agento's own is there too. So it runs in the sandbox it brings.
    has_own_sandbox: bool,
    args: fn(&Task) -> Vec<String>,
}

pub struct Task<'a> {
    pub task: &'a str,
    pub folder: &'a Path,
    pub conversation: Option<&'a str>,
    pub model: Option<&'a str>,
    /// The system keeps it inside the session's limits.
    pub is_contained: bool,
}

const KINDS: &[Kind] = &[
    Kind {
        name: "claude",
        label: "Claude Code, by Anthropic",
        own: &[".claude", ".claude.json"],
        fixed: &[
            ".claude/settings.json",
            ".claude/settings.local.json",
            ".claude/skills",
            ".claude/agents",
            ".claude/commands",
            ".claude/plugins",
            ".claude/hooks",
            ".claude/CLAUDE.md",
        ],
        signed_in: Some(".claude/.credentials.json"),
        variables: &["ANTHROPIC_"],
        has_own_sandbox: false,
        args: claude,
    },
    Kind {
        name: "codex",
        label: "Codex, by OpenAI (GPT)",
        own: &[".codex"],
        fixed: &[".codex/config.toml", ".codex/skills", ".codex/AGENTS.md"],
        signed_in: Some(".codex/auth.json"),
        variables: &["OPENAI_", "CODEX_"],
        has_own_sandbox: false,
        args: codex,
    },
    Kind {
        name: "agy",
        label: "Antigravity, by Google (Gemini)",
        own: &[".gemini", ".antigravity"],
        fixed: &[".gemini/settings.json", ".gemini/GEMINI.md"],
        signed_in: None,
        variables: &["GEMINI_", "GOOGLE_"],
        has_own_sandbox: true,
        args: agy,
    },
];

/// Seen elsewhere, but without options that were tried here.
const OTHERS: &[&str] = &[
    "gemini",
    "copilot",
    "opencode",
    "cursor-agent",
    "aider",
    "goose",
    "qwen",
    "amp",
    "crush",
    "ollama",
];

fn args(fixed: &[&str]) -> Vec<String> {
    fixed.iter().map(|&arg| arg.to_owned()).collect()
}

fn claude(task: &Task) -> Vec<String> {
    let mut list = args(&[
        "--print",
        "--output-format",
        "stream-json",
        "--verbose",
        "--permission-mode",
        "acceptEdits",
    ]);
    if task.is_contained {
        // So it can run what it builds, where a command can't do more than the session's.
        list.extend(args(&["--allowedTools", "Bash Read Edit Write Glob Grep"]));
    }
    if let Some(model) = task.model {
        list.extend(["--model".into(), model.into()]);
    }
    if let Some(conversation) = task.conversation {
        list.extend(["--resume".into(), conversation.into()]);
    }
    list.extend(["--".into(), task.task.into()]);
    list
}

fn codex(task: &Task) -> Vec<String> {
    let mut list = args(&["exec"]);
    if task.conversation.is_some() {
        list.push("resume".into());
    } else {
        list.extend(["--sandbox".into(), "workspace-write".into()]);
        list.extend(["-C".into(), task.folder.to_string_lossy().into_owned()]);
    }
    list.extend(args(&["--json", "--skip-git-repo-check"]));
    if let Some(model) = task.model {
        list.extend(["--model".into(), model.into()]);
    }
    list.extend(task.conversation.map(str::to_owned));
    list.extend(["--".into(), task.task.into()]);
    list
}

fn agy(task: &Task) -> Vec<String> {
    let mut list = args(&[
        "--sandbox",
        "--mode",
        "accept-edits",
        "--output-format",
        "stream-json",
    ]);
    if let Some(model) = task.model {
        list.extend(["--model".into(), model.into()]);
    }
    if let Some(conversation) = task.conversation {
        list.extend(["--conversation".into(), conversation.into()]);
    }
    list.push(format!("--print={}", task.task));
    list
}

/// The command for `name`, inside the session's limits with its own sign-in.
pub fn command(
    name: &str,
    task: &Task,
    places: &Places,
    scratch: &Path,
) -> Result<Command, &'static str> {
    let kind = KINDS
        .iter()
        .find(|kind| kind.name == name)
        .ok_or("no_such_worker")?;
    let path = shell::search_path(&places.home);
    let program = shell::which(kind.name, &path).ok_or("this_worker_is_not_installed")?;
    let from_home = |parts: &[&str]| -> Vec<PathBuf> {
        parts.iter().map(|part| places.home.join(part)).collect()
    };
    let (own, fixed) = (from_home(kind.own), from_home(kind.fixed));
    let reach = Reach {
        places,
        scratch,
        own: &own,
        fixed: &fixed,
        own_variables: kind.variables,
    };
    let args: Vec<OsString> = (kind.args)(task).into_iter().map(OsString::from).collect();
    Ok(if kind.has_own_sandbox {
        shell::with_sign_ins(&reach, task.folder, &program, &args)
    } else {
        shell::contained(&reach, task.folder, &program, &args)
    })
}

/// What this account may use, as Codex keeps it. The model in the user's own settings
/// may not be one of them.
fn models(kind: &Kind, home: &Path) -> String {
    let Some(list) = (kind.name == "codex")
        .then(|| std::fs::read(home.join(".codex/models_cache.json")).ok())
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
    else {
        return String::new();
    };
    let names: Vec<&str> = list["models"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|model| model["slug"].as_str())
        .take(8)
        .collect();
    if names.is_empty() {
        String::new()
    } else {
        format!(", models of this account: {}", names.join(", "))
    }
}

/// What there is, for the model. Each is asked for its version, in the session's limits, so
/// a program of the same name that has a window can't open it.
pub fn describe(places: &Places, scratch: &Path) -> String {
    let path = shell::search_path(&places.home);
    let answers: Vec<Option<String>> = thread::scope(|scope| {
        let asked: Vec<_> = KINDS
            .iter()
            .map(|kind| {
                let program = shell::which(kind.name, &path);
                scope.spawn(move || version(places, scratch, &program?))
            })
            .collect();
        asked
            .into_iter()
            .map(|each| each.join().ok().flatten())
            .collect()
    });
    let mut text = String::new();
    for (kind, version) in KINDS.iter().zip(answers) {
        let Some(version) = version else { continue };
        let sign_in = match kind.signed_in {
            Some(file) if places.home.join(file).exists() => ", signed in",
            Some(_) => ", maybe not signed in",
            None => "",
        };
        let limits = if kind.has_own_sandbox {
            ", in its own sandbox"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            "- {}: {}, {version}{sign_in}{limits}{}",
            kind.name,
            kind.label,
            models(kind, &places.home)
        );
    }
    let others: Vec<&str> = OTHERS
        .iter()
        .copied()
        .filter(|name| shell::which(name, &path).is_some())
        .collect();
    if !others.is_empty() {
        let _ = writeln!(
            text,
            "- Also found, but not for start_worker: {}. A program of that name may be something else.",
            others.join(", ")
        );
    }
    text
}

fn version(places: &Places, scratch: &Path, program: &Path) -> Option<String> {
    let reach = Reach {
        places,
        scratch,
        own: &[],
        fixed: &[],
        own_variables: &[],
    };
    let mut asked = shell::contained(&reach, &places.folder, program, &["--version".into()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    while asked.try_wait().ok()?.is_none() {
        if start.elapsed() > LONGEST_ANSWER {
            let _ = asked.kill();
            let _ = asked.wait();
            return None;
        }
        thread::sleep(Duration::from_millis(30));
    }
    let output = asked.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().find(|line| !line.trim().is_empty())?.trim();
    let has_number = line.chars().any(|letter| letter.is_ascii_digit()) && line.contains('.');
    (output.status.success() && has_number).then(|| short(line, 60))
}

fn short(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most).collect();
    format!("{cut}…")
}

/// One line of a worker's JSON as something short to read. The three write different
/// shapes; what is known in them is taken, and the rest left out.
pub fn read_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed == "Reading additional input from stdin..." {
        return None;
    }
    let Ok(Value::Object(event)) = serde_json::from_str::<Value>(trimmed) else {
        return Some(line.to_owned());
    };
    let get = |name: &str| event.get(name).and_then(Value::as_str);
    let mut said = String::new();
    let id = ["session_id", "thread_id", "conversation_id"]
        .iter()
        .find_map(|name| get(name));
    let kind = get("type").or(get("event")).unwrap_or_default();
    let is_start = get("subtype") == Some("init") || ["thread.started", "init"].contains(&kind);
    if let (true, Some(id)) = (is_start, id) {
        return Some(format!("[conversation {id}]"));
    }
    if let Some(step) = event.get("step_update") {
        return antigravity(step);
    }
    // Antigravity puts it one level deeper.
    if let Some(result) = event.get("result").filter(|result| result.is_object()) {
        let get = |name: &str| result.get(name).and_then(Value::as_str);
        let ended = match get("error") {
            Some(error) => format!("[FAILED] {}", speech(error)),
            None => format!("[FINISHED] {}", speech(get("response").unwrap_or_default())),
        };
        let denied = result.get("denied_actions").filter(|all| all.is_array());
        let denied = denied.map(|all| format!("\nIt was not allowed: {}", detail(all)));
        return Some(ended + &denied.unwrap_or_default());
    }
    if kind == "error" {
        return Some(format!(
            "[error] {}",
            speech(get("message").unwrap_or_default())
        ));
    }
    if kind == "result" {
        let ended = if event.get("is_error").and_then(Value::as_bool) == Some(true) {
            "FAILED"
        } else {
            "FINISHED"
        };
        let result = get("result").or(get("response")).unwrap_or_default();
        return Some(format!("[{ended}] {}", speech(result)));
    }
    if let Some(error) = event.get("error").filter(|error| !error.is_null()) {
        let message = error.get("message").unwrap_or(error);
        let _ = write!(said, "[error] {}", detail(message));
    }
    // Claude: `message.content`. Codex: `item`. Others: the event itself.
    if let Some(parts) = event
        .get("message")
        .and_then(|message| message.get("content"))
        .and_then(Value::as_array)
    {
        for part in parts {
            tell(part, &mut said);
        }
    } else if let Some(item) = event.get("item") {
        if kind == "item.completed" {
            tell(item, &mut said);
        }
    } else {
        tell(&Value::Object(event), &mut said);
    }
    let said = said.trim_end();
    (!said.is_empty()).then(|| said.to_owned())
}

fn antigravity(step: &Value) -> Option<String> {
    let get = |name: &str| step.get(name).and_then(Value::as_str);
    if let Some(text) = get("text").or(get("content")).or(get("response")) {
        return Some(speech(text));
    }
    let tool = step.get("tool_info")?;
    let failed = tool.get("error").and_then(|error| error.get("message"));
    match (get("state"), failed) {
        (Some("ERROR"), error) => Some(format!(
            "  {} failed: {}",
            get("tool_name").unwrap_or("tool"),
            error.map(detail).unwrap_or_default()
        )),
        (Some("DONE"), _) => Some(format!(
            "· {} {}",
            get("tool_name").unwrap_or("tool"),
            tool.get("parameters").map(detail).unwrap_or_default()
        )),
        _ => None,
    }
}

fn speech(text: &str) -> String {
    text.chars().take(LONGEST_SPEECH).collect()
}

fn detail(value: &Value) -> String {
    match value {
        Value::String(text) => short(text, LONGEST_DETAIL),
        other => short(&other.to_string(), LONGEST_DETAIL),
    }
}

fn tell(part: &Value, said: &mut String) {
    let get = |name: &str| part.get(name).and_then(Value::as_str);
    let kind = get("type").unwrap_or_default();
    match kind {
        "text" | "agent_message" | "assistant" => {
            if let Some(text) = get("text").or(get("content")) {
                let _ = writeln!(said, "{}", speech(text));
            }
        }
        "message" if get("role") != Some("user") => {
            if let Some(text) = get("content").or(get("text")) {
                let _ = writeln!(said, "{}", speech(text));
            }
        }
        "tool_use" | "tool_call" => {
            let name = get("name").or(get("tool_name")).unwrap_or("tool");
            let input = ["input", "parameters", "args"]
                .iter()
                .find_map(|name| part.get(name));
            let _ = writeln!(said, "· {name} {}", input.map(detail).unwrap_or_default());
        }
        "tool_result" => {
            let has_failed = part.get("is_error").and_then(Value::as_bool) == Some(true)
                || get("status") == Some("error");
            if has_failed {
                let answer = part.get("content").or(part.get("output"));
                let _ = writeln!(said, "  failed: {}", answer.map(detail).unwrap_or_default());
            }
        }
        "command_execution" => {
            let code = part.get("exit_code").and_then(Value::as_i64);
            let command = part.get("command").map(detail).unwrap_or_default();
            let _ = write!(said, "· ran {command}");
            match code {
                Some(0) | None => said.push('\n'),
                Some(code) => {
                    let _ = writeln!(said, " (exit code {code})");
                }
            }
        }
        "file_change" => {
            let changes = part.get("changes").map(detail).unwrap_or_default();
            let _ = writeln!(said, "· changed {changes}");
        }
        "mcp_tool_call" | "web_search" => {
            let _ = writeln!(said, "· {kind} {}", detail(part));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_worker_writes_is_short_and_keeps_its_conversation() {
        let read = |line: &str| read_line(line).unwrap_or_default();
        assert_eq!(
            read(r#"{"type":"system","subtype":"init","session_id":"a-1","tools":["x"]}"#),
            "[conversation a-1]"
        );
        assert_eq!(
            read(r#"{"type":"thread.started","thread_id":"t-2"}"#),
            "[conversation t-2]"
        );
        assert_eq!(
            read(
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hello"},
                {"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#
            ),
            "Hello\n· Bash {\"command\":\"ls\"}"
        );
        assert_eq!(
            read(
                r#"{"type":"item.completed","item":{"type":"command_execution","command":"npm test","exit_code":1}}"#
            ),
            "· ran npm test (exit code 1)"
        );
        assert_eq!(
            read(r#"{"type":"result","is_error":false,"result":"All done"}"#),
            "[FINISHED] All done"
        );
        assert_eq!(
            read(r#"{"event":"init","conversation_id":"g-3","init":{}}"#),
            "[conversation g-3]"
        );
        assert_eq!(
            read(
                r#"{"event":"step_update","step_update":{"state":"DONE","step_type":"tool","tool_name":"run_command","tool_info":{"parameters":{"CommandLine":"ls"}}}}"#
            ),
            "· run_command {\"CommandLine\":\"ls\"}"
        );
        assert_eq!(
            read(
                r#"{"event":"result","result":{"status":"ERROR","response":"","error":"no sign-in"}}"#
            ),
            "[FAILED] no sign-in"
        );
        assert_eq!(
            read(r#"{"type":"error","message":"No such model"}"#),
            "[error] No such model"
        );
        assert_eq!(read(r#"{"type":"rate_limit_event","x":1}"#), "");
        assert_eq!(read("Not JSON"), "Not JSON");
    }

    #[test]
    fn no_worker_skips_its_permissions() {
        let task = Task {
            task: "--dangerous",
            folder: Path::new("/w"),
            conversation: Some("c"),
            model: Some("m"),
            is_contained: true,
        };
        for kind in KINDS {
            let args = (kind.args)(&task);
            let own = &args[..args.len() - 1];
            let is_skipping = |arg: &String| {
                ["dangerous", "skip", "bypass", "yolo", "full-access"]
                    .iter()
                    .any(|word| arg.contains(word) && arg != "--skip-git-repo-check")
            };
            assert!(!own.iter().any(is_skipping), "{}", kind.name);
            // The task is never read as an option.
            let last = args.last().unwrap();
            assert!(last.starts_with("--print=") || own.last().unwrap() == "--");
        }
    }
}
