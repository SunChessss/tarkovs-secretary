//! Party synchronisation through a relay server.
//!
//! A group code is `TSG1-` followed by URL-safe base64 of the relay address, a line break and
//! the group id. Every member sends the relay their party code (see `party`) and reads the
//! codes of the others. The relay address travels inside the code, so only the player who
//! creates the group has to know it.

use crate::data::Db;
use crate::party::{self, Mate};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::hash::{BuildHasher, Hasher};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex};

const PREFIX: &str = "TSG1-";
const NO_WINDOW: u32 = 0x0800_0000;
/// Seconds between exchanges with the relay.
pub const PERIOD: f64 = 20.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// `http://host:port` or `https://host`, without a trailing slash.
    pub server: String,
    pub id: String,
}

/// 22 characters from the system's random source, the clock and the process id.
pub fn random_id() -> String {
    let mut h = Sha256::new();
    for _ in 0..4 {
        h.update(std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes());
    }
    h.update(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0).to_le_bytes());
    h.update(std::process::id().to_le_bytes());
    URL_SAFE_NO_PAD.encode(&h.finalize()[..16])
}

fn valid_id(id: &str) -> bool {
    (16..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Bring a relay address typed by the player to `scheme://host[:port]`.
pub fn server_address(text: &str) -> Result<String, String> {
    let text = text.trim().trim_end_matches('/');
    let full = if text.contains("://") { text.to_string() } else { format!("http://{text}") };
    let host = full.strip_prefix("http://").or_else(|| full.strip_prefix("https://")).ok_or("Адрес сервера начинается с http:// или https://.")?;
    let plain = !host.is_empty() && host.len() <= 100 && !host.starts_with('-') && host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c));
    if !plain {
        return Err("Адрес сервера — это имя или IP и, если нужно, порт: 203.0.113.5:8787.".into());
    }
    Ok(full)
}

impl Group {
    pub fn create(server: &str) -> Result<Group, String> {
        Ok(Group { server: server_address(server)?, id: random_id() })
    }

    pub fn code(&self) -> String {
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(format!("{}\n{}", self.server, self.id)))
    }

    pub fn parse(code: &str) -> Result<Group, String> {
        let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        if code.starts_with("TS1-") {
            return Err("Это код игрока, а не группы. Вставьте его в поле «код напарника».".into());
        }
        let body = code.strip_prefix(PREFIX).ok_or("Это не код группы. Он начинается с «TSG1-».")?;
        let bytes = URL_SAFE_NO_PAD.decode(body).map_err(|_| "Код группы повреждён. Скопируйте его целиком.")?;
        let text = String::from_utf8(bytes).map_err(|_| "Код группы повреждён.")?;
        let (server, id) = text.split_once('\n').ok_or("Код группы повреждён.")?;
        if !valid_id(id) {
            return Err("Код группы повреждён.".into());
        }
        Ok(Group { server: server_address(server).map_err(|_| "В коде группы недопустимый адрес сервера.")?, id: id.to_string() })
    }

    fn url(&self, member: Option<&str>) -> String {
        match member {
            Some(m) => format!("{}/v1/g/{}/{m}", self.server, self.id),
            None => format!("{}/v1/g/{}", self.server, self.id),
        }
    }
}

fn curl(extra: &[&str], url: &str) -> Result<String, String> {
    let out = Command::new("curl.exe")
        .args(["--silent", "--show-error", "--fail", "--connect-timeout", "8", "--max-time", "15", "--user-agent", "tarkovs-secretary"])
        .args(extra)
        .arg(url)
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("не удалось запустить curl ({e})"))?;
    if out.status.success() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let status = err.split("returned error: ").nth(1).map(|s| s.trim().chars().take(3).collect::<String>());
    Err(match status.as_deref() {
        Some("409") => "в группе уже пять игроков".into(),
        Some("429") => "слишком частые запросы, сервер просит подождать".into(),
        Some(code) => format!("сервер ответил ошибкой {code}"),
        None => "сервер не отвечает".into(),
    })
}

