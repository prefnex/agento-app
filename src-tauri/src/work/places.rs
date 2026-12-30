//! Where a work session may write, and what nobody may read through it (P027 WRK-20,
//! WRK-22, T307 CW-12).

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

type Result<T> = std::result::Result<T, &'static str>;

/// Sign-ins, keys and browser data, from the home folder.
const SECRETS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".azure",
    ".kube",
    ".docker/config.json",
    ".netrc",
    ".npmrc",
    ".pypirc",
    ".git-credentials",
    ".vault-token",
    ".pgpass",
    ".my.cnf",
    ".password-store",
    ".cargo/credentials.toml",
    ".cargo/credentials",
    ".bash_history",
    ".zsh_history",
    ".local/share/fish/fish_history",
    ".mozilla",
    ".thunderbird",
    ".config/gh",
    ".config/gcloud",
    ".config/rclone",
    ".config/op",
    ".config/google-chrome",
    ".config/chromium",
    ".config/BraveSoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    ".config/Claude",
    ".config/Slack",
    ".config/discord",
    ".config/Signal",
    ".config/Code/User/globalStorage",
    ".config/Cursor/User/globalStorage",
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".local/share/TelegramDesktop",
    ".claude.json",
    ".claude/.credentials.json",
    ".codex/auth.json",
    ".codex/config.toml",
    ".gemini",
    ".antigravity",
    ".local/share/opencode/auth.json",
    ".config/github-copilot",
    ".copilot",
    "Library/Keychains",
    "Library/Cookies",
    "Library/Application Support/Google",
    "Library/Application Support/Firefox",
    "Library/Application Support/BraveSoftware",
    "AppData/Local/Google",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Local/BraveSoftware",
    "AppData/Roaming/Mozilla",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Protect",
];

/// Folders of the system, where no project is.
const SYSTEM: &[&str] = &[
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/lib",
    "/lib64",
    "/opt",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/sys",
    "/usr",
    "/var",
    "/System",
    "/Library",
    "/Applications",
    "/private/etc",
];

#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    /// The session's folder. Everything it writes is in it.
    pub folder: PathBuf,
    secrets: Vec<PathBuf>,
}

impl Places {
    /// `own` is where the app keeps its data.
    pub fn new(home: &Path, folder: PathBuf, own: &[PathBuf]) -> Self {
        let home = plain(home);
        let secrets = SECRETS
            .iter()
            .map(|secret| home.join(secret))
            .chain(own.iter().map(|path| plain(path)))
            .collect();
        Self {
            home,
            folder,
            secrets,
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn secrets(&self) -> &[PathBuf] {
        &self.secrets
    }

    /// The path a model means: from `~`, from the session's folder, or absolute.
    pub fn meant_by(&self, text: &str) -> PathBuf {
        expand(text, &self.home).unwrap_or_else(|| self.folder.join(text))
    }

    /// An existing path that may be read.
    pub fn to_read(&self, text: &str) -> Result<PathBuf> {
        let path = fs::canonicalize(self.meant_by(text)).map_err(|_| "not_found")?;
        let path = plain(&path);
        if self.is_secret(&path) {
            Err("holds_secrets")
        } else {
            Ok(path)
        }
    }

    pub fn is_secret(&self, path: &Path) -> bool {
        self.secrets.iter().any(|secret| path.starts_with(secret)) || has_secret_name(path)
    }

    /// Where a file may be written, whether it exists or not. Links are followed first, so
    /// one can't lead out of the folder.
    pub fn to_write(&self, text: &str) -> Result<PathBuf> {
        let asked = self.meant_by(text);
        let mut there = asked.as_path();
        let mut missing = Vec::new();
        let real = loop {
            match fs::canonicalize(there) {
                Ok(real) => break plain(&real),
                // A link to nothing: what it points at would be created.
                Err(_) if there.is_symlink() => return Err("outside_the_folder"),
                Err(_) => {}
            }
            match there.components().next_back() {
                Some(Component::Normal(name)) => missing.push(name.to_owned()),
                _ => return Err("outside_the_folder"),
            }
            there = there.parent().ok_or("outside_the_folder")?;
        };
        let path = missing
            .iter()
            .rev()
            .fold(real, |path, name| path.join(name));
        if !path.starts_with(&self.folder) || path == self.folder {
            return Err("outside_the_folder");
        }
        // Git runs what is in there by itself, later and outside.
        let inside = path.strip_prefix(&self.folder).unwrap_or(&path);
        if inside.components().any(|part| part.as_os_str() == ".git") {
            return Err("use_git_commands_for_that");
        }
        Ok(path)
    }

    /// A folder to run something in.
    pub fn to_run_in(&self, text: Option<&str>) -> Result<PathBuf> {
        let Some(text) = text else {
            return Ok(self.folder.clone());
        };
        let path = self.to_read(text)?;
        if path.is_dir() {
            Ok(path)
        } else {
            Err("not_a_folder")
        }
    }
}

fn expand(text: &str, home: &Path) -> Option<PathBuf> {
    if text == "~" {
        return Some(home.to_owned());
    }
    if let Some(rest) = text.strip_prefix("~/").or_else(|| text.strip_prefix("~\\")) {
        return Some(home.join(rest));
    }
    let path = PathBuf::from(text);
    path.is_absolute().then_some(path)
}

/// Windows answers with `\\?\C:\…`, which most programs don't take.
pub fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(short) if !short.starts_with("UNC\\") => PathBuf::from(short),
        _ => path.to_owned(),
    }
}

