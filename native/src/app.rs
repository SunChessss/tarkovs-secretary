//! Application state, navigation and the parts shared by all screens.

use crate::data::{norm, Db, Task};
use crate::images::Images;
use crate::logs::Scan;
use crate::party::Mate;
use crate::profile::{Custom, Profile, Settings, State, Store};
use crate::raid::{self, RaidState};
use crate::ui_map::MapView;
use crate::ui_tree::TreeView;
use crate::worker::{self, Cmd, Msg};
use egui::{vec2, Align2, Color32, FontFamily, FontId, Key, Rect, RichText, Sense, Stroke, Ui};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const GREEN: Color32 = Color32::from_rgb(0xce, 0xef, 0x72);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xa6);
pub const TEXT: Color32 = Color32::from_rgb(0xef, 0xf1, 0xef);
pub const BORDER: Color32 = Color32::from_rgb(0x30, 0x36, 0x38);
pub const BG: Color32 = Color32::from_rgb(0x10, 0x13, 0x15);
pub const SIDE: Color32 = Color32::from_rgb(0x15, 0x19, 0x1b);
pub const PANEL: Color32 = Color32::from_rgb(0x19, 0x1e, 0x21);
pub const CONTROL: Color32 = Color32::from_rgb(0x20, 0x25, 0x29);
pub const SELECTED: Color32 = Color32::from_rgb(0x23, 0x2a, 0x22);
pub const GOLD: Color32 = Color32::from_rgb(0xed, 0xb7, 0x77);
pub const BLUE: Color32 = Color32::from_rgb(0x8a, 0xb1, 0xff);
pub const PARTY: Color32 = Color32::from_rgb(0xd9, 0x9c, 0xff);

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).size(13.0)
}

pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold(size)).color(TEXT)
}

/// Small upper-case section heading.
pub fn h4(ui: &mut Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(text.to_uppercase()).font(bold(11.0)).color(MUTED).extra_letter_spacing(1.4));
    ui.add_space(2.0);
}

pub fn chip(ui: &mut Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Button::new(text).small())
}

pub fn primary(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).font(bold(14.0)).color(Color32::from_rgb(0x14, 0x19, 0x12))).fill(GREEN))
}

pub fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0, BORDER));
}

/// Texture coordinates that crop a picture to fill the rectangle.
pub fn cover_uv(tex: egui::Vec2, rect: Rect) -> Rect {
    let (ta, ra) = (tex.x / tex.y, rect.width() / rect.height());
    if ta > ra {
        let w = ra / ta;
        Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ta / ra;
        Rect::from_min_max(egui::pos2(0.0, (1.0 - h) / 2.0), egui::pos2(1.0, (1.0 + h) / 2.0))
    }
}

pub const FULL_UV: Rect = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Quests,
    Story,
    Tree,
    Loot,
    Hideout,
    Maps,
    Pinned,
    Profiles,
    Stats,
    Items,
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Quests => "Задания",
            Page::Story => "Сюжет",
            Page::Tree => "Дерево квестов",
            Page::Loot => "Список сбора",
            Page::Hideout => "Убежище",
            Page::Maps => "Карты",
            Page::Pinned => "Избранное",
            Page::Profiles => "Профили",
            Page::Stats => "Статистика",
            Page::Items => "Предметы и ключи",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    All,
    Live,
    Todo,
    Done,
    Ready,
    Kappa,
    Party,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LootMode {
    Left,
    Sum,
    Quests,
    Hideout,
    Raid,
    Kappa,
    Pinned,
    Mine,
    Full,
}

pub enum Undo {
    Custom(usize, Custom),
    Photo(PathBuf, Vec<u8>),
    Mate(usize, Mate),
}

pub struct Toast {
    pub text: String,
    pub until: f64,
    pub undo: Option<Undo>,
}

pub enum Confirm {
    Reset,
    Import(Box<Profile>),
    /// Bind the profile to another game profile, optionally starting progress over.
    SwitchPid(String, bool),
    Wipe,
}

pub enum Notice {
    OtherPid(String),
    Wipe(String),
}

pub struct Viewer {
    pub title: String,
    /// Picture and its caption.
    pub items: Vec<(PathBuf, String)>,
    pub idx: usize,
    /// Index from which the player's own pictures start.
    pub own_from: usize,
    pub zoom: f32,
    pub task: String,
}

/// Start-up options, mostly for automated screenshots.
#[derive(Default, Clone)]
pub struct Launch {
    pub shot: Option<PathBuf>,
    pub page: Option<String>,
    pub task: Option<String>,
    pub map: Option<String>,
    pub layer: Option<usize>,
    pub find: Option<String>,
    pub demo: bool,
}

pub struct App {
    pub db: Arc<Db>,
    pub home: PathBuf,
    pub store: Store,
    pub settings: Settings,
    pub profile: Profile,
    pub images: Images,
    pub watcher: worker::Watcher,

    pub page: Page,
    pub q: String,
    pub f_trader: String,
    pub f_map: String,
    pub f_status: Status,
    pub f_loot: LootMode,
    pub cur: Option<usize>,
    /// Normalised searchable text per task.
    pub haystack: Vec<String>,
    pub rows: Vec<usize>,
    pub rows_key: String,
    pub scroll_to_cur: bool,

    pub map: Option<MapView>,
    pub show_map: bool,
    pub tree: TreeView,
    pub viewer: Option<Viewer>,
    pub toasts: Vec<Toast>,
    pub confirm: Option<Confirm>,
    pub notice: Option<Notice>,
    pub setup_open: bool,

    pub raid: Option<RaidState>,
    pub scan: Option<Scan>,
    pub sync_text: String,
    pub sync_bad: bool,
    pub logs_source: String,
    pub data_note: Option<String>,

