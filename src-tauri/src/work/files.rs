//! Files of a work session: looking, reading, writing (T307 CW-10).

use super::{
    cut,
    places::{is_env_file, Places},
    Reply,
};
use ignore::WalkBuilder;
use regex::RegexBuilder;
use std::{
    collections::HashSet,
    fmt::Write as _,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MOST_ENTRIES: usize = 400;
const MOST_MATCHES: usize = 150;
const LONGEST_LINE: usize = 400;
const LONGEST_SEARCH: Duration = Duration::from_secs(25);
/// A bigger file is data, not something to read.
const BIGGEST_READ: u64 = 20 * 1024 * 1024;
const BIGGEST_SEARCHED: u64 = 4 * 1024 * 1024;
/// What tools make by themselves.
const MADE: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".cache",
    ".turbo",
];

fn walk(root: &Path, depth: Option<usize>, places: &Places) -> ignore::Walk {
    let places = places.clone();
    WalkBuilder::new(root)
        .hidden(false)
        .require_git(false)
        .max_depth(depth)
        .filter_entry(move |entry| {
            let is_made = entry
                .file_name()
                .to_str()
                .is_some_and(|name| MADE.contains(&name));
            (entry.depth() == 0 || !is_made)
                && (is_env_file(entry.path()) || !places.is_secret(entry.path()))
        })
        .build()
}

fn shown(path: &Path, root: &Path) -> String {
    let short = path.strip_prefix(root).unwrap_or(path);
    short.to_string_lossy().replace('\\', "/")
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{} KB", bytes / 1024),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}

pub fn tree(root: &Path, depth: usize, most: usize, places: &Places) -> String {
    let mut text = String::new();
    let mut count = 0;
    let mut entries: Vec<_> = walk(root, Some(depth), places)
        .flatten()
        .filter(|entry| entry.depth() > 0)
        .take(most + 1)
        .collect();
    entries.sort_by(|a, b| a.path().cmp(b.path()));
    for entry in &entries {
        if count == most {
            text.push_str("[more is not shown: list a folder inside, or search]\n");
            break;
        }
        count += 1;
        let name = shown(entry.path(), root);
        let _ = if entry.file_type().is_some_and(|kind| kind.is_dir()) {
            writeln!(text, "{name}/")
        } else {
            let bytes = entry.metadata().map_or(0, |data| data.len());
            writeln!(text, "{name} ({})", size(bytes))
        };
    }
    if count == 0 {
        text.push_str("[empty]\n");
    }
    text
}

pub fn list(places: &Places, path: &str, depth: usize) -> Reply {
    let root = places.to_read(path)?;
    if !root.is_dir() {
        return Err("not_a_folder".into());
    }
    let tree = tree(&root, depth, MOST_ENTRIES, places);
    Ok(format!("{}\n{tree}", root.display()))
}

pub fn search(places: &Places, path: &str, query: &str, in_names: bool) -> Reply {
    let root = places.to_read(path)?;
    let start = Instant::now();
    let mut text = String::new();
    let mut found = 0;
    let mut is_whole = true;
    let pattern = RegexBuilder::new(query)
        .case_insensitive(in_names || !query.chars().any(char::is_uppercase))
        .build();
    let pattern = match pattern {
        Ok(pattern) => pattern,
        // What looks like an expression and is none is meant as it is.
        Err(_) => RegexBuilder::new(&regex::escape(query))
            .case_insensitive(true)
            .build()
            .map_err(|_| "bad_query")?,
    };
    'files: for entry in walk(&root, None, places).flatten() {
        if start.elapsed() > LONGEST_SEARCH {
            is_whole = false;
            break;
        }
        let name = shown(entry.path(), &root);
        if in_names {
            if pattern.is_match(&name) {
                let _ = writeln!(text, "{}", entry.path().display());
                found += 1;
            }
        } else {
            let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
            let is_small = entry
                .metadata()
                .is_ok_and(|data| data.len() <= BIGGEST_SEARCHED);
            if !is_file || !is_small || places.is_secret(entry.path()) {
                continue;
            }
            let Ok(file) = fs::File::open(entry.path()) else {
                continue;
            };
            for (number, line) in BufReader::new(file).lines().enumerate() {
                // Not text.
                let Ok(line) = line else { break };
                if pattern.is_match(&line) {
                    let line: String = line.trim().chars().take(LONGEST_LINE).collect();
                    let _ = writeln!(text, "{name}:{}: {line}", number + 1);
                    found += 1;
                }
                if found >= MOST_MATCHES {
                    break 'files;
                }
            }
        }
        if found >= MOST_MATCHES {
            break;
        }
    }
    if found >= MOST_MATCHES {
        text.push_str("[more is not shown: search for something narrower]\n");
    } else if !is_whole {
        text.push_str("[the search took too long and is not complete: choose a smaller folder]\n");
    } else if found == 0 {
        text.push_str("[nothing found]\n");
    }
    Ok(format!("In {}\n{text}", root.display()))
}

