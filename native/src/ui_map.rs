//! Interactive map: plan, floors, marks, the player's position and nearby exits.

use crate::app::*;
use crate::data::{norm, P3};
use crate::geo;
use crate::images::Key;
use crate::profile::Profile;
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};
use regex::Regex;
use std::sync::LazyLock;

const BASE_PX: f32 = 2048.0;
const MAX_ZOOM: f32 = 40.0;
const NO_LABEL: &str = "Кл";

static ROOM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:комнат[ыауе]?|кабинет[а]?|номер[а]?|квартир[ыа]?|офис[а]?|помещения|склада|общежития)\s*(?:№|#)?\s*(\d{2,4})").unwrap()
});
static ROOM_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:№|#)\s*(\d{2,4})").unwrap());
static GATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:RB|РБ|ЗБ|ZB)-[\wА-Яа-я-]+").unwrap());

/// Short door label from the key's name: room number, wing prefix or gate code.
pub fn room_label(name: &str) -> String {
    if let Some(c) = ROOM.captures(name).or_else(|| ROOM_NO.captures(name)) {
        let lower = name.to_lowercase();
        let wing = if lower.contains("восточного") { "В" } else if lower.contains("западного") { "З" } else { "" };
        return format!("{wing}{}", &c[1]);
    }
    GATE.find(name).map(|m| m.as_str().to_string()).unwrap_or_else(|| NO_LABEL.into())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Goal,
    Pick,
    Door,
    Exit,
    Loot,
    /// A loot container.
    Box,
    /// A step of a story chapter.
    Story,
}

impl Kind {
    fn color(self) -> Color32 {
        match self {
            Kind::Goal => Color32::from_rgb(0xd4, 0xfc, 0x78),
            Kind::Pick => Color32::from_rgb(0x59, 0xe5, 0xe0),
            Kind::Door => Color32::from_rgb(0xff, 0xa8, 0x72),
            Kind::Exit => BLUE,
            Kind::Loot => Color32::from_rgb(0xff, 0xda, 0x64),
            Kind::Box => Color32::from_rgb(0xc9, 0xd1, 0xd6),
            Kind::Story => Color32::from_rgb(0xff, 0x8f, 0xc8),
        }
    }
    fn title(self) -> &'static str {
        match self {
            Kind::Goal => "Цели",
            Kind::Pick => "Предметы",
            Kind::Door => "Двери",
            Kind::Exit => "Выходы",
            Kind::Loot => "Лут",
            Kind::Box => "Контейнеры",
            Kind::Story => "Сюжет",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    Loot,
    One,
    Active,
    Todo,
    All,
}

/// Whose quests are marked when the party is not empty.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    All,
    /// The player's quests, shared ones included.
    Mine,
    /// Quests that only party members have.
    Party,
    /// Quests the player and a party member both have.
    Shared,
}

pub struct Mark {
    pub p: P3,
    /// Position on the plan as fractions of its size.
    pub f: Vec2,
    pub name: String,
    pub kind: Kind,
    pub task: Option<usize>,
    pub idx: usize,
    pub key: Option<String>,
    pub label: String,
    /// Quests that use this door's key.
    pub tasks: Vec<usize>,
    pub floors: Vec<usize>,
    pub edge: bool,
    /// A container of a kind that may hold the item looked for.
    pub gold: bool,
    hay: String,
}

pub struct MapView {
    pub id: String,
    pub task: Option<usize>,
    pub obj: Option<usize>,
    pub loot: Option<String>,
    pub scope: Scope,
    pub who: Who,
    pub layer: usize,
    pub show: [bool; 7],
    /// Story chapter whose steps are marked.
    pub story: Option<usize>,
    /// Only this kind of container is shown; empty for all.
    pub box_kind: String,
    pub only_floor: bool,
    pub query: String,
    pub sel: Option<usize>,
    pub group: Vec<usize>,
    pub marks: Vec<Mark>,
    pub zoom: f32,
    /// Plan fraction shown at the centre of the view.
    pub center: Vec2,
    pub dirty: bool,
    visible: Vec<usize>,
    visible_key: String,
    sharp: Vec<Option<(Key, Rect)>>,
    /// Visible marks on every layer, for the floor buttons.
    floor_counts: Vec<usize>,
    moved_at: f64,
    focus: Option<usize>,
}

impl MapView {
    pub fn set_layer(&mut self, layer: usize) {
        if layer != self.layer {
            self.layer = layer;
            self.sharp.clear();
            self.dirty = true;
        }
    }

    fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.center = vec2(0.5, 0.5);
        self.sharp.clear();
    }
}

fn brief(kind: &str) -> &'static str {
    match kind {
        "findQuestItem" => "Забрать",
        "plantItem" | "plantQuestItem" => "Заложить",
        "visit" => "Осмотреть",
        "shoot" => "Устранить",
        "mark" => "Пометить",
        "extract" => "Выйти",
        _ => "Цель",
    }
}

