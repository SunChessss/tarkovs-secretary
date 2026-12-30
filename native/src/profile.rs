//! Player progress, settings and their storage under %LOCALAPPDATA%\TarkovsSecretary.

use crate::data::{Db, Task};
use crate::party::Mate;
use base64::Engine;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SCHEMA: u32 = 3;
const KEEP_BACKUPS: usize = 20;
const PHOTO_PREFIX: &str = "data:image/jpeg;base64,";

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Custom {
    pub n: String,
    pub max: u64,
    pub id: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Idle,
    Active,
    Done,
    /// Drop the manual override and follow the log again.
    Auto,
}

fn lenient_u32<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    let n = v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(1.0);
    Ok(n.clamp(0.0, 4e9) as u32)
}

fn lenient_counts<'de, D: Deserializer<'de>>(d: D) -> Result<HashMap<String, u64>, D::Error> {
    let raw: HashMap<String, serde_json::Value> = HashMap::deserialize(d)?;
    Ok(raw.into_iter().filter_map(|(k, v)| v.as_f64().map(|n| (k, n.max(0.0) as u64))).collect())
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub v: u32,
    pub done: HashMap<String, bool>,
    pub active: HashMap<String, bool>,
    /// Statuses set by hand; the log does not change them.
    pub manual: HashMap<String, bool>,
    /// Latest log event per task: state and time.
    pub history: HashMap<String, (String, String)>,
    pub pin: HashMap<String, bool>,
    /// Finished objectives, keyed `taskId_index`.
    pub obj: HashMap<String, bool>,
    #[serde(deserialize_with = "lenient_counts")]
    pub counts: HashMap<String, u64>,
    pub notes: HashMap<String, String>,
    pub custom: Vec<Custom>,
    #[serde(deserialize_with = "lenient_u32")]
    pub level: u32,
    /// Game profile id this progress belongs to.
    pub pid: Option<String>,
    /// Another game profile the player chose to ignore.
    pub pid_skip: Option<String>,
    /// Time of the last wipe warning the player has seen.
    pub wipe_seen: Option<String>,
    /// Finished story steps, keyed `chapter_index`.
    pub story: HashMap<String, bool>,
    pub party: Vec<Mate>,
    pub party_name: String,
    /// Code of the relay group the player is in; empty when not in one.
    pub party_group: String,
    /// The player's id in relay groups.
    pub party_member: String,
    /// Pictures from exports of the browser version; moved to files on import.
    #[serde(skip_serializing)]
    pub photos: HashMap<String, Vec<String>>,
}

/// What a log scan changed in the profile.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changes: usize,
    /// Finished quests that were accepted again, which normally means a wipe.
    pub reaccepted: usize,
    pub latest: String,
}

impl Profile {
    pub fn new() -> Profile {
        Profile { v: SCHEMA, level: 1, ..Default::default() }
    }

    pub fn obj_key(id: &str, j: usize) -> String {
        format!("{id}_{j}")
    }

    pub fn is_done(&self, id: &str) -> bool {
        self.done.get(id).copied().unwrap_or(false)
    }

    pub fn is_live(&self, id: &str) -> bool {
        !self.is_done(id) && self.active.get(id).copied().unwrap_or(false)
    }

    pub fn pinned(&self, id: &str) -> bool {
        self.pin.get(id).copied().unwrap_or(false)
    }

    pub fn story_done(&self, id: &str, j: usize) -> bool {
        self.story.get(&Self::obj_key(id, j)).copied().unwrap_or(false)
    }

    pub fn obj_done(&self, id: &str, j: usize) -> bool {
        self.obj.get(&Self::obj_key(id, j)).copied().unwrap_or(false)
    }

    /// Collected amount for a need, never above what is required.
    pub fn amount(&self, key: &str, n: u64) -> u64 {
        self.counts.get(key).copied().unwrap_or(0).min(n)
    }

    pub fn set_state(&mut self, id: &str, state: State) {
        if state == State::Auto {
            self.manual.remove(id);
            let h = self.history.get(id).map(|h| h.0.as_str());
            self.done.insert(id.into(), h == Some("done"));
            self.active.insert(id.into(), h == Some("active"));
            return;
        }
        self.manual.insert(id.into(), true);
        self.done.insert(id.into(), state == State::Done);
        self.active.insert(id.into(), state == State::Active);
    }

