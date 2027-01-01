//! Opens an installed program by its name (P026 SCN-15), the way the system's own menu
//! does. The list stays here: the server only learns whether there was one.

use std::path::PathBuf;
use tauri::{AppHandle, Runtime};

const NOT_FOUND: &str = "app_not_found";
const NOT_OPENED: &str = "app_not_opened";
/// The assistant never uses the app that approves for it (SCN-21).
const ITSELF: &str = "agento";

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `vs code` is Visual Studio Code: each word starts one of the name's, or is the first
/// letters of several.
fn is_short_for(asked: &[String], name: &[String]) -> bool {
    let Some((first, rest)) = asked.split_first() else {
        return true;
    };
    (0..name.len()).any(|at| {
        let begins = name[at].starts_with(first.as_str()) && is_short_for(rest, &name[at + 1..]);
        let count = first.chars().count();
        let initials = || {
            name.get(at..at + count).is_some_and(|part| {
                count > 1
                    && part
                        .iter()
                        .zip(first.chars())
                        .all(|(word, letter)| word.starts_with(letter))
            }) && is_short_for(rest, &name[at + count..])
        };
        begins || initials()
    })
}

/// What `open` did. A window that was there needs no time to load.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub enum Opened {
    Front,
    Started,
    /// Nothing: it has these windows, and only the user knows which one is meant.
    Several(Vec<String>),
    /// Nothing: it is not open, and this is its name in the system's menu.
    InMenu(String),
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Asked {
    pub name: String,
    pub file: Option<PathBuf>,
    /// A part of the title of the window that is meant.
    pub window: Option<String>,
    /// Someone watches: don't choose between windows, and leave starting to the menu.
    pub is_watched: bool,
}

/// The one window that is meant. `None` when that is not clear.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn meant(asked: Option<&str>, titles: &[String]) -> Option<usize> {
    if titles.len() == 1 {
        return Some(0);
    }
    let asked = asked?.trim().to_lowercase();
    let only = |fits: &dyn Fn(&str) -> bool| {
        let mut found = (0..titles.len()).filter(|at| fits(&titles[*at].trim().to_lowercase()));
        found.next().filter(|_| found.next().is_none())
    };
    if asked.is_empty() {
        return None;
    }
    only(&|title| title == asked).or_else(|| only(&|title| title.contains(&asked)))
}

/// How well a name fits what was asked for. 0 when it doesn't.
fn fit(asked: &str, name: &str) -> u8 {
    let (asked, name) = (words(asked), words(name));
    let (whole_asked, whole_name) = (asked.concat(), name.concat());
    if whole_asked.is_empty() || whole_name.is_empty() {
        0
    } else if whole_asked == whole_name {
        4
    } else if is_short_for(&asked, &name) {
        3
    } else if whole_asked.chars().count() > 2 && whole_name.contains(&whole_asked) {
        2
    } else {
        // "Firefox browser" for Firefox.
        u8::from(whole_name.chars().count() > 3 && name.iter().all(|word| asked.contains(word)))
    }
}

/// The program that fits best, and of equals the one with the shortest name. Each has its
/// name first, then other names it goes by.
fn find(asked: &str, programs: &[Vec<String>]) -> Option<usize> {
    let best = |names: &[String]| names.iter().map(|name| fit(asked, name)).max().unwrap_or(0);
    programs
        .iter()
        .enumerate()
        .map(|(at, names)| (best(names), names.first().map_or(0, String::len), at))
        .filter(|(fit, ..)| *fit > 0)
        .min_by_key(|(fit, length, _)| (std::cmp::Reverse(*fit), *length))
        .map(|(.., at)| at)
}

fn pick(asked: &str, programs: &[Vec<String>]) -> Result<usize, &'static str> {
    let at = find(asked, programs).ok_or(NOT_FOUND)?;
    if programs[at]
        .iter()
        .any(|name| words(name).concat() == ITSELF)
    {
        return Err("agento_window");
    }
    Ok(at)
}

#[cfg(target_os = "linux")]
pub mod system {
    use super::{meant, pick, Asked, Opened, NOT_OPENED};
    use crate::screen_control::capture;
    use gtk::{gio, glib, prelude::*};

