//! Current raid from the newest application log and the player's position from screenshot names.

use crate::data::P3;
use crate::logs;
use chrono::{DateTime, Local, NaiveDateTime};
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?m)^(\d{4}-\d\d-\d\d \d\d:\d\d:\d\d)[^\r\n]*?\|application\|",
        r"(TRACE-NetworkGameCreate profileStatus:[^\r\n]*?Location:\s*(\w+)|GameStarted:|PrepareSelectedProfileLocally",
        r"|CompleteSelectedProfile|MatchingCompleted:|GameEnded|GameStopped)"
    ))
    .unwrap()
});

const NUM: &str = r"(-?\d+(?:\.\d+)?(?:[eE]-?\d+)?)";
static SHOT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)^\d{{4}}-\d\d-\d\d\[\d\d-\d\d\]_?{NUM},\s*{NUM},\s*{NUM}_?{NUM},\s*{NUM},\s*{NUM},\s*{NUM}(?:_\d+(?:\.\d+)?)?(?: \(\d+\))?\.png$"
    ))
    .unwrap()
});

/// Minutes to wait for the start signal after the location is known, and to keep a started raid.
const WAIT_MIN: i64 = 12;
const RAID_MIN: i64 = 90;
const TRAIL: usize = 40;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct RaidState {
    /// Location name from the log, lower case.
    pub loc: String,
    pub started: bool,
    /// Distinguishes raids on the same map.
    pub token: String,
    pub pos: Option<P3>,
    /// Local time of the last position, HH:MM:SS.
    pub at: String,
    /// Unit view direction in the X/Z plane.
    pub dir: Option<[f64; 2]>,
    /// Earlier positions of this raid, oldest first, including the last one.
    pub trail: Vec<P3>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    pub time: NaiveDateTime,
    pub pos: P3,
    pub dir: Option<[f64; 2]>,
}

fn stamp(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok()
}

/// Location, start flag and the time of the last relevant event, if a raid is in progress.
pub fn parse_raid(lines: &str, now: NaiveDateTime) -> Option<(String, bool, NaiveDateTime)> {
    let (mut loc, mut started, mut begun) = (String::new(), false, None);
    for c in LINE.captures_iter(lines) {
        let time = stamp(&c[1]);
        if let Some(l) = c.get(3) {
            loc = l.as_str().to_lowercase();
            begun = time;
            started = false;
        } else if &c[2] == "GameStarted:" && !loc.is_empty() {
            started = true;
            begun = time;
        } else {
            loc.clear();
            started = false;
        }
    }
    let begun = begun?;
    let age = (now - begun).num_seconds();
    if loc.is_empty() || age < 0 || age > 60 * if started { RAID_MIN } else { WAIT_MIN } {
        return None;
    }
    Some((loc, started, begun))
}

/// Position (X, Z, Y) and view direction from an EFT screenshot name.
/// The name holds X, Y, Z and the rotation quaternion; the picture itself is never opened.
pub fn parse_shot(name: &str) -> Option<(P3, Option<[f64; 2]>)> {
    let c = SHOT.captures(name)?;
    let v: Vec<f64> = (1..=7).map(|i| c[i].parse().ok()).collect::<Option<_>>()?;
    let (x, y, z, w) = (v[3], v[4], v[5], v[6]);
    let len = (x * x + y * y + z * z + w * w).sqrt();
    let dir = (len > 0.5).then(|| {
        let (x, y, z, w) = (x / len, y / len, z / len, w / len);
        // Unity forward vector rotated by the quaternion, projected on the ground plane.
        let (fx, fz) = (2.0 * (x * z + w * y), 1.0 - 2.0 * (x * x + y * y));
        let n = (fx * fx + fz * fz).sqrt();
        (n > 0.05).then(|| [fx / n, fz / n])
    });
    Some(([v[0], v[2], v[1]], dir.flatten()))
}

/// Screenshots with coordinates written between the two moments, oldest first.
pub fn read_shots(dir: &Path, since: NaiveDateTime, until: NaiveDateTime) -> Vec<Shot> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else { return out };
    for e in entries.flatten() {
        let name = e.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.to_ascii_lowercase().ends_with(".png") {
            continue;
        }
        let Some(time) = e.metadata().ok().and_then(|m| m.modified().ok()) else { continue };
        let time = DateTime::<Local>::from(time).naive_local();
        if time < since || time > until {
            continue;
        }
        if let Some((pos, dir)) = parse_shot(name) {
            out.push(Shot { time, pos, dir });
        }
    }
    out.sort_by_key(|s| s.time);
    out
}