    /// Whether a prerequisite with the given accepted statuses is satisfied.
    pub fn met(&self, id: &str, statuses: &[String]) -> bool {
        statuses.iter().any(|s| match s.as_str() {
            "complete" => self.is_done(id),
            "active" => self.is_done(id) || self.is_live(id),
            "failed" => self.history.get(id).is_some_and(|h| h.0 == "failed"),
            _ => false,
        })
    }

    /// Level and direct prerequisites allow taking the task.
    pub fn ready(&self, t: &Task) -> bool {
        t.l <= self.level && t.req.iter().all(|(id, st)| self.met(id, st))
    }

    /// All unfinished tasks that stand before this one, nearest first.
    pub fn blockers(&self, t: &Task, db: &Db) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        let mut queue: Vec<&Task> = vec![t];
        while let Some(cur) = queue.pop() {
            for (id, st) in &cur.req {
                let Some(&i) = db.index.get(id) else { continue };
                if self.met(id, st) || out.contains(&i) {
                    continue;
                }
                out.push(i);
                queue.insert(0, &db.all[i]);
            }
        }
        out
    }

    /// Apply log events that are newer than the ones already seen.
    pub fn apply_log(&mut self, events: &HashMap<String, (String, String)>, db: &Db) -> Applied {
        let mut out = Applied::default();
        let mut ids: Vec<&String> = events.keys().collect();
        ids.sort();
        for id in ids {
            let (state, stamp) = &events[id];
            if !db.index.contains_key(id) || self.history.get(id).is_some_and(|h| h.1 >= *stamp) {
                continue;
            }
            if self.done.contains_key(id) && !self.history.contains_key(id) {
                self.manual.insert(id.clone(), true);
            }
            let again = state == "active" && self.history.get(id).is_some_and(|h| h.0 == "done");
            self.history.insert(id.clone(), (state.clone(), stamp.clone()));
            if *stamp > out.latest {
                out.latest = stamp.clone();
            }
            if !self.manual.get(id).copied().unwrap_or(false) {
                self.done.insert(id.clone(), state == "done");
                self.active.insert(id.clone(), state == "active");
                out.changes += 1;
                out.reaccepted += again as usize;
            }
        }
        out
    }

    /// Add a party member from a pasted code. A code from the same name replaces the earlier one.
    pub fn add_mate(&mut self, mate: Mate) -> Result<(), String> {
        if self.party.iter().any(|m| m.name == mate.name && !m.id.is_empty()) {
            return Err(format!("{} уже в пати через группу и обновляется сам.", mate.name));
        }
        if let Some(old) = self.party.iter_mut().find(|m| m.name == mate.name) {
            *old = mate;
            return Ok(());
        }
        if self.party.len() >= crate::party::MATES_MAX {
            return Err(format!("В пати уже {} напарника. Уберите одного, чтобы добавить нового.", crate::party::MATES_MAX));
        }
        self.party.push(mate);
        Ok(())
    }

    /// Check a profile read from a file and bring it to the current schema.
    pub fn migrate(mut self) -> Result<Profile, String> {
        if self.v > SCHEMA {
            return Err("Копия сделана в более новой версии программы.".into());
        }
        if self.custom.iter().any(|c| c.id.is_empty() || !c.id.chars().all(|ch| ch.is_ascii_alphanumeric())) {
            return Err("Повреждён список своих предметов.".into());
        }
        self.level = self.level.clamp(1, 100);
        self.v = SCHEMA;
        Ok(self)
    }

    pub fn parse(text: &str) -> Result<Profile, String> {
        let value: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| "Файл не является копией профиля: это не JSON.".to_string())?;
        if !value.is_object() || !["done", "notes", "counts"].iter().any(|k| value.get(k).is_some()) {
            return Err("Файл не похож на копию профиля: нет разделов прогресса.".into());
        }
        let p: Profile = serde_json::from_value(value).map_err(|e| format!("Копия повреждена: {e}"))?;
        p.migrate()
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub logs_dir: Option<PathBuf>,
    pub screens_dir: Option<PathBuf>,
    pub profile: u8,
    /// Profile that receives log events.
    pub sync_profile: u8,
    pub auto_open: bool,
    pub setup_done: bool,
    /// Address of a party relay, when one is used.
    pub party_server: String,
    /// Download flea market prices from the network.
    pub prices: bool,
    /// Show the satellite picture instead of the drawn plan where there is one.
    pub satellite: bool,
    /// Check the release branch at start and download new versions.
    pub updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            logs_dir: None,
            screens_dir: None,
            profile: 1,
            sync_profile: 1,
            auto_open: true,
            setup_done: false,
            party_server: String::new(),
            prices: true,
            satellite: false,
            updates: true,
        }
    }
}