/// A member's line from the relay: member id, seconds since their last message, their party code.
pub type Remote = (String, u64, String);

/// Send the player's code and read the group. The player's own line is left out.
pub fn exchange(group: &Group, member: &str, code: &str) -> Result<Vec<Remote>, String> {
    curl(&["--request", "PUT", "--header", "Content-Type: text/plain", "--data-binary", code], &group.url(Some(member)))?;
    let text = curl(&[], &group.url(None))?;
    Ok(read_group(&text, member))
}

pub fn read_group(text: &str, me: &str) -> Vec<Remote> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (member, age, code) = (parts.next()?, parts.next()?.parse().ok()?, parts.next()?);
            (valid_id(member) && member != me).then(|| (member.to_string(), age, code.trim().to_string()))
        })
        .collect()
}

/// Tell the relay that the player left. Nobody waits for the answer.
pub fn leave(group: Group, member: String) {
    std::thread::spawn(move || {
        curl(&["--request", "DELETE"], &group.url(Some(&member))).ok();
    });
}

/// Party members from the relay's lines. Lines that are not party codes are dropped.
pub fn mates(lines: &[Remote], db: &Db, now: chrono::DateTime<chrono::Local>) -> Vec<Mate> {
    lines
        .iter()
        .filter_map(|(member, age, code)| {
            let at = (now - chrono::Duration::seconds((*age).min(86_400 * 30) as i64)).format("%Y-%m-%d %H:%M").to_string();
            let mut mate = party::decode(code, db, &at).ok()?;
            mate.id = member.clone();
            Some(mate)
        })
        .take(party::MATES_MAX)
        .collect()
}

/// Put the group's members into the party: they replace earlier members from the relay and
/// pasted codes of the same name; other pasted codes stay while there is room. Returns whether
/// anything but the time of the codes changed.
pub fn merge(party: &mut Vec<Mate>, fresh: Vec<Mate>) -> bool {
    let plain = |list: &[Mate]| list.iter().map(|m| (m.id.clone(), m.name.clone(), m.quests.clone())).collect::<Vec<_>>();
    let before = plain(party);
    let mut next = fresh;
    for old in party.drain(..) {
        if old.id.is_empty() && next.len() < party::MATES_MAX && !next.iter().any(|m| m.name == old.name) {
            next.push(old);
        }
    }
    *party = next;
    before != plain(party)
}

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Status {
    #[default]
    Idle,
    /// Local time of the last successful exchange and the number of other members.
    Ok(String, usize),
    Failed(String),
}

/// Runs exchanges in the background, one at a time.
#[derive(Default)]
pub struct Syncer {
    result: Arc<Mutex<Option<Result<Vec<Remote>, String>>>>,
    busy: bool,
    /// Time of the last start, in seconds of the interface clock.
    pub last: Option<f64>,
    pub status: Status,
}

impl Syncer {
    pub fn busy(&self) -> bool {
        self.busy
    }

