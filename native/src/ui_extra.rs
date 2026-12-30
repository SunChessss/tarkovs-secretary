//! Item tiles, the Kappa page, the hideout plan and statistics from the logs.

use crate::app::*;
use crate::data::Db;
use crate::profile::{Profile, State};
use crate::raid;
use crate::ui_quests::num_ru;

use egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const TILE: Vec2 = vec2(184.0, 196.0);

pub enum Tile {
    /// Index into the player's own items.
    Custom(usize),
    /// Task and the index of its need.
    Need(usize, usize),
    /// Item, needed, collected, places, found-in-raid.
    Sum(String, u64, u64, usize, bool),
}

fn stat(ui: &mut Ui, value: String, label: &str) {
    egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(14).show(ui, |ui| {
        ui.vertical(|ui| {
            ui.set_width(176.0);
            ui.label(RichText::new(value).font(bold(24.0)).color(GREEN));
            ui.add(egui::Label::new(muted(label)).truncate());
        });
    });
}

fn hours(secs: u64) -> String {
    if secs >= 3600 {
        format!("{} ч {:02} мин", secs / 3600, secs % 3600 / 60)
    } else {
        format!("{} мин", secs / 60)
    }
}

/// The game's "found in raid" mark: a tick in a ring at the corner of the item.
pub fn found_in_raid(p: &egui::Painter, c: egui::Pos2, r: f32) {
    p.circle(c, r, Color32::from_rgb(0x10, 0x13, 0x14), Stroke::new(1.6, Color32::WHITE));
    let tick = vec![c + vec2(-0.48, 0.02) * r, c + vec2(-0.12, 0.40) * r, c + vec2(0.52, -0.36) * r];
    p.line(tick, Stroke::new(1.9, Color32::WHITE));
}

struct Station {
    id: String,
    name: String,
    /// Index in the catalogue of every level, starting from the first.
    levels: Vec<usize>,
}

fn stations(db: &Db) -> Vec<Station> {
    let mut out: Vec<Station> = Vec::new();
    for (i, t) in db.hideout().iter().enumerate() {
        let Some((id, _)) = t.id.rsplit_once('-') else { continue };
        let name = t.n.rsplit_once(" · ").map_or(t.n.as_str(), |p| p.0).to_string();
        match out.iter_mut().find(|s| s.id == id) {
            Some(s) => s.levels.push(db.quests + i),
            None => out.push(Station { id: id.to_string(), name, levels: vec![db.quests + i] }),
        }
    }
    for s in &mut out {
        s.levels.sort_by_key(|&i| db.all[i].l);
    }
    out
}