pub fn read(
    places: &Places,
    seen: &mut HashSet<PathBuf>,
    path: &str,
    from: usize,
    lines: usize,
) -> Reply {
    let asked = places.meant_by(path);
    if is_env_file(&asked) && places.to_read(path) == Err("holds_secrets") {
        return names_of_env(&asked);
    }
    let path = places.to_read(path)?;
    let data = fs::metadata(&path).map_err(|_| "not_found")?;
    if data.is_dir() {
        return Err("it_is_a_folder".into());
    }
    if data.len() > BIGGEST_READ {
        return Err("too_big_to_read".into());
    }
    let is_pdf = path
        .extension()
        .is_some_and(|end| end.eq_ignore_ascii_case("pdf"));
    let text = if is_pdf {
        pdf_text(&path)?
    } else {
        let bytes = fs::read(&path).map_err(|_| "not_readable")?;
        if bytes.iter().take(8000).any(|byte| *byte == 0) {
            return Err("not_a_text_file".into());
        }
        seen.insert(path.clone());
        String::from_utf8_lossy(&bytes).into_owned()
    };
    let all = text.lines().count();
    let mut shown = String::new();
    for (index, line) in text.lines().enumerate().skip(from.max(1) - 1).take(lines) {
        let _ = writeln!(shown, "{:>5}\t{line}", index + 1);
    }
    Ok(format!(
        "{} ({all} lines, {})\n{}",
        path.display(),
        size(data.len()),
        cut(&shown)
    ))
}

/// Which settings there are, and never their values.
fn names_of_env(path: &Path) -> Reply {
    let text = fs::read_to_string(path).map_err(|_| "not_found")?;
    let names: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .filter_map(|line| line.split_once('='))
        .map(|(name, _)| name.trim().trim_start_matches("export ").trim())
        .collect();
    Ok(format!(
        "{} holds secrets, so only the names are shown:\n{}",
        path.display(),
        names.join("\n")
    ))
}

fn pdf_text(path: &Path) -> Result<String, &'static str> {
    let mut reader = Command::new("pdftotext")
        .args(["-layout", "-enc", "UTF-8"])
        .arg(path)
        .arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "pdftotext_is_not_installed")?;
    let mut bytes = Vec::new();
    if let Some(out) = reader.stdout.take() {
        let _ = out.take(BIGGEST_READ).read_to_end(&mut bytes);
    }
    let _ = reader.wait();
    let text = String::from_utf8_lossy(&bytes).replace('\u{c}', "\n--- next page ---\n");
    if text.chars().any(char::is_alphanumeric) {
        Ok(text)
    } else {
        Err("this_pdf_has_no_text")
    }
}

pub fn write(places: &Places, seen: &mut HashSet<PathBuf>, path: &str, content: &str) -> Reply {
    let path = places.to_write(path)?;
    let is_new = !path.exists();
    if path.is_dir() {
        return Err("it_is_a_folder".into());
    }
    // Something may be in it that the model does not know of.
    if !is_new && !seen.contains(&path) {
        return Err("it_exists_read_it_first".into());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|_| "not_writable")?;
    }
    fs::write(&path, content).map_err(|_| "not_writable")?;
    seen.insert(path.clone());
    Ok(format!(
        "{} {} ({} lines)",
        if is_new { "Created" } else { "Replaced" },
        path.display(),
        content.lines().count()
    ))
}

pub fn edit(
    places: &Places,
    seen: &mut HashSet<PathBuf>,
    path: &str,
    find: &str,
    replace: &str,
    all: bool,
) -> Reply {
    let path = places.to_write(path)?;
    let text = fs::read_to_string(&path).map_err(|_| "not_found")?;
    // A model writes `\n`, whatever the file has.
    let has_returns = text.contains("\r\n");
    let fitted = |part: &str| {
        if has_returns {
            part.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            part.to_owned()
        }
    };
    let (find, replace) = (fitted(find), fitted(replace));
    let count = text.matches(&find).count();
    match count {
        0 => return Err("the_text_is_not_there_read_the_file_again".into()),
        1 => {}
        _ if all => {}
        _ => {
            return Err(format!(
                "the_text_is_there_more_than_once: {count} times. Give more of what is around it, or set all."
            )
            .into())
        }
    }
    let line = text[..text.find(&find).unwrap_or(0)].lines().count().max(1);
    fs::write(&path, text.replace(&find, &replace)).map_err(|_| "not_writable")?;
    seen.insert(path.clone());
    Ok(format!(
        "Changed {} ({count} place(s), from line {line})",
        path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;

    #[test]
    fn it_finds_reads_writes_and_edits() {
        let scratch = Scratch::new("files");
        let home = &scratch.0;
        let folder = home.join("work");
        fs::create_dir_all(folder.join("node_modules/x")).unwrap();
        fs::write(folder.join("node_modules/x/a.js"), "needle").unwrap();
        fs::write(folder.join(".env"), "API_KEY=needle-secret\n").unwrap();
        let places = Places::new(home, folder.clone(), &[]);
        let seen = &mut HashSet::new();

        write(&places, seen, "src/a.txt", "one\nneedle\nthree\n").unwrap();
        assert!(list(&places, ".", 3).unwrap().contains("src/a.txt"));
        let found = search(&places, ".", "need.e", false).unwrap();
        assert!(found.contains("src/a.txt:2: needle"));
        assert!(!found.contains("secret") && !found.contains("node_modules"));
        assert!(search(&places, "~", "A.TXT", true)
            .unwrap()
            .contains("a.txt"));

        assert!(read(&places, seen, "src/a.txt", 2, 1)
            .unwrap()
            .ends_with("    2\tneedle\n"));
        let env = read(&places, seen, ".env", 1, 9).unwrap();
        assert!(env.contains("API_KEY") && !env.contains("needle-secret"));

        assert!(edit(&places, seen, "src/a.txt", "e", "E", false).is_err());
        edit(&places, seen, "src/a.txt", "needle", "found", false).unwrap();
        assert_eq!(
            fs::read_to_string(folder.join("src/a.txt")).unwrap(),
            "one\nfound\nthree\n"
        );

        // Something the session did not see is not written over.
        fs::write(folder.join("theirs.txt"), "mine").unwrap();
        assert!(write(&places, seen, "theirs.txt", "x").is_err());
        assert!(write(&places, seen, "../theirs.txt", "x").is_err());
    }
}
