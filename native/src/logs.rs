//! Quest events from the game's local logs. Read-only; nothing is sent anywhere.

use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const STAMP: &str = r"(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)";

static MODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?m)^{STAMP}.*?Session mode: (\w+)")).unwrap());
static PROFILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?m)^{STAMP}[^\n]*?SelectedProfile\w* ProfileId:([a-f0-9]{{24}})")).unwrap());
static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?m)^{STAMP}[^\n]*")).unwrap());
static MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""templateId":\s*"([a-f0-9]{24}) (description|successMessageText|failMessageText)"#).unwrap()
});

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub id: String,
    /// `active`, `done` or `failed`.
    pub state: &'static str,
    pub time: String,
    /// Game profile id, empty when the session did not log one.
    pub pid: String,
}

/// One raid as seen in the application log.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RaidRec {
    pub time: String,
    pub loc: String,
    pub regular: bool,
    pub group: bool,
    /// Seconds spent in matching, when logged.
    pub matching: Option<f32>,
    /// Seconds from the start of the raid to the return to the menu.
    pub secs: Option<u32>,
}

static LOC: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"profileStatus:.*?Location: (\w+)").unwrap());
static MATCHED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"MatchingCompleted:([\d.]+)").unwrap());

fn seconds_between(a: &str, b: &str) -> Option<u32> {
    let parse = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M:%S").ok();
    u32::try_from((parse(b)? - parse(a)?).num_seconds()).ok()
}

/// Raids of one session: where, when, how long.
pub fn parse_raids(app: &str, mode_at: impl Fn(&str) -> bool) -> Vec<RaidRec> {
    let mut out: Vec<RaidRec> = Vec::new();
    let mut next = RaidRec::default();
    let mut open = false;
    let mut last = "";
    for line in app.lines() {
        let Some(time) = line.get(..19).filter(|t| t.as_bytes().get(4) == Some(&b'-') && line.as_bytes().get(19) == Some(&b'.')) else { continue };
        last = time;
        if let Some(c) = LOC.captures(line) {
            // Matching lines can come before or after this one, so only the location is set here.
            next.loc = c[1].to_string();
        } else if let Some(at) = line.find("Matching with group id:") {
            next.group = line[at + 23..].trim().chars().next().is_some_and(|c| c.is_ascii_digit() && c != '0');
        } else if let Some(c) = MATCHED.captures(line) {
            next.matching = c[1].parse().ok();
        } else if line.contains("|GameStarted:") && !next.loc.is_empty() {
            let mut raid = std::mem::take(&mut next);
            raid.time = time.to_string();
            raid.regular = mode_at(time);
            out.push(raid);
            open = true;
        } else if open && line.contains("SelectedProfile") {
            open = false;
            let raid = out.last_mut().unwrap();
            raid.secs = seconds_between(&raid.time, time).filter(|s| *s < 4 * 3600);
        }
    }
    if open {
        // The game was closed from the raid; the last line of the log ends it.
        let raid = out.last_mut().unwrap();
        raid.secs = seconds_between(&raid.time, last).filter(|s| *s < 4 * 3600);
    }
    out
}

#[derive(Debug, Clone, Default)]
pub struct Session {
    pub raids: Vec<RaidRec>,
    /// Seconds between the first and the last line of the application log.
    pub span: u32,
    pub has_modes: bool,
    pub events: Vec<Event>,
    /// Game profiles seen in the regular mode, with the time of the record.
    pub pids: Vec<(String, String)>,
}