impl App {
    pub fn open_map(&mut self, id: &str, task: Option<usize>, obj: Option<usize>, loot: Option<String>) {
        let db = self.db.clone();
        let Some(m) = db.maps.get(id) else { return };
        let Some(plan) = db.plans.get(&m.plan) else {
            // Variants without their own plan fall back to the main map of the same location.
            let twin = db.maps.iter().find(|(_, o)| o.k.contains("ground-zero") && m.k.contains("ground-zero") && db.plans.contains_key(&o.plan));
            match twin {
                Some((other, _)) => self.open_map(&other.clone(), task, obj, loot),
                None => self.toast(format!("Для локации «{}» нет калиброванного плана.", m.n)),
            }
            return;
        };
        let mut marks: Vec<Mark> = Vec::new();
        let mut add = |p: P3, name: String, kind: Kind, task: Option<usize>, idx: usize| -> bool {
            if marks.iter().any(|v| v.kind == kind && v.task == task && v.idx == idx && v.name == name && v.p == p) {
                return false;
            }
            let (x, y) = geo::xy(plan, p[0], p[1]);
            let edge = !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y);
            marks.push(Mark {
                p,
                f: vec2(x as f32, y as f32),
                name,
                kind,
                task,
                idx,
                key: None,
                label: String::new(),
                tasks: Vec::new(),
                floors: geo::floors_of(plan, p),
                edge,
                gold: false,
                hay: String::new(),
            });
            true
        };
        for (ti, t) in db.quests().iter().enumerate() {
            for (k, o) in t.o.iter().enumerate() {
                for (map, p) in &o.points {
                    if map == id {
                        let item = o.p.quest_item.as_ref().map(|q| format!("{} · ", db.item(q))).unwrap_or_default();
                        let kind = if o.p.kind == "findQuestItem" { Kind::Pick } else { Kind::Goal };
                        add(*p, format!("{item}{}", o.text), kind, Some(ti), k);
                    }
                }
            }
        }
        let mut doors: Vec<(usize, String)> = Vec::new();
        for (key, p) in &m.locks {
            if add(*p, db.item(key).into_owned(), Kind::Door, None, 0) {
                doors.push((0, key.clone()));
            }
        }
        for (name, faction, p) in &m.ex {
            add(*p, format!("{name} {faction}"), Kind::Exit, None, 0);
        }
        if let Some(points) = loot.as_ref().and_then(|l| m.loot.get(l)) {
            let name = format!("{} · возможное появление", db.item(loot.as_ref().unwrap()));
            for p in points {
                add(*p, name.clone(), Kind::Loot, None, 0);
            }
        }
        // Every loot container; the kinds that may hold the item looked for come first and are marked.
        let holds: Vec<&String> = loot.as_ref().and_then(|l| db.finds.get(l)).map(|f| f.containers.iter().map(|c| &c.0).collect()).unwrap_or_default();
        let mut kinds: Vec<&String> = m.boxes.keys().collect();
        kinds.sort();
        for kind in kinds {
            for p in &m.boxes[kind] {
                add(*p, kind.clone(), Kind::Box, None, 0);
            }
        }
        let holds: Vec<String> = holds.into_iter().cloned().collect();
        for mark in marks.iter_mut().filter(|a| a.kind == Kind::Box) {
            mark.gold = holds.contains(&mark.name);
        }
        let mut door_keys = doors.into_iter().map(|d| d.1);
        for mark in marks.iter_mut() {
            if mark.kind == Kind::Door {
                let key = door_keys.next().unwrap();
                mark.label = room_label(&mark.name);
                mark.tasks = db.quests().iter().enumerate().filter(|(_, t)| t.keys.contains(&key) && (t.m.is_empty() || t.m.iter().any(|x| x == id))).map(|(i, _)| i).collect();
                mark.key = Some(key);
            }
            let mut parts = vec![mark.name.clone(), mark.label.clone()];
            if let Some(t) = mark.task {
                parts.push(db.all[t].n.clone());
                parts.extend(db.all[t].keys.iter().map(|k| db.item(k).into_owned()));
            }
            parts.extend(mark.tasks.iter().map(|&t| db.all[t].n.clone()));
            mark.hay = norm(&parts.join("\n"));
        }
        let in_raid = self.raid.as_ref().is_some_and(|r| r.started) && self.raid_map() == Some(db.maps.get_key_value(id).unwrap().0.as_str());
        let scope = if loot.is_some() { Scope::Loot } else if task.is_some() { Scope::One } else if in_raid { Scope::Active } else { Scope::Todo };
        let no_goals = !marks.iter().any(|a| a.task.is_some());
        let show = if loot.is_some() { [false, false, false, false, true, false, true] } else { [true, true, true, scope == Scope::Active || no_goals, false, false, true] };
        self.map = Some(MapView {
            id: id.to_string(),
            task,
            obj,
            loot,
            scope,
            who: Who::All,
            box_kind: String::new(),
            story: None,
            layer: 0,
            show,
            only_floor: false,
            query: String::new(),
            sel: None,
            group: Vec::new(),
            marks,
            zoom: 1.0,
            center: vec2(0.5, 0.5),
            dirty: true,
            visible: Vec::new(),
            visible_key: String::new(),
            sharp: Vec::new(),
            floor_counts: Vec::new(),
            moved_at: 0.0,
            focus: None,
        });
        self.show_map = true;
        // Start on the floor of the single objective that was asked for.
        if let Some(t) = task {
            let first = self.map.as_ref().unwrap().marks.iter().position(|a| a.task == Some(t) && obj.is_none_or(|j| a.idx == j));
            if let Some(i) = first {
                self.pick_floor(i);
            }
        }
    }

    /// Open the map of a story step with the chapter's steps on this location marked.
    pub fn open_story_map(&mut self, ci: usize, step: usize) {
        let db = self.db.clone();
        let Some(c) = db.story.get(ci) else { return };
        let Some(id) = c.steps.get(step).map(|s| s.map.clone()).filter(|m| !m.is_empty()) else { return };
        self.open_map(&id, None, None, None);
        let Some(m) = &mut self.map else { return };
        // A variant without its own plan opens its twin.
        let shown = m.id.clone();
        let plan = &db.plans[&db.maps[&shown].plan];
        m.story = Some(ci);
        m.show = [false, false, true, false, false, false, true];
        m.scope = Scope::All;
        let mut target = None;
        for (j, s) in c.steps.iter().enumerate() {
            let (true, Some(p)) = (s.map == id, s.p) else { continue };
            let (x, y) = geo::xy(plan, p[0], p[1]);
            if j == step {
                target = Some(m.marks.len());
            }
            m.marks.push(Mark {
                p,
                f: vec2(x as f32, y as f32),
                name: s.t.clone(),
                kind: Kind::Story,
                task: None,
                idx: j,
                key: None,
                // An area has no height: its mark is shown on every floor.
                label: if s.exact { String::new() } else { "≈".into() },
                tasks: Vec::new(),
                floors: if s.exact { geo::floors_of(plan, p) } else { Vec::new() },
                edge: !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y),
                gold: false,
                hay: norm(&format!("{}\n{}\n{}", s.t, s.h, c.n)),
            });
        }
        m.dirty = true;
        match target {
            Some(i) => self.focus_mark(i),
            None => self.toast(format!("Точного места для этого шага нет — открыта локация «{}».", db.maps[&shown].n)),
        }
    }

    /// The player's position on the shown map, when a raid is running there.
    fn me(&self) -> Option<(P3, Option<[f64; 2]>, &[P3], &str)> {
        let (m, r) = (self.map.as_ref()?, self.raid.as_ref()?);
        if !r.started || self.raid_map() != Some(m.id.as_str()) {
            return None;
        }
        Some((r.pos?, r.dir, &r.trail, &r.at))
    }

    /// Switch the plan to the floor of the mark.
    fn pick_floor(&mut self, i: usize) {
        let db = self.db.clone();
        let Some(m) = &mut self.map else { return };
        let plan = &db.plans[&db.maps[&m.id].plan];
        let a = &m.marks[i];
        let mut target = None;
        if !a.floors.is_empty() {
            target = Some(if a.floors.contains(&m.layer) { m.layer } else { a.floors[0] });
        } else if a.kind == Kind::Door && (a.name.contains("общежития") || a.name.contains("крыла Санатория")) {
            // Room numbers of dorms and the resort start with the floor.
            let digits: String = a.label.chars().filter(|c| c.is_ascii_digit()).collect();
            let floor = match (digits.len(), digits.chars().next()) {
                (3, Some('1')) => Some("First_Floor"),
                (3, Some('2')) => Some("Second_Floor"),
                (3, Some('3')) => Some("Third_Floor"),
                _ => None,
            };
            target = floor.and_then(|f| plan.layers.iter().position(|l| l.name == f));
        }
        if target.is_none() && geo::has_floors(plan) && !plan.layers[m.layer].extents.is_empty() {
            target = Some(0);
        }
        if let Some(layer) = target {
            // The first floor is drawn together with the ground and has no button of its own.
            m.set_layer(if floor_list(plan).contains(&layer) { layer } else { 0 });
        }
    }

    /// Show the floor the player stands on.
    pub fn follow_floor(&mut self) {
        let db = self.db.clone();
        let Some(p) = self.me().map(|m| m.0) else { return };
        let Some(m) = &mut self.map else { return };
        let plan = &db.plans[&db.maps[&m.id].plan];
        if geo::has_floors(plan) {
            m.set_layer(geo::floors_of(plan, p).first().copied().unwrap_or(0));
        }
    }

    /// Centre on the first mark that matches the search.
    pub fn focus_found(&mut self) {
        self.rebuild_visible();
        if let Some(i) = self.map.as_ref().and_then(|m| m.visible.first().copied()) {
            self.focus_mark(i);
        }
    }

    fn focus_mark(&mut self, i: usize) {
        self.pick_floor(i);
        let Some(m) = &mut self.map else { return };
        let a = &m.marks[i];
        let kind = a.kind;
        m.center = vec2(a.f.x.clamp(0.0, 1.0), a.f.y.clamp(0.0, 1.0));
        m.zoom = m.zoom.max(if kind == Kind::Door { 12.0 } else { 5.0 });
        m.sel = Some(i);
        m.group = vec![i];
        m.show[kind as usize] = true;
        m.dirty = true;
        m.moved_at = -1.0;
    }

    fn rebuild_visible(&mut self) {
        let db = self.db.clone();
        let mates: Vec<bool> = db.quests().iter().map(|t| self.profile.party.iter().any(|m| m.has(&t.id))).collect();
        let Some(m) = &mut self.map else { return };
        let key = format!("{:?}{:?}{:?}{}{}{:?}{}{}{}", m.scope, m.who, m.show, m.query, m.layer, m.only_floor, self.rev, self.profile.party.len(), m.box_kind);
        if !m.dirty && key == m.visible_key {
            return;
        }
        m.visible_key = key;
        m.dirty = false;
        let plan = &db.plans[&db.maps[&m.id].plan];
        let q = norm(m.query.trim());
        let p = &self.profile;
        m.visible = (0..m.marks.len())
            .filter(|&i| {
                let a = &m.marks[i];
                if a.kind == Kind::Box {
                    // Containers: all of them when the layer is on, else those that may hold the item looked for.
                    let wanted = if m.show[Kind::Box as usize] { m.box_kind.is_empty() || m.box_kind == a.name } else { a.gold && m.show[Kind::Loot as usize] && m.scope == Scope::Loot };
                    return wanted && (q.is_empty() || a.hay.contains(&q) || norm(&a.name).contains(&q)) && !(a.edge && (a.f.x < -0.04 || a.f.x > 1.04 || a.f.y < -0.04 || a.f.y > 1.04));
                }
                if !m.show[a.kind as usize] && !(a.kind == Kind::Door && !q.is_empty()) {
                    return false;
                }
                if !q.is_empty() && !a.hay.contains(&q) {
                    return false;
                }
                if a.kind == Kind::Door && m.scope == Scope::One && q.is_empty() && !m.task.is_some_and(|t| a.tasks.contains(&t)) {
                    return false;
                }
                if let Some(t) = a.task {
                    let id = &db.all[t].id;
                    let hidden = match m.scope {
                        Scope::One => Some(t) != m.task || m.obj.is_some_and(|j| j != a.idx),
                        Scope::Active => !p.is_live(id) && !mates[t],
                        Scope::Todo => p.is_done(id),
                        Scope::Loot => true,
                        Scope::All => false,
                    };
                    if hidden {
                        return false;
                    }
                    let theirs = mates[t] && !p.is_live(id);
                    let off = match m.who {
                        _ if matches!(m.scope, Scope::One | Scope::Loot) => false,
                        Who::All => false,
                        Who::Mine => theirs,
                        Who::Party => !theirs,
                        Who::Shared => !(mates[t] && p.is_live(id)),
                    };
                    if off {
                        return false;
                    }
                }
                if a.kind == Kind::Loot && m.scope != Scope::Loot {
                    return false;
                }
                if a.edge && (a.f.x < -0.04 || a.f.x > 1.04 || a.f.y < -0.04 || a.f.y > 1.04) {
                    return false;
                }
                true
            })
            .collect();
        m.floor_counts = (0..plan.layers.len()).map(|l| m.visible.iter().filter(|&&i| !geo::off_level(plan, &m.marks[i].floors, l)).count()).collect();
        if m.only_floor {
            let (layer, marks) = (m.layer, &m.marks);
            m.visible.retain(|&i| !geo::off_level(plan, &marks[i].floors, layer));
        }
    }

    fn map_toolbar(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        let me = self.me().map(|(p, _, _, at)| (p, at.to_string()));
        let Some(m) = &mut self.map else { return };
        let info = &db.maps[&m.id];
        let plan = &db.plans[&info.plan];
        let mut close = false;
        let mut print = false;
        let mut view_changed = false;
        let mut center_me = false;
        ui.horizontal(|ui| {
            if ui.button("← Назад").clicked() {
                close = true;
            }
            let context = match (&m.loot, m.task) {
                (Some(l), _) => db.item(l).into_owned(),
                (None, Some(t)) => db.all[t].n.clone(),
                _ => "Интерактивная карта".into(),
            };
            ui.label(strong(format!("{}   /   {context}", info.n), 18.0));
        });
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(egui::TextEdit::singleline(&mut m.query).hint_text("Номер, ключ, цель…").desired_width(200.0));
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            if search.changed() {
                m.sel = None;
                m.group.clear();
            }
            let mut scopes = Vec::new();
            if m.loot.is_some() {
                scopes.push((Scope::Loot, "Поиск лута"));
            }
            if m.task.is_some() {
                scopes.push((Scope::One, if m.obj.is_some() { "Этот этап" } else { "Этот квест" }));
            }
            scopes.extend([(Scope::Active, "Активные"), (Scope::Todo, "Не выполнены"), (Scope::All, "Все квесты")]);
            let current = scopes.iter().find(|s| s.0 == m.scope).map_or("", |s| s.1);
            egui::ComboBox::from_id_salt("scope").selected_text(current).width(140.0).show_ui(ui, |ui| {
                for (value, label) in scopes {
                    if ui.selectable_value(&mut m.scope, value, label).changed() {
                        m.sel = None;
                        m.group.clear();
                    }
                }
            });
            if !self.profile.party.is_empty() && matches!(m.scope, Scope::Active | Scope::Todo | Scope::All) {
                for (value, label, hint) in [
                    (Who::All, "Все", "Свои задания и задания напарников"),
                    (Who::Mine, "Свои", "Только ваши задания, включая общие с пати"),
                    (Who::Party, "Пати", "Задания, которые есть только у напарников — фиолетовые метки"),
                    (Who::Shared, "Общие", "Задания, активные и у вас, и у напарника — метки с фиолетовым ободком"),
                ] {
                    if ui.add(egui::Button::new(label).selected(m.who == value)).on_hover_text(hint).clicked() && m.who != value {
                        m.who = value;
                        m.sel = None;
                        m.group.clear();
                    }
                }
            }
            if ui.button("−").clicked() {
                m.zoom = (m.zoom * 0.75).max(1.0);
            }
            if ui.button("+").clicked() {
                m.zoom = (m.zoom * 1.4).min(MAX_ZOOM);
            }
            if ui.button("По размеру").clicked() {
                m.reset_view();
            }
            if plan.sat.is_some() {
                ui.separator();
                for (on, label) in [(false, "Схема"), (true, "Спутник")] {
                    if ui.add(egui::Button::new(label).selected(self.settings.satellite == on)).clicked() && self.settings.satellite != on {
                        self.settings.satellite = on;
                        view_changed = true;
                    }
                }
            }
            if chip(ui, "Печатный план").clicked() {
                print = true;
            }
        });
        let floors = floor_list(plan);
        if floors.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.label(muted("Этаж"));
                let mut layer = m.layer;
                let at = floors.iter().position(|&f| f == layer).unwrap_or(0);
                if ui.ctx().memory(|mem| mem.focused().is_none()) {
                    let step = ui.input(|i| i.key_pressed(egui::Key::PageUp) as i32 - i.key_pressed(egui::Key::PageDown) as i32);
                    layer = floors[(at as i32 + step).clamp(0, floors.len() as i32 - 1) as usize];
                }
                for &f in &floors {
                    let count = m.floor_counts.get(f).copied().unwrap_or(0);
                    let title = layer_title(plan, f);
                    let text = if count > 0 { format!("{title} · {count}") } else { title };
                    let text = if count > 0 { RichText::new(text) } else { RichText::new(text).color(MUTED) };
                    if ui.add(egui::Button::new(text).selected(f == m.layer)).on_hover_text("Точек на этаже. PageUp / PageDown — этаж выше и ниже").clicked() {
                        layer = f;
                    }
                }
                m.set_layer(layer);
            });
        }
        ui.horizontal_wrapped(|ui| {
            for kind in [Kind::Story, Kind::Goal, Kind::Pick, Kind::Door, Kind::Exit, Kind::Loot] {
                if (kind == Kind::Loot && m.loot.is_none()) || (kind == Kind::Story && m.story.is_none()) {
                    continue;
                }
                ui.checkbox(&mut m.show[kind as usize], RichText::new(kind.title().to_uppercase()).color(kind.color()).font(bold(11.5)));
            }
            if !info.boxes.is_empty() {
                ui.checkbox(&mut m.show[Kind::Box as usize], RichText::new("КОНТЕЙНЕРЫ").color(Kind::Box.color()).font(bold(11.5)));
                if m.show[Kind::Box as usize] {
                    let mut kinds: Vec<(&String, usize)> = info.boxes.iter().map(|(k, v)| (k, v.len())).collect();
                    kinds.sort_by(|a, b| b.1.cmp(&a.1));
                    let title = if m.box_kind.is_empty() { format!("Все · {}", kinds.iter().map(|k| k.1).sum::<usize>()) } else { m.box_kind.clone() };
                    egui::ComboBox::from_id_salt("box-kind").selected_text(title).width(210.0).height(420.0).show_ui(ui, |ui| {
                        if ui.selectable_label(m.box_kind.is_empty(), "Все контейнеры").clicked() {
                            m.box_kind.clear();
                        }
                        for (kind, n) in kinds {
                            ui.horizontal(|ui| {
                                crate::ui_boxes::icon(ui, kind, 22.0);
                                if ui.selectable_label(&m.box_kind == kind, format!("{kind} · {n}")).clicked() {
                                    m.box_kind = kind.clone();
                                }
                            });
                        }
                    });
                }
            }
            if geo::has_floors(plan) {
                ui.checkbox(&mut m.only_floor, "Только этот этаж");
            }
            let off = m.visible.iter().filter(|&&i| m.marks[i].edge).count();
            ui.label(muted(format!("Точек · {}{}", m.visible.len(), if off > 0 { format!(" · за краем {off}") } else { String::new() })));
            let raid_here = self.raid.as_ref().is_some_and(|r| r.started && raid_map_is(&r.loc, &m.id));
            match &me {
                Some((p, at)) => {
                    let (x, y) = geo::xy(plan, p[0], p[1]);
                    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                        ui.label(RichText::new("Координаты снимка вне границ плана").color(GOLD));
                    } else {
                        if chip(ui, RichText::new(format!("◎ Мой снимок · {at}")).color(BLUE)).clicked() {
                            center_me = true;
                        }
                        let floors = geo::floors_of(plan, *p);
                        let floor = floors.first().map_or(String::new(), |&f| format!(" · {}", layer_title(plan, f)));
                        ui.label(muted(format!("Y {} м{floor} · обновить снимком", p[2])));
                    }
                }
                None if raid_here => {
                    ui.label(muted("В рейде · сделайте снимок игры для отметки позиции"));
                }
                None => {}
            }
        });
        if close {
            self.show_map = false;
        }
        if view_changed {
            self.store.save_settings(&self.settings).ok();
        }
        if print {
            let path = self.icon(&info.k);
            self.viewer = Some(Viewer { title: info.n.clone(), items: vec![(path, "Печатный план".into())], idx: 0, own_from: 1, zoom: 1.0, task: String::new() });
        }
        if let (true, Some((p, _))) = (center_me, me) {
            let m = self.map.as_mut().unwrap();
            let (x, y) = geo::xy(plan, p[0], p[1]);
            m.center = vec2(x as f32, y as f32);
            m.zoom = m.zoom.max(3.0);
            if let Some(&f) = geo::floors_of(plan, p).first() {
                m.set_layer(f);
            } else if geo::has_floors(plan) {
                m.set_layer(0);
            }
        }
    }

    pub fn map_ui(&mut self, ui: &mut Ui) {
        self.map_toolbar(ui);
        if !self.show_map {
            return;
        }
        self.rebuild_visible();
        let width = (ui.available_width() * 0.25).clamp(270.0, 380.0);
        egui::Panel::right("map-results").exact_size(width).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 6, bottom: 0 })).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("map-results-scroll").auto_shrink([false, false]).show(ui, |ui| self.map_results(ui));
        });
        egui::CentralPanel::default().frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 6, bottom: 0 })).show(ui, |ui| {
            let foot = 22.0;
            let size = vec2(ui.available_width(), ui.available_height() - foot);
            self.map_canvas(ui, size);
            let loot = self.map.as_ref().is_some_and(|m| m.loot.is_some());
            ui.label(muted(format!(
                "Колесо — масштаб, перетаскивание — обзор, PageUp / PageDown — этажи. Приглушённые метки находятся на другом этаже.{}",
                if loot { " Лут случайный, появление не гарантировано." } else { "" }
            )));
        });
    }

    fn map_canvas(&mut self, ui: &mut Ui, size: Vec2) -> Vec<Vec<usize>> {
        let db = self.db.clone();
        let now = ui.input(|i| i.time);
        let me = self.me().map(|(p, d, trail, _)| (p, d, trail.to_vec()));
        let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
        let view = resp.rect;
        painter.rect_filled(view, CornerRadius::same(10), Color32::from_rgb(0x0e, 0x15, 0x18));
        let painter = painter.with_clip_rect(view);
        let pending_focus = self.map.as_mut().and_then(|m| m.focus.take());
        if let Some(i) = pending_focus {
            self.focus_mark(i);
        }
        let done: Vec<bool> = db.quests().iter().map(|t| self.profile.is_done(&t.id)).collect();
        let live: Vec<bool> = db.quests().iter().map(|t| self.profile.is_live(&t.id)).collect();
        let mates: Vec<bool> = db.quests().iter().map(|t| self.profile.party.iter().any(|m| m.has(&t.id))).collect();
        let ppp = ui.ctx().pixels_per_point();
        let Some(m) = &mut self.map else { return Vec::new() };
        let info = &db.maps[&m.id];
        let plan = &db.plans[&info.plan];
        let aspect = geo::aspect(plan) as f32;
        let fit = vec2((view.width() - 4.0).min((view.height() - 4.0) * aspect), 0.0);
        let fit = vec2(fit.x, fit.x / aspect);

        // Zoom around the pointer, pan by dragging.
        let before = (m.zoom, m.center);
        if let Some(pointer) = resp.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = pinch * (scroll * 0.0035).exp();
            if (factor - 1.0).abs() > 1e-4 {
                let size = fit * m.zoom;
                let under = m.center + (pointer - view.center()) / size;
                m.zoom = (m.zoom * factor).clamp(1.0, MAX_ZOOM);
                m.center = under - (pointer - view.center()) / (fit * m.zoom);
            }
        }
        if resp.dragged() {
            m.center -= resp.drag_delta() / (fit * m.zoom);
        }
        m.center = m.center.clamp(vec2(0.0, 0.0), vec2(1.0, 1.0));
        if before != (m.zoom, m.center) || m.moved_at < 0.0 {
            m.moved_at = now;
        }
        let size = fit * m.zoom;
        let plan_rect = Rect::from_center_size(view.center() + (vec2(0.5, 0.5) - m.center) * size, size);
        let to_screen = |f: Vec2| plan_rect.min + f * size;

        // Plan image.
        let layer = &plan.layers[m.layer];
        if plan.tile.is_some() {
            let mut files = vec![(plan.layers[0].file.clone(), if m.layer == 0 { Color32::WHITE } else { Color32::from_gray(110) })];
            if m.layer != 0 {
                files.push((layer.file.clone(), Color32::WHITE));
            }
            let tile = vec2(size.x / plan.cols as f32, size.y / 8.0);
            for (file, tint) in files {
                for ty in 0..8 {
                    for tx in 0..plan.cols {
                        let r = Rect::from_min_size(plan_rect.min + vec2(tx as f32 * tile.x, ty as f32 * tile.y), tile);
                        if !r.intersects(view) {
                            continue;
                        }
                        if let Some(tex) = self.images.file(self.home.join("assets").join("maps").join(format!("{file}_{tx}_{ty}.png")), 0) {
                            painter.image(tex.id(), r.expand(0.3), FULL_UV, tint);
                        }
                    }
                }
            }
        } else {
            // Satellite picture in place of the drawn ground: coarse tiles always, fine ones once zoomed in.
            let sat = plan.sat.as_ref().filter(|_| self.settings.satellite);
            if let Some(sat) = sat {
                let frame = Rect::from_min_max(to_screen(vec2(sat.frame[0] as f32, sat.frame[1] as f32)), to_screen(vec2(sat.frame[2] as f32, sat.frame[3] as f32)));
                let tint = if m.layer == 0 { Color32::WHITE } else { Color32::from_gray(120) };
                let fine = frame.width() * ppp / 8.0 > 256.0 * 1.25;
                for zoom in [3u32, 4] {
                    let Some(have) = sat.tiles.get(&zoom.to_string()).filter(|_| zoom == 3 || fine) else { continue };
                    let n = (1u32 << zoom) as f32;
                    let tile = frame.size() / n;
                    for name in have {
                        let Some((tx, ty)) = name.split_once('_').and_then(|(x, y)| Some((x.parse::<u32>().ok()?, y.parse::<u32>().ok()?))) else { continue };
                        let r = Rect::from_min_size(frame.min + vec2(tx as f32 * tile.x, ty as f32 * tile.y), tile);
                        if !r.intersects(view) {
                            continue;
                        }
                        if let Some(tex) = self.images.file(self.home.join("assets").join("sat").join(&info.plan).join(format!("{zoom}_{name}.jpg")), 0) {
                            painter.image(tex.id(), r.expand(0.3), FULL_UV, tint);
                        }
                    }
                }
            }
            let path = self.home.join("assets").join("maps").join(&plan.layers[0].file);
            // The chosen floor is drawn in full colour over a darkened ground plan.
            let mut passes: Vec<(Vec<String>, Color32)> = vec![(vec![plan.layers[0].name.clone()], if m.layer == 0 { Color32::WHITE } else { Color32::from_gray(88) })];
            if m.layer != 0 {
                passes.push((vec![layer.name.clone()], Color32::WHITE));
            }
            let base_px = if aspect >= 1.0 { [BASE_PX as u32, (BASE_PX / aspect) as u32] } else { [(BASE_PX * aspect) as u32, BASE_PX as u32] };
            let zoomed = size.x * ppp > BASE_PX * 1.15;
            let vis = plan_rect.intersect(view);
            let still = now - m.moved_at > 0.18;
            m.sharp.resize(passes.len(), None);
            for (k, (shown, tint)) in passes.into_iter().enumerate() {
                if k == 0 && sat.is_some() {
                    m.sharp[0] = None;
                    continue;
                }
                let base = Key::Svg(path.clone(), shown.clone(), [0, 0, 1_000_000, 1_000_000], base_px);
                match self.images.get(base) {
                    Some(tex) => {
                        painter.image(tex.id(), plan_rect, FULL_UV, tint);
                    }
                    None if k == 0 => {
                        painter.text(view.center(), Align2::CENTER_CENTER, "Загрузка плана…", font(14.0), MUTED);
                    }
                    None => {}
                }
                // A sharp render of the visible part once the view has been still for a moment.
                if !zoomed || vis.width() <= 8.0 || vis.height() <= 8.0 {
                    m.sharp[k] = None;
                    continue;
                }
                if still {
                    let q = |v: f32| (v.clamp(0.0, 1.0) * 1e6) as u32;
                    let region = [q((vis.left() - plan_rect.left()) / size.x), q((vis.top() - plan_rect.top()) / size.y), q((vis.right() - plan_rect.left()) / size.x), q((vis.bottom() - plan_rect.top()) / size.y)];
                    let px = [(vis.width() * ppp).min(2600.0) as u32, (vis.height() * ppp).min(2000.0) as u32];
                    let key = Key::Svg(path.clone(), shown, region, px);
                    if self.images.get(key.clone()).is_some() {
                        let f = |v: u32| v as f32 / 1e6;
                        m.sharp[k] = Some((key, Rect::from_min_max(pos2(f(region[0]), f(region[1])), pos2(f(region[2]), f(region[3])))));
                    }
                } else {
                    ui.ctx().request_repaint_after_secs(0.2);
                }
                if let Some((key, region)) = &m.sharp[k] {
                    if let Some(tex) = self.images.peek(key) {
                        let r = Rect::from_min_max(to_screen(region.min.to_vec2()), to_screen(region.max.to_vec2()));
                        painter.image(tex.id(), r, FULL_UV, tint);
                    }
                }
            }
            // Place names, skipping the ones that would overlap.
            let mut kept: Vec<Rect> = Vec::new();
            for (p, name) in &plan.labels {
                let (x, y) = geo::xy(plan, p[0], p[1]);
                let at = to_screen(vec2(x as f32, y as f32));
                if !view.contains(at) {
                    continue;
                }
                let galley = painter.layout_no_wrap(name.clone(), bold(11.5), Color32::WHITE);
                let r = Rect::from_center_size(at, galley.size() + vec2(8.0, 4.0));
                if kept.iter().any(|k| k.expand(3.0).intersects(r)) {
                    continue;
                }
                painter.rect_filled(r, CornerRadius::same(3), Color32::from_black_alpha(150));
                painter.galley(r.min + vec2(4.0, 2.0), galley, Color32::WHITE);
                kept.push(r);
            }
        }

        // Group nearby marks into one pin.
        let mut cells: Vec<Vec<usize>> = Vec::new();
        let mut cell_of: std::collections::HashMap<(u8, bool, i32, i32), usize> = std::collections::HashMap::new();
        for &i in &m.visible {
            let a = &m.marks[i];
            let f = if a.edge { a.f.clamp(vec2(0.01, 0.01), vec2(0.99, 0.99)) } else { a.f };
            let off = geo::off_level(plan, &a.floors, m.layer);
            // Doors, containers and the rest pile up separately; containers of one kind only with each other.
            let (class, step) = match a.kind {
                Kind::Door => (1u8, vec2(37.0, 26.0)),
                Kind::Box => (2 + (a.name.len() as u8 ^ a.name.bytes().fold(0u8, |h, b| h.wrapping_mul(31).wrapping_add(b))) % 250, vec2(30.0, 30.0)),
                _ => (0, vec2(26.0, 26.0)),
            };
            let cell = (class, off, (f.x * size.x / step.x).floor() as i32, (f.y * size.y / step.y).floor() as i32);
            match cell_of.get(&cell) {
                Some(&c) => cells[c].push(i),
                None => {
                    cell_of.insert(cell, cells.len());
                    cells.push(vec![i]);
                }
            }
        }
        let groups: Vec<Vec<usize>> = cells;

        // Pins: doors first, goals above, the selected group on top.
        let hover = resp.hover_pos();
        let mut hit: Option<usize> = None;
        let mut order: Vec<usize> = (0..groups.len()).collect();
        order.sort_by_key(|&g| {
            let a = &m.marks[groups[g][0]];
            (m.sel.is_some_and(|s| groups[g].contains(&s)), a.kind != Kind::Door && a.kind != Kind::Exit)
        });
        let dark = Color32::from_rgb(0x10, 0x13, 0x14);
        for &g in &order {
            let ids = &groups[g];
            let lead = ids.iter().find(|&&i| m.marks[i].kind == Kind::Pick).or_else(|| ids.iter().find(|&&i| m.marks[i].kind == Kind::Goal)).unwrap_or(&ids[0]);
            let a = &m.marks[*lead];
            let f = if a.edge { a.f.clamp(vec2(0.01, 0.01), vec2(0.99, 0.99)) } else { a.f };
            let at = to_screen(f);
            if !view.expand(30.0).contains(at) {
                continue;
            }
            let off = geo::off_level(plan, &a.floors, m.layer);
            let tag = if ids.len() > 1 {
                if ids.iter().all(|&i| m.marks[i].kind == Kind::Door) { format!("{NO_LABEL} {}", ids.len()) } else { ids.len().to_string() }
            } else {
                match a.kind {
                    Kind::Door => a.label.clone(),
                    Kind::Pick => "◆".into(),
                    Kind::Exit => "↗".into(),
                    Kind::Loot => "?".into(),
                    Kind::Box => String::new(),
                    Kind::Story => if m.story.is_some_and(|c| self.profile.story_done(&db.story[c].id, a.idx)) { "✓".into() } else { "С".into() },
                    Kind::Goal => {
                        let t = a.task.unwrap_or(0);
                        if done[t] || self.profile.obj_done(&db.all[t].id, a.idx) { "✓".into() } else { "✦".into() }
                    }
                }
            };
            // A goal that only party members have is drawn in the party colour.
            let party_only = a.task.is_some_and(|t| mates[t] && !live[t] && !done[t]);
            // A goal the player shares with a party member keeps its colour and gets a party rim.
            let shared = a.task.is_some_and(|t| mates[t] && live[t]);
            let mut color = if party_only { PARTY } else { mark_color(a) };
            let mut text_color = dark;
            if off {
                color = color.gamma_multiply(0.5);
                text_color = Color32::from_gray(200);
            }
            let galley = painter.layout_no_wrap(tag, bold(if off { 11.0 } else { 13.0 }), text_color);
            let selected = m.sel.is_some_and(|s| ids.contains(&s));
            if a.kind == Kind::Box {
                // Containers are plates with a picture of the object; a pile shows how many are under it.
                let gold = ids.iter().any(|&i| m.marks[i].gold);
                let name = ids.iter().find(|&&i| m.marks[i].gold).map_or(&a.name, |&i| &m.marks[i].name);
                let side = if off { 19.0 } else { 24.0 };
                let hovered = hover.is_some_and(|h| Rect::from_center_size(at, Vec2::splat(side + 2.0)).contains(h));
                if hovered {
                    hit = Some(g);
                }
                let r = crate::ui_boxes::badge(&painter, at, side, name, gold, selected || hovered, off);
                if ids.len() > 1 {
                    let n = painter.layout_no_wrap(ids.len().to_string(), bold(10.5), Color32::WHITE);
                    let tag = Rect::from_min_size(r.right_bottom() - vec2(n.size().x + 3.0, 9.0), n.size() + vec2(6.0, 1.0));
                    painter.rect_filled(tag, CornerRadius::same(5), Color32::from_rgb(0x0b, 0x0e, 0x10));
                    painter.galley(tag.min + vec2(3.0, 0.0), n, Color32::WHITE);
                }
                continue;
            }
            if matches!(a.kind, Kind::Goal | Kind::Pick | Kind::Loot | Kind::Story) {
                // Quest marks are drops whose tip stands on the exact spot.
                let rad = if off { 9.5 } else { 13.0 } + if galley.size().x > 16.0 { 3.0 } else { 0.0 };
                let c = at - vec2(0.0, rad * 2.1);
                let hovered = hover.is_some_and(|h| h.distance(c) <= rad + 2.0 || Rect::from_two_pos(c - vec2(rad * 0.5, 0.0), at + vec2(rad * 0.5, 0.0)).contains(h));
                if hovered {
                    hit = Some(g);
                }
                let edge = if selected || hovered {
                    Stroke::new(2.0, Color32::WHITE)
                } else if shared {
                    Stroke::new(3.0, if off { PARTY.gamma_multiply(0.6) } else { PARTY })
                } else {
                    Stroke::new(2.0, Color32::from_rgb(0x0c, 0x0f, 0x10))
                };
                let tail = vec![c + vec2(-rad * 0.866, rad * 0.5), c + vec2(rad * 0.866, rad * 0.5), at];
                painter.circle_filled(at, 2.5, Color32::from_black_alpha(120));
                painter.add(egui::Shape::convex_polygon(tail.clone(), color, edge));
                painter.circle(c, rad, color, edge);
                painter.add(egui::Shape::convex_polygon(tail, color, Stroke::NONE));
                painter.circle_filled(c, rad * 0.62, Color32::from_rgba_unmultiplied(255, 255, 255, if off { 40 } else { 90 }));
                painter.galley(c - galley.size() / 2.0, galley, text_color);
                continue;
            }
            let wide = a.kind == Kind::Door || galley.size().x > 16.0;
            let r = if wide { Rect::from_center_size(at, vec2(galley.size().x + 12.0, 23.0)) } else { Rect::from_center_size(at, Vec2::splat(if off { 20.0 } else { 25.0 })) };
            let radius = if wide { CornerRadius::same(6) } else { CornerRadius::same(13) };
            let hovered = hover.is_some_and(|h| r.contains(h));
            if hovered {
                hit = Some(g);
            }
            painter.rect(r, radius, color, Stroke::new(2.0, if selected || hovered { Color32::WHITE } else { Color32::from_rgb(0x13, 0x17, 0x19) }), egui::StrokeKind::Outside);
            painter.galley(r.center() - galley.size() / 2.0, galley, text_color);
        }
        // The player's trail and position.
        if let Some((p, dir, trail)) = &me {
            let frac = |p: &P3| {
                let (x, y) = geo::xy(plan, p[0], p[1]);
                to_screen(vec2(x as f32, y as f32))
            };
            let pts: Vec<Pos2> = trail.iter().map(frac).collect();
            if pts.len() > 1 {
                painter.line(pts.clone(), Stroke::new(2.0, Color32::from_rgba_unmultiplied(0x4d, 0xa8, 0xff, 150)));
                for q in &pts[..pts.len() - 1] {
                    painter.circle_filled(*q, 3.0, Color32::from_rgb(0x4d, 0xa8, 0xff));
                }
            }
            let at = frac(p);
            painter.circle_filled(at, 17.0, Color32::from_rgba_unmultiplied(0x16, 0x8c, 0xff, 70));
            if let Some(d) = dir {
                let ahead = frac(&[p[0] + d[0] * 5.0, p[1] + d[1] * 5.0, p[2]]);
                let v = (ahead - at).normalized();
                if v.is_finite() && v.length() > 0.5 {
                    let side = vec2(-v.y, v.x);
                    let wedge = vec![at + v * 30.0, at + v * 12.0 + side * 9.0, at + v * 12.0 - side * 9.0];
                    painter.add(egui::Shape::convex_polygon(wedge, Color32::from_rgb(0x4d, 0xa8, 0xff), Stroke::new(1.5, Color32::WHITE)));
                }
            }
            painter.circle(at, 9.0, Color32::from_rgb(0x00, 0x8c, 0xff), Stroke::new(3.0, Color32::WHITE));
        }

        if let Some(g) = hit {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let ids = groups[g].clone();
            let lines: Vec<String> = ids.iter().take(8).map(|&i| {
                let b = &m.marks[i];
                format!("{}{}", b.task.map(|t| format!("{} · ", db.all[t].n)).unwrap_or_default(), b.name)
            }).collect();
            resp.clone().on_hover_text(lines.join("\n"));
            if resp.clicked() {
                m.sel = Some(ids[0]);
                m.group = ids.clone();
                if ids.len() == 1 {
                    m.focus = None;
                    let i = ids[0];
                    self.pick_floor(i);
                }
            }
        } else if resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        groups
    }

    fn map_results(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        let me = self.me().map(|(p, _, _, _)| p);
        let Some(m) = &self.map else { return };
        let map_id = m.id.clone();
        let info = &db.maps[&map_id];
        let plan = &db.plans[&info.plan];
        let (scope, task_filter, layer) = (m.scope, m.task, m.layer);
        let mut focus: Option<usize> = None;
        let mut open_task: Option<usize> = None;
        let mut photos: Option<usize> = None;
        let mut toggle: Option<(usize, usize)> = None;
        let (mut story_toggle, mut back_to_story): (Option<String>, Option<usize>) = (None, None);
        let mut clear_group = false;

        if m.query.is_empty() && m.loot.is_none() && m.group.is_empty() {
            // Active quests of this map that have no fixed point to show.
            let here: Vec<usize> = (0..db.quests)
                .filter(|&i| {
                    let t = &db.all[i];
                    self.profile.is_live(&t.id) && t.m.contains(&map_id) && !t.o.iter().any(|o| o.points.iter().any(|p| p.0 == map_id))
                })
                .collect();
            if !here.is_empty() {
                egui::Frame::new().fill(Color32::from_rgb(0x24, 0x2d, 0x20)).corner_radius(10).inner_margin(9).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("В работе без точки на карте · {}", here.len())).color(GREEN).font(bold(14.0)));
                    for &i in &here {
                        let t = &db.all[i];
                        if ui.add(egui::Button::new(strong(&t.n, 13.5)).frame(false)).clicked() {
                            open_task = Some(i);
                        }
                        let next = t.o.iter().enumerate().find(|(j, _)| !self.profile.obj_done(&t.id, *j)).or(t.o.iter().enumerate().next());
                        if let Some((_, o)) = next {
                            ui.add(egui::Label::new(muted(format!("Без фиксированной точки · {}", o.text))).wrap());
                        }
                    }
                });
            }
            if let Some(me) = me {
                let mut exits: Vec<(f64, usize)> = m.marks.iter().enumerate().filter(|(_, a)| a.kind == Kind::Exit).map(|(i, a)| (geo::dist(a.p, me), i)).collect();
                exits.sort_by(|a, b| a.0.total_cmp(&b.0));
                if !exits.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new("Ближайшие выходы").color(BLUE).font(bold(13.5)));
                    for (d, i) in exits.into_iter().take(3) {
                        if ui.add(egui::Button::new(RichText::new(format!("↗ {} · {} м", m.marks[i].name, d.round())).color(BLUE)).frame(false)).clicked() {
                            focus = Some(i);
                        }
                    }
                }
            }
        }
        // Plain containers are too many for the list: they are read on the map, the list keeps the ones looked for.
        let mut rows: Vec<usize> = if m.group.is_empty() { m.visible.iter().copied().filter(|&i| m.marks[i].kind != Kind::Box || m.marks[i].gold || !m.box_kind.is_empty()).take(400).collect() } else { m.group.clone() };
        if !m.group.is_empty() {
            if chip(ui, "← Все точки").clicked() {
                clear_group = true;
            }
        } else {
            ui.label(muted(if me.is_some() { "Ближайшие к вам — сверху" } else { "Выберите метку или строку" }));
            let key = |i: &usize| {
                let a = &m.marks[*i];
                (geo::off_level(plan, &a.floors, layer), me.map(|p| geo::dist(a.p, p)).unwrap_or(0.0))
            };
            if me.is_some() || geo::has_floors(plan) {
                rows.sort_by(|a, b| {
                    let (ka, kb) = (key(a), key(b));
                    ka.0.cmp(&kb.0).then(ka.1.total_cmp(&kb.1))
                });
            }
        }
        if rows.is_empty() {
            ui.add_space(20.0);
            ui.label(muted("По этому фильтру точек нет. Проверьте слои и запрос."));
        }
        for &i in rows.iter().take(250) {
            let a = &m.marks[i];
            let t = a.task.map(|t| &db.all[t]);
            let finished = t.is_some_and(|t| self.profile.is_done(&t.id) || self.profile.obj_done(&t.id, a.idx));
            let off = geo::off_level(plan, &a.floors, layer);
            let action = match (a.kind, t) {
                (Kind::Door, _) => if a.label == NO_LABEL { "Замок".to_string() } else { format!("Дверь {}", a.label) },
                (_, Some(t)) => brief(&t.o[a.idx].p.kind).to_string(),
                (Kind::Loot, None) => "Возможный лут".into(),
                (Kind::Story, _) => format!("Сюжет{}", if a.label.is_empty() { "" } else { " · примерно здесь" }),
                (Kind::Box, _) => if a.gold { "Контейнер · проверить".into() } else { "Контейнер".to_string() },
                _ => a.name.clone(),
            };
            let heading = t.map_or(a.name.as_str(), |t| t.n.as_str());
            let title = format!("{}{action}{}", if finished { "✓ " } else { "" }, if a.kind == Kind::Exit { String::new() } else { format!(" · {heading}") });
            let color = if off { mark_color(a).gamma_multiply(0.55) } else { mark_color(a) };
            if ui.add(egui::Button::new(RichText::new(title).color(color).font(bold(13.5))).frame(false).wrap()).clicked() {
                focus = Some(i);
            }
            if t.is_some() {
                ui.add(egui::Label::new(RichText::new(&a.name).size(13.0)).wrap());
            }
            let keys: Vec<&String> = match (a.kind, t) {
                (Kind::Door, _) => a.key.iter().collect(),
                (_, Some(t)) => t.keys.iter().filter(|k| info.locks.iter().any(|l| &l.0 == *k) || t.m.len() == 1).collect(),
                _ => Vec::new(),
            };
            for key in keys {
                let path = self.icon(key);
                ui.horizontal(|ui| {
                    let (pic, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    if let Some(tex) = self.images.file(path, 96) {
                        egui::Image::new(&tex).paint_at(ui, pic);
                    }
                    ui.add(egui::Label::new(RichText::new(db.item(key)).color(Color32::from_rgb(0xff, 0xbe, 0x87)).size(13.0)).wrap());
                });
            }
            let mut meta = format!("{}X {}   Z {}   Y {}", if a.edge { "Край плана · " } else { "" }, a.p[0], a.p[1], a.p[2]);
            if let Some(&f) = a.floors.first() {
                meta.push_str(&format!(" · {}", layer_title(plan, f)));
            }
            if let Some(me) = me {
                let dy = a.p[2] - me[2];
                meta.push_str(&format!(" · ≈ {} м", geo::dist(a.p, me).round()));
                if dy.abs() > 2.5 {
                    meta.push_str(&format!(", {} на {} м", if dy > 0.0 { "выше" } else { "ниже" }, dy.abs().round()));
                }
            }
            ui.label(muted(meta).size(12.0));
            ui.horizontal_wrapped(|ui| {
                if let (Some(t), Some(ti)) = (t, a.task) {
                    if chip(ui, "Квест").clicked() {
                        open_task = Some(ti);
                    }
                    if !t.shots.is_empty() && chip(ui, "Фото").clicked() {
                        photos = Some(ti);
                    }
                    if !self.profile.is_done(&t.id) && chip(ui, if finished { "✓ Снять" } else { "Зачесть" }).clicked() {
                        toggle = Some((ti, a.idx));
                    }
                    let mates = self.mates_with(&t.id);
                    if !mates.is_empty() {
                        ui.label(RichText::new(format!("Пати · {}", mates.join(", "))).color(PARTY).size(12.5));
                    }
                } else if let (Kind::Story, Some(ci)) = (a.kind, m.story) {
                    let c = &db.story[ci];
                    if chip(ui, &c.n).clicked() {
                        back_to_story = Some(ci);
                    }
                    if chip(ui, if self.profile.story_done(&c.id, a.idx) { "✓ Снять" } else { "Зачесть" }).clicked() {
                        story_toggle = Some(Profile::obj_key(&c.id, a.idx));
                    }
                } else {
                    for &ti in &a.tasks {
                        let rt = &db.all[ti];
                        let wanted = match scope {
                            Scope::Active => self.profile.is_live(&rt.id),
                            Scope::One => Some(ti) == task_filter,
                            Scope::Todo => !self.profile.is_done(&rt.id),
                            _ => true,
                        };
                        if wanted && chip(ui, &rt.n).clicked() {
                            open_task = Some(ti);
                        }
                    }
                }
            });
            separator(ui);
        }
        if rows.len() > 250 {
            ui.label(muted(format!("Показаны первые 250 из {}. Уточните запрос или фильтр.", rows.len())));
        }
        if clear_group {
            let m = self.map.as_mut().unwrap();
            m.group.clear();
            m.sel = None;
        }
        if let Some(key) = story_toggle {
            let now = self.profile.story.get(&key).copied().unwrap_or(false);
            self.profile.story.insert(key, !now);
            self.touch();
        }
        if let Some(ci) = back_to_story {
            self.story_sel = ci;
            self.go(Page::Story);
        }
        if let Some((ti, j)) = toggle {
            let id = db.all[ti].id.clone();
            let now = self.profile.obj_done(&id, j);
            self.profile.obj.insert(Profile::obj_key(&id, j), !now);
            self.touch();
        }
        if let Some(i) = focus {
            self.focus_mark(i);
        }
        if let Some(ti) = photos {
            self.open_viewer(&db.all[ti], 0);
        }
        if let Some(ti) = open_task {
            self.jump(ti);
        }
    }
}