pub fn state(lines: &str, now: NaiveDateTime, shots_dir: Option<&Path>) -> Option<RaidState> {
    let (loc, started, begun) = parse_raid(lines, now)?;
    let mut s = RaidState { loc, started, token: begun.format("%Y%m%d%H%M%S").to_string(), ..Default::default() };
    if let (true, Some(dir)) = (started, shots_dir) {
        let shots = read_shots(dir, begun, now);
        if let Some(last) = shots.last() {
            s.pos = Some(last.pos);
            s.dir = last.dir;
            s.at = last.time.format("%H:%M:%S").to_string();
            let from = shots.len().saturating_sub(TRAIL);
            s.trail = shots[from..].iter().map(|x| x.pos).collect();
        }
    }
    Some(s)
}

/// Follows the application logs of the newest session and keeps only raid-related lines.
/// Only bytes appended since the previous call are read.
#[derive(Default)]
pub struct Tail {
    dir: PathBuf,
    pos: HashMap<PathBuf, u64>,
    lines: Vec<String>,
}

impl Tail {
    pub fn lines(&self) -> String {
        self.lines.join("\n")
    }

    pub fn last_line(&self) -> Option<&str> {
        self.lines.last().map(|s| s.as_str())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn reset(&mut self, dir: &Path) {
        self.dir = dir.to_path_buf();
        self.pos.clear();
        self.lines.clear();
    }

    pub fn update(&mut self, root: &Path) -> std::io::Result<()> {
        let Some(latest) = logs::session_dirs(root)?.pop() else {
            self.reset(Path::new(""));
            return Ok(());
        };
        if latest != self.dir {
            self.reset(&latest);
        }
        let mut files: Vec<PathBuf> =
            fs::read_dir(&latest)?.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| logs::is_log(p, "application")).collect();
        files.sort();
        for path in files {
            let mut file = fs::File::open(&path)?;
            let len = file.seek(SeekFrom::End(0))?;
            let mut pos = self.pos.get(&path).copied().unwrap_or(0);
            if len < pos {
                // The file was replaced: start over.
                self.reset(&latest);
                return self.update(root);
            }
            while pos < len {
                let want = (len - pos).min(8 << 20) as usize;
                let mut buf = vec![0u8; want];
                file.seek(SeekFrom::Start(pos))?;
                file.read_exact(&mut buf)?;
                // Stop at the last complete line; the rest is read on the next call.
                let Some(end) = buf.iter().rposition(|&b| b == b'\n') else {
                    if want < 8 << 20 {
                        break;
                    }
                    pos += want as u64;
                    continue;
                };
                let text = String::from_utf8_lossy(&buf[..=end]);
                self.lines.extend(LINE.find_iter(&text).map(|m| m.as_str().to_string()));
                pos += end as u64 + 1;
            }
            self.pos.insert(path, pos);
        }
        Ok(())
    }
}

