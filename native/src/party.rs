//! Sharing active quests with party members through a code: pasted by hand or sent through a relay (see `sync`).
//!
//! The code is `TS1-` followed by URL-safe base64 of: version, name, quest count,
//! then for every active quest its 12-byte id and a bit mask of finished objectives,
//! and a CRC-32 of everything before it.

use crate::data::Db;
use crate::profile::Profile;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};

const PREFIX: &str = "TS1-";
const NAME_MAX: usize = 24;
const QUESTS_MAX: usize = 250;
/// Party members besides the player.
pub const MATES_MAX: usize = 4;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Mate {
    /// Member id on the relay; empty when the code was pasted by hand.
    #[serde(default)]
    pub id: String,
    pub name: String,
    /// Local date and time when the code was pasted.
    pub at: String,
    /// Quest id and bit mask of finished objectives.
    pub quests: Vec<(String, u32)>,
}

impl Mate {
    pub fn has(&self, id: &str) -> bool {
        self.quests.iter().any(|q| q.0 == id)
    }

    pub fn objective_done(&self, id: &str, j: usize) -> bool {
        self.quests.iter().any(|q| q.0 == id && j < 32 && q.1 >> j & 1 == 1)
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

fn hex_to_bytes(id: &str) -> Option<[u8; 12]> {
    if id.len() != 24 || !id.is_ascii() {
        return None;
    }
    let mut out = [0u8; 12];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&id[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Build the code for the player's active quests.
pub fn encode(name: &str, profile: &Profile, db: &Db) -> String {
    let mut name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    while name.len() > NAME_MAX {
        name.pop();
    }
    let mut buf = vec![1u8, name.len() as u8];
    buf.extend_from_slice(name.as_bytes());
    let quests: Vec<([u8; 12], u32)> = db
        .quests()
        .iter()
        .filter(|t| profile.is_live(&t.id))
        .filter_map(|t| {
            let mask = (0..t.o.len().min(32)).filter(|&j| profile.obj_done(&t.id, j)).fold(0u32, |m, j| m | 1 << j);
            hex_to_bytes(&t.id).map(|id| (id, mask))
        })
        .take(QUESTS_MAX)
        .collect();
    buf.push(quests.len() as u8);
    for (id, mask) in quests {
        buf.extend_from_slice(&id);
        buf.extend_from_slice(&mask.to_le_bytes());
    }
    let crc = crc32(&buf);
    buf.extend_from_slice(&crc.to_le_bytes());
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(buf))
}

/// Read a pasted code. Quests unknown to the local catalogue are dropped.
pub fn decode(code: &str, db: &Db, now: &str) -> Result<Mate, String> {
    let code: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let body = code.strip_prefix(PREFIX).ok_or("Это не код пати. Он начинается с «TS1-».")?;
    let buf = URL_SAFE_NO_PAD.decode(body).map_err(|_| "Код повреждён. Скопируйте его целиком.")?;
    if buf.len() < 7 {
        return Err("Код слишком короткий. Скопируйте его целиком.".into());
    }
    let (data, tail) = buf.split_at(buf.len() - 4);
    if crc32(data) != u32::from_le_bytes(tail.try_into().unwrap()) {
        return Err("Код повреждён или скопирован не полностью.".into());
    }
    if data[0] != 1 {
        return Err("Код создан в другой версии программы.".into());
    }
    let n = data[1] as usize;
    let rest = data.get(2 + n..).ok_or("Код повреждён.")?;
    let name = String::from_utf8_lossy(&data[2..2 + n]).into_owned();
    let (&count, rest) = rest.split_first().ok_or("Код повреждён.")?;
    if rest.len() != count as usize * 16 {
        return Err("Код повреждён.".into());
    }
    let quests = rest
        .chunks_exact(16)
        .map(|c| {
            let id: String = c[..12].iter().map(|b| format!("{b:02x}")).collect();
            (id, u32::from_le_bytes(c[12..].try_into().unwrap()))
        })
        .filter(|q| db.task(&q.0).is_some_and(|t| !t.h))
        .collect();
    Ok(Mate { id: String::new(), name: if name.is_empty() { "Напарник".into() } else { name }, at: now.to_string(), quests })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn round_trip_and_damage() {
        let db = Db::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/data")).unwrap();
        let mut p = Profile::default();
        let (a, b) = (db.all[0].id.clone(), db.all[5].id.clone());
        p.set_state(&a, crate::profile::State::Active);
        p.set_state(&b, crate::profile::State::Active);
        p.set_state(&db.all[2].id, crate::profile::State::Done);
        p.obj.insert(Profile::obj_key(&b, 1), true);
        let code = encode("  Саня\n", &p, &db);
        assert!(code.starts_with("TS1-") && code.len() < 80);
        let mate = decode(&format!(" {} \n", code), &db, "2026-12-30 01:00").unwrap();
        assert_eq!(mate.name, "Саня");
        assert_eq!(mate.quests.len(), 2);
        assert!(mate.has(&a) && mate.objective_done(&b, 1) && !mate.objective_done(&b, 0));
        assert!(decode(&code[..code.len() - 3], &db, "").is_err());
        let mut broken = code.clone().into_bytes();
        let i = broken.len() - 10;
        broken[i] = if broken[i] == b'A' { b'B' } else { b'A' };
        assert!(decode(&String::from_utf8(broken).unwrap(), &db, "").is_err());
        assert!(decode("hello", &db, "").is_err());
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut me = Profile::new();
        for name in ["А", "Б", "В", "Г"] {
            me.add_mate(Mate { name: name.into(), ..mate.clone() }).unwrap();
        }
        assert!(me.add_mate(Mate { name: "Д".into(), ..mate.clone() }).is_err(), "four mates at most");
        me.add_mate(Mate { name: "Б".into(), quests: vec![], ..mate.clone() }).unwrap();
        assert_eq!(me.party.len(), 4);
        assert!(me.party[1].quests.is_empty(), "a new code from the same player replaces the old one");
    }
}