/// Parse one game session from the text of its application and push-notification logs.
pub fn parse_session(app: &str, push: &str) -> Session {
    let mut modes: Vec<(&str, &str)> =
        MODE.captures_iter(app).map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str())).collect();
    modes.sort_by(|a, b| a.0.cmp(b.0));
    if modes.is_empty() {
        return Session::default();
    }
    let hits: Vec<(&str, &str)> =
        PROFILE.captures_iter(app).map(|c| (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str())).collect();
    let mode_at = |time: &str| modes.iter().rev().find(|m| m.0 <= time).map(|m| m.1);
    let mut out = Session { has_modes: true, ..Default::default() };
    for (time, pid) in &hits {
        if mode_at(time).unwrap_or(modes[0].1) == "Regular" {
            out.pids.push((pid.to_string(), time.to_string()));
        }
    }
    out.raids = parse_raids(app, |t| mode_at(t).unwrap_or(modes[0].1) == "Regular");
    let stamps = || app.lines().filter_map(|l| l.get(..19)).filter(|t| t.as_bytes().get(4) == Some(&b'-') && t.as_bytes()[13] == b':');
    if let (Some(a), Some(b)) = (stamps().next(), stamps().last()) {
        out.span = seconds_between(a, b).unwrap_or(0);
    }
    let heads: Vec<_> = HEADER.captures_iter(push).collect();
    for (i, h) in heads.iter().enumerate() {
        let line = h.get(0).unwrap();
        if !line.as_str().contains("ChatMessageReceived") {
            continue;
        }
        let time = h.get(1).unwrap().as_str();
        if mode_at(time) != Some("Regular") {
            continue;
        }
        let end = heads.get(i + 1).map(|n| n.get(0).unwrap().start()).unwrap_or(push.len());
        let Some(m) = MESSAGE.captures(&push[line.start()..end]) else { continue };
        let state = match &m[2] {
            "description" => "active",
            "successMessageText" => "done",
            _ => "failed",
        };
        let pid = hits.iter().rev().find(|p| p.0 <= time).or(hits.first()).map(|p| p.1).unwrap_or("");
        out.events.push(Event { id: m[1].to_string(), state, time: time.to_string(), pid: pid.to_string() });
    }
    out
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    /// Task id to the latest state and its time.
    pub events: HashMap<String, (String, String)>,
    pub last: String,
    pub sessions: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scan {
    /// Events grouped by game profile id.
    pub groups: BTreeMap<String, Group>,
    pub sessions: u32,
    pub skips: u32,
    pub folder: PathBuf,
    pub raids: Vec<RaidRec>,
    /// Every quest event of the regular mode, for the activity chart.
    pub timeline: Vec<Event>,
    /// Total seconds the game was running.
    pub play_secs: u64,
    pub first: String,
}

impl Scan {
    /// Game profile with the most recent record in the regular mode.
    pub fn latest_pid(&self) -> Option<&str> {
        self.groups.iter().filter(|(k, _)| !k.is_empty()).max_by(|a, b| a.1.last.cmp(&b.1.last)).map(|(k, _)| k.as_str())
    }

    /// Events for a profile together with sessions that logged no profile id.
    pub fn events_for(&self, pid: &str) -> HashMap<String, (String, String)> {
        let mut out: HashMap<String, (String, String)> = HashMap::new();
        for key in ["", pid] {
            let Some(g) = self.groups.get(key) else { continue };
            for (id, ev) in &g.events {
                if out.get(id).is_none_or(|old| old.1 <= ev.1) {
                    out.insert(id.clone(), ev.clone());
                }
            }
            if key == pid {
                break;
            }
        }
        out
    }
}

/// Read every file matching the pattern in a session folder, in name order.
/// Files are opened with full sharing so the running game is not disturbed.
pub fn read_logs(dir: &Path, part: &str) -> std::io::Result<String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| is_log(p, part))
        .collect();
    files.sort();
    let mut bytes = Vec::new();
    for f in files {
        fs::File::open(&f)?.read_to_end(&mut bytes)?;
        bytes.push(b'\n');
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

pub fn is_log(path: &Path, part: &str) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".log") && n.contains(&format!("{part}_")))
}

/// Session folders (`log_*`) in name order, which is also chronological.
pub fn session_dirs(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut dirs: Vec<PathBuf> = fs::read_dir(root)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| e.file_name().to_string_lossy().starts_with("log_"))
        .map(|e| e.path())
        .collect();
    dirs.sort();
    Ok(dirs)
}

pub fn valid_logs(root: &Path) -> bool {
    session_dirs(root).map(|d| !d.is_empty()).unwrap_or(false)
}