/// Layers that have a button: the base and every floor with its own picture, from the lowest up.
pub fn floor_list(plan: &crate::data::Plan) -> Vec<usize> {
    let height = |i: usize| -> f64 {
        match plan.layers[i].extents.first() {
            Some(e) if i != 0 => (e.height[0].clamp(-60.0, 120.0) + e.height[1].clamp(-60.0, 120.0)) / 2.0,
            _ => 0.0,
        }
    };
    let mut out: Vec<usize> = (0..plan.layers.len()).filter(|&i| i == 0 || plan.tile.is_some() || !plan.layers[i].extents.is_empty()).collect();
    // Ship decks and lab levels all lie above zero, so their base stays first.
    let base_first = plan.tile.is_some();
    out.sort_by(|&a, &b| match (a, b) {
        (0, _) if base_first => std::cmp::Ordering::Less,
        (_, 0) if base_first => std::cmp::Ordering::Greater,
        _ => height(a).total_cmp(&height(b)),
    });
    out
}

pub fn layer_title(plan: &crate::data::Plan, i: usize) -> String {
    let name = plan.layers[i].name.as_str();
    if i == 0 {
        let merged = plan.tile.is_none() && plan.layers.iter().skip(1).any(|l| l.extents.is_empty());
        return if merged { "Земля и 1 этаж".into() } else { geo::floor_name(name).to_string() };
    }
    let (base, deck) = match name.rsplit_once(" (") {
        Some((b, d)) if d.ends_with(')') && !b.contains('(') || d.trim_end_matches(')').parse::<i32>().is_ok() => (b, Some(d.trim_end_matches(')'))),
        _ => (name, None),
    };
    let ru = match base {
        "Helipad" => "Вертолётная площадка",
        "Gym/Canteen" => "Спортзал и столовая",
        "Archives" => "Архив",
        "Conference Room" => "Конференц-зал",
        "Cabins" => "Каюты",
        "Officers' Deck" => "Офицерская палуба",
        "Stairs (blocked)" => "Лестница (закрыта)",
        "Bridge" => "Мостик",
        "Bridge Roof" => "Крыша мостика",
        "Engine Room" => "Машинное отделение",
        "Fuel Pumps" => "Топливные насосы",
        "Storage/Security" => "Склад и охрана",
        "Second Level" => "2 уровень",
        "Technical" => "Технический",
        other => geo::floor_name(other),
    };
    match deck {
        Some(d) => format!("{d} · {ru}"),
        None => ru.to_string(),
    }
}

