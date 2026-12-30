//! Self-update from the project's release branch.
//!
//! The branch `release` holds one small file, `latest.json`: the version and, for each part of the
//! installation, the address of the release file, its size and SHA-256. The parts are the program
//! itself (`app`) and archives of the folders under `assets` (`core`: data, icons, maps, sat;
//! `photos`). Only the parts that differ from what is installed are downloaded.
//!
//! Everything is staged in `.update` next to the program and checked before anything is replaced.
//! The swap itself happens at the next start (or on "restart now"): whole folders are replaced, so
//! files dropped by the new version disappear, and `.update` and the previous executable are deleted.
//! Nothing is written outside the program's folder.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REPO: &str = "SunChessss/tarkovs-secretary";
const MANIFEST: &str = "https://raw.githubusercontent.com/SunChessss/tarkovs-secretary/release/latest.json";
const DOWNLOADS: &str = "https://github.com/SunChessss/tarkovs-secretary/releases/download/";
const NO_WINDOW: u32 = 0x0800_0000;
const STAGE: &str = ".update";
const APP: &str = "app";

#[derive(Deserialize, Debug, Clone)]
pub struct Part {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: String,
    pub files: BTreeMap<String, Part>,
}

/// What is installed: the version and the hash of each archive the folders came from.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Installed {
    pub version: String,
    #[serde(default)]
    pub parts: BTreeMap<String, String>,
}

/// A staged update waiting for the swap.
#[derive(Serialize, Deserialize, Debug, Default)]
struct Ready {
    installed: Installed,
    app: bool,
    dirs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    Idle,
    Checking,
    Latest,
    Loading { version: String, done: u64, total: u64 },
    Unpacking { version: String },
    Ready { version: String, notes: String },
    Failed(String),
}

pub struct Updater {
    pub state: Arc<Mutex<State>>,
    home: PathBuf,
}