    /// Ours alone, for the web view.
    const NOT_FOR_OTHERS: [&str; 2] = [
        "GST_PLUGIN_FEATURE_RANK",
        "WEBKIT_GST_ALLOW_PLAYBACK_OF_INVISIBLE_VIDEOS",
    ];

    pub fn open(asked: &Asked) -> Result<Opened, &'static str> {
        let programs: Vec<gio::AppInfo> = gio::AppInfo::all()
            .into_iter()
            .filter(|program| program.should_show())
            .collect();
        let names: Vec<Vec<String>> = programs
            .iter()
            .map(|program| {
                let id = program.id().map(|id| id.replace(".desktop", ""));
                let file = program
                    .executable()
                    .and_then(|file| Some(file.file_name()?.to_string_lossy().into_owned()));
                [
                    Some(program.display_name().to_string()),
                    Some(program.name().to_string()),
                    id.as_deref()
                        .and_then(|id| id.rsplit('.').next())
                        .map(str::to_owned),
                    file,
                ]
                .into_iter()
                .flatten()
                .collect()
            })
            .collect();
        let at = pick(&asked.name, &names)?;
        // Many programs answer a second start with a second, empty window.
        if asked.file.is_none() {
            // The last used one comes first.
            let windows = capture::windows_of(&window_names(&programs[at])).unwrap_or_default();
            let titles: Vec<String> = windows.iter().map(|(_, title)| title.clone()).collect();
            let chosen = match meant(asked.window.as_deref(), &titles) {
                None if asked.is_watched && !titles.is_empty() => {
                    return Ok(Opened::Several(titles));
                }
                chosen => chosen.unwrap_or(0),
            };
            if let Some((window, _)) = windows.get(chosen) {
                capture::bring_to_front(*window).ok_or(NOT_OPENED)?;
                return Ok(Opened::Front);
            }
            if asked.is_watched {
                return Ok(Opened::InMenu(programs[at].display_name().to_string()));
            }
        }
        let files: Vec<gio::File> = asked.file.iter().map(gio::File::for_path).collect();
        let context = gio::AppLaunchContext::new();
        for name in NOT_FOR_OTHERS {
            context.unsetenv(name);
        }
        programs[at]
            .launch(&files, Some(&context))
            .map(|()| Opened::Started)
            .map_err(|_| NOT_OPENED)
    }

    /// The names its windows carry: the one it declares, or else what it is called by.
    fn window_names(program: &gio::AppInfo) -> Vec<String> {
        let id = program.id().map(|id| id.replace(".desktop", ""));
        let declared = program
            .id()
            .and_then(|id| {
                let entry = glib::KeyFile::new();
                let path = format!("applications/{id}");
                entry
                    .load_from_data_dirs(path, glib::KeyFileFlags::NONE)
                    .ok()?;
                entry.string("Desktop Entry", "StartupWMClass").ok()
            })
            .map(|class| class.to_string());
        let file = program
            .executable()
            .and_then(|file| Some(file.file_name()?.to_string_lossy().into_owned()))
            // The starters of others: every such program would match.
            .filter(|file| !["env", "sh", "bash", "flatpak", "snap", "ll-cli"].contains(&&**file));
        [declared, id, file].into_iter().flatten().collect()
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{pick, Asked, Opened, NOT_OPENED};
    use std::{fs, path::PathBuf, process::Command};

    pub fn open(asked: &Asked) -> Result<Opened, &'static str> {
        let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
        let folders = [
            "/Applications",
            "/Applications/Utilities",
            "/System/Applications",
            "/System/Applications/Utilities",
        ];
        let programs: Vec<PathBuf> = folders
            .into_iter()
            .map(PathBuf::from)
            .chain(home)
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|kind| kind == "app"))
            .collect();
        let names: Vec<Vec<String>> = programs
            .iter()
            .map(|path| {
                path.file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
                    .into_iter()
                    .collect()
            })
            .collect();
        let done = Command::new("open")
            .arg("-a")
            .arg(&programs[pick(&asked.name, &names)?])
            .args(&asked.file)
            .status();
        done.is_ok_and(|status| status.success())
            .then_some(Opened::Started)
            .ok_or(NOT_OPENED)
    }
}