    pub rev: u64,
    pub save_at: Option<f64>,
    pub focus_search: bool,
    pub party_input: String,
    pub group_input: String,
    pub syncer: crate::sync::Syncer,
    /// Party code that was last sent to the relay.
    sync_sent: String,
    pub custom_name: String,
    pub custom_max: u64,
    pub custom_open: bool,
    pub loot_limit: usize,
    /// Selected hideout station.
    pub station: Option<String>,
    pub items: crate::ui_items::Items,
    /// Selected story chapter.
    pub story_sel: usize,
    pub updater: crate::update::Updater,
    update_asked: bool,
    pub prices_tried: bool,

    pub launch: Launch,
    pub shot_done: Arc<AtomicBool>,
    pub shot_sent: bool,
    pub frames: u32,
}

fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let dir = std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into()).join("Fonts");
    let mut load = |name: &str, file: &str| -> bool {
        match std::fs::read(dir.join(file)) {
            Ok(bytes) => {
                defs.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
                true
            }
            Err(_) => false,
        }
    };
    let regular = load("segoe", "segoeui.ttf");
    let heavy = load("segoe-bold", "seguisb.ttf") || load("segoe-bold", "segoeuib.ttf");
    let symbols = load("segoe-symbols", "seguisym.ttf");
    let base = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut text: Vec<String> = Vec::new();
    if regular {
        text.push("segoe".into());
    }
    if symbols {
        text.push("segoe-symbols".into());
    }
    text.extend(base.iter().cloned());
    let mut heavy_list: Vec<String> = if heavy { vec!["segoe-bold".into()] } else { Vec::new() };
    heavy_list.extend(text.iter().cloned());
    defs.families.insert(FontFamily::Proportional, text);
    defs.families.insert(FontFamily::Name("bold".into()), heavy_list);
    ctx.set_fonts(defs);
}

