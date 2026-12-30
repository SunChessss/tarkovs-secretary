//! Background thread that watches the game's logs and screenshots and reports changes to the UI.

use crate::logs::{Scan, Scanner};
use crate::raid::{self, RaidState, Tail};
use chrono::Local;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RAID_PERIOD: Duration = Duration::from_millis(2500);
const LOGS_PERIOD: Duration = Duration::from_secs(60);

pub enum Cmd {
    Paths { logs: Option<PathBuf>, screens: PathBuf },
    Rescan,
}

pub enum Msg {
    Logs(Result<Scan, String>),
    Raid(Option<RaidState>),
}

/// What the watcher saw last; shown on the diagnostics panel.
#[derive(Default, Clone, Debug)]
pub struct Diag {
    pub scan_at: String,
    pub scan_ms: u128,
    pub session: String,
    pub last_event: String,
    pub raid: String,
    pub shots: String,
    pub error: String,
}

pub struct Watcher {
    pub cmd: Sender<Cmd>,
    pub msg: Receiver<Msg>,
    pub diag: Arc<Mutex<Diag>>,
}

pub fn start(ctx: egui::Context) -> Watcher {
    let (cmd, cmd_rx) = channel::<Cmd>();
    let (msg_tx, msg) = channel::<Msg>();
    let diag = Arc::new(Mutex::new(Diag::default()));
    let shared = diag.clone();
    std::thread::spawn(move || {
        let (mut logs, mut screens): (Option<PathBuf>, PathBuf) = (None, PathBuf::new());
        let mut scanner = Scanner::default();
        let mut tail = Tail::default();
        let mut last_raid: Option<RaidState> = None;
        let mut scanned: Option<Instant> = None;
        loop {
            let mut rescan = false;
            match cmd_rx.recv_timeout(RAID_PERIOD) {
                Ok(Cmd::Paths { logs: l, screens: s }) => {
                    (logs, screens) = (l, s);
                    scanner = Scanner::default();
                    tail = Tail::default();
                    rescan = true;
                }
                Ok(Cmd::Rescan) => rescan = true,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let Some(root) = logs.clone() else {
                if rescan && msg_tx.send(Msg::Logs(Err("Папка Logs не выбрана.".into()))).is_ok() {
                    ctx.request_repaint();
                }
                continue;
            };
            if rescan || scanned.is_none_or(|t| t.elapsed() >= LOGS_PERIOD) {
                let began = Instant::now();
                let result = scanner.scan(&root);
                scanned = Some(Instant::now());
                {
                    let mut d = shared.lock().unwrap();
                    d.scan_at = Local::now().format("%H:%M:%S").to_string();
                    d.scan_ms = began.elapsed().as_millis();
                    if let Err(e) = &result {
                        d.error = format!("{} · журналы: {e}", d.scan_at);
                    }
                }
                if msg_tx.send(Msg::Logs(result)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
            let now = Local::now().naive_local();
            let state = match tail.update(&root) {
                Ok(()) => raid::state(&tail.lines(), now, Some(&screens)),
                Err(e) => {
                    shared.lock().unwrap().error = format!("{} · рейд: {e}", now.format("%H:%M:%S"));
                    None
                }
            };
            {
                let mut d = shared.lock().unwrap();
                d.session = tail.dir().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                d.last_event = tail.last_line().map(|l| l.chars().take(90).collect()).unwrap_or_default();
                d.raid = match &state {
                    Some(s) => format!("{} · {}", s.loc, if s.started { "идёт" } else { "ожидание старта" }),
                    None => "нет".into(),
                };
                d.shots = match &state {
                    Some(s) if s.pos.is_some() => format!("последний в {} · точек в рейде {}", s.at, s.trail.len()),
                    Some(s) if s.started => "в этом рейде снимков с координатами нет".into(),
                    _ => "проверяются только во время рейда".into(),
                };
            }
            if state != last_raid {
                last_raid = state.clone();
                if msg_tx.send(Msg::Raid(state)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        }
    });
    Watcher { cmd, msg, diag }
}
