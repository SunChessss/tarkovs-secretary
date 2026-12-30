//! Game catalogue: quests, hideout, maps and plans loaded from prepared JSON files.

use indexmap::IndexMap;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// World position in the order used by the catalogue: X, Z, Y (height last).
pub type P3 = [f64; 3];

pub const SCHEMA: u32 = 1;

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default, rename_all = "camelCase")]
pub struct Params {
    #[serde(rename = "type")]
    pub kind: String,
    pub count: Option<i64>,
    pub quest_item: Option<String>,
    pub found_in_raid: bool,
    pub items: Vec<String>,
    pub maps: Vec<String>,
    pub marker_item: Option<String>,
    pub using_weapon: Vec<String>,
    pub item: Option<String>,
    pub contains_all: Vec<String>,
    pub exit_name: Option<String>,
    pub level: Option<i64>,
    pub wearing: Vec<Vec<String>>,
    pub not_wearing: Vec<Vec<String>>,
    pub dist: Option<String>,
    pub ll: Option<Vec<serde_json::Value>>,
    pub pay: Option<String>,
    pub task: Option<String>,
    pub skill: Option<String>,
    pub time_from_hour: Option<i64>,
    pub time_until_hour: Option<i64>,
    pub health_effect: Option<serde_json::Value>,
    pub stats: Vec<String>,
}

#[derive(Deserialize)]
struct ObjRaw(String, bool, Vec<(String, P3)>, Params);

#[derive(Deserialize, Debug, Clone)]
#[serde(from = "ObjRaw")]
pub struct Objective {
    pub text: String,
    pub optional: bool,
    /// Map id and position.
    pub points: Vec<(String, P3)>,
    pub p: Params,
}

impl From<ObjRaw> for Objective {
    fn from(r: ObjRaw) -> Self {
        Objective { text: r.0, optional: r.1, points: r.2, p: r.3 }
    }
}

#[derive(Deserialize)]
struct NeedRaw(Vec<String>, u64, Option<bool>, usize);

/// Items to hand in: interchangeable ids, amount, found-in-raid flag and objective index.
#[derive(Deserialize, Debug, Clone)]
#[serde(from = "NeedRaw")]
pub struct Need {
    pub ids: Vec<String>,
    pub n: u64,
    pub fir: bool,
    pub idx: usize,
}