impl App {
    /// Picture, name and a line below; returns the strip for controls and whether the line was clicked.
    fn tile_base(&mut self, ui: &mut Ui, icon: Option<PathBuf>, name: &str, sub: &str, raid: bool, full: bool) -> (Rect, bool, bool) {
        let (rect, _) = ui.allocate_exact_size(TILE, Sense::hover());
        if !ui.is_rect_visible(rect) {
            return (Rect::NOTHING, false, false);
        }
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        let line = if full { Color32::from_rgb(0x6f, 0x8d, 0x45) } else { BORDER };
        p.rect(rect, CornerRadius::same(12), if full { Color32::from_rgb(0x1c, 0x25, 0x19) } else { PANEL }, Stroke::new(1.0, line), egui::StrokeKind::Inside);
        let pic = Rect::from_center_size(pos2(rect.center().x, rect.top() + 48.0), vec2(72.0, 72.0));
        p.rect_filled(pic, CornerRadius::same(8), Color32::from_rgb(0x12, 0x16, 0x18));
        let icon_given = icon.is_some();
        match icon.and_then(|path| self.images.file(path, 128)) {
            Some(tex) => egui::Image::new(&tex).corner_radius(8).paint_at(ui, pic),
            None => {
                p.text(pic.center(), Align2::CENTER_CENTER, "＋", font(26.0), MUTED);
            }
        }
        if raid {
            found_in_raid(&p, pic.right_top() + vec2(-2.0, 2.0), 9.0);
        }
        if full {
            p.text(rect.right_top() + vec2(-16.0, 16.0), Align2::CENTER_CENTER, "✓", bold(16.0), GREEN);
        }
        // The picture and the name lead to the reference of items.
        let head = Rect::from_min_max(rect.min + vec2(8.0, 8.0), pos2(rect.right() - 8.0, rect.top() + 126.0));
        let opened = icon_given && ui.interact(head, ui.scope_id().with(("head", rect.min.x as i32, rect.min.y as i32)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Где найти и сколько стоит").clicked();
        let mut job = egui::text::LayoutJob::simple(name.to_string(), font(13.0), TEXT, TILE.x - 16.0);
        job.wrap.max_rows = 2;
        job.halign = egui::Align::Center;
        let galley = p.layout_job(job);
        p.galley(pos2(rect.center().x, rect.top() + 90.0), galley, TEXT);
        let sub_rect = Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + 128.0), vec2(TILE.x - 16.0, 18.0));
        let resp = ui.interact(sub_rect, ui.scope_id().with(("sub", rect.min.x as i32, rect.min.y as i32)), Sense::click());
        p.with_clip_rect(sub_rect.intersect(ui.clip_rect())).text(sub_rect.center(), Align2::CENTER_CENTER, sub, font(12.0), if resp.hovered() { GREEN } else { MUTED });
        (Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 40.0), rect.max - vec2(8.0, 8.0)), resp.clicked(), opened)
    }

    /// Minus, value, total, plus inside the strip at the bottom of a tile.
    fn tile_counter(&mut self, ui: &mut Ui, strip: Rect, key: &str, have: u64, max: u64) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 4.0;
        let mut value = have;
        if chip(ui, "−").clicked() {
            value = have.saturating_sub(1);
        }
        ui.add(egui::DragValue::new(&mut value).range(0..=max).speed(0.2));
        ui.label(muted(format!("/ {}", num_ru(max as f64))));
        if chip(ui, "+").clicked() {
            value = (have + 1).min(max);
        }
        if max > 1 && have < max && chip(ui, "✓").on_hover_text("Собрано полностью").clicked() {
            value = max;
        }
        if value != have {
            self.profile.counts.insert(key.to_string(), value);
            self.touch();
        }
    }

    fn tile(&mut self, ui: &mut Ui, tile: &Tile) -> Option<usize> {
        let db = self.db.clone();
        match tile {
            Tile::Custom(ci) => {
                let c = self.profile.custom.get(*ci)?.clone();
                let have = self.profile.amount(&c.id, c.max);
                let (strip, clicked, _) = self.tile_base(ui, None, &c.n, "Свой предмет · удалить", false, have >= c.max);
                if strip != Rect::NOTHING {
                    self.tile_counter(ui, strip, &c.id, have, c.max);
                }
                clicked.then_some(*ci)
            }
            Tile::Need(ti, ni) => {
                let t = &db.all[*ti];
                let need = &t.a[*ni];
                let key = Profile::obj_key(&t.id, need.idx);
                let done = self.profile.is_done(&t.id);
                let have = if done { need.n } else { self.profile.amount(&key, need.n) };
                let name = if need.ids.len() == 1 { db.item(&need.ids[0]).into_owned() } else { format!("{} · или ещё {}", db.item(&need.ids[0]), need.ids.len() - 1) };
                let (strip, clicked, opened) = self.tile_base(ui, Some(self.icon(&need.ids[0])), &name, &t.n, need.fir, have >= need.n);
                if opened {
                    self.show_item(&need.ids[0]);
                }
                if strip != Rect::NOTHING {
                    if done {
                        ui.painter().text(strip.center(), Align2::CENTER_CENTER, format!("Сдано · {}", num_ru(need.n as f64)), font(13.0), GREEN);
                    } else {
                        self.tile_counter(ui, strip, &key, have, need.n);
                    }
                }
                if clicked {
                    self.jump(*ti);
                }
                None
            }
            Tile::Sum(id, need, have, places, fir) => {
                let (strip, _, opened) = self.tile_base(ui, Some(self.icon(id)), &db.item(id), &format!("мест · {places}"), *fir, have >= need);
                if opened {
                    self.show_item(id);
                }
                if strip != Rect::NOTHING {
                    ui.painter().text(strip.center(), Align2::CENTER_CENTER, format!("{} / {}", num_ru(*have as f64), num_ru(*need as f64)), bold(15.0), TEXT);
                }
                None
            }
        }
    }

    pub fn tile_grid(&mut self, ui: &mut Ui, tiles: &[Tile], salt: &str) {
        let gap = 8.0;
        let per_row = ((ui.available_width() + gap) / (TILE.x + gap)).floor().max(1.0) as usize;
        let mut remove = None;
        egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show_rows(ui, TILE.y, tiles.len().div_ceil(per_row), |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for tile in tiles.iter().skip(row * per_row).take(per_row) {
                        if let Some(ci) = self.tile(ui, tile) {
                            remove = Some(ci);
                        }
                    }
                });
            }
        });
        if let Some(ci) = remove.filter(|&ci| ci < self.profile.custom.len()) {
            let c = self.profile.custom.remove(ci);
            self.touch();
            self.toast_undo(format!("Удалено · {}", c.n), Undo::Custom(ci, c));
        }
    }

    fn station_level(&self, db: &Db, s: &Station) -> usize {
        s.levels.iter().take_while(|&&i| self.profile.is_done(&db.all[i].id)).count()
    }

    pub fn hideout_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        let list = stations(&db);
        let level: Vec<usize> = list.iter().map(|s| self.station_level(&db, s)).collect();
        // Whether the next level of a station can be built now.
        let open: Vec<bool> = list.iter().zip(&level).map(|(s, &l)| s.levels.get(l).is_some_and(|&i| db.all[i].req.iter().all(|r| self.profile.met(&r.0, &r.1)))).collect();
        let built: usize = level.iter().sum();
        let total: usize = list.iter().map(|s| s.levels.len()).sum();
        ui.horizontal_wrapped(|ui| {
            ui.label(muted(format!("Построено уровней · {built} из {total}")));
            ui.label(RichText::new(format!("можно строить сейчас · {}", open.iter().filter(|o| **o).count())).color(GREEN).size(13.0));
            ui.label(muted("Щёлкните зону, чтобы увидеть требования и изменить уровень. Игра не пишет уровни убежища в журнал, поэтому они отмечаются вручную."));
        });
        ui.add_space(4.0);
        let sel = self.station.as_ref().and_then(|id| list.iter().position(|s| &s.id == id));
        if let Some(si) = sel {
            egui::Panel::right("station").exact_size(360.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(14).outer_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 })).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.station_info(ui, &list, si, &level));
            });
        }
        // Stations a selected one waits for.
        let wanted: Vec<usize> = sel
            .and_then(|si| list[si].levels.get(level[si]))
            .map(|&i| db.all[i].req.iter().filter_map(|r| list.iter().position(|s| r.0.rsplit_once('-').is_some_and(|p| p.0 == s.id))).collect())
            .unwrap_or_default();
        egui::ScrollArea::vertical().id_salt("hideout-plan").auto_shrink([false, false]).show(ui, |ui| {
            let cell = vec2(176.0, 150.0);
            let gap = 14.0;
            let per_row = ((ui.available_width() + gap) / (cell.x + gap)).floor().max(1.0) as usize;
            let rows = list.len().div_ceil(per_row);
            let (area, _) = ui.allocate_exact_size(vec2(per_row as f32 * (cell.x + gap) - gap, rows as f32 * (cell.y + gap) + 10.0), Sense::hover());
            let rect_of = |i: usize| Rect::from_min_size(area.min + vec2((i % per_row) as f32 * (cell.x + gap), (i / per_row) as f32 * (cell.y + gap)), cell);
            let p = ui.painter().clone();
            // Corridors of the bunker between the rows of rooms.
            for row in 0..rows {
                let y = rect_of(row * per_row).bottom() + gap / 2.0;
                p.hline(area.x_range(), y, Stroke::new(gap - 6.0, Color32::from_rgb(0x16, 0x1b, 0x1d)));
            }
            if let Some(si) = sel {
                for &w in &wanted {
                    p.line_segment([rect_of(si).center(), rect_of(w).center()], Stroke::new(2.0, GOLD.gamma_multiply(0.7)));
                }
            }
            for (i, s) in list.iter().enumerate() {
                let r = rect_of(i);
                let resp = ui.interact(r, ui.scope_id().with(("station", i)), Sense::click());
                let (lvl, max) = (level[i], s.levels.len());
                let share = lvl as f32 / max as f32;
                let tone = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * share) as u8;
                let fill = Color32::from_rgb(tone(0x15, 0x24), tone(0x19, 0x33), tone(0x1b, 0x1f));
                let line = if sel == Some(i) { Color32::WHITE } else if wanted.contains(&i) { GOLD } else if lvl == max { Color32::from_rgb(0xa6, 0xc4, 0x5f) } else if open[i] { GREEN.gamma_multiply(0.6) } else { BORDER };
                p.rect(r, CornerRadius::same(10), if resp.hovered() { fill.gamma_multiply(1.25) } else { fill }, Stroke::new(if sel == Some(i) { 2.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
                // The picture grows with the level: one more lit module per level.
                let stage = Rect::from_min_max(r.min + vec2(12.0, 12.0), pos2(r.right() - 12.0, r.top() + 78.0));
                p.rect_filled(stage, CornerRadius::same(6), Color32::from_rgb(0x0d, 0x10, 0x12));
                let unit = ((stage.width() - 12.0) / max.max(3) as f32).min(44.0);
                for k in 0..max {
                    let h = 22.0 + 30.0 * (k + 1) as f32 / max as f32;
                    let b = Rect::from_min_max(pos2(stage.left() + 6.0 + k as f32 * unit, stage.bottom() - 6.0 - h), pos2(stage.left() + k as f32 * unit + unit, stage.bottom() - 6.0));
                    if k < lvl {
                        p.rect_filled(b, CornerRadius::same(3), Color32::from_rgb(0x5d, 0x78, 0x35));
                        let lamps = (h / 12.0) as usize;
                        for w in 0..lamps {
                            p.rect_filled(Rect::from_center_size(pos2(b.center().x, b.bottom() - 8.0 - w as f32 * 11.0), vec2(b.width() - 10.0, 4.0)), 1.0, GREEN);
                        }
                    } else {
                        p.rect_stroke(b, CornerRadius::same(3), Stroke::new(1.0, Color32::from_rgb(0x3a, 0x42, 0x45)), egui::StrokeKind::Inside);
                    }
                }
                if lvl == 0 {
                    p.text(stage.right_top() + vec2(-6.0, 5.0), Align2::RIGHT_TOP, "не построено", font(11.0), MUTED);
                } else if lvl == max {
                    p.text(stage.right_top() + vec2(-6.0, 5.0), Align2::RIGHT_TOP, "★ максимум", font(11.0), GOLD);
                }
                p.with_clip_rect(r.shrink(8.0)).text(pos2(r.left() + 12.0, r.top() + 86.0), Align2::LEFT_TOP, &s.name, bold(14.0), TEXT);
                let state = if lvl == max { ("готово".to_string(), MUTED) } else if open[i] { (format!("можно строить ур. {}", lvl + 1), GREEN) } else { (format!("ур. {} закрыт", lvl + 1), GOLD) };
                p.text(pos2(r.left() + 12.0, r.top() + 108.0), Align2::LEFT_TOP, state.0, font(12.0), state.1);
                p.text(pos2(r.left() + 12.0, r.top() + 126.0), Align2::LEFT_TOP, format!("уровень {lvl} / {max}"), font(12.0), MUTED);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.station = if sel == Some(i) { None } else { Some(s.id.clone()) };
                }
            }
        });
    }

    fn station_info(&mut self, ui: &mut Ui, list: &[Station], si: usize, level: &[usize]) {
        let db = self.db.clone();
        let s = &list[si];
        let (lvl, max) = (level[si], s.levels.len());
        let mut set = None;
        ui.horizontal(|ui| {
            ui.add(egui::Label::new(strong(&s.name, 19.0)).wrap());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chip(ui, "×").clicked() {
                    self.station = None;
                }
            });
        });
        ui.horizontal(|ui| {
            if ui.add_enabled(lvl > 0, egui::Button::new("−")).on_hover_text("Понизить уровень").clicked() {
                set = Some(lvl - 1);
            }
            ui.label(strong(format!("Уровень {lvl} из {max}"), 15.0));
            if ui.add_enabled(lvl < max, egui::Button::new("+")).on_hover_text("Отметить следующий уровень построенным").clicked() {
                set = Some(lvl + 1);
            }
        });
        ui.horizontal(|ui| {
            for k in 0..=max {
                if ui.add(egui::Button::new(k.to_string()).selected(k == lvl).small()).clicked() {
                    set = Some(k);
                }
            }
        });
        if let Some(target) = set {
            for (k, &i) in s.levels.iter().enumerate() {
                let id = db.all[i].id.clone();
                let want = k < target;
                if self.profile.is_done(&id) != want {
                    self.profile.set_state(&id, if want { State::Done } else { State::Idle });
                }
            }
            self.touch();
            return;
        }
        let Some(&next) = s.levels.get(lvl) else {
            ui.add_space(8.0);
            ui.label(RichText::new("★ Зона построена полностью").color(GOLD));
            return;
        };
        let t = &db.all[next];
        h4(ui, &format!("Для уровня {} нужны зоны", lvl + 1));
        if t.req.is_empty() {
            ui.label(muted("Другие зоны не требуются."));
        }
        for (rid, statuses) in &t.req {
            let Some(other) = db.task(rid) else { continue };
            let ok = self.profile.met(rid, statuses);
            let text = RichText::new(format!("{} {}", if ok { "✓" } else { "🔒" }, other.n)).color(if ok { GREEN } else { GOLD });
            if ui.add(egui::Button::new(text).frame(false)).clicked() {
                self.station = rid.rsplit_once('-').map(|p| p.0.to_string());
            }
        }
        h4(ui, &format!("Материалы · {}", t.a.len()));
        if t.a.is_empty() {
            ui.label(muted("Материалы не нужны."));
        }
        for ni in 0..t.a.len() {
            self.need_row(ui, next, ni, false);
        }
        // What is still to be gathered for all remaining levels of the station.
        let later: usize = s.levels.iter().skip(lvl + 1).map(|&i| db.all[i].a.len()).sum();
        if later > 0 {
            ui.label(muted(format!("На следующих уровнях понадобится ещё позиций · {later}")));
        }
        ui.add_space(6.0);
        if primary(ui, &format!("Отметить уровень {} построенным", lvl + 1)).clicked() {
            self.set_state(&t.id.clone(), State::Done);
        }
    }

    pub fn stats_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        let Some(scan) = &self.scan else {
            ui.add_space(20.0);
            ui.label(muted("Статистика собирается из журналов игры. Журналы ещё не прочитаны — проверьте папку Logs в разделе «Профили»."));
            return;
        };
        let raids = &scan.raids;
        let timed: Vec<u32> = raids.iter().filter_map(|r| r.secs).collect();
        let in_raids: u64 = timed.iter().map(|s| *s as u64).sum();
        let waits: Vec<f32> = raids.iter().filter_map(|r| r.matching).collect();
        let group = raids.iter().filter(|r| r.group).count();
        let regular = raids.iter().filter(|r| r.regular).count();
        let (mut done, mut failed) = (0, 0);
        let pid = self.profile.pid.clone().unwrap_or_default();
        for e in scan.timeline.iter().filter(|e| e.pid.is_empty() || e.pid == pid) {
            match e.state {
                "done" => done += 1,
                "failed" => failed += 1,
                _ => {}
            }
        }
        let first = raids.iter().map(|r| r.time.as_str()).min().unwrap_or("");
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add(egui::Label::new(muted(format!(
                "Собрано из журналов игры на этом компьютере{}. Игра хранит журналы не вечно, поэтому счёт идёт только по сохранившимся сеансам.",
                if first.is_empty() { String::new() } else { format!(" с {}", &first[..10]) }
            ))).wrap());
            ui.add_space(4.0);
            let cards: Vec<(String, &str)> = vec![
                (raids.len().to_string(), "рейдов"),
                (hours(in_raids), "в рейдах"),
                (if timed.is_empty() { "—".into() } else { format!("{} мин", in_raids / timed.len() as u64 / 60) }, "средний рейд"),
                (timed.iter().max().map_or("—".into(), |s| format!("{} мин", s / 60)), "самый долгий рейд"),
                (if raids.is_empty() { "—".into() } else { format!("{} %", group * 100 / raids.len()) }, "рейдов в группе"),
                (if waits.is_empty() { "—".into() } else { format!("{:.0} с", waits.iter().sum::<f32>() / waits.len() as f32) }, "среднее ожидание матча"),
                (scan.sessions.to_string(), "запусков игры"),
                (hours(scan.play_secs), "игра была открыта"),
                (format!("{regular} / {}", raids.len() - regular), "рейдов PvP / PvE"),
                (done.to_string(), "заданий сдано"),
                (failed.to_string(), "заданий провалено"),
                (self.profile.level.to_string(), "уровень ЧВК (из профиля)"),
            ];
            // Rows are laid out by hand: an overflowing row would stretch everything below it.
            let per_row = ((ui.available_width() + 8.0) / 214.0).floor().max(1.0) as usize;
            for row in cards.chunks(per_row) {
                ui.horizontal(|ui| {
                    for (value, label) in row {
                        stat(ui, value.clone(), label);
                    }
                });
            }
            if raids.is_empty() {
                ui.add_space(10.0);
                ui.label(muted("В сохранившихся журналах рейдов нет."));
                return;
            }
            let name = |loc: &str| raid::map_id(loc).and_then(|id| db.maps.get(id)).map_or(loc.to_string(), |m| m.n.clone());
            let mut by_map: BTreeMap<String, (usize, u64, usize)> = BTreeMap::new();
            for r in raids {
                let e = by_map.entry(name(&r.loc)).or_default();
                e.0 += 1;
                if let Some(s) = r.secs {
                    e.1 += s as u64;
                    e.2 += 1;
                }
            }
            let mut maps: Vec<_> = by_map.into_iter().collect();
            maps.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
            let top = maps[0].1 .0 as f32;
            let half = (ui.available_width() - 28.0) / 2.0;
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                ui.set_width(half);
                h4(ui, "Рейды по локациям");
                for (map, (count, secs, timed)) in &maps {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
                    let bar = Rect::from_min_size(rect.min + vec2(150.0, 5.0), vec2((rect.width() - 290.0).max(20.0) * *count as f32 / top, 16.0));
                    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, map, font(13.5), TEXT);
                    ui.painter().rect_filled(bar, CornerRadius::same(4), Color32::from_rgb(0x7f, 0xa0, 0x58));
                    let avg = if *timed > 0 { format!(" · в среднем {} мин", secs / *timed as u64 / 60) } else { String::new() };
                    ui.painter().text(pos2(bar.right() + 8.0, rect.center().y), Align2::LEFT_CENTER, format!("{count}{avg}"), font(13.0), MUTED);
                }
                h4(ui, "Рейды по дням · последние 14 дней с игрой");
                let mut days: BTreeMap<&str, usize> = BTreeMap::new();
                for r in raids {
                    *days.entry(&r.time[..10]).or_default() += 1;
                }
                let days: Vec<_> = days.into_iter().rev().take(14).collect::<Vec<_>>().into_iter().rev().collect();
                let peak = days.iter().map(|d| d.1).max().unwrap_or(1) as f32;
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 130.0), Sense::hover());
                let step = (rect.width() / days.len().max(1) as f32).min(60.0);
                for (k, (day, count)) in days.iter().enumerate() {
                    let x = rect.left() + k as f32 * step;
                    let h = 86.0 * *count as f32 / peak;
                    ui.painter().rect_filled(Rect::from_min_max(pos2(x + 4.0, rect.bottom() - 22.0 - h), pos2(x + step - 4.0, rect.bottom() - 22.0)), CornerRadius::same(3), Color32::from_rgb(0x7f, 0xa0, 0x58));
                    ui.painter().text(pos2(x + step / 2.0, rect.bottom() - 26.0 - h), Align2::CENTER_BOTTOM, count.to_string(), font(12.0), TEXT);
                    ui.painter().text(pos2(x + step / 2.0, rect.bottom() - 4.0), Align2::CENTER_BOTTOM, format!("{}.{}", &day[8..10], &day[5..7]), font(11.0), MUTED);
                }
                });
                ui.add_space(12.0);
                ui.vertical(|ui| {
                ui.set_width(half);
                h4(ui, "Последние рейды");
                egui::Grid::new("raids").num_columns(4).spacing(vec2(16.0, 6.0)).striped(true).show(ui, |ui| {
                    for r in raids.iter().rev().take(16) {
                        ui.label(muted(format!("{}.{} {}", &r.time[8..10], &r.time[5..7], &r.time[11..16])));
                        ui.label(name(&r.loc));
                        ui.label(r.secs.map_or("—".to_string(), |s| format!("{} мин", s / 60)));
                        ui.label(muted(format!("{}{}", if r.group { "группа" } else { "соло" }, if r.regular { "" } else { " · PvE" })));
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                ui.add(egui::Label::new(muted("Чего в журналах нет: убийств, смертей и исхода рейда, заработка, опыта, навыков и уровней убежища. Игра отправляет их на сервер и на диск не пишет, поэтому здесь они не показаны. Длительность рейда — время от старта до возврата в меню.")).wrap());
                });
            });
        });
    }
}
