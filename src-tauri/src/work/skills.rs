//! Skills of the user and of the project (T307 CW-40): folders with a `SKILL.md`.

use super::{cut, places::Places, Reply};
use std::{
    collections::HashSet,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
};

const MOST_LISTED: usize = 80;
const LONGEST_DESCRIPTION: usize = 220;
const FOLDERS: &[&str] = &[".agents/skills", ".claude/skills", ".codex/skills"];

struct Skill {
    name: String,
    description: String,
    folder: PathBuf,
    is_project: bool,
}

/// The project's first: it hides one of the user's with the same name.
fn find(places: &Places) -> Vec<Skill> {
    let mut seen = HashSet::new();
    let roots = [(&places.folder, true), (&places.home, false)];
    let mut found = Vec::new();
    for (root, is_project) in roots {
        for folder in FOLDERS {
            let Ok(entries) = fs::read_dir(root.join(folder)) else {
                continue;
            };
            let mut folders: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            folders.sort();
            for folder in folders {
                let Some(skill) = read_head(places, &folder, is_project) else {
                    continue;
                };
                if seen.insert(skill.name.clone()) {
                    found.push(skill);
                }
            }
        }
    }
    found
}

fn text_of(places: &Places, folder: &Path) -> Option<String> {
    // A project can link anywhere.
    let file = places
        .to_read(&folder.join("SKILL.md").to_string_lossy())
        .ok()?;
    fs::read_to_string(file).ok()
}

fn read_head(places: &Places, folder: &Path, is_project: bool) -> Option<Skill> {
    let text = text_of(places, folder)?;
    let head = text
        .strip_prefix("---")
        .and_then(|rest| rest.split_once("\n---"))
        .map_or("", |(head, _)| head);
    let folder_name = folder.file_name()?.to_string_lossy().into_owned();
    Some(Skill {
        name: field(head, "name").unwrap_or(folder_name),
        description: field(head, "description").unwrap_or_default(),
        folder: folder.to_owned(),
        is_project,
    })
}

/// A field of the head, on one line or on the ones under it.
fn field(head: &str, name: &str) -> Option<String> {
    let mut lines = head.lines();
    let first = lines
        .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?
        .trim();
    let is_block = ["", ">", "|", ">-", "|-"].contains(&first);
    let mut words = if is_block { "" } else { first }.to_owned();
    for line in lines.take_while(|line| line.starts_with([' ', '\t'])) {
        words.push(' ');
        words.push_str(line.trim());
    }
    let text = words.trim().trim_matches(['"', '\'']).to_owned();
    (!text.is_empty()).then_some(text)
}

pub fn describe(places: &Places) -> String {
    let skills = find(places);
    let mut text = String::new();
    for skill in skills.iter().take(MOST_LISTED) {
        let about: String = skill
            .description
            .chars()
            .take(LONGEST_DESCRIPTION)
            .collect();
        let whose = if skill.is_project {
            " (this project)"
        } else {
            ""
        };
        let _ = writeln!(text, "- {}{whose}: {about}", skill.name);
    }
    if skills.len() > MOST_LISTED {
        let rest: Vec<&str> = skills[MOST_LISTED..]
            .iter()
            .map(|skill| skill.name.as_str())
            .collect();
        let _ = writeln!(text, "- And: {}", rest.join(", "));
    }
    text
}

pub fn read(places: &Places, name: &str) -> Reply {
    let skills = find(places);
    let skill = skills
        .iter()
        .find(|skill| skill.name.eq_ignore_ascii_case(name.trim()))
        .ok_or("no_such_skill")?;
    let text = text_of(places, &skill.folder).ok_or("not_readable")?;
    let files = super::files::tree(&skill.folder, 3, 60, places);
    Ok(cut(&format!(
        "The skill's folder: {}\nIts files, for read_file or run:\n{files}\n{text}",
        skill.folder.display()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;

    #[test]
    fn the_projects_skills_and_the_users_are_found_and_read() {
        let scratch = Scratch::new("skills");
        let home = &scratch.0;
        let write = |folder: &str, text: &str| {
            fs::create_dir_all(home.join(folder)).unwrap();
            fs::write(home.join(folder).join("SKILL.md"), text).unwrap();
        };
        write(
            ".agents/skills/a",
            "---\nname: tests\ndescription: >-\n  How to\n  test\n---\nBody",
        );
        write(
            ".claude/skills/b",
            "---\ndescription: \"Mine\"\n---\nBody of b",
        );
        write(
            "work/.claude/skills/tests",
            "---\nname: tests\ndescription: Here\n---\nOurs",
        );
        let places = Places::new(home, home.join("work"), &[]);

        let list = describe(&places);
        assert_eq!(list, "- tests (this project): Here\n- b: Mine\n");
        assert!(read(&places, "Tests").unwrap().contains("Ours"));
        assert!(read(&places, "b").unwrap().contains("Body of b"));
        assert!(read(&places, "../b").is_err());
        assert_eq!(
            field("description: >-\n  How to\n  test\nx: y", "description").unwrap(),
            "How to test"
        );
    }
}