fn theme(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = Color32::from_rgb(0x14, 0x18, 0x19);
    v.extreme_bg_color = Color32::from_rgb(0x1c, 0x21, 0x24);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(0x3d, 0x4a, 0x26);
    v.selection.stroke = Stroke::new(1.0, GREEN);
    v.hyperlink_color = GREEN;
    let r = egui::CornerRadius::same(7);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = r;
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.bg_fill = CONTROL;
    v.widgets.inactive.weak_bg_fill = CONTROL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x28, 0x2f, 0x33);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, GREEN);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x28, 0x2f, 0x21);
    v.widgets.active.bg_stroke = Stroke::new(1.0, GREEN);
    v.window_corner_radius = egui::CornerRadius::same(12);
    v.window_stroke = Stroke::new(1.0, BORDER);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(8.0, 7.0);
        s.spacing.button_padding = vec2(11.0, 6.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        for (style, id) in [
            (egui::TextStyle::Body, font(14.0)),
            (egui::TextStyle::Button, font(14.0)),
            (egui::TextStyle::Small, font(12.0)),
            (egui::TextStyle::Heading, bold(24.0)),
            (egui::TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ] {
            s.text_styles.insert(style, id);
        }
    });
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, home: PathBuf, launch: Launch) -> Result<App, String> {
        let ctx = &cc.egui_ctx;
        fonts(ctx);
        theme(ctx);
        let store = match std::env::var_os("TS_STORE") {
            Some(dir) => Store::at(dir.into()),
            None => Store::open(),
        };
        let (db, data_note) = Db::open(&home.join("assets").join("data"), &store.pack_dir())?;
        let db = Arc::new(db);
        let mut settings = store.settings();
        settings.profile = settings.profile.clamp(1, 3);
        settings.sync_profile = settings.sync_profile.clamp(1, 3);
        let updater = crate::update::Updater::new(&home);
        let (profile, load_error) = store.load(settings.profile);
        store.backup(settings.profile, "").ok();
        let haystack = db
            .all
            .iter()
            .map(|t| {
                let mut parts = vec![t.n.clone(), t.k.clone(), db.trader(&t.r).to_string(), db.maps_of(t)];
                parts.extend(t.o.iter().map(|o| o.text.clone()));
                parts.extend(t.a.iter().flat_map(|a| a.ids.iter().map(|i| db.item(i).into_owned())));
                norm(&parts.join("\n"))
            })
            .collect();
        let watcher = worker::start(ctx.clone());
        let mut app = App {
            db,
            home,
            store,
            settings,
            profile,
            images: Images::new(ctx),
            watcher,
            page: Page::Quests,
            q: String::new(),
            f_trader: String::new(),
            f_map: String::new(),
            f_status: Status::Live,
            f_loot: LootMode::Left,
            cur: Some(0),
            haystack,
            rows: Vec::new(),
            rows_key: String::new(),
            scroll_to_cur: false,
            map: None,
            show_map: false,
            tree: TreeView::default(),
            viewer: None,
            toasts: Vec::new(),
            confirm: None,
            notice: None,
            setup_open: false,
            raid: None,
            scan: None,
            sync_text: "Проверка журналов…".into(),
            sync_bad: false,
            logs_source: String::new(),
            data_note: None,
            rev: 0,
            save_at: None,
            focus_search: false,
            party_input: String::new(),
            group_input: String::new(),
            syncer: Default::default(),
            sync_sent: String::new(),
            custom_name: String::new(),
            custom_max: 1,
            custom_open: false,
            loot_limit: 60,
            station: None,
            items: Default::default(),
            story_sel: 0,
            updater,
            update_asked: launch.shot.is_some(),
            prices_tried: false,
            launch,
            shot_done: Arc::new(AtomicBool::new(false)),
            shot_sent: false,
            frames: 0,
        };
        if let Some(e) = load_error {
            app.toast_for(e, 20.0);
        }
        if let Some(n) = data_note {
            app.toast_for(n, 15.0);
        }
        app.load_prices();
        app.detect_paths();
        app.send_paths();
        app.apply_launch();
        Ok(app)
    }

    /// Use saved folders, or find the game's Logs folder automatically on the first run.
    fn detect_paths(&mut self) {
        if self.launch.shot.is_some() {
            return;
        }
        match &self.settings.logs_dir {
            Some(_) => self.logs_source = "сохранённый путь".into(),
            None => {
                if let Some((dir, how)) = crate::logs::detect_logs() {
                    self.settings.logs_dir = Some(dir);
                    self.logs_source = format!("найдено автоматически · {how}");
                    self.store.save_settings(&self.settings).ok();
                }
            }
        }
        self.setup_open = !self.settings.setup_done;
    }

    pub fn screens_dir(&self) -> PathBuf {
        self.settings.screens_dir.clone().unwrap_or_else(|| {
            let docs = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Documents");
            docs.join("Escape from Tarkov").join("Screenshots")
        })
    }

    pub fn send_paths(&self) {
        if self.launch.shot.is_some() {
            return;
        }
        self.watcher.cmd.send(Cmd::Paths { logs: self.settings.logs_dir.clone(), screens: self.screens_dir() }).ok();
    }

    fn apply_launch(&mut self) {
        let l = self.launch.clone();
        if l.demo {
            let ids: Vec<String> = self.db.quests().iter().filter(|t| !t.m.is_empty()).take(14).map(|t| t.id.clone()).collect();
            for (i, id) in ids.iter().enumerate() {
                self.profile.set_state(id, if i % 3 == 0 { State::Done } else { State::Active });
            }
            self.profile.level = 15;
            // A party member with half of the player's quests and thirty of their own.
            let theirs = self.db.quests().iter().filter(|t| !t.m.is_empty()).skip(14).take(30).map(|t| t.id.clone());
            let shared: Vec<String> = self.db.quests().iter().filter(|t| self.profile.is_live(&t.id)).step_by(2).map(|t| t.id.clone()).collect();
            let quests = shared.into_iter().chain(theirs).map(|id| (id, 0)).collect();
            self.profile.party = vec![Mate { id: String::new(), name: "Напарник".into(), at: "2026-12-30 12:00".into(), quests }];
            let mut scan = Scan::default();
            for k in 0..23u32 {
                let loc = ["bigmap", "woods", "shoreline", "bigmap", "interchange", "factory4_day"][k as usize % 6];
                scan.raids.push(crate::logs::RaidRec { time: format!("2026-12-{:02} 2{}:1{}:00", 10 + k / 2, k % 4, k % 6), loc: loc.into(), regular: k % 7 != 0, group: k % 3 == 0, matching: Some(40.0 + k as f32 * 3.0), secs: Some(900 + k * 97) });
            }
            scan.sessions = 14;
            scan.play_secs = 61_000;
            self.scan = Some(scan);
        }
        if let Some(k) = &l.task {
            self.f_status = Status::All;
            self.cur = self.db.all.iter().position(|t| &t.k == k || &t.id == k);
        }
        // Screenshot checks can ask for the satellite view.
        if l.shot.is_some() && std::env::var_os("TS_SAT").is_some() {
            self.settings.satellite = true;
        }
        match l.page.as_deref() {
            Some("tree") => self.page = Page::Tree,
            Some("story") => {
                self.page = Page::Story;
                self.story_sel = std::env::var("TS_STORY").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            }
            Some("loot") => self.page = Page::Loot,
            Some("hideout") => self.page = Page::Hideout,
            Some("maps") => self.page = Page::Maps,
            Some("profiles") => self.page = Page::Profiles,
            Some("stats") => self.page = Page::Stats,
            Some("items") => {
                self.page = Page::Items;
                self.q = l.find.clone().unwrap_or_default();
            }
            Some("viewer") => {
                if let Some(i) = self.cur {
                    let db = self.db.clone();
                    self.open_viewer(&db.all[i], 0);
                }
            }
            _ => {}
        }
        if let Some(loc) = &l.map {
            if let Some(id) = raid::map_id(loc) {
                if l.demo {
                    self.raid = Some(RaidState {
                        loc: loc.clone(),
                        started: true,
                        token: "demo".into(),
                        pos: Some([200.0, 150.0, 4.0]),
                        at: "10:02:11".into(),
                        dir: Some([0.6, 0.8]),
                        trail: vec![[120.0, 90.0, 1.0], [160.0, 110.0, 1.0], [200.0, 150.0, 4.0]],
                    });
                }
                let task = l.task.as_ref().and(self.cur);
                // Screenshot checks can ask for the places of one item.
                let loot = std::env::var("TS_LOOT").ok().filter(|_| l.shot.is_some());
                self.open_map(id, task, None, loot);
                if let (Some(m), Some(layer)) = (&mut self.map, l.layer) {
                    m.set_layer(layer);
                }
                if let (Some(m), true, Ok(who)) = (&mut self.map, l.shot.is_some(), std::env::var("TS_WHO")) {
                    use crate::ui_map::Who;
                    m.who = match who.as_str() { "mine" => Who::Mine, "party" => Who::Party, "shared" => Who::Shared, _ => Who::All };
                }
                if let (Some(m), true) = (&mut self.map, l.shot.is_some() && std::env::var_os("TS_BOXES").is_some()) {
                    m.show = [false, false, false, false, false, true, false];
                }
                if let Some((c, j)) = std::env::var("TS_STORY_MAP").ok().filter(|_| l.shot.is_some()).and_then(|v| v.split_once(',').and_then(|(c, j)| Some((c.parse().ok()?, j.parse().ok()?)))) {
                    self.open_story_map(c, j);
                }
                if let (Some(m), Some(find)) = (&mut self.map, &l.find) {
                    m.query = find.clone();
                }
                if l.find.is_some() {
                    self.focus_found();
                }
                if let (Some(m), Some(layer)) = (&mut self.map, l.layer) {
                    m.set_layer(layer);
                }
            }
        }
    }

    pub fn asset(&self, file: &str) -> PathBuf {
        self.home.join("assets").join("photos").join(file)
    }

    pub fn icon(&self, key: &str) -> PathBuf {
        self.home.join("assets").join("icons").join(format!("{key}.webp"))
    }

    /// Mark the profile as changed: lists are rebuilt and the file is saved shortly.
    pub fn touch(&mut self) {
        self.rev += 1;
        self.save_at.get_or_insert(0.0);
    }

    pub fn save_now(&mut self) {
        self.save_at = None;
        if self.launch.shot.is_some() {
            return;
        }
        if let Err(e) = self.store.save(self.settings.profile, &self.profile) {
            self.store.note(&format!("save: {e}"));
            self.toast(format!("Не удалось сохранить профиль: {e}"));
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast_for(text.into(), 5.0);
    }

    pub fn toast_for(&mut self, text: String, secs: f64) {
        self.toasts.push(Toast { text, until: -secs, undo: None });
    }

    pub fn toast_undo(&mut self, text: impl Into<String>, undo: Undo) {
        self.toasts.push(Toast { text: text.into(), until: -9.0, undo: Some(undo) });
    }

    pub fn go(&mut self, page: Page) {
        self.page = page;
        self.show_map = false;
        self.q.clear();
        self.f_trader.clear();
        self.f_map.clear();
        // The quest list opens on what is being done right now.
        self.f_status = if page == Page::Quests { Status::Live } else { Status::All };
        self.f_loot = LootMode::Left;
        self.loot_limit = 60;
    }

    /// Open a task's card on the page it belongs to.
    pub fn jump(&mut self, i: usize) {
        let hideout = self.db.all[i].h;
        self.go(if hideout { Page::Hideout } else { Page::Quests });
        if hideout {
            self.station = self.db.all[i].id.rsplit_once('-').map(|p| p.0.to_string());
        } else if !self.profile.is_live(&self.db.all[i].id) {
            self.f_status = Status::All;
        }
        self.cur = Some(i);
        self.scroll_to_cur = true;
    }

    pub fn set_state(&mut self, id: &str, state: State) {
        self.profile.set_state(id, state);
        self.touch();
    }

    pub fn party_code(&self) -> String {
        let name = if self.profile.party_name.trim().is_empty() { "Игрок" } else { self.profile.party_name.trim() };
        crate::party::encode(name, &self.profile, &self.db)
    }

    /// Exchange with the relay of the group: at once when the player's quests changed, else every `PERIOD` seconds.
    fn sync_pump(&mut self, ctx: &egui::Context) {
        use crate::sync::{self, Group, Status};
        if self.profile.party_group.is_empty() || self.launch.shot.is_some() {
            return;
        }
        let now = ctx.input(|i| i.time);
        if let Some(result) = self.syncer.take() {
            match result {
                Ok(lines) => {
                    let fresh = sync::mates(&lines, &self.db, chrono::Local::now());
                    let count = fresh.len();
                    if sync::merge(&mut self.profile.party, fresh) {
                        self.touch();
                    }
                    self.syncer.status = Status::Ok(chrono::Local::now().format("%H:%M:%S").to_string(), count);
                }
                Err(e) => {
                    self.sync_sent.clear();
                    self.syncer.status = Status::Failed(e);
                }
            }
        }
        if self.syncer.busy() {
            return;
        }
        let code = self.party_code();
        let waited = self.syncer.last.map_or(f64::MAX, |at| now - at);
        if waited >= sync::PERIOD || (code != self.sync_sent && waited >= 3.0) {
            match Group::parse(&self.profile.party_group) {
                Ok(group) => {
                    if self.profile.party_member.is_empty() {
                        self.profile.party_member = sync::random_id();
                        self.touch();
                    }
                    self.sync_sent = code.clone();
                    self.syncer.start(group, self.profile.party_member.clone(), code, ctx, now);
                }
                Err(e) => self.syncer.status = Status::Failed(e),
            }
        }
        ctx.request_repaint_after_secs(2.0);
    }

    pub fn leave_group(&mut self) {
        if let (Ok(group), false) = (crate::sync::Group::parse(&self.profile.party_group), self.profile.party_member.is_empty()) {
            crate::sync::leave(group, self.profile.party_member.clone());
        }
        self.profile.party_group.clear();
        self.profile.party.retain(|m| m.id.is_empty());
        self.syncer.reset();
        self.sync_sent.clear();
        self.touch();
    }

    pub fn live_count(&self) -> usize {
        self.db.quests().iter().filter(|t| self.profile.is_live(&t.id)).count()
    }

    /// Names of party members who have the quest active.
    pub fn mates_with(&self, id: &str) -> Vec<&str> {
        self.profile.party.iter().filter(|m| m.has(id)).map(|m| m.name.as_str()).collect()
    }

    pub fn open_viewer(&mut self, t: &Task, idx: usize) {
        let mut items: Vec<(PathBuf, String)> = t
            .shots
            .iter()
            .map(|s| {
                let caption = if s.caption.is_empty() { "Иллюстрация" } else { &s.caption };
                (self.asset(&s.file), caption.to_string())
            })
            .collect();
        if !t.art.is_empty() {
            items.push((self.asset(&t.art), "Карточка задания".into()));
        }
        let own_from = items.len();
        items.extend(self.store.photos(self.settings.profile, &t.id).into_iter().map(|p| (p, "Мой снимок".to_string())));
        if items.is_empty() {
            return;
        }
        self.viewer = Some(Viewer { title: t.n.clone(), idx: idx.min(items.len() - 1), items, own_from, zoom: 1.0, task: t.id.clone() });
    }

    /// Take results from the background watcher.
    fn pump(&mut self) {
        while let Ok(msg) = self.watcher.msg.try_recv() {
            match msg {
                Msg::Logs(Ok(scan)) => self.on_scan(scan),
                Msg::Logs(Err(e)) => {
                    self.sync_text = e;
                    self.sync_bad = true;
                }
                Msg::Raid(state) => self.on_raid(state),
            }
        }
    }

    fn on_scan(&mut self, scan: Scan) {
        let db = self.db.clone();
        self.sync_bad = scan.sessions == 0;
        if self.settings.profile != self.settings.sync_profile {
            self.sync_text = format!("Синхронизация идёт в профиль {}", self.settings.sync_profile);
            self.scan = Some(scan);
            return;
        }
        let latest = scan.latest_pid().map(|s| s.to_string());
        match (&self.profile.pid, &latest) {
            (None, Some(l)) => {
                self.profile.pid = Some(l.clone());
                self.touch();
            }
            (Some(mine), Some(l)) if mine != l && self.profile.pid_skip.as_ref() != Some(l) && self.notice.is_none() => {
                self.notice = Some(Notice::OtherPid(l.clone()));
            }
            _ => {}
        }
        let events = scan.events_for(self.profile.pid.as_deref().unwrap_or(""));
        let unknown = events.keys().filter(|id| !db.index.contains_key(*id)).count();
        let applied = self.profile.apply_log(&events, &db);
        if applied.changes > 0 {
            self.touch();
            if self.scan.is_some() {
                self.toast(format!("Журнал игры: обновлено заданий · {}", applied.changes));
            }
        }
        if applied.reaccepted >= 3 && self.profile.wipe_seen.as_ref().is_none_or(|w| *w < applied.latest) {
            self.notice = Some(Notice::Wipe(applied.latest.clone()));
        }
        self.sync_text = if scan.sessions == 0 {
            "В папке нет сеансов игры".into()
        } else {
            format!(
                "Проверено {} · сеансов {} · квестов {}{}{}",
                chrono::Local::now().format("%H:%M:%S"),
                scan.sessions,
                events.len() - unknown,
                if unknown > 0 { format!(" · неизвестных ID {unknown}") } else { String::new() },
                if scan.skips > 0 { format!(" · недоступно папок {}", scan.skips) } else { String::new() },
            )
        };
        self.scan = Some(scan);
        self.store.backup(self.settings.profile, "").ok();
    }

    fn on_raid(&mut self, state: Option<RaidState>) {
        let prev = self.raid.take();
        let fresh = state.as_ref().is_some_and(|s| {
            s.started && prev.as_ref().is_none_or(|p| p.token != s.token || p.loc != s.loc || !p.started)
        });
        self.raid = state;
        if let (true, true, Some(s)) = (fresh, self.settings.auto_open, &self.raid) {
            if let Some(id) = raid::map_id(&s.loc) {
                if self.db.maps.get(id).is_some_and(|m| self.db.plans.contains_key(&m.plan)) {
                    self.viewer = None;
                    self.open_map(id, None, None, None);
                }
            }
        }
        if let Some(m) = &mut self.map {
            m.dirty = true;
        }
        let moved = self.raid.as_ref().and_then(|r| r.pos) != prev.as_ref().and_then(|r| r.pos);
        if moved {
            self.follow_floor();
        }
    }

    /// Map id of the raid in progress.
    pub fn raid_map(&self) -> Option<&'static str> {
        self.raid.as_ref().and_then(|r| raid::map_id(&r.loc))
    }

    /// Start a fresh copy, which swaps in the staged update, and close this one.
    pub fn restart_for_update(&mut self, ctx: &egui::Context) {
        self.save_now();
        match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--after-update").spawn()) {
            Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => self.toast_for(format!("Не удалось перезапустить программу: {e}. Закройте и откройте её вручную."), 12.0),
        }
    }

    fn nav(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("///").font(bold(17.0)).color(GREEN).italics());
            ui.label(RichText::new("Tarkov's Secretary").font(bold(16.0)).italics());
        });
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(muted("Задания и карты Таркова"));
        });
        ui.add_space(6.0);
        let width = ui.available_width();
        let raid_name = self.raid_map().and_then(|id| db.maps.get(id).map(|m| (id, m.n.clone())));
        if let (Some((id, name)), Some(r)) = (raid_name, &self.raid) {
            let label = format!("{} {name}", if r.started { "●" } else { "◷" });
            if ui.add_sized([width, 34.0], egui::Button::new(RichText::new(label).color(GREEN)).fill(SELECTED)).clicked() {
                self.open_map(id, None, None, None);
            }
        } else if let (Some(m), false) = (&self.map, self.show_map) {
            let label = format!("↶ {}", db.maps[&m.id].n);
            if ui.add_sized([width, 34.0], egui::Button::new(RichText::new(label).color(GREEN)).fill(SELECTED)).clicked() {
                self.show_map = true;
            }
        }
        if let crate::update::State::Ready { version, .. } = self.updater.state() {
            let label = RichText::new(format!("⟳ Обновить до {version}")).color(GOLD);
            if ui.add_sized([width, 34.0], egui::Button::new(label).fill(SELECTED)).on_hover_text("Обновление загружено и проверено. Программа закроется, заменит файлы и откроется снова. Без нажатия оно установится при следующем запуске.").clicked() {
                self.restart_for_update(ui.ctx());
            }
        }
        h4(ui, "Навигация");
        for page in [Page::Quests, Page::Story, Page::Tree, Page::Loot, Page::Items, Page::Hideout, Page::Maps, Page::Pinned, Page::Stats] {
            let on = self.page == page && !self.show_map;
            let text = RichText::new(page.title()).font(bold(14.0)).color(if on { GREEN } else { Color32::from_rgb(0xb9, 0xc1, 0xc3) });
            let button = egui::Button::new(text).fill(if on { SELECTED } else { Color32::TRANSPARENT }).stroke(Stroke::NONE);
            if ui.add_sized([width, 34.0], button).clicked() {
                self.go(page);
            }
        }
        let done = db.quests().iter().filter(|t| self.profile.is_done(&t.id)).count();
        let hide = db.hideout().iter().filter(|t| self.profile.is_done(&t.id)).count();
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(muted("Задания"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(format!("{done} / {}", db.quests)).monospace().color(MUTED));
            });
        });
        ui.add(egui::ProgressBar::new(done as f32 / db.quests.max(1) as f32).desired_height(6.0).fill(GREEN));
        ui.label(muted(format!("Убежище · {hide} / {}", db.hideout().len())));
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(12.0);
            let (text, color) = if self.settings.profile != self.settings.sync_profile {
                (format!("Профиль {} · авто", self.settings.sync_profile), MUTED)
            } else if self.sync_bad {
                ("⚠ Проверить Logs".to_string(), GOLD)
            } else {
                ("● Авто · журналы".to_string(), GREEN)
            };
            ui.label(RichText::new(text).size(12.0).color(color));
            ui.label(muted(format!("Активно · {}", self.live_count())));
            let on = self.page == Page::Profiles && !self.show_map;
            let label = RichText::new(format!("Профиль {}", self.settings.profile)).font(bold(14.0)).color(if on { GREEN } else { TEXT });
            if ui.add_sized([width, 36.0], egui::Button::new(label).fill(if on { SELECTED } else { Color32::TRANSPARENT })).clicked() {
                self.go(Page::Profiles);
            }
            separator(ui);
        });
    }

    fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.page.title()).font(bold(30.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.page == Page::Loot {
                    if primary(ui, "+ Свой предмет").clicked() {
                        self.custom_open = true;
                    }
                } else {
                    let mut level = self.profile.level;
                    if ui.add(egui::DragValue::new(&mut level).range(1..=100).speed(0.1)).changed() {
                        self.profile.level = level;
                        self.touch();
                    }
                    ui.label(muted("Уровень ЧВК"));
                }
            });
        });
        ui.add_space(8.0);
    }

    fn notices(&mut self, ui: &mut Ui) {
        let Some(notice) = &self.notice else { return };
        let mut action: Option<u8> = None;
        egui::Frame::new().fill(Color32::from_rgb(0x2c, 0x26, 0x18)).stroke(Stroke::new(1.0, GOLD)).corner_radius(10).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match notice {
                Notice::OtherPid(pid) => {
                    ui.label(strong("В журналах появился другой игровой профиль", 15.0));
                    ui.label(format!(
                        "Последние записи обычного режима относятся к профилю …{}. Так бывает после вайпа или входа под другим аккаунтом. \
                         Пока вы не выберете, новые события к этому профилю не применяются.",
                        &pid[pid.len().saturating_sub(6)..]
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, "Привязать и начать заново").clicked() {
                            action = Some(1);
                        }
                        if ui.button("Привязать, прогресс оставить").clicked() {
                            action = Some(2);
                        }
                        if ui.button("Не трогать").clicked() {
                            action = Some(3);
                        }
                    });
                }
                Notice::Wipe(_) => {
                    ui.label(strong("Похоже, был вайп", 15.0));
                    ui.label("Несколько сданных заданий приняты в игре заново. Можно начать профиль с чистого листа — копия текущего прогресса сохранится в папке копий.");
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, "Начать профиль заново").clicked() {
                            action = Some(4);
                        }
                        if ui.button("Оставить как есть").clicked() {
                            action = Some(5);
                        }
                    });
                }
            }
        });
        ui.add_space(8.0);
        let Some(action) = action else { return };
        match (self.notice.take(), action) {
            (Some(Notice::OtherPid(pid)), 1) => self.confirm = Some(Confirm::SwitchPid(pid, true)),
            (Some(Notice::OtherPid(pid)), 2) => self.confirm = Some(Confirm::SwitchPid(pid, false)),
            (Some(Notice::OtherPid(pid)), _) => {
                self.profile.pid_skip = Some(pid);
                self.touch();
            }
            (Some(Notice::Wipe(at)), 4) => {
                self.profile.wipe_seen = Some(at);
                self.confirm = Some(Confirm::Wipe);
            }
            (Some(Notice::Wipe(at)), _) => {
                self.profile.wipe_seen = Some(at);
                self.touch();
            }
            _ => {}
        }
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.confirm else { return };
        let (text, yes) = match c {
            Confirm::Reset => ("Удалить прогресс, заметки и снимки этого профиля? Копия прогресса сохранится в папке копий.".to_string(), "Сбросить профиль"),
            Confirm::Import(_) => ("Заменить текущий профиль данными из файла? Копия текущего прогресса сохранится в папке копий.".to_string(), "Заменить"),
            Confirm::SwitchPid(_, true) => ("Привязать профиль к новому игровому профилю и начать прогресс заново? Заметки и избранное останутся, копия сохранится.".to_string(), "Начать заново"),
            Confirm::SwitchPid(_, false) => ("Привязать профиль к новому игровому профилю и оставить текущие отметки? События нового профиля будут применяться поверх них.".to_string(), "Привязать"),
            Confirm::Wipe => ("Начать прогресс заново? Заметки и избранное останутся, копия сохранится.".to_string(), "Начать заново"),
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique("confirm")).show(ctx, |ui| {
            ui.set_width(430.0);
            ui.label(text);
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, yes).clicked() {
                    answer = Some(true);
                }
                if ui.button("Отмена").clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() {
            answer = answer.or(Some(false));
        }
        let Some(yes) = answer else { return };
        let c = self.confirm.take().unwrap();
        if !yes {
            return;
        }
        let n = self.settings.profile;
        self.save_now();
        match c {
            Confirm::Reset => {
                self.store.backup(n, "before-reset").ok();
                if let Err(e) = self.store.reset(n) {
                    self.toast(format!("Не удалось сбросить профиль: {e}"));
                    return;
                }
                self.profile = Profile::new();
                self.toast("Профиль сброшен. Копия лежит в папке копий.");
            }
            Confirm::Import(p) => {
                self.store.backup(n, "before-restore").ok();
                match self.store.import(n, *p) {
                    Ok(p) => {
                        self.profile = p;
                        self.toast("Профиль восстановлен из файла.");
                    }
                    Err(e) => self.toast(format!("Не удалось восстановить профиль: {e}")),
                }
            }
            Confirm::SwitchPid(pid, fresh) => {
                self.store.backup(n, "before-switch").ok();
                if fresh {
                    self.start_over();
                }
                self.profile.pid = Some(pid);
                self.profile.pid_skip = None;
                self.watcher.cmd.send(Cmd::Rescan).ok();
            }
            Confirm::Wipe => {
                self.store.backup(n, "before-wipe").ok();
                self.start_over();
                self.watcher.cmd.send(Cmd::Rescan).ok();
            }
        }
        self.touch();
    }

    /// Clear quest progress but keep notes, favourites, own items and the party.
    fn start_over(&mut self) {
        let old = std::mem::replace(&mut self.profile, Profile::new());
        self.profile.notes = old.notes;
        self.profile.pin = old.pin;
        self.profile.custom = old.custom;
        self.profile.party = old.party;
        self.profile.party_name = old.party_name;
        self.profile.party_group = old.party_group;
        self.profile.party_member = old.party_member;
        self.profile.pid = old.pid;
        self.profile.wipe_seen = old.wipe_seen;
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        for t in &mut self.toasts {
            if t.until < 0.0 {
                t.until = now - t.until;
            }
        }
        self.toasts.retain(|t| t.until > now);
        if self.toasts.is_empty() {
            return;
        }
        let mut undo = None;
        let mut close = None;
        egui::Area::new(egui::Id::unique("toasts")).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -22.0)).order(egui::Order::Tooltip).show(ctx, |ui| {
            for (i, t) in self.toasts.iter().enumerate() {
                egui::Frame::new().fill(Color32::from_rgb(0x26, 0x2d, 0x31)).stroke(Stroke::new(1.0, BORDER)).corner_radius(10).inner_margin(egui::Margin::symmetric(14, 9)).show(ui, |ui| {
                    ui.set_max_width(620.0);
                    ui.horizontal(|ui| {
                        ui.add(egui::Label::new(&t.text).wrap());
                        if t.undo.is_some() && chip(ui, RichText::new("Вернуть").color(GREEN)).clicked() {
                            undo = Some(i);
                        }
                        if chip(ui, "×").clicked() {
                            close = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = undo {
            let t = self.toasts.remove(i);
            match t.undo {
                Some(Undo::Custom(at, c)) => {
                    let at = at.min(self.profile.custom.len());
                    self.profile.custom.insert(at, c);
                    self.touch();
                }
                Some(Undo::Photo(path, bytes)) => {
                    if std::fs::write(&path, bytes).is_err() {
                        self.toast("Не удалось вернуть снимок.");
                    }
                }
                Some(Undo::Mate(at, m)) => {
                    let at = at.min(self.profile.party.len());
                    self.profile.party.insert(at, m);
                    self.touch();
                }
                None => {}
            }
        } else if let Some(i) = close {
            self.toasts.remove(i);
        }
        ctx.request_repaint_after_secs(0.5);
    }

    /// Pictures open over the whole window and are fitted into it.
    fn viewer_ui(&mut self, ctx: &egui::Context) {
        let Some(v) = &mut self.viewer else { return };
        let n = v.items.len();
        let (mut close, mut delete) = (false, false);
        ctx.input(|i| {
            if i.key_pressed(Key::ArrowLeft) {
                v.idx = (v.idx + n - 1) % n;
                v.zoom = 1.0;
            }
            if i.key_pressed(Key::ArrowRight) {
                v.idx = (v.idx + 1) % n;
                v.zoom = 1.0;
            }
            close |= i.key_pressed(Key::Escape);
        });
        let (path, caption) = v.items[v.idx].clone();
        let own = v.idx >= v.own_from;
        let tex = self.images.file(path.clone(), 0);
        let content = ctx.content_rect();
        egui::Area::new(egui::Id::unique("viewer")).order(egui::Order::Foreground).fixed_pos(content.min).show(ctx, |ui| {
            // The backdrop takes every click so nothing underneath reacts.
            let (rect, _) = ui.allocate_exact_size(content.size(), Sense::click_and_drag());
            ui.painter().rect_filled(rect, 0.0, Color32::from_rgb(0x08, 0x0a, 0x0b));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(16.0, 10.0))));
            let ui = &mut ui;
            ui.horizontal(|ui| {
                ui.label(strong(format!("{} · {} / {n}", v.title, v.idx + 1), 16.0));
                ui.add(egui::Label::new(muted(caption)).truncate());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Закрыть · Esc").clicked() {
                        close = true;
                    }
                    if own && ui.button("Удалить мой снимок").clicked() {
                        delete = true;
                    }
                    if ui.button("+").clicked() {
                        v.zoom = (v.zoom * 1.5).min(6.0);
                    }
                    if ui.button("−").clicked() {
                        v.zoom = (v.zoom / 1.5).max(1.0);
                    }
                    if n > 1 {
                        if ui.button("→").clicked() {
                            v.idx = (v.idx + 1) % n;
                            v.zoom = 1.0;
                        }
                        if ui.button("←").clicked() {
                            v.idx = (v.idx + n - 1) % n;
                            v.zoom = 1.0;
                        }
                    }
                });
            });
            let room = ui.available_rect_before_wrap();
            let Some(tex) = &tex else {
                ui.painter().text(room.center(), Align2::CENTER_CENTER, "Загрузка…", font(15.0), MUTED);
                return;
            };
            let size = tex.resolution_vec2();
            let fit = (room.width() / size.x).min(room.height() / size.y);
            if v.zoom <= 1.01 {
                let at = Rect::from_center_size(room.center(), size * fit);
                egui::Image::new(tex).paint_at(ui, at);
                let resp = ui.interact(at, egui::Id::unique("viewer-picture"), Sense::click());
                if resp.on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() {
                    v.zoom = 2.0;
                }
            } else {
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room));
                egui::ScrollArea::both().id_salt("viewer-scroll").auto_shrink([false, false]).show(&mut inner, |ui| {
                    let resp = ui.add(egui::Image::new(tex).fit_to_exact_size(size * fit * v.zoom).sense(Sense::click()));
                    if resp.on_hover_cursor(egui::CursorIcon::ZoomOut).clicked() {
                        v.zoom = 1.0;
                    }
                });
            }
        });
        if delete {
            if let Ok(bytes) = std::fs::read(&path) {
                if std::fs::remove_file(&path).is_ok() {
                    self.images.forget(&path);
                    self.toast_undo("Снимок удалён", Undo::Photo(path, bytes));
                }
            }
            close = true;
        }
        if close {
            self.viewer = None;
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, had_viewer: bool) {
        let (find, esc) = ctx.input(|i| (i.modifiers.command && i.key_pressed(Key::K), i.key_pressed(Key::Escape)));
        if find {
            if !self.show_map && matches!(self.page, Page::Maps | Page::Profiles | Page::Stats | Page::Hideout) && self.page != Page::Items {
                self.go(Page::Quests);
            }
            self.focus_search = true;
        }
        if esc && self.viewer.is_none() && !had_viewer && self.confirm.is_none() && self.show_map && ctx.memory(|m| m.focused().is_none()) {
            self.show_map = false;
        }
    }

    fn shot_mode(&mut self, ctx: &egui::Context) {
        let Some(path) = self.launch.shot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.shot_done.load(Ordering::Relaxed) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if !self.shot_sent && ctx.input(|i| i.time) > 3.0 && self.frames > 30 {
            self.shot_sent = true;
            let done = self.shot_done.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img: Arc<egui::ColorImage>| {
                let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                image::save_buffer(&path, &raw, img.width() as u32, img.height() as u32, image::ColorType::Rgba8).ok();
                done.store(true, Ordering::Relaxed);
            })));
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.images.begin_frame();
        self.pump();
        self.prices_pump();
        self.sync_pump(&ctx);
        if !self.update_asked && self.settings.updates {
            self.update_asked = true;
            self.updater.start(ui.ctx());
        }
        let had_viewer = self.viewer.is_some();
        self.shortcuts(&ctx, had_viewer);
        egui::Panel::left("nav").exact_size(218.0).resizable(false).frame(egui::Frame::new().fill(SIDE).inner_margin(egui::Margin::symmetric(14, 0))).show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin::symmetric(26, 18))).show(ui, |ui| {
            if self.show_map && self.map.is_some() {
                self.map_ui(ui);
                return;
            }
            self.notices(ui);
            self.header(ui);
            match self.page {
                Page::Quests | Page::Pinned => self.quests_page(ui),
                Page::Hideout => self.hideout_page(ui),
                Page::Stats => self.stats_page(ui),
                Page::Items => self.items_page(ui),
                Page::Tree => self.tree_page(ui),
                Page::Story => self.story_page(ui),
                Page::Loot => self.loot_page(ui),
                Page::Maps => self.atlas_page(ui),
                Page::Profiles => self.profiles_page(ui),
            }
        });
        if self.setup_open {
            self.setup_ui(&ctx);
        }
        self.custom_ui(&ctx);
        self.viewer_ui(&ctx);
        self.confirm_ui(&ctx);
        self.toasts_ui(&ctx);
        let now = ctx.input(|i| i.time);
        match self.save_at {
            Some(0.0) => {
                self.save_at = Some(now + 0.6);
                ctx.request_repaint_after_secs(0.7);
            }
            Some(at) if now >= at => self.save_now(),
            Some(_) => ctx.request_repaint_after_secs(0.3),
            None => {}
        }
        self.shot_mode(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.save_at.is_some() {
            self.save_now();
        }
    }
}