/// Every quest keeps its own colour on the map and in the list.
pub fn quest_color(task: usize) -> Color32 {
    const COLORS: [[u8; 3]; 12] = [
        [0xd4, 0xfc, 0x78], [0xff, 0x7e, 0xb6], [0xff, 0xc0, 0x4d], [0xb9, 0x9c, 0xff], [0x5c, 0xe6, 0xc8], [0xff, 0x8a, 0x65],
        [0x7c, 0xc4, 0xff], [0xf5, 0xe6, 0x63], [0x8c, 0xe9, 0x8a], [0xff, 0x9f, 0xf3], [0x6f, 0xe0, 0xff], [0xff, 0x6b, 0x6b],
    ];
    let c = COLORS[task % COLORS.len()];
    Color32::from_rgb(c[0], c[1], c[2])
}

fn mark_color(a: &Mark) -> Color32 {
    match (a.kind, a.task) {
        (Kind::Goal | Kind::Pick, Some(t)) => quest_color(t),
        _ => a.kind.color(),
    }
}

fn raid_map_is(loc: &str, id: &str) -> bool {
    crate::raid::map_id(loc) == Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn door_labels() {
        assert_eq!(room_label("Ключ от комнаты 206 общежития"), "206");
        assert_eq!(room_label("Ключ от комнаты 306 восточного крыла Санатория"), "В306");
        assert_eq!(room_label("Ключ от кабинета № 4"), NO_LABEL, "single digits are not room numbers");
        assert_eq!(room_label("Ключ РБ-ВО от арсенала"), "РБ-ВО");
        assert_eq!(room_label("Ключ от времянки"), NO_LABEL);
    }
}