fn numbers(version: &str) -> Vec<u64> {
    version.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// `a` is a later version than `b`.
pub fn newer(a: &str, b: &str) -> bool {
    numbers(a) > numbers(b)
}

/// Parts to download: the program when the version is later, and every archive whose hash changed.
pub fn plan(manifest: &Manifest, installed: &Installed, current: &str) -> Vec<String> {
    if newer(current, &manifest.version) {
        return Vec::new();
    }
    manifest
        .files
        .iter()
        .filter(|(name, part)| {
            if name.as_str() == APP {
                newer(&manifest.version, current)
            } else {
                installed.parts.get(*name) != Some(&part.sha256)
            }
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn installed_file(home: &Path) -> PathBuf {
    home.join("assets").join("installed.json")
}

pub fn installed(home: &Path) -> Option<Installed> {
    serde_json::from_slice(&fs::read(installed_file(home)).ok()?).ok()
}

/// The program is a released copy that sits next to its `assets`, not a developer build.
fn managed(home: &Path) -> bool {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d == home)).unwrap_or(false);
    beside && installed_file(home).is_file()
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn curl(url: &str, to: &Path) -> Command {
    let mut c = Command::new("curl.exe");
    c.args(["--silent", "--show-error", "--fail", "--location", "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60"])
        .args(["--user-agent", "tarkovs-secretary", "--output"])
        .arg(to)
        .arg(url)
        .creation_flags(NO_WINDOW);
    c
}

fn fetch_manifest(stage: &Path) -> Result<Manifest, String> {
    let custom = std::env::var("TS_UPDATE_URL").ok();
    let url = custom.as_deref().unwrap_or(MANIFEST);
    let file = stage.join("latest.json");
    let out = curl(url, &file).args(["--max-time", "30"]).output().map_err(|e| format!("не удалось запустить curl ({e})"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(&file).map_err(|e| e.to_string())?).map_err(|_| "описание выпуска повреждено".to_string())?;
    fs::remove_file(&file).ok();
    let safe = |name: &str| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric());
    for (name, part) in &manifest.files {
        if !safe(name) || (custom.is_none() && !part.url.starts_with(DOWNLOADS)) || part.sha256.len() != 64 {
            return Err("описание выпуска содержит недопустимую запись".into());
        }
    }
    Ok(manifest)
}

/// Unpack a zip with the system's tar and return the names of the top-level folders.
fn unpack(zip: &Path, into: &Path) -> Result<Vec<String>, String> {
    let scratch = into.with_extension("part");
    fs::remove_dir_all(&scratch).ok();
    fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("tar.exe");
    let out = Command::new(tar).arg("-xf").arg(zip).arg("-C").arg(&scratch).creation_flags(NO_WINDOW).output().map_err(|e| format!("не удалось запустить tar ({e})"))?;
    if !out.status.success() {
        return Err(format!("архив не распаковался: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut dirs = Vec::new();
    fs::create_dir_all(into).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(&scratch).map_err(|e| e.to_string())?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !entry.path().is_dir() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("в архиве неожиданное содержимое".into());
        }
        fs::rename(entry.path(), into.join(&name)).map_err(|e| e.to_string())?;
        dirs.push(name);
    }
    fs::remove_dir_all(&scratch).ok();
    Ok(dirs)
}

fn run(home: &Path, state: &Arc<Mutex<State>>, ctx: &egui::Context) -> Result<State, String> {
    let set = |s: State| {
        *state.lock().unwrap() = s;
        ctx.request_repaint();
    };
    let stage = home.join(STAGE);
    if stage.join("ready.json").is_file() {
        // An earlier download is waiting for the restart.
        let ready: Ready = serde_json::from_slice(&fs::read(stage.join("ready.json")).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        return Ok(State::Ready { version: ready.installed.version, notes: String::new() });
    }
    fs::remove_dir_all(&stage).ok();
    fs::create_dir_all(&stage).map_err(|e| format!("нет доступа к папке программы ({e})"))?;
    let manifest = fetch_manifest(&stage)?;
    let have = installed(home).unwrap_or_default();
    let parts = plan(&manifest, &have, env!("CARGO_PKG_VERSION"));
    if parts.is_empty() {
        return Ok(State::Latest);
    }
    let version = manifest.version.clone();
    let total: u64 = parts.iter().map(|p| manifest.files[p].size).sum();
    let mut before = 0u64;
    let mut ready = Ready { installed: Installed { version: version.clone(), parts: have.parts.clone() }, app: false, dirs: Vec::new() };
    for name in &parts {
        let part = &manifest.files[name];
        let file = stage.join(format!("{name}.download"));
        let mut child = curl(&part.url, &file).spawn().map_err(|e| format!("не удалось запустить curl ({e})"))?;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            let done = before + fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            set(State::Loading { version: version.clone(), done: done.min(total), total });
            std::thread::sleep(Duration::from_millis(400));
        };
        if !status.success() {
            return Err("загрузка прервалась".into());
        }
        if sha256(&file).map_err(|e| e.to_string())? != part.sha256.to_lowercase() {
            return Err("загруженный файл не прошёл проверку".into());
        }
        before += part.size;
        if name == APP {
            fs::rename(&file, stage.join("app.exe")).map_err(|e| e.to_string())?;
            ready.app = true;
        } else {
            set(State::Unpacking { version: version.clone() });
            ready.dirs.extend(unpack(&file, &stage.join("new"))?);
            fs::remove_file(&file).ok();
            ready.installed.parts.insert(name.clone(), part.sha256.to_lowercase());
        }
    }
    let text = serde_json::to_vec(&ready).map_err(|e| e.to_string())?;
    fs::write(stage.join("ready.json"), text).map_err(|e| e.to_string())?;
    Ok(State::Ready { version, notes: manifest.notes })
}

impl Updater {
    pub fn new(home: &Path) -> Updater {
        Updater { state: Arc::new(Mutex::new(State::Idle)), home: home.to_path_buf() }
    }

    /// False for a developer build: there is nothing to replace.
    pub fn managed(&self) -> bool {
        managed(&self.home)
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// Check and download in the background. Does nothing while a check is running.
    pub fn start(&self, ctx: &egui::Context) {
        {
            let mut s = self.state.lock().unwrap();
            if matches!(*s, State::Checking | State::Loading { .. } | State::Unpacking { .. } | State::Ready { .. }) || !self.managed() {
                return;
            }
            *s = State::Checking;
        }
        let (home, state, ctx) = (self.home.clone(), self.state.clone(), ctx.clone());
        std::thread::spawn(move || {
            let result = run(&home, &state, &ctx);
            if !matches!(result, Ok(State::Ready { .. })) {
                fs::remove_dir_all(home.join(STAGE)).ok();
            }
            *state.lock().unwrap() = result.unwrap_or_else(State::Failed);
            ctx.request_repaint();
        });
    }
}

/// Swap in a staged update. Returns `Some(true)` when the program file itself was replaced
/// and the caller has to start it again, `Some(false)` when only data changed.
pub fn apply_pending(home: &Path, exe: &Path) -> Option<bool> {
    let stage = home.join(STAGE);
    let ready: Option<Ready> = fs::read(stage.join("ready.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let Some(ready) = ready else {
        fs::remove_dir_all(&stage).ok();
        return None;
    };
    let result = swap(home, exe, &stage, &ready);
    fs::remove_dir_all(&stage).ok();
    result.then_some(ready.app)
}

fn swap(home: &Path, exe: &Path, stage: &Path, ready: &Ready) -> bool {
    let assets = home.join("assets");
    let old = stage.join("old");
    if fs::create_dir_all(&old).is_err() {
        return false;
    }
    let mut moved: Vec<&String> = Vec::new();
    let mut ok = ready.dirs.iter().all(|d| d.chars().all(|c| c.is_ascii_alphanumeric()) && stage.join("new").join(d).is_dir());
    for d in &ready.dirs {
        if !ok {
            break;
        }
        let live = assets.join(d);
        if live.exists() && fs::rename(&live, old.join(d)).is_err() {
            ok = false;
            break;
        }
        moved.push(d);
        ok = fs::rename(stage.join("new").join(d), &live).is_ok();
    }
    let previous = exe.with_extension("exe.old");
    if ok && ready.app {
        fs::remove_file(&previous).ok();
        ok = fs::rename(exe, &previous).is_ok();
        if ok && fs::rename(stage.join("app.exe"), exe).is_err() {
            fs::rename(&previous, exe).ok();
            ok = false;
        }
    }
    if !ok {
        // Put back what was moved; the installation stays as it was.
        for d in moved {
            let live = assets.join(d);
            if old.join(d).exists() {
                fs::remove_dir_all(&live).ok();
                fs::rename(old.join(d), &live).ok();
            }
        }
        return false;
    }
    let text = serde_json::to_vec(&ready.installed).unwrap_or_default();
    fs::write(installed_file(home), text).is_ok()
}

/// Delete the previous program file left by an update. It cannot delete itself while running.
pub fn cleanup(exe: &Path) {
    let previous = exe.with_extension("exe.old");
    for _ in 0..20 {
        if !previous.exists() || fs::remove_file(&previous).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(version: &str) -> Manifest {
        let part = |hash: &str| Part { url: String::new(), sha256: hash.repeat(64), size: 1 };
        Manifest { version: version.into(), notes: String::new(), files: [("app", "a"), ("core", "b"), ("photos", "c")].iter().map(|(n, h)| (n.to_string(), part(h))).collect() }
    }

    #[test]
    fn only_changed_parts_are_downloaded() {
        assert!(newer("5.10.0", "5.9.3") && !newer("5.0.0", "5.0.0") && newer("v6.0", "5.9.9"));
        let mut have = Installed { version: "5.0.0".into(), parts: [("core", "b"), ("photos", "c")].iter().map(|(n, h)| (n.to_string(), h.repeat(64))).collect() };
        assert!(plan(&manifest("5.0.0"), &have, "5.0.0").is_empty());
        assert_eq!(plan(&manifest("5.1.0"), &have, "5.0.0"), ["app"]);
        have.parts.insert("core".into(), "x".repeat(64));
        assert_eq!(plan(&manifest("5.0.0"), &have, "5.0.0"), ["core"], "a data-only release");
        assert!(plan(&manifest("4.9.0"), &have, "5.0.0").is_empty(), "never go back");
    }

    #[test]
    fn swap_replaces_folders_and_leaves_no_trash() {
        let home = std::env::temp_dir().join(format!("ts-update-{}", std::process::id()));
        fs::remove_dir_all(&home).ok();
        let stage = home.join(STAGE);
        fs::create_dir_all(home.join("assets/data")).unwrap();
        fs::create_dir_all(home.join("assets/photos")).unwrap();
        fs::create_dir_all(stage.join("new/data")).unwrap();
        fs::write(home.join("assets/data/gone.json"), "old").unwrap();
        fs::write(home.join("assets/photos/keep.webp"), "photo").unwrap();
        fs::write(stage.join("new/data/tasks.json"), "new").unwrap();
        fs::write(stage.join("app.exe"), "new program").unwrap();
        let exe = home.join("App.exe");
        fs::write(&exe, "old program").unwrap();
        let ready = Ready { installed: Installed { version: "9.0.0".into(), parts: BTreeMap::new() }, app: true, dirs: vec!["data".into()] };
        fs::write(stage.join("ready.json"), serde_json::to_vec(&ready).unwrap()).unwrap();

        assert_eq!(apply_pending(&home, &exe), Some(true));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new program");
        assert_eq!(fs::read_to_string(home.join("assets/data/tasks.json")).unwrap(), "new");
        assert!(!home.join("assets/data/gone.json").exists(), "files dropped by the new version disappear");
        assert!(home.join("assets/photos/keep.webp").is_file(), "untouched parts stay");
        assert_eq!(installed(&home).unwrap().version, "9.0.0");
        cleanup(&exe);
        let mut left: Vec<String> = fs::read_dir(&home).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["App.exe", "assets"], "no staging folder and no old program remain");
        assert_eq!(apply_pending(&home, &exe), None);
        fs::remove_dir_all(&home).ok();
    }
}