impl From<NeedRaw> for Need {
    fn from(r: NeedRaw) -> Self {
        Need { ids: r.0, n: r.1, fir: r.2.unwrap_or(false), idx: r.3 }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(from = "Vec<String>")]
pub struct Shot {
    pub file: String,
    pub caption: String,
}

impl From<Vec<String>> for Shot {
    fn from(v: Vec<String>) -> Self {
        let mut it = v.into_iter();
        Shot {
            file: it.next().unwrap_or_default(),
            caption: it.next().unwrap_or_default(),
        }
    }
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub n: String,
    pub r: String,
    pub k: String,
    pub l: u32,
    pub m: Vec<String>,
    pub o: Vec<Objective>,
    pub a: Vec<Need>,
    pub x: i64,
    pub kap: bool,
    /// Previous task id and accepted statuses.
    pub req: Vec<(String, Vec<String>)>,
    pub keys: Vec<String>,
    pub reward: Vec<(String, i64)>,
    pub shots: Vec<Shot>,
    pub art: String,
    pub fails: Vec<String>,
    /// Faction that can take the quest: Any, BEAR or USEC.
    pub fac: String,
    /// Extra conditions for taking the quest, such as a trader's loyalty level.
    pub reqs: Vec<String>,
    /// Hideout upgrade rather than a trader quest.
    pub h: bool,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct MapInfo {
    pub n: String,
    pub k: String,
    pub time: i64,
    pub players: String,
    /// Name, faction, position.
    pub ex: Vec<(String, String, P3)>,
    pub spawn: Vec<P3>,
    pub plan: String,
    /// Key item id and lock position.
    pub locks: Vec<(String, P3)>,
    pub loot: HashMap<String, Vec<P3>>,
    /// Loot containers by name.
    #[serde(default)]
    pub boxes: HashMap<String, Vec<P3>>,
}

/// One step of a story chapter; the point is a door (exact) or the middle of a named area.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct StoryStep {
    pub t: String,
    pub h: String,
    pub map: String,
    pub p: Option<P3>,
    pub exact: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Chapter {
    pub id: String,
    pub n: String,
    pub start: String,
    pub note: String,
    pub prev: Vec<String>,
    pub next: Vec<String>,
    pub items: Vec<String>,
    pub steps: Vec<StoryStep>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Extent {
    pub height: [f64; 2],
    #[serde(default)]
    pub bounds: Option<Vec<[[f64; 2]; 2]>>,
}

#[derive(Deserialize)]
struct LayerRaw(String, String, #[serde(default)] Vec<Extent>);

#[derive(Deserialize, Debug, Clone)]
#[serde(from = "LayerRaw")]
pub struct Layer {
    pub name: String,
    pub file: String,
    pub extents: Vec<Extent>,
}

impl From<LayerRaw> for Layer {
    fn from(r: LayerRaw) -> Self {
        Layer { name: r.0, file: r.1, extents: r.2 }
    }
}

#[derive(Deserialize, Debug, Clone)]
pub struct Plan {
    pub bounds: [[f64; 2]; 2],
    pub rot: f64,
    pub layers: Vec<Layer>,
    /// Tile size, scale X, offset X, scale Y, offset Y, zoom level, rotation.
    pub tile: Option<[f64; 7]>,
    pub labels: Vec<([f64; 2], String)>,
    #[serde(default = "eight")]
    pub cols: u32,
    /// Satellite picture that can replace the drawn ground plan.
    #[serde(default)]
    pub sat: Option<Sat>,
}

/// Satellite tiles of a plan: where the whole tile square lies on the plan (fractions: left, top, right, bottom)
/// and which tiles exist for each zoom level, as "x_y".
#[derive(Deserialize, Debug, Clone)]
pub struct Sat {
    pub frame: [f64; 4],
    pub tiles: HashMap<String, Vec<String>>,
}

fn eight() -> u32 {
    8
}

/// Craft flag, place, output count, ingredients (id, amount, tool), unlocking task.
pub type Way = (bool, String, i64, Vec<(String, f64, Option<bool>)>, Option<String>);

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Meta {
    pub schema: u32,
    pub date: String,
    pub tasks: usize,
}

pub struct Db {
    /// Trader quests first, then hideout upgrades.
    pub all: Vec<Task>,
    pub quests: usize,
    pub items: HashMap<String, String>,
    pub traders: IndexMap<String, String>,
    pub maps: IndexMap<String, MapInfo>,
    pub plans: HashMap<String, Plan>,
    pub ways: HashMap<String, Vec<Way>>,
    /// Where an item is found, by item id.
    pub finds: HashMap<String, Finds>,
    /// Story chapters.
    pub story: Vec<Chapter>,
    pub tips: HashMap<String, String>,
    pub meta: Meta,
    pub index: HashMap<String, usize>,
    /// Tasks unlocked by each task.
    pub next: Vec<Vec<usize>>,
    /// True when loaded from a user data pack instead of the bundled snapshot.
    pub pack: bool,
}

/// Where an item is found: number of places per map, then containers and spawn groups of the first map.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Finds {
    pub maps: Vec<(String, u32)>,
    pub top: String,
    pub containers: Vec<(String, u32)>,
    pub spawns: Vec<(String, u32)>,
}

fn read<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<T, String> {
    let path = dir.join(format!("{name}.json"));
    let text = fs::read_to_string(&path).map_err(|e| format!("{name}.json: {e}"))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{name}.json: {e}"))
}

fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) && !s.starts_with('.')
}

impl Db {
    pub fn load(dir: &Path) -> Result<Db, String> {
        let meta: Meta = read(dir, "meta")?;
        if meta.schema != SCHEMA {
            return Err(format!("версия формата {} вместо {SCHEMA}", meta.schema));
        }
        let quests: Vec<Task> = read(dir, "tasks")?;
        let hideout: Vec<Task> = read(dir, "hideout")?;
        let n = quests.len();
        let mut all = quests;
        all.extend(hideout);
        let mut db = Db {
            all,
            quests: n,
            items: read(dir, "items")?,
            traders: read(dir, "traders")?,
            maps: read(dir, "maps")?,
            plans: read(dir, "plans")?,
            ways: read(dir, "ways")?,
            finds: read(dir, "finds").unwrap_or_default(),
            story: read(dir, "story").unwrap_or_default(),
            tips: read(dir, "tips").unwrap_or_default(),
            meta,
            index: HashMap::new(),
            next: Vec::new(),
            pack: false,
        };
        db.link()?;
        Ok(db)
    }