fn signature(dir: &Path) -> std::io::Result<String> {
    let mut parts = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if is_log(&p, "application") || is_log(&p, "push-notifications") {
            let m = e.metadata()?;
            let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos());
            parts.push(format!("{}|{}|{:?}", e.file_name().to_string_lossy(), m.len(), t));
        }
    }
    parts.sort();
    Ok(parts.join(";"))
}

/// Scans the Logs folder and remembers finished sessions so they are parsed only once.
#[derive(Default)]
pub struct Scanner {
    cache: HashMap<PathBuf, (String, Session)>,
}

impl Scanner {
    pub fn scan(&mut self, root: &Path) -> Result<Scan, String> {
        let dirs = session_dirs(root).map_err(|_| "Не найдена папка Logs. Проверьте путь.".to_string())?;
        self.cache.retain(|k, _| dirs.contains(k));
        let mut scan = Scan { folder: root.to_path_buf(), ..Default::default() };
        let newest = dirs.last().cloned();
        for dir in &dirs {
            // The newest session may still be written and its file metadata can lag, so it is always re-read.
            let fresh = Some(dir) == newest.as_ref();
            let sig = signature(dir).unwrap_or_default();
            let cached = self.cache.get(dir).filter(|c| !fresh && c.0 == sig).map(|c| c.1.clone());
            let session = match cached {
                Some(s) => s,
                None => {
                    let texts = read_logs(dir, "application").and_then(|a| Ok((a, read_logs(dir, "push-notifications")?)));
                    let Ok((app, push)) = texts else {
                        scan.skips += 1;
                        continue;
                    };
                    let s = parse_session(&app, &push);
                    self.cache.insert(dir.clone(), (sig, s.clone()));
                    s
                }
            };
            if !session.has_modes {
                continue;
            }
            scan.sessions += 1;
            scan.raids.extend(session.raids.iter().cloned());
            scan.timeline.extend(session.events.iter().cloned());
            scan.play_secs += session.span as u64;
            let mut seen: Vec<&str> = Vec::new();
            for (pid, time) in &session.pids {
                let g = scan.groups.entry(pid.clone()).or_default();
                if *time > g.last {
                    g.last = time.clone();
                }
                if !seen.contains(&pid.as_str()) {
                    seen.push(pid);
                    g.sessions += 1;
                }
            }
            for ev in &session.events {
                let g = scan.groups.entry(ev.pid.clone()).or_default();
                if g.events.get(&ev.id).is_none_or(|old| old.1 <= ev.time) {
                    g.events.insert(ev.id.clone(), (ev.state.to_string(), ev.time.clone()));
                }
            }
        }
        Ok(scan)
    }
}