#[cfg(target_os = "windows")]
mod system {
    use super::{pick, Asked, Opened, NOT_OPENED};
    use serde::Deserialize;
    use std::{os::windows::process::CommandExt, process::Command};

    const NO_WINDOW: u32 = 0x0800_0000;
    /// What the Start menu lists, with the apps of the store. Nothing from the server is in
    /// the command.
    const LIST: &str = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; \
        ConvertTo-Json -Compress @(Get-StartApps | Select-Object Name, AppID)";

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Program {
        name: String,
        #[serde(rename = "AppID")]
        id: String,
    }

    pub fn open(asked: &Asked) -> Result<Opened, &'static str> {
        // The Start menu starts a program with nothing.
        if asked.file.is_some() {
            return Err("file_not_supported");
        }
        let listed = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", LIST])
            .creation_flags(NO_WINDOW)
            .output()
            .map_err(|_| NOT_OPENED)?;
        let programs: Vec<Program> =
            serde_json::from_slice(&listed.stdout).map_err(|_| NOT_OPENED)?;
        let names: Vec<Vec<String>> = programs
            .iter()
            .map(|program| vec![program.name.clone()])
            .collect();
        let program = &programs[pick(&asked.name, &names)?];
        Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{}", program.id))
            .spawn()
            .map(|_| Opened::Started)
            .map_err(|_| NOT_OPENED)
    }
}

/// Nothing was opened when this fails.
pub fn open<R: Runtime>(app: &AppHandle<R>, asked: Asked) -> Result<Opened, &'static str> {
    if !cfg!(target_os = "linux") {
        return system::open(&asked);
    }
    // GTK's own thread.
    let (tell, told) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tell.send(system::open(&asked));
    })
    .map_err(|_| NOT_OPENED)?;
    told.recv().map_err(|_| NOT_OPENED)?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs a desktop with two windows of this program, and brings none to the front.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs a desktop with two windows of a program"]
    fn several_windows_are_given_back() {
        let asked = Asked {
            name: std::env::var("AGENTO_TEST_PROGRAM").unwrap(),
            is_watched: true,
            ..Asked::default()
        };
        let opened = system::open(&asked);
        println!("{opened:?}");
        assert!(matches!(opened, Ok(Opened::Several(titles)) if titles.len() > 1));
    }

    #[test]
    fn one_of_several_windows_is_never_guessed() {
        let titles = ["api - Code", "site - Code", "site - Code (2)"].map(str::to_owned);
        assert_eq!(meant(None, &titles[..1]), Some(0));
        assert_eq!(meant(None, &titles), None);
        assert_eq!(meant(Some(" API "), &titles), Some(0));
        assert_eq!(meant(Some("site - code"), &titles), Some(1));
        assert_eq!(meant(Some("site"), &titles), None);
        assert_eq!(meant(Some("shop"), &titles), None);
        assert_eq!(meant(Some(" "), &titles), None);
        assert_eq!(meant(Some("shop"), &[]), None);
    }

    #[test]
    fn a_program_is_found_by_the_names_people_use() {
        let programs: Vec<Vec<String>> = [
            &["Visual Studio Code - Insiders", "code-insiders"][..],
            &["Visual Studio Code", "VSCode", "code"],
            &["Google Chrome", "google-chrome"],
            &["Firefox", "firefox"],
            &["Barcode Scanner", "barcode"],
            &["Agento", "agento-app"],
        ]
        .iter()
        .map(|names| names.iter().map(|name| (*name).to_owned()).collect())
        .collect();
        let found = |asked| pick(asked, &programs);
        for asked in [
            "Visual Studio Code",
            "VS Code",
            "vscode",
            "code",
            "visual studio",
        ] {
            assert_eq!(found(asked), Ok(1), "{asked}");
        }
        assert_eq!(found("chrome"), Ok(2));
        assert_eq!(found("Firefox Browser"), Ok(3));
        assert_eq!(found("Photoshop"), Err(NOT_FOUND));
        assert_eq!(found("?"), Err(NOT_FOUND));
        assert_eq!(found("agento"), Err("agento_window"));
    }
}