/// Files of the application in the user's local data folder.
#[derive(Debug, Clone)]
pub struct Store {
    pub dir: PathBuf,
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)
}

/// Move the data kept under the program's previous name to the new folder, once, leaving nothing behind.
pub fn migrate_old_store() {
    let Some(base) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return };
    let (old_root, dir) = (base.join("RAID"), base.join("TarkovsSecretary"));
    let old = old_root.join("Native");
    if dir.exists() || !old.is_dir() || fs::rename(&old, &dir).is_err() {
        return;
    }
    fs::remove_dir(&old_root).ok();
    fs::rename(dir.join("raid.log"), dir.join("app.log")).ok();
    for entry in fs::read_dir(dir.join("backups")).into_iter().flatten().flatten() {
        if let Some(rest) = entry.file_name().to_str().and_then(|n| n.strip_prefix("raid-")) {
            fs::rename(entry.path(), entry.path().with_file_name(format!("secretary-{rest}"))).ok();
        }
    }
}

impl Store {
    pub fn open() -> Store {
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Store::at(base.join("TarkovsSecretary"))
    }

    pub fn at(dir: PathBuf) -> Store {
        fs::create_dir_all(&dir).ok();
        Store { dir }
    }

    pub fn pack_dir(&self) -> PathBuf {
        self.dir.join("data")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.dir.join("backups")
    }

    fn profile_path(&self, n: u8) -> PathBuf {
        self.dir.join(format!("profile-{n}.json"))
    }

    pub fn settings(&self) -> Settings {
        fs::read_to_string(self.dir.join("settings.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save_settings(&self, s: &Settings) -> std::io::Result<()> {
        write_atomic(&self.dir.join("settings.json"), serde_json::to_string_pretty(s).unwrap().as_bytes())
    }

    /// Load a profile. A damaged file is kept aside and reported, never overwritten silently.
    pub fn load(&self, n: u8) -> (Profile, Option<String>) {
        let path = self.profile_path(n);
        let Ok(text) = fs::read_to_string(&path) else { return (Profile::new(), None) };
        match Profile::parse(&text) {
            Ok(p) => (p, None),
            Err(e) => {
                let aside = self.dir.join(format!("profile-{n}-damaged.json"));
                fs::copy(&path, &aside).ok();
                (Profile::new(), Some(format!("Профиль {n} не прочитан: {e} Файл сохранён как {}.", aside.display())))
            }
        }
    }

    pub fn save(&self, n: u8, p: &Profile) -> std::io::Result<()> {
        write_atomic(&self.profile_path(n), serde_json::to_string(p).unwrap().as_bytes())
    }

    /// Copy the stored profile into the backups folder. Without a tag at most one copy per day is made.
    pub fn backup(&self, n: u8, tag: &str) -> std::io::Result<Option<PathBuf>> {
        let src = self.profile_path(n);
        if !src.is_file() {
            return Ok(None);
        }
        let dir = self.backups_dir();
        fs::create_dir_all(&dir)?;
        let now = chrono::Local::now();
        let name = if tag.is_empty() {
            format!("secretary-{n}-{}.json", now.format("%Y%m%d"))
        } else {
            format!("secretary-{n}-{}-{tag}.json", now.format("%Y%m%d-%H%M%S"))
        };
        let target = dir.join(name);
        if tag.is_empty() && target.is_file() {
            return Ok(None);
        }
        fs::copy(&src, &target)?;
        let prefix = format!("secretary-{n}-");
        let mut old: Vec<PathBuf> = fs::read_dir(&dir)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.starts_with(&prefix)))
            .collect();
        old.sort();
        for p in old.iter().rev().skip(KEEP_BACKUPS) {
            fs::remove_file(p).ok();
        }
        Ok(Some(target))
    }