/// Catalogue map id for a location name from the log.
pub fn map_id(loc: &str) -> Option<&'static str> {
    Some(match loc {
        "factory4_day" => "55f2d3fd4bdc2d5f408b4567",
        "bigmap" => "56f40101d2720b2a4d8b45d6",
        "woods" => "5704e3c2d2720bac5b8b4567",
        "lighthouse" => "5704e4dad2720bb55b8b4567",
        "shoreline" => "5704e554d2720bac5b8b456e",
        "rezervbase" => "5704e5fad2720bc05b8b4567",
        "interchange" => "5714dbc024597771384a510d",
        "tarkovstreets" => "5714dc692459777137212e12",
        "factory4_night" => "59fc81d786f774390775787e",
        "laboratory" => "5b0fc42d86f7744a585f9105",
        "sandbox" => "653e6760052c01c1c805532f",
        "sandbox_high" => "65b8d6f5cdde2479cb2a3125",
        "terminal" => "65cc8f81a9aac3e77d0cfd3e",
        "labyrinth" => "6733700029c367a3d40b02af",
        "sandbox_start" => "68236e8153654e8c1200798a",
        "icebreaker" => "69af492a4819ea4ba10a69c5",
        "laboratory_dark" => "6a294a5b5eb5f9a1700417b7",
        "end_of_line" => "6abfb97d7cf98258c40ebf11",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> String {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/log_demo");
        logs::read_logs(&dir, "application").unwrap()
    }

    fn at(s: &str) -> NaiveDateTime {
        stamp(s).unwrap()
    }

    #[test]
    fn raid_lifecycle() {
        let text = demo();
        let upto = |needle: &str| &text[..text.find(needle).unwrap() + needle.len()];
        let waiting = parse_raid(upto("Location: bigmap"), at("2026-01-01 10:02:30")).unwrap();
        assert_eq!((waiting.0.as_str(), waiting.1), ("bigmap", false));
        let started = state(upto("GameStarted:"), at("2026-01-01 10:03:01"), None).unwrap();
        assert!(started.started && started.token == "20260101100300" && started.pos.is_none());
        assert!(parse_raid(&text, at("2026-01-01 10:06:00")).is_none(), "returning to the menu ends the raid");
        assert!(parse_raid(upto("GameStarted:"), at("2026-01-01 11:40:00")).is_none(), "a stale raid expires");
        assert!(parse_raid(upto("Location: bigmap"), at("2026-01-01 10:20:00")).is_none(), "waiting expires sooner");
        assert_eq!(map_id("bigmap"), Some("56f40101d2720b2a4d8b45d6"));
    }

    #[test]
    fn real_line_shapes() {
        let text = "2026-12-29 16:42:06.097|1.4.0.1.49629|Debug|application|TRACE-NetworkGameCreate profileStatus: 'Profileid: 000000000000000000000000, Status: Busy, RaidMode: Online, Ip: 1.2.3.4, Port: 1700, Location: Woods, Sid: x'\n\
                    2026-12-29 16:42:46.468|1.4.0.1.49629|Info|application|GameStarted:39.02(39.02) real:48.08(48.08) diff:9.06\n";
        let r = parse_raid(text, at("2026-12-29 16:50:00")).unwrap();
        assert_eq!((r.0.as_str(), r.1), ("woods", true));
        let ended = format!("{text}2026-12-29 16:56:07.331|1.4.0.1.49629|Info|application|PrepareSelectedProfileLocally ProfileId:000000000000000000000000 AccountId:1\n");
        assert!(parse_raid(&ended, at("2026-12-29 16:56:10")).is_none());
    }

    #[test]
    fn screenshot_names() {
        let (pos, dir) = parse_shot("2026-12-29[16-20]_100.50, 23.00, -5.10_0.0, 0.1, 0.0, 0.9 (0).png").unwrap();
        assert_eq!(pos, [100.5, -5.1, 23.0]);
        let d = dir.unwrap();
        assert!(d[1] > 0.95 && d[0] > 0.1, "looking mostly along +Z, slightly to +X: {d:?}");
        let (_, east) = parse_shot("2026-12-29[16-20]_1.00, 2.00, 3.00_0.0, 0.70711, 0.0, 0.70711_12.5.png").unwrap();
        let e = east.unwrap();
        assert!(e[0] > 0.99 && e[1].abs() < 0.01);
        assert!(parse_shot("Screenshot 2026-12-29.png").is_none());
        assert!(parse_shot("2026-12-29[16-20]_1.00, 2.00.png").is_none());
    }

    #[test]
    fn tail_matches_full_read_and_follows_appends() {
        let tmp = std::env::temp_dir().join(format!("raid-tail-{}", std::process::id()));
        let session = tmp.join("log_2026.01.01_10-00-00_test");
        fs::create_dir_all(&session).unwrap();
        let file = session.join("x application_000.log");
        let text = demo();
        let cut = text.find("GameStarted").unwrap() + 4;
        fs::write(&file, &text[..cut]).unwrap();
        let mut tail = Tail::default();
        tail.update(&tmp).unwrap();
        assert_eq!(tail.lines.len(), 1, "the unfinished line is not consumed");
        fs::write(&file, &text).unwrap();
        tail.update(&tmp).unwrap();
        let full: Vec<&str> = LINE.find_iter(&text).map(|m| m.as_str()).collect();
        assert_eq!(tail.lines, full);
        tail.update(&tmp).unwrap();
        assert_eq!(tail.lines.len(), full.len(), "nothing is read twice");
        fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn shots_are_limited_to_the_raid() {
        let tmp = std::env::temp_dir().join(format!("raid-shots-{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("2026-12-29[16-20]_10.00, 1.00, 20.00_0.0, 0.0, 0.0, 1.0_1.0.png"), b"").unwrap();
        fs::write(tmp.join("holiday.png"), b"").unwrap();
        let now = Local::now().naive_local();
        let hour = chrono::Duration::hours(1);
        assert_eq!(read_shots(&tmp, now - hour, now + hour).len(), 1);
        assert!(read_shots(&tmp, now + hour, now + hour * 2).is_empty(), "older files are ignored");
        fs::remove_dir_all(&tmp).ok();
    }
}