/// Files that hold keys wherever they are. Their examples don't.
fn has_secret_name(path: &Path) -> bool {
    let Some(name) = path
        .file_name()
        .map(|name| name.to_string_lossy().to_lowercase())
    else {
        return false;
    };
    let is_example = [".example", ".sample", ".template", ".dist"]
        .iter()
        .any(|end| name.ends_with(end));
    is_env(&name) && !is_example
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name.starts_with("id_ecdsa")
        || [".pem", ".key", ".p12", ".pfx", ".kdbx", ".keystore", ".jks"]
            .iter()
            .any(|end| name.ends_with(end))
}

fn is_env(name: &str) -> bool {
    name == ".env" || name.starts_with(".env.")
}

pub fn is_env_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| is_env(&name.to_string_lossy().to_lowercase()))
}

/// The session's folder, made when it is missing. Never one whose write access would be
/// access to the whole computer.
pub fn open_folder(
    asked: Option<&str>,
    home: &Path,
    documents: &Path,
    name: &str,
) -> Result<PathBuf> {
    const REFUSED: &str = "folder_not_allowed";
    let home = plain(&fs::canonicalize(home).map_err(|_| REFUSED)?);
    let folder = match asked.map(str::trim).filter(|text| !text.is_empty()) {
        Some(text) => expand(text, &home).unwrap_or_else(|| home.join(text)),
        None => documents.join("Agento").join(name),
    };
    if folder.components().any(|part| part == Component::ParentDir) || !is_fit(&folder, &home) {
        return Err(REFUSED);
    }
    fs::create_dir_all(&folder).map_err(|_| REFUSED)?;
    // A link may lead somewhere else than its name says.
    let real = plain(&fs::canonicalize(&folder).map_err(|_| REFUSED)?);
    if is_fit(&real, &home) {
        Ok(real)
    } else {
        Err(REFUSED)
    }
}

fn is_fit(folder: &Path, home: &Path) -> bool {
    // The home folder itself, and what holds it.
    if home.starts_with(folder) || folder.parent().is_none() {
        return false;
    }
    if let Ok(inside) = folder.strip_prefix(home) {
        let first = inside.components().next();
        return first.is_some_and(|part| {
            let name = part.as_os_str().to_string_lossy();
            !name.starts_with('.') && name != "Library" && name != "AppData"
        });
    }
    if cfg!(windows) {
        let text = folder.to_string_lossy().to_lowercase();
        return !(text.contains(":\\windows") || text.contains(":\\program"));
    }
    !SYSTEM.iter().any(|system| folder.starts_with(system))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::testing::Scratch;

    #[test]
    fn it_writes_only_in_the_folder() {
        let scratch = Scratch::new("places");
        let home = &scratch.0;
        fs::create_dir_all(home.join("work/.git")).unwrap();
        fs::create_dir_all(home.join("other")).unwrap();
        let places = Places::new(home, home.join("work"), &[]);

        assert_eq!(places.to_write("a/b.txt"), Ok(home.join("work/a/b.txt")));
        assert_eq!(places.to_write("~/work/c"), Ok(home.join("work/c")));
        for outside in ["../other/x", "/etc/x", "~/x", "a/../../x", "."] {
            assert!(places.to_write(outside).is_err(), "{outside}");
        }
        assert!(places.to_write(".git/hooks/pre-commit").is_err());

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(home.join("other"), home.join("work/way-out")).unwrap();
            symlink(home.join("other/new"), home.join("work/to-nothing")).unwrap();
            assert_eq!(places.to_write("way-out/x"), Err("outside_the_folder"));
            assert_eq!(places.to_write("to-nothing"), Err("outside_the_folder"));
        }
    }

    #[test]
    fn sign_ins_and_keys_are_never_read() {
        let scratch = Scratch::new("secrets");
        let home = &scratch.0;
        for (folder, file) in [
            (".ssh", "config"),
            (".claude", ".credentials.json"),
            (".claude/skills/a", "SKILL.md"),
            ("work", ".env"),
            ("work", ".env.example"),
            ("own", "agento.db"),
        ] {
            fs::create_dir_all(home.join(folder)).unwrap();
            fs::write(home.join(folder).join(file), "x").unwrap();
        }
        let places = Places::new(home, home.join("work"), &[home.join("own")]);
        let refused = Err("holds_secrets");
        assert_eq!(places.to_read("~/.ssh/config"), refused);
        assert_eq!(places.to_read("~/.claude/.credentials.json"), refused);
        assert_eq!(places.to_read(".env"), refused);
        assert_eq!(places.to_read("../own/agento.db"), refused);
        assert!(places.to_read(".env.example").is_ok());
        assert!(places.to_read("~/.claude/skills/a/SKILL.md").is_ok());

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(home.join(".ssh/config"), home.join("work/notes")).unwrap();
            assert_eq!(places.to_read("notes"), refused);
        }
    }

    #[test]
    fn a_session_never_gets_the_whole_home_or_the_system() {
        let scratch = Scratch::new("folder");
        let home = &scratch.0;
        let open = |asked: Option<&str>| open_folder(asked, home, &home.join("Documents"), "new");
        assert_eq!(open(None), Ok(home.join("Documents/Agento/new")));
        assert_eq!(open(Some("~/code/app")), Ok(home.join("code/app")));
        for refused in [
            "~",
            "/",
            "/etc",
            "~/.config/x",
            "~/code/../..",
            "/usr/local/x",
        ] {
            assert!(open(Some(refused)).is_err(), "{refused}");
        }
    }
}