    /// Check references and build lookup tables.
    fn link(&mut self) -> Result<(), String> {
        if self.quests < 50 {
            return Err("слишком мало заданий".into());
        }
        let mut seen = HashSet::new();
        for (i, t) in self.all.iter().enumerate() {
            if !safe_name(&t.id) || !seen.insert(t.id.as_str()) {
                return Err(format!("повторный или неверный ID «{}»", t.id));
            }
            self.index.insert(t.id.clone(), i);
        }
        self.next = vec![Vec::new(); self.all.len()];
        for (i, t) in self.all.iter().enumerate() {
            if (i < self.quests) != !t.h {
                return Err(format!("{}: признак убежища", t.id));
            }
            for (req, _) in &t.req {
                let Some(&p) = self.index.get(req) else {
                    return Err(format!("{}: неизвестный этап {req}", t.id));
                };
                self.next[p].push(i);
            }
            for s in &t.shots {
                if !safe_name(&s.file) {
                    return Err(format!("{}: имя файла {}", t.id, s.file));
                }
            }
            if !t.art.is_empty() && !safe_name(&t.art) {
                return Err(format!("{}: имя файла {}", t.id, t.art));
            }
            for o in &t.o {
                for (mid, _) in &o.points {
                    let ok = self.maps.get(mid).is_some_and(|m| self.plans.contains_key(&m.plan));
                    if !ok {
                        return Err(format!("{}: точка на карте без плана {mid}", t.id));
                    }
                }
            }
        }
        for (key, plan) in &self.plans {
            if plan.layers.is_empty() || plan.layers.iter().any(|l| !safe_name(&l.file)) {
                return Err(format!("план {key}: слои"));
            }
        }
        Ok(())
    }

    /// Load the user pack when it is present and valid, otherwise the bundled snapshot.
    /// Returns the catalogue and a note when the pack was rejected.
    pub fn open(bundled: &Path, pack: &Path) -> Result<(Db, Option<String>), String> {
        let mut note = None;
        if pack.join("meta.json").is_file() {
            match Db::load(pack) {
                Ok(mut db) => {
                    db.pack = true;
                    return Ok((db, None));
                }
                Err(e) => note = Some(format!("Пакет данных отклонён: {e}. Используется встроенная база.")),
            }
        }
        Db::load(bundled).map(|db| (db, note))
    }

    pub fn task(&self, id: &str) -> Option<&Task> {
        self.index.get(id).map(|&i| &self.all[i])
    }

    pub fn quests(&self) -> &[Task] {
        &self.all[..self.quests]
    }

    pub fn hideout(&self) -> &[Task] {
        &self.all[self.quests..]
    }

    pub fn item<'a>(&'a self, id: &'a str) -> std::borrow::Cow<'a, str> {
        match self.items.get(id) {
            Some(n) => n.as_str().into(),
            None => format!("Предмет {id}").into(),
        }
    }

    pub fn trader<'a>(&'a self, id: &str) -> &'a str {
        self.traders.get(id).map(|s| s.as_str()).unwrap_or("")
    }

    /// Distinct map names of a task, or a note that it can be done anywhere.
    pub fn maps_of(&self, t: &Task) -> String {
        let mut names: Vec<String> = Vec::new();
        for id in &t.m {
            if let Some(m) = self.maps.get(id) {
                let n = m.n.replace(" 21+", "");
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
        if names.is_empty() {
            "Любая локация".into()
        } else {
            names.join(", ")
        }
    }
}

/// Find the folder that holds `assets`, starting from the executable.
pub fn find_home() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("TS_HOME") {
        let p = PathBuf::from(dir);
        if p.join("assets").is_dir() {
            return Some(p);
        }
    }
    let exe = std::env::current_exe().ok()?;
    let mut dir = exe.parent();
    while let Some(d) = dir {
        if d.join("assets").join("data").is_dir() {
            return Some(d.to_path_buf());
        }
        dir = d.parent();
    }
    None
}

/// Lower-case text with «ё» folded into «е» for search.
pub fn norm(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_snapshot_loads() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/data");
        let db = Db::load(&dir).expect("snapshot");
        assert!(db.quests > 400 && db.hideout().len() > 20);
        assert!(db.all[..db.quests].iter().all(|t| !t.shots.is_empty()));
        let customs = &db.plans["customs"];
        assert!(customs.layers.iter().any(|l| !l.extents.is_empty()));
        assert!(db.tips.contains_key("operation-aquarius"));
    }
}
