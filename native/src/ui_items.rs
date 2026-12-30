//! Reference of items and keys: where to get them, what they are for, flea market prices.

use crate::app::*;
use crate::data::{norm, Db};
use crate::ui_quests::num_ru;
use egui::{vec2, Align2, Color32, CornerRadius, RichText, Sense, Stroke, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

pub const PRICES_URL: &str = "https://json.tarkov.dev/regular/prices";

#[derive(Clone, Debug, Default)]
pub struct Price {
    pub low: i64,
    pub avg: i64,
    pub change: f64,
    pub offers: i64,
}

#[derive(Default)]
pub struct ItemRef {
    pub id: String,
    pub name: String,
    hay: String,
    pub key: bool,
    /// Task and need index.
    pub needs: Vec<(usize, usize)>,
    /// Quests that ask for this key.
    pub key_tasks: Vec<usize>,
    /// Map and number of locks or loot points.
    pub locks: Vec<(String, usize)>,
    pub loot: Vec<(String, usize)>,
    pub rewards: Vec<usize>,
    /// Nothing is known but a quest reward: shown only when searched for or opened.
    pub plain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ItemFilter {
    All,
    Keys,
    Needed,
    Loot,
    Made,
}

pub struct Items {
    pub list: Vec<ItemRef>,
    pub sel: Option<usize>,
    pub filter: ItemFilter,
    pub prices: HashMap<String, Price>,
    /// When the price file was written, as text.
    pub prices_at: String,
    pub job: Option<Receiver<Result<(), String>>>,
    built_for: usize,
}

impl Default for Items {
    fn default() -> Self {
        Items { list: Vec::new(), sel: None, filter: ItemFilter::All, prices: HashMap::new(), prices_at: String::new(), job: None, built_for: usize::MAX }
    }
}

fn build(db: &Db) -> Vec<ItemRef> {
    let mut map: HashMap<&str, ItemRef> = HashMap::new();
    macro_rules! at {
        ($id:expr) => {
            map.entry($id.as_str()).or_insert_with(|| ItemRef { id: $id.clone(), ..Default::default() })
        };
    }
    for (ti, t) in db.all.iter().enumerate() {
        for (ni, need) in t.a.iter().enumerate() {
            for id in &need.ids {
                at!(id).needs.push((ti, ni));
            }
        }
        for id in &t.keys {
            let e = at!(id);
            e.key = true;
            e.key_tasks.push(ti);
        }
        for (id, _) in &t.reward {
            at!(id).rewards.push(ti);
        }
    }
    for (mid, m) in &db.maps {
        for (id, _) in &m.locks {
            let e = at!(id);
            e.key = true;
            match e.locks.iter_mut().find(|l| &l.0 == mid) {
                Some(l) => l.1 += 1,
                None => e.locks.push((mid.clone(), 1)),
            }
        }
        if db.plans.contains_key(&m.plan) {
            for (id, points) in &m.loot {
                at!(id).loot.push((mid.clone(), points.len()));
            }
        }
    }
    for id in db.ways.keys() {
        at!(id);
    }
    let mut list: Vec<ItemRef> = map
        .into_values()
        // Items that are only quest rewards would triple the list without telling where to get them.
        .filter(|e| db.items.contains_key(&e.id))
        .map(|mut e| {
            e.plain = !(e.key || !e.needs.is_empty() || !e.loot.is_empty() || db.ways.contains_key(&e.id) || db.finds.contains_key(&e.id));
            e.name = db.item(&e.id).into_owned();
            e.hay = norm(&e.name);
            e
        })
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

/// Read the flea market prices in roubles from a saved response of the price service.
pub fn read_prices(path: &Path) -> Option<HashMap<String, Price>> {
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let prices = json.get("data")?.get("prices")?.as_object()?;
    let mut out = HashMap::new();
    for (id, by_currency) in prices {
        let Some(r) = by_currency.get("RUB") else { continue };
        let n = |k: &str| r.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let price = Price { low: n("lastLowPrice") as i64, avg: n("avg24hPrice") as i64, change: n("changeLast48hPercent"), offers: n("lastOfferCount") as i64 };
        if price.low > 0 || price.avg > 0 {
            out.insert(id.clone(), price);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn file_time(path: &Path) -> Option<chrono::DateTime<chrono::Local>> {
    Some(std::fs::metadata(path).ok()?.modified().ok()?.into())
}

impl App {
    pub fn prices_file(&self) -> PathBuf {
        self.store.dir.join("prices.json")
    }

    pub fn load_prices(&mut self) {
        let file = self.prices_file();
        if let Some(prices) = read_prices(&file) {
            self.items.prices = prices;
            self.items.prices_at = file_time(&file).map(|t| t.format("%d.%m %H:%M").to_string()).unwrap_or_default();
        }
    }

    /// Prices older than an hour are refreshed when the player allowed it.
    pub fn prices_stale(&self) -> bool {
        file_time(&self.prices_file()).is_none_or(|t| (chrono::Local::now() - t).num_minutes() > 60)
    }

    /// Download the price list in the background with the system's curl; nothing about the player is sent.
    pub fn fetch_prices(&mut self, ctx: &egui::Context) {
        if self.items.job.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let (file, ctx) = (self.prices_file(), ctx.clone());
        self.items.job = Some(rx);
        std::thread::spawn(move || {
            use std::os::windows::process::CommandExt;
            let tmp = file.with_extension("download");
            let run = std::process::Command::new("curl.exe")
                .args(["--silent", "--show-error", "--fail", "--compressed", "--max-time", "45", "--user-agent", "tarkovs-secretary", "--output"])
                .arg(&tmp)
                .arg(PRICES_URL)
                .creation_flags(0x0800_0000)
                .output();
            let result = match run {
                Err(e) => Err(format!("не удалось запустить curl ({e})")),
                Ok(out) if !out.status.success() => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
                Ok(_) if read_prices(&tmp).is_none() => Err("сервис вернул неожиданный ответ".into()),
                Ok(_) => std::fs::rename(&tmp, &file).map_err(|e| e.to_string()),
            };
            std::fs::remove_file(&tmp).ok();
            tx.send(result).ok();
            ctx.request_repaint();
        });
    }

    pub fn prices_pump(&mut self) {
        let Some(result) = self.items.job.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.items.job = None;
        match result {
            Ok(()) => {
                self.load_prices();
                if self.page == Page::Items {
                    self.toast(format!("Цены обновлены · позиций {}", self.items.prices.len()));
                }
            }
            Err(e) => {
                if self.page == Page::Items {
                    self.toast_for(format!("Цены не обновились: {e}"), 9.0);
                }
            }
        }
    }

    /// Open the reference on one item.
    pub fn show_item(&mut self, id: &str) {
        self.go(Page::Items);
        self.items_ready();
        self.items.filter = ItemFilter::All;
        self.q.clear();
        self.items.sel = self.items.list.iter().position(|e| e.id == id);
        self.scroll_to_cur = true;
    }

    fn items_ready(&mut self) {
        let stamp = std::sync::Arc::as_ptr(&self.db) as usize;
        if self.items.built_for != stamp {
            self.items.list = build(&self.db);
            self.items.built_for = stamp;
            self.items.sel = None;
        }
    }

    pub fn items_page(&mut self, ui: &mut Ui) {
        self.items_ready();
        let ctx = ui.ctx().clone();
        if self.settings.prices && self.items.job.is_none() && self.launch.shot.is_none() && self.prices_stale() && !self.prices_tried {
            self.prices_tried = true;
            self.fetch_prices(&ctx);
        }
        ui.horizontal_wrapped(|ui| {
            self.search_box(ui, "Предмет или ключ…  Ctrl+K", 280.0);
            for (f, label) in [(ItemFilter::All, "Все"), (ItemFilter::Keys, "Ключи"), (ItemFilter::Needed, "Нужны для заданий"), (ItemFilter::Loot, "Есть точки лута"), (ItemFilter::Made, "Крафт и бартер")] {
                if ui.add(egui::Button::new(label).selected(self.items.filter == f)).clicked() {
                    self.items.filter = f;
                }
            }
            ui.separator();
            if ui.checkbox(&mut self.settings.prices, "Цены барахолки из сети").on_hover_text("Раз в час загружается общий список цен. О вас ничего не отправляется.").changed() {
                self.store.save_settings(&self.settings).ok();
            }
            if self.items.job.is_some() {
                ui.spinner();
            } else if chip(ui, "Обновить цены").clicked() {
                self.fetch_prices(&ctx);
            }
            ui.label(muted(if self.items.prices.is_empty() { "цен пока нет".to_string() } else { format!("цены от {}", self.items.prices_at) }));
        });
        ui.add_space(6.0);
        let db = self.db.clone();
        let q = norm(self.q.trim());
        let filter = self.items.filter;
        let rows: Vec<usize> = (0..self.items.list.len())
            .filter(|&i| {
                let e = &self.items.list[i];
                (q.is_empty() || e.hay.contains(&q))
                    && (!e.plain || !q.is_empty() || self.items.sel == Some(i))
                    && match filter {
                        ItemFilter::All => true,
                        ItemFilter::Keys => e.key,
                        ItemFilter::Needed => !e.needs.is_empty() || !e.key_tasks.is_empty(),
                        ItemFilter::Loot => !e.loot.is_empty(),
                        ItemFilter::Made => db.ways.contains_key(&e.id),
                    }
            })
            .collect();
        if !self.items.sel.is_some_and(|s| rows.contains(&s)) {
            self.items.sel = rows.first().copied();
        }
        if rows.is_empty() {
            ui.add_space(20.0);
            ui.label(muted("Ничего не найдено."));
            return;
        }
        let width = (ui.available_width() * 0.42).clamp(330.0, 540.0);
        egui::Panel::left("item-list").exact_size(width).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 })).show(ui, |ui| {
            ui.label(muted(format!("Найдено · {}", rows.len())));
            let row_h = 52.0;
            let mut area = egui::ScrollArea::vertical().id_salt("items").auto_shrink([false, false]);
            if std::mem::take(&mut self.scroll_to_cur) {
                if let Some(at) = self.items.sel.and_then(|s| rows.iter().position(|&r| r == s)) {
                    area = area.vertical_scroll_offset((at as f32 * (row_h + ui.spacing().item_spacing.y) - 2.0 * row_h).max(0.0));
                }
            }
            area.show_rows(ui, row_h, rows.len(), |ui, range| {
                for at in range {
                    let i = rows[at];
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let e = &self.items.list[i];
                    let on = self.items.sel == Some(i);
                    let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                    p.rect(rect, CornerRadius::same(9), if on { SELECTED } else if resp.hovered() { Color32::from_rgb(0x22, 0x29, 0x2b) } else { PANEL }, Stroke::new(1.0, if on { Color32::from_rgb(0xa6, 0xc4, 0x5f) } else { BORDER }), egui::StrokeKind::Inside);
                    let pic = egui::Rect::from_min_size(rect.min + vec2(8.0, 6.0), vec2(40.0, 40.0));
                    if let Some(tex) = self.images.file(self.home.join("assets").join("icons").join(format!("{}.webp", e.id)), 96) {
                        egui::Image::new(&tex).corner_radius(5).paint_at(ui, pic);
                    }
                    let price = self.items.prices.get(&e.id).map(|pr| format!("{} ₽", num_ru(if pr.avg > 0 { pr.avg } else { pr.low } as f64)));
                    let right = rect.right() - 10.0 - if price.is_some() { 92.0 } else { 0.0 };
                    let text = p.with_clip_rect(egui::Rect::from_min_max(rect.min, egui::pos2(right, rect.bottom())).intersect(ui.clip_rect()));
                    text.text(egui::pos2(rect.left() + 58.0, rect.top() + 8.0), Align2::LEFT_TOP, &e.name, bold(14.0), TEXT);
                    let mut tags = Vec::new();
                    if e.key {
                        tags.push("ключ".to_string());
                    }
                    let quests = e.needs.len() + e.key_tasks.len();
                    if quests > 0 {
                        tags.push(format!("заданий {quests}"));
                    }
                    if !e.loot.is_empty() {
                        tags.push("лут".into());
                    }
                    if db.ways.contains_key(&e.id) {
                        tags.push("крафт / бартер".into());
                    }
                    text.text(egui::pos2(rect.left() + 58.0, rect.top() + 29.0), Align2::LEFT_TOP, tags.join(" · "), font(12.0), MUTED);
                    if let Some(price) = price {
                        p.text(egui::pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, price, font(13.0), GOLD);
                    }
                    if resp.clicked() {
                        self.items.sel = Some(i);
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(13).inner_margin(20)).show(ui, |ui| {
            if let Some(i) = self.items.sel {
                egui::ScrollArea::vertical().id_salt(("item", i)).auto_shrink([false, false]).show(ui, |ui| self.item_detail(ui, i));
            }
        });
    }

    fn item_detail(&mut self, ui: &mut Ui, i: usize) {
        let db = self.db.clone();
        let e = &self.items.list[i];
        let (id, name, key) = (e.id.clone(), e.name.clone(), e.key);
        let (needs, key_tasks, locks, loot, rewards) = (e.needs.clone(), e.key_tasks.clone(), e.locks.clone(), e.loot.clone(), e.rewards.clone());
        ui.horizontal(|ui| {
            let (pic, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
            ui.painter().rect_filled(pic, CornerRadius::same(10), Color32::from_rgb(0x12, 0x16, 0x18));
            if let Some(tex) = self.images.file(self.icon(&id), 160) {
                egui::Image::new(&tex).corner_radius(10).paint_at(ui, pic);
            }
            ui.vertical(|ui| {
                ui.add(egui::Label::new(strong(&name, 21.0)).wrap());
                ui.label(muted(if key { "Ключ" } else { "Предмет" }));
                match self.items.prices.get(&id) {
                    Some(p) => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{} ₽", num_ru(if p.avg > 0 { p.avg } else { p.low } as f64))).font(bold(20.0)).color(GOLD));
                            ui.label(muted(format!("средняя за сутки · минимальная сейчас {} ₽ · предложений {}", num_ru(p.low as f64), p.offers)));
                            if p.change.abs() >= 0.1 {
                                ui.label(RichText::new(format!("{}{:.1} % за 2 дня", if p.change > 0.0 { "▲ +" } else { "▼ " }, p.change)).color(if p.change > 0.0 { GREEN } else { Color32::from_rgb(0xff, 0x8a, 0x80) }).size(13.0));
                            }
                        });
                        ui.label(muted(format!("Барахолка, PvP · {}", self.items.prices_at)));
                    }
                    None => {
                        ui.label(muted(if self.items.prices.is_empty() { "Цены не загружены." } else { "На барахолке не продаётся или цены нет." }));
                    }
                }
            });
        });

        h4(ui, "Где взять");
        let mut any = false;
        if let Some(f) = db.finds.get(&id) {
            any = true;
            if !f.containers.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(strong("Контейнеры:", 14.0));
                    for (name, n) in &f.containers {
                        crate::ui_boxes::icon(ui, name, 22.0);
                        ui.label(RichText::new(format!("{name} · {n}")).color(GOLD));
                    }
                });
            }
            if !f.spawns.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(strong("Места появления:", 14.0));
                    for (name, n) in &f.spawns {
                        ui.label(RichText::new(format!("{name} · {n}")).color(BLUE));
                    }
                });
            }
            if !f.containers.is_empty() || !f.spawns.is_empty() {
                ui.label(muted(format!("Число мест указано для локации «{}».", f.top)));
            }
            if !f.maps.is_empty() {
                ui.add_space(4.0);
                ui.label("Локации для поиска — число мест, где предмет может лежать:");
                ui.add(egui::Label::new(muted("На карте отмечаются контейнеры из списка выше и точки, где предмет лежит открыто. Общие места появления (например «Ключи») на картах не отмечены — их координат в данных нет.")).wrap());
                let most = f.maps.iter().map(|m| m.1).max().unwrap_or(1).max(1) as f32;
                for (name, n) in &f.maps {
                    let map = db.maps.iter().find(|(_, m)| &m.n == name && db.plans.contains_key(&m.plan)).map(|(k, _)| k.clone());
                    ui.horizontal(|ui| {
                        let (bar, _) = ui.allocate_exact_size(vec2(150.0, 16.0), Sense::hover());
                        ui.painter().rect_filled(bar, CornerRadius::same(4), Color32::from_rgb(0x12, 0x16, 0x18));
                        let mut fill = bar;
                        fill.set_width((bar.width() * *n as f32 / most).max(3.0));
                        ui.painter().rect_filled(fill, CornerRadius::same(4), Color32::from_rgb(0x5a, 0x74, 0x36));
                        ui.label(format!("{name} · {n}"));
                        let points = map.as_ref().map_or(0, |k| {
                            let m = &db.maps[k];
                            m.loot.get(&id).map_or(0, |p| p.len()) + f.containers.iter().map(|(kind, _)| m.boxes.get(kind).map_or(0, |b| b.len())).sum::<usize>()
                        });
                        if let Some(k) = map.filter(|_| points > 0) {
                            if chip(ui, format!("⌖ на карте · {points}")).clicked() {
                                self.open_map(&k, None, None, Some(id.clone()));
                            }
                        }
                    });
                }
                separator(ui);
            }
        }
        if !loot.is_empty() {
            any = true;
            ui.label("Точки на наших картах — предмет лежит открыто, появление не гарантировано:");
            ui.horizontal_wrapped(|ui| {
                for (mid, count) in &loot {
                    if ui.button(RichText::new(format!("⌖ {} · {count}", db.maps[mid].n)).color(GREEN)).clicked() {
                        self.open_map(mid, None, None, Some(id.clone()));
                    }
                }
            });
        }
        for (craft, place, count, mats, unlock) in db.ways.get(&id).map(|w| w.as_slice()).unwrap_or(&[]) {
            any = true;
            separator(ui);
            ui.label(strong(format!("{} · {place} · выходит {count}", if *craft { "Крафт" } else { "Бартер" }), 14.0));
            let mut cost = 0i64;
            let mut priced = true;
            ui.horizontal_wrapped(|ui| {
                for (m, n, tool) in mats {
                    let tool = tool.unwrap_or(false);
                    match self.items.prices.get(m) {
                        Some(p) if !tool => cost += ((if p.avg > 0 { p.avg } else { p.low }) as f64 * n) as i64,
                        Some(_) => {}
                        None => priced &= tool || m == "5449016a4bdc2d6f028b456f",
                    }
                    if m == "5449016a4bdc2d6f028b456f" {
                        cost += *n as i64;
                    }
                    if chip(ui, format!("{} × {}{}", db.item(m), num_ru(*n), if tool { " (инструмент)" } else { "" })).clicked() {
                        self.show_item(m);
                    }
                }
            });
            if cost > 0 {
                ui.label(muted(format!("Материалы по барахолке ≈ {} ₽{}", num_ru(cost as f64), if priced { "" } else { " · часть без цены" })));
            }
            if let Some(u) = unlock.as_ref().and_then(|u| db.index.get(u).copied()) {
                if chip(ui, format!("Открывается после «{}»", db.all[u].n)).clicked() {
                    self.jump(u);
                }
            }
        }
        if !rewards.is_empty() {
            any = true;
            separator(ui);
            ui.label("Награда за задания:");
            ui.horizontal_wrapped(|ui| {
                for &t in rewards.iter().take(12) {
                    if chip(ui, &db.all[t].n).clicked() {
                        self.jump(t);
                    }
                }
            });
        }
        if !any {
            ui.add(egui::Label::new(muted("В каталоге нет точек появления, крафта или бартера для этого предмета. Обычно такие вещи падают в случайных контейнерах или покупаются на барахолке.")).wrap());
        }

        if key {
            h4(ui, "Что открывает");
            if locks.is_empty() {
                ui.label(muted("Замок на планах не отмечен."));
            }
            ui.horizontal_wrapped(|ui| {
                for (mid, count) in &locks {
                    let Some(m) = db.maps.get(mid).filter(|m| db.plans.contains_key(&m.plan)) else { continue };
                    if ui.button(RichText::new(format!("⌖ {} · дверей {count}", m.n)).color(Color32::from_rgb(0xff, 0xa8, 0x72))).clicked() {
                        self.open_map(mid, None, None, None);
                        if let Some(map) = &mut self.map {
                            map.query = name.clone();
                            map.show[2] = true;
                        }
                        self.focus_found();
                    }
                }
            });
        }

        if !needs.is_empty() || !key_tasks.is_empty() {
            h4(ui, "Зачем нужен");
            let total: u64 = needs.iter().filter(|(t, _)| !self.profile.is_done(&db.all[*t].id)).map(|(t, n)| db.all[*t].a[*n].n).sum();
            if total > 0 {
                ui.label(format!("На невыполненные задания и убежище нужно ещё · {}", num_ru(total as f64)));
            }
            for (t, n) in &needs {
                let task = &db.all[*t];
                let need = &task.a[*n];
                ui.horizontal(|ui| {
                    let done = self.profile.is_done(&task.id);
                    if ui.add(egui::Button::new(RichText::new(format!("{}{}", if done { "✓ " } else { "" }, task.n)).color(if done { MUTED } else { TEXT })).frame(false)).clicked() {
                        self.jump(*t);
                    }
                    ui.label(muted(format!("× {}{}{}", num_ru(need.n as f64), if need.fir { " · найдено в рейде" } else { "" }, if task.h { " · убежище" } else { "" })));
                });
            }
            for &t in &key_tasks {
                let task = &db.all[t];
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new(&task.n).color(TEXT)).frame(false)).clicked() {
                        self.jump(t);
                    }
                    ui.label(muted("· нужен как ключ"));
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_are_read_and_bad_files_rejected() {
        let dir = std::env::temp_dir().join(format!("raid-prices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.json");
        std::fs::write(&file, r#"{"data":{"prices":{"a":{"RUB":{"lastLowPrice":100,"avg24hPrice":150,"changeLast48hPercent":-2.5,"lastOfferCount":7}},"b":{"USD":{"lastLowPrice":1}},"c":{"RUB":{"lastLowPrice":0,"avg24hPrice":0}}}}}"#).unwrap();
        let p = read_prices(&file).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!((p["a"].low, p["a"].avg, p["a"].offers), (100, 150, 7));
        std::fs::write(&file, "<html>").unwrap();
        assert!(read_prices(&file).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn reference_covers_keys_and_needs() {
        let home = crate::data::find_home().unwrap();
        let db = Db::load(&home.join("assets").join("data")).unwrap();
        let list = build(&db);
        assert!(list.len() > 300);
        assert!(list.iter().any(|e| e.key && !e.locks.is_empty()));
        assert!(list.iter().any(|e| !e.needs.is_empty() && !e.loot.is_empty()));
    }
}