    pub fn photos_dir(&self, n: u8, task: &str) -> PathBuf {
        self.dir.join("photos").join(n.to_string()).join(task)
    }

    /// The player's own pictures for a task, oldest first.
    pub fn photos(&self, n: u8, task: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(self.photos_dir(n, task))
            .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jpg")).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    pub fn add_photo(&self, n: u8, task: &str, jpeg: &[u8]) -> std::io::Result<PathBuf> {
        let dir = self.photos_dir(n, task);
        fs::create_dir_all(&dir)?;
        let next = self
            .photos(n, task)
            .last()
            .and_then(|p| p.file_stem()?.to_str()?.parse::<u32>().ok())
            .map_or(1, |x| x + 1);
        let path = dir.join(format!("{next:04}.jpg"));
        write_atomic(&path, jpeg)?;
        Ok(path)
    }

    /// Replace a profile with an imported copy, moving embedded pictures into files.
    pub fn import(&self, n: u8, mut p: Profile) -> std::io::Result<Profile> {
        let photos = std::mem::take(&mut p.photos);
        fs::remove_dir_all(self.dir.join("photos").join(n.to_string())).ok();
        for (task, list) in photos {
            if !task.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                continue;
            }
            for uri in list {
                let Some(body) = uri.strip_prefix(PHOTO_PREFIX) else { continue };
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(body) {
                    self.add_photo(n, &task, &bytes)?;
                }
            }
        }
        self.save(n, &p)?;
        Ok(p)
    }

    /// Profile with pictures embedded, in the format of the browser version's export.
    pub fn export(&self, n: u8, p: &Profile) -> String {
        let mut value = serde_json::to_value(p).unwrap();
        let mut photos = serde_json::Map::new();
        if let Ok(dir) = fs::read_dir(self.dir.join("photos").join(n.to_string())) {
            for e in dir.flatten() {
                let task = e.file_name().to_string_lossy().into_owned();
                let list: Vec<serde_json::Value> = self
                    .photos(n, &task)
                    .iter()
                    .filter_map(|f| fs::read(f).ok())
                    .map(|b| format!("{PHOTO_PREFIX}{}", base64::engine::general_purpose::STANDARD.encode(b)).into())
                    .collect();
                if !list.is_empty() {
                    photos.insert(task, list.into());
                }
            }
        }
        value["photos"] = photos.into();
        value.to_string()
    }

    pub fn reset(&self, n: u8) -> std::io::Result<()> {
        fs::remove_dir_all(self.dir.join("photos").join(n.to_string())).ok();
        match fs::remove_file(self.profile_path(n)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Append a line to the diagnostic log, starting over when it grows large.
    pub fn note(&self, text: &str) {
        let path = self.dir.join("app.log");
        if fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
            fs::remove_file(&path).ok();
        }
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
            writeln!(f, "{} {text}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Db {
        Db::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/data")).unwrap()
    }

    fn temp(name: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("raid-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        Store::at(dir)
    }

    fn ev(list: &[(&str, &str, &str)]) -> HashMap<String, (String, String)> {
        list.iter().map(|(id, s, t)| (id.to_string(), (s.to_string(), t.to_string()))).collect()
    }

    #[test]
    fn log_events_and_manual_override() {
        let db = db();
        let (a, b, c) = (db.all[0].id.as_str(), db.all[1].id.as_str(), db.all[2].id.as_str());
        let mut p = Profile::new();
        p.set_state(c, State::Done);
        let first = p.apply_log(&ev(&[(a, "done", "2026-01-01 10:00:00"), (b, "active", "2026-01-01 10:01:00"), (c, "active", "2026-01-01 10:02:00"), ("ffffffffffffffffffffffff", "active", "2026-01-01 10:00:00")]), &db);
        assert_eq!((first.changes, first.reaccepted), (2, 0));
        assert!(p.is_done(a) && p.is_live(b) && p.is_done(c), "the manual status wins");
        assert_eq!(p.apply_log(&ev(&[(a, "done", "2026-01-01 10:00:00")]), &db).changes, 0, "old events are skipped");
        p.set_state(c, State::Auto);
        assert!(p.is_live(c), "back to the log");
        let wipe = p.apply_log(&ev(&[(a, "active", "2026-02-01 10:00:00")]), &db);
        assert_eq!((wipe.changes, wipe.reaccepted), (1, 1));
    }

    #[test]
    fn readiness_and_blockers() {
        let db = db();
        let t = db.quests().iter().find(|t| t.req.len() == 1 && t.req[0].1 == ["complete"] && db.task(&t.req[0].0).unwrap().req.is_empty()).unwrap();
        let mut p = Profile::new();
        p.level = 100;
        assert!(!p.ready(t));
        assert_eq!(p.blockers(t, &db), vec![db.index[&t.req[0].0]]);
        p.set_state(&t.req[0].0, State::Done);
        assert!(p.ready(t) && p.blockers(t, &db).is_empty());
        p.level = 0;
        assert!(t.l == 0 || !p.ready(t));
    }

    #[test]
    fn browser_export_is_imported_with_pictures() {
        let store = temp("import");
        let text = r#"{"done":{"x":true},"pin":{},"obj":{"x_0":true},"counts":{"x_1":3},"notes":{"x":"ключ"},"custom":[{"n":"Болты","max":5,"id":"c1700000000000"}],"level":"17","photos":{"x":["data:image/jpeg;base64,/9j/4AAQ"]},"seedLoaded":true,"active":{},"history":{"x":["done","2026-01-01 10:00:00"]},"manual":{}}"#;
        let p = store.import(2, Profile::parse(text).unwrap()).unwrap();
        assert_eq!((p.level, p.v, p.amount("x_1", 2)), (17, SCHEMA, 2));
        assert_eq!(store.photos(2, "x").len(), 1);
        let (again, err) = store.load(2);
        assert!(err.is_none() && again.is_done("x") && again.notes["x"] == "ключ");
        let exported = store.export(2, &again);
        assert!(exported.contains("data:image/jpeg;base64,/9j/4AAQ"));
        assert!(Profile::parse(&exported).is_ok());
        fs::remove_dir_all(&store.dir).ok();
    }

    #[test]
    fn bad_files_are_explained_and_kept() {
        assert!(Profile::parse("not json").unwrap_err().contains("JSON"));
        assert!(Profile::parse(r#"{"hello":1}"#).unwrap_err().contains("не похож"));
        assert!(Profile::parse(r#"{"done":{},"v":99}"#).unwrap_err().contains("новой версии"));
        assert!(Profile::parse(r#"{"done":[1]}"#).unwrap_err().contains("повреждена"));
        let store = temp("damaged");
        fs::write(store.dir.join("profile-1.json"), "{broken").unwrap();
        let (p, err) = store.load(1);
        assert!(err.is_some() && p == Profile::new());
        assert!(store.dir.join("profile-1-damaged.json").is_file());
        fs::remove_dir_all(&store.dir).ok();
    }

    #[test]
    fn backups_are_daily_and_pruned() {
        let store = temp("backup");
        assert!(store.backup(1, "").unwrap().is_none(), "nothing to copy yet");
        store.save(1, &Profile::new()).unwrap();
        assert!(store.backup(1, "").unwrap().is_some());
        assert!(store.backup(1, "").unwrap().is_none(), "one automatic copy per day");
        for i in 0..KEEP_BACKUPS + 5 {
            fs::write(store.backups_dir().join(format!("secretary-1-2020010{}-{i:03}.json", i % 9)), "{}").unwrap();
        }
        assert!(store.backup(1, "before-reset").unwrap().is_some());
        assert_eq!(fs::read_dir(store.backups_dir()).unwrap().count(), KEEP_BACKUPS);
        fs::remove_dir_all(&store.dir).ok();
    }
}
