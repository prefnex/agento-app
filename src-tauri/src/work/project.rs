//! What the assistant is told when it arrives in a folder, and the notes it keeps about
//! that project alone (P027, T307 CW-10, CW-42).

use super::{cut, files, places::Places, shell};
use std::{
    env,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MOST_IN_TREE: usize = 120;
const LONGEST_INSTRUCTIONS: usize = 8000;
/// Programs worth knowing about before choosing how to do something.
const TOOLS: &[&str] = &[
    "git",
    "gh",
    "node",
    "npm",
    "pnpm",
    "bun",
    "deno",
    "python3",
    "uv",
    "pip",
    "php",
    "composer",
    "ruby",
    "go",
    "cargo",
    "java",
    "dotnet",
    "gcc",
    "make",
    "cmake",
    "docker",
    "psql",
    "mysql",
    "sqlite3",
    "redis-cli",
    "soffice",
    "pdftotext",
    "pdftoppm",
    "qpdf",
    "gs",
    "pandoc",
    "ffmpeg",
    "magick",
    "convert",
    "tesseract",
    "jq",
    "rg",
    "curl",
    "chromium",
    "google-chrome",
    "playwright",
];

/// The folder that holds `.git`, or the session's own.
pub fn root(folder: &Path) -> PathBuf {
    folder
        .ancestors()
        .find(|parent| parent.join(".git").exists())
        .unwrap_or(folder)
        .to_owned()
}

/// Without what a project could make it run.
fn git(folder: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(["-c", "core.fsmonitor=", "-c", "core.hooksPath=/dev/null"])
        .arg("--no-optional-locks")
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

pub struct Around<'a> {
    pub places: &'a Places,
    pub is_contained: bool,
    pub system: String,
    pub notes: Vec<(i64, String)>,
    pub skills: String,
    pub workers: String,
    pub servers: String,
}

pub fn describe(around: &Around) -> String {
    let places = around.places;
    let folder = &places.folder;
    let mut text = String::new();
    let mut part = |title: &str, body: &str| {
        let body = body.trim_end();
        if !body.is_empty() {
            let _ = write!(text, "## {title}\n{body}\n\n");
        }
    };
    part("Computer", &around.system);
    let limits = if around.is_contained {
        "Commands run in a sandbox: the computer can be read, only the session folder, /tmp and the caches of build tools can be written, there is no desktop, and the network works. What a program changes in its own settings is thrown away with the command."
    } else {
        "This system has no sandbox, so commands that are not plain reading may wait for the user."
    };
    part("Session folder", &format!("{}\n{limits}", folder.display()));
    part("Files", &files::tree(folder, 2, MOST_IN_TREE, places));
    if let Some(branch) = git(folder, &["branch", "--show-current"]) {
        let changed = git(folder, &["status", "--short"]).unwrap_or_default();
        let count = changed.lines().count();
        let shown: Vec<&str> = changed.lines().take(30).collect();
        part(
            "Git",
            &format!(
                "On branch {branch}. {count} changed file(s) before you began. They are the user's:\n{}",
                shown.join("\n")
            ),
        );
    }
    let notes: String = around
        .notes
        .iter()
        .map(|(number, note)| format!("{number}. {note}\n"))
        .collect();
    part("Your notes from earlier sessions in this project", &notes);
    for name in ["AGENTS.md", "CLAUDE.md", "GEMINI.md"] {
        let Ok(file) = places.to_read(name) else {
            continue;
        };
        if let Ok(rules) = fs::read_to_string(file) {
            let rules: String = rules.chars().take(LONGEST_INSTRUCTIONS).collect();
            part(&format!("The project's {name}"), &rules);
        }
    }
    part("Skills on this computer", &around.skills);
    part("AI programs, for start_worker", &around.workers);
    part("MCP servers, for mcp_tools", &around.servers);
    let path = shell::search_path(&places.home);
    let (has, not): (Vec<&str>, Vec<&str>) = TOOLS
        .iter()
        .partition(|tool| shell::which(tool, &path).is_some());
    part(
        "Programs",
        &format!(
            "Installed: {}\nNot installed: {}\nShell: {}",
            has.join(", "),
            not.join(", "),
            if cfg!(windows) { "PowerShell" } else { "bash" }
        ),
    );
    if let Ok(zone) = env::var("LANG") {
        part("Language of the system", &zone);
    }
    cut(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;

    #[test]
    fn it_tells_what_is_in_the_folder_and_whose_project_it_is() {
        let scratch = Scratch::new("project");
        let folder = scratch.0.join("app/src");
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(scratch.0.join("app/.git")).unwrap();
        fs::write(folder.join("AGENTS.md"), "Use tabs").unwrap();
        assert_eq!(root(&folder), scratch.0.join("app"));

        let places = Places::new(&scratch.0, folder.clone(), &[]);
        let text = describe(&Around {
            places: &places,
            is_contained: false,
            system: "Linux".into(),
            notes: vec![(3, "Run make test".into())],
            skills: String::new(),
            workers: String::new(),
            servers: String::new(),
        });
        assert!(text.contains("3. Run make test") && text.contains("Use tabs"));
        assert!(text.contains(&folder.display().to_string()));
        assert!(!text.contains("MCP servers"));
    }
}