    pub fn start(&mut self, group: Group, member: String, code: String, ctx: &egui::Context, now: f64) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.last = Some(now);
        let (result, ctx) = (self.result.clone(), ctx.clone());
        std::thread::spawn(move || {
            let out = exchange(&group, &member, &code);
            *result.lock().unwrap() = Some(out);
            ctx.request_repaint();
        });
    }

    pub fn take(&mut self) -> Option<Result<Vec<Remote>, String>> {
        let out = self.result.lock().unwrap().take();
        if out.is_some() {
            self.busy = false;
        }
        out
    }

    /// Forget the group: a result that is still on its way is dropped.
    pub fn reset(&mut self) {
        *self = Syncer::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_code_round_trip() {
        let g = Group::create(" 203.0.113.5:8787/ ").unwrap();
        assert_eq!(g.server, "http://203.0.113.5:8787");
        assert!(valid_id(&g.id) && g.id != random_id());
        let code = g.code();
        assert!(code.starts_with("TSG1-"));
        assert_eq!(Group::parse(&format!(" {code}\n")).unwrap(), g);
        assert!(Group::parse("TS1-AAAA").unwrap_err().contains("код игрока"));
        assert!(Group::parse(&code[..code.len() - 9]).is_err());
        let evil = format!("TSG1-{}", URL_SAFE_NO_PAD.encode(format!("http://a b/ --output x\n{}", g.id)));
        assert!(Group::parse(&evil).is_err());
        assert!(server_address("ftp://x").is_err() && server_address("-o").is_err() && server_address("").is_err());
        assert_eq!(server_address("https://relay.example.org").unwrap(), "https://relay.example.org");
    }

    /// Needs a running relay: `TS_RELAY=127.0.0.1:8787 cargo test --lib -- --ignored relay`.
    #[test]
    #[ignore]
    fn relay_exchange() {
        let db = Db::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/data")).unwrap();
        let group = Group::parse(&Group::create(&std::env::var("TS_RELAY").unwrap()).unwrap().code()).unwrap();
        let mut p = crate::profile::Profile::default();
        p.set_state(&db.all[0].id, crate::profile::State::Active);
        let (a, b) = (random_id(), random_id());
        assert!(exchange(&group, &a, &party::encode("Первый", &p, &db)).unwrap().is_empty());
        p.set_state(&db.all[5].id, crate::profile::State::Active);
        let seen = exchange(&group, &b, &party::encode("Второй", &p, &db)).unwrap();
        let found = mates(&seen, &db, chrono::Local::now());
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].id.as_str(), found[0].name.as_str(), found[0].quests.len()), (a.as_str(), "Первый", 1));
        let back = mates(&exchange(&group, &a, &party::encode("Первый", &p, &db)).unwrap(), &db, chrono::Local::now());
        assert_eq!((back[0].name.as_str(), back[0].quests.len()), ("Второй", 2));
        for i in 0..3 {
            exchange(&group, &random_id(), &party::encode(&format!("И{i}"), &p, &db)).unwrap();
        }
        assert!(exchange(&group, &random_id(), &party::encode("Шестой", &p, &db)).unwrap_err().contains("пять"));
        assert!(curl(&["--request", "PUT", "--data-binary", "hello"], &group.url(Some(&a))).unwrap_err().contains("400"));
        curl(&["--request", "DELETE"], &group.url(Some(&b))).unwrap();
        assert_eq!(read_group(&curl(&[], &group.url(None)).unwrap(), &a).len(), 3);
        let dead = Group { server: "http://127.0.0.1:9".into(), id: random_id() };
        assert_eq!(exchange(&dead, &a, "TS1-AAAAAAAAAAAA").unwrap_err(), "сервер не отвечает");
    }

    #[test]
    fn group_lines_and_merge() {
        let me = "m".repeat(16);
        let other = "o".repeat(16);
        let text = format!("{me}\t3\tTS1-AAAA\n{other}\t70\tTS1-BBBB\nbad line\nshort\t1\tTS1-CCCC\n");
        assert_eq!(read_group(&text, &me), vec![(other.clone(), 70, "TS1-BBBB".to_string())]);
        let mate = |id: &str, name: &str, n: usize| Mate { id: id.into(), name: name.into(), at: "t".into(), quests: vec![("q".into(), 0); n] };
        let mut party = vec![mate("", "Вася", 1), mate("old", "Петя", 1), mate("", "Коля", 1)];
        assert!(merge(&mut party, vec![mate("a", "Вася", 2), mate("b", "Дима", 1)]));
        let names: Vec<_> = party.iter().map(|m| (m.id.as_str(), m.name.as_str())).collect();
        assert_eq!(names, [("a", "Вася"), ("b", "Дима"), ("", "Коля")]);
        let again = vec![Mate { at: "later".into(), ..mate("a", "Вася", 2) }, mate("b", "Дима", 1)];
        assert!(!merge(&mut party, again), "a newer time alone is not a change");
        assert_eq!(party[0].at, "later");
    }
}