/// Look for the game's Logs folder in Steam libraries and the launcher's install record.
/// Returns the folder with the newest session and how it was found.
#[cfg(windows)]
pub fn detect_logs() -> Option<(PathBuf, &'static str)> {
    use winreg::enums::*;
    use winreg::RegKey;
    let mut found: Vec<(PathBuf, &'static str)> = Vec::new();
    let steam: Option<String> =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam").ok().and_then(|k| k.get_value("SteamPath").ok());
    if let Some(steam) = steam {
        let mut libs = vec![PathBuf::from(&steam)];
        if let Ok(vdf) = fs::read_to_string(Path::new(&steam).join("steamapps").join("libraryfolders.vdf")) {
            let re = Regex::new(r#""path"\s+"([^"]+)""#).unwrap();
            libs.extend(re.captures_iter(&vdf).map(|c| PathBuf::from(c[1].replace(r"\\", r"\"))));
        }
        for lib in libs {
            found.push((lib.join("steamapps").join("common").join("Escape from Tarkov").join("build").join("Logs"), "Steam"));
        }
    }
    for flag in [KEY_WOW64_32KEY, KEY_WOW64_64KEY] {
        let key = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\EscapeFromTarkov", KEY_READ | flag);
        if let Ok(loc) = key.and_then(|k| k.get_value::<String, _>("InstallLocation")) {
            if !loc.is_empty() {
                found.push((Path::new(&loc).join("Logs"), "лаунчер BSG"));
            }
        }
    }
    found
        .into_iter()
        .filter_map(|(p, how)| session_dirs(&p).ok().and_then(|d| d.last().cloned()).map(|last| (last, p, how)))
        .max_by(|a, b| a.0.file_name().cmp(&b.0.file_name()))
        .map(|(_, p, how)| (p, how))
}

#[cfg(not(windows))]
pub fn detect_logs() -> Option<(PathBuf, &'static str)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures")
    }

    #[test]
    fn groups_events_by_profile_and_mode() {
        let scan = Scanner::default().scan(&fixtures()).unwrap();
        assert_eq!(scan.sessions, 2);
        assert_eq!(scan.latest_pid(), Some("aaaaaaaaaaaaaaaaaaaaaaaa"), "the PvE profile must not count");
        let ev = scan.events_for("aaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(ev["657315ddab5a49b71f098853"].0, "done");
        assert_eq!(ev["657315df034d76585f032e01"].0, "failed", "the later failure overrides acceptance");
        assert_eq!(ev["657315e270bb0b8dba00cc48"].0, "active");
        assert!(ev.contains_key("ffffffffffffffffffffffff"), "unknown ids are kept for the counter");
        assert!(!ev.contains_key("657315e4a6af4ab4b50f3459"), "PvE and non-chat records are ignored");
        assert_eq!(ev.len(), 4);
    }

    #[test]
    fn cache_gives_the_same_result() {
        let mut s = Scanner::default();
        let a = s.scan(&fixtures()).unwrap();
        assert_eq!(a, s.scan(&fixtures()).unwrap());
    }

    #[test]
    fn missing_folder_is_an_error() {
        assert!(Scanner::default().scan(&fixtures().join("nope")).is_err());
    }

    #[test]
    fn unfinished_last_line_is_ignored() {
        let app = "2026-01-01 10:00:00.000|1|Info|application|Session mode: Regular\n";
        let push = "2026-01-01 10:01:00.000|1|Info|push-notifications|ChatMessageReceived\n{\"templateId\": \"657315ddab5a49b71f09";
        assert!(parse_session(app, push).events.is_empty());
    }
    #[test]
    fn raids_are_read_from_the_application_log() {
        let app = "2026-12-29 16:00:00.100|1.4|Info|application|Session mode: Regular\n\
2026-12-29 16:01:00.000|1.4|Info|application|Matching with group id: 5\n\
2026-12-29 16:02:00.000|1.4|Info|application|TRACE-NetworkGameCreate profileStatus: 'Profileid: aaaaaaaaaaaaaaaaaaaaaaaa, Status: Busy, RaidMode: Online, Ip: 1.2.3.4, Port: 17000, Location: bigmap, Sid: x'\n\
2026-12-29 16:02:30.000|1.4|Info|application|MatchingCompleted:61.50 real:62.00 diff:0.5\n\
2026-12-29 16:03:00.000|1.4|Info|application|GameStarted:39.02(39.02) real:40.00(40.00) diff:1\n\
2026-12-29 16:33:00.000|1.4|Info|application|PrepareSelectedProfileLocally ProfileId:aaaaaaaaaaaaaaaaaaaaaaaa AccountId:1\n\
2026-12-29 16:40:00.000|1.4|Info|application|TRACE-NetworkGameCreate profileStatus: 'Profileid: aaaaaaaaaaaaaaaaaaaaaaaa, Status: Busy, RaidMode: Online, Ip: 1.2.3.4, Port: 17000, Location: woods, Sid: x'\n\
2026-12-29 16:41:00.000|1.4|Info|application|GameStarted:39.02(39.02) real:40.00(40.00) diff:1\n\
2026-12-29 16:51:00.000|1.4|Info|application|BEClient exit\n";
        let s = parse_session(app, "");
        assert_eq!(s.raids.len(), 2);
        assert_eq!((s.raids[0].loc.as_str(), s.raids[0].group, s.raids[0].secs, s.raids[0].regular), ("bigmap", true, Some(1800), true));
        assert_eq!(s.raids[0].matching, Some(61.5));
        assert_eq!((s.raids[1].loc.as_str(), s.raids[1].group, s.raids[1].secs), ("woods", false, Some(600)), "a raid cut by closing the game ends at the last line");
        assert_eq!(s.span, 51 * 60);
    }

}
