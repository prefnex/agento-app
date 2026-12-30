//! What this computer is, in short, so the assistant can answer about it (P026 SCN-06).
//! Never its name, its user, or what is on it.

use crate::store;
use serde::Serialize;
use std::{env, fs, path::Path, sync::OnceLock};
use sysinfo::{Disks, System};
use tauri::{AppHandle, Manager, Runtime};

/// Its name in the local database.
const NAME: &str = "device";
/// Where it was before the database. Not encrypted, so it goes.
const OLD_FILE: &str = "device.json";
/// The longest line the server takes.
const LONGEST: usize = 80;
const GB: f64 = 1024.0 * 1024.0 * 1024.0;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    os: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kernel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    arch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    desktop: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_server: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cores: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_gb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disk_gb: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
}

/// Read once in each run of the app.
#[derive(Default)]
pub struct ThisDevice(OnceLock<Device>);

impl ThisDevice {
    /// For the assistant that works on it. Empty until it was read.
    pub fn in_words(&self) -> String {
        let device = self
            .0
            .get()
            .and_then(|each| serde_json::to_value(each).ok());
        let parts = device.as_ref().and_then(|each| each.as_object());
        parts
            .into_iter()
            .flatten()
            .map(|(name, value)| format!("{name}: {}\n", value.to_string().trim_matches('"')))
            .collect()
    }
}

/// One short line, or nothing.
fn line(text: impl AsRef<str>) -> Option<String> {
    let words: Vec<&str> = text
        .as_ref()
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect();
    let short: String = words.join(" ").chars().take(LONGEST).collect();
    let short = short.trim_end();
    (!short.is_empty()).then(|| short.to_owned())
}

fn gb(bytes: u64) -> Option<u64> {
    (bytes > 0).then(|| (bytes as f64 / GB).round() as u64)
}

/// The size of the disk that holds the user's files.
fn disk(home: &Path) -> Option<u64> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|disk| home.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .and_then(|disk| gb(disk.total_space()))
}

fn read(home: Option<&Path>) -> Device {
    let system = System::new().ok().map(|mut system| {
        system.refresh_memory();
        system.refresh_cpu_all();
        system
    });
    let cpus = system.as_ref().map_or(&[][..], System::cpus);
    let on_linux = |name: &str| {
        cfg!(target_os = "linux")
            .then(|| env::var(name).ok())
            .flatten()
            .and_then(line)
    };
    Device {
        os: System::name()
            .ok()
            .and_then(line)
            .unwrap_or_else(|| env::consts::OS.to_owned()),
        version: System::os_version().ok().and_then(line),
        kernel: System::kernel_version().ok().and_then(line),
        arch: line(System::cpu_arch()),
        desktop: on_linux("XDG_CURRENT_DESKTOP"),
        display_server: on_linux("XDG_SESSION_TYPE"),
        cpu: cpus.first().and_then(|cpu| line(cpu.brand())),
        cores: Some(cpus.len()).filter(|cores| *cores > 0),
        memory_gb: system.as_ref().and_then(|system| gb(system.total_memory())),
        disk_gb: home.and_then(disk),
        language: tauri_plugin_os::locale().and_then(line),
    }
}

fn this_device<R: Runtime>(app: &AppHandle<R>) -> Device {
    app.state::<ThisDevice>()
        .0
        .get_or_init(|| {
            let device = read(app.path().home_dir().ok().as_deref());
            if let Ok(folder) = app.path().app_local_data_dir() {
                let _ = fs::remove_file(folder.join(OLD_FILE));
            }
            if let Ok(text) = serde_json::to_string(&device) {
                store::keep(app, NAME, &text);
            }
            device
        })
        .clone()
}

/// When the app starts, without holding its window back.
pub fn learn<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    std::thread::spawn(move || this_device(&app));
}

#[tauri::command(async)]
pub fn read_device<R: Runtime>(app: AppHandle<R>) -> Device {
    this_device(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_this_computer() {
        let device = read(Some(Path::new("/")));
        println!("{device:?}");
        assert!(!device.os.is_empty());
        assert!(device.memory_gb > Some(0));
    }

    #[test]
    fn a_text_is_one_short_line() {
        assert_eq!(
            line(" Intel(R)\n  Core \u{7}"),
            Some("Intel(R) Core".into())
        );
        assert_eq!(line("x".repeat(200)).unwrap().len(), LONGEST);
        assert_eq!(line(" \n"), None);
    }
}
