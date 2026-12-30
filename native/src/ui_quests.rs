//! Quest, hideout and favourites lists with the task card.

use crate::app::*;
use crate::data::{norm, Db, Task};

use crate::profile::{Profile, State};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Key, Rect, RichText, Sense, Stroke, Ui};

const ROW: f32 = 70.0;

pub fn num_ru(v: f64) -> String {
    let whole = v.abs().trunc() as u64;
    let digits = whole.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{a0}');
        }
        out.push(c);
    }
    let frac = v.abs().fract();
    if frac > 1e-9 {
        out.push_str(format!("{frac:.2}").trim_start_matches('0').trim_end_matches('0'));
    }
    if v < 0.0 {
        out.insert(0, '−');
    }
    out
}

fn skill_tip(skill: &str) -> &'static str {
    match skill {
        "Attention" => "Обыскивайте ещё не открытые контейнеры, последовательно раскрывая содержимое. Проверяйте прогресс навыка после рейда.",
        "Vitality" => "Прогресс идёт при получении повреждений и кровотечениях. Берите средства остановки обоих типов кровотечения и аптечку.",
        "Health" => "Развивайте силу, выносливость и жизнеспособность в рейдах. Чередуйте передвижение с лёгким и тяжёлым рюкзаком.",
        "StressResistance" => "Навык растёт при получении урона и болевом шоке. Проверяйте шкалу в разделе навыков ЧВК.",
        "Charisma" => "Обыскивайте контейнеры и подбирайте найденные предметы. Прокачка связана с навыками поиска и внимательности.",
        _ => "Проверяйте вкладку навыков ЧВК.",
    }
}

/// Practical notes for one objective, derived from its parameters.
pub fn hints(db: &Db, t: &Task, j: usize) -> Vec<String> {
    let o = &t.o[j];
    let d = &o.p;
    let items = |ids: &[String]| ids.iter().map(|i| db.item(i).into_owned()).collect::<Vec<_>>().join(", ");
    let mut a: Vec<String> = Vec::new();
    if let Some(skill) = &d.skill {
        a.push(format!("Требуется уровень {}. {}", d.level.unwrap_or(0), skill_tip(skill)));
    }
    if let Some(ll) = &d.ll {
        let n = |i: usize| ll.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0);
        let cur = ll.get(3).and_then(|v| v.as_str()).unwrap_or("");
        a.push(format!(
            "Проверьте все три порога · уровень ЧВК {}, репутация {}, оборот {} {cur}. Покупки и продажи проводите у нужного торговца.",
            num_ru(n(0)),
            num_ru(n(1)),
            num_ru(n(2))
        ));
    }
    if let Some(pay) = &d.pay {
        a.push(format!("Базовая стоимость · {pay}. Возьмите запас на случай изменения тарифа."));
    }
    if let Some(secs) = d.health_effect.as_ref().and_then(|h| h.get("time")?.get("value")?.as_f64()) {
        a.push(format!("Длительность эффекта · {} сек.", num_ru(secs)));
    }
    match d.kind.as_str() {
        "sellItem" => a.push("Откройте торговлю и продайте предметы указанному торговцу. Обычная передача через меню задания не засчитывает продажу.".into()),
        "findItem" => a.push("В разделе «Где искать лут» проверьте доступные места появления. Для подходящих вещей также посмотрите рецепты в разделе «Как получить».".into()),
        "taskStatus" => {
            if let Some(other) = d.task.as_deref().and_then(|id| db.task(id)) {
                a.push(format!("Сначала завершите «{}» у торговца {}.", other.n, db.trader(&other.r)));
            }
        }
        "shoot" if d.maps.is_empty() => a.push("Проверьте оружие и экипировку перед входом. После первого подходящего попадания или убийства проверьте счётчик, прежде чем продолжать.".into()),
        _ => {}
    }
    let names: Vec<&str> = d.maps.iter().filter_map(|i| db.maps.get(i)).map(|m| m.n.as_str()).collect();
    if !names.is_empty() && names.len() < 6 {
        a.push(names.join(" / "));
    }
    if let Some(c) = d.count.filter(|c| *c > 0) {
        a.push(format!("Количество · {c}"));
    }
    let first = o.points.first().map(|p| p.0.as_str());
    let here: Vec<_> = o.points.iter().filter(|p| Some(p.0.as_str()) == first).collect();
    if let Some((map, plan)) = first.and_then(|id| db.maps.get(id)).and_then(|m| db.plans.get(&m.plan).map(|p| (m, p))) {
        let [x, z, y] = here[0].1;
        let near = plan.labels.iter().map(|(p, n)| (((p[0] - x).powi(2) + (p[1] - z).powi(2)).sqrt(), n)).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((dist, name)) = near.filter(|n| n.0 < 170.0) {
            a.push(format!("Ближний ориентир · {name} (≈ {} м от первой точки)", dist.round()));
        }
        a.push(format!("На карте «{}» точек · {}. Высота первой точки Y = {y} м", map.n, here.len()));
    }
    if let Some(q) = &d.quest_item {
        a.push(format!("Квестовый предмет · {}", db.item(q)));
    }
    let has_points = !o.points.is_empty();
    match d.kind.as_str() {
        "findQuestItem" if has_points => a.push(format!(
            "Проверьте бирюзовые метки{} После подбора проверьте квестовый инвентарь и выходите через доступную эвакуацию.",
            if here.len() > 1 { " по очереди. Это варианты появления одного предмета." } else { " на плане." }
        )),
        "giveQuestItem" => a.push("Откройте задание у торговца и передайте предмет из квестового инвентаря до следующего выхода.".into()),
        "mark" => {
            let marker = d.marker_item.as_ref().or(d.items.first()).map(|i| db.item(i).into_owned()).unwrap_or_else(|| "маркер".into());
            a.push(format!("Возьмите {marker}. Встаньте рядом с объектом, установите маяк и дождитесь завершения таймера защиты."));
        }
        k if k.starts_with("plant") => a.push("Освободите подход к месту закладки, присядьте и удерживайте действие до конца отсчёта. Проверьте зачёт до ухода из зоны.".into()),
        "visit" if has_points => a.push("Войдите в отмеченную зону. Если нет зачёта, проверьте высоту и соседний этаж, затем проверьте список задач в рейде.".into()),
        "shoot" => {
            if let Some(dist) = &d.dist {
                a.push(format!("Дистанция {dist}"));
            }
            if d.time_from_hour.is_some() || d.time_until_hour.is_some() {
                a.push(format!("Период · {}–{} ч", d.time_from_hour.unwrap_or(0), d.time_until_hour.unwrap_or(0)));
            }
            if has_points {
                a.push("Метка обозначает центр зоны. Держите цель внутри неё.".into());
            }
            if !d.using_weapon.is_empty() {
                a.push(format!("Допустимое оружие · {}", items(&d.using_weapon)));
            }
        }
        "buildWeapon" => {
            let gun = d.item.as_ref().map(|i| db.item(i).into_owned()).unwrap_or_default();
            a.push(format!("Откройте пресеты для {gun}. Установите обязательные детали, затем проверьте итоговые характеристики в окне осмотра."));
            if !d.contains_all.is_empty() {
                a.push(format!("Комплектующие · {}", items(&d.contains_all)));
            }
            if !d.stats.is_empty() {
                a.push(d.stats.join(" • "));
            }
        }
        "giveItem" => a.push(format!("Торговец — {}. При передаче выберите подходящие экземпляры и проверьте содержимое контейнеров.", db.trader(&t.r))),
        "extract" => a.push("Проверьте список доступных выходов двойным нажатием O. Сверьте название и условия эвакуации с целью.".into()),
        _ => {}
    }
    for (list, label) in [(&d.wearing, "Надеть · "), (&d.not_wearing, "Снять · ")] {
        if !list.is_empty() {
            let groups: Vec<String> = list.iter().map(|g| g.iter().map(|i| db.item(i).into_owned()).collect::<Vec<_>>().join(" + ")).collect();
            a.push(format!("{label}{}", groups.join(" или ")));
        }
    }
    if d.found_in_raid {
        a.push("Нужен статус «Найдено в рейде». Проверьте галочку после эвакуации перед передачей.".into());
    }
    a
}

impl App {
    /// Item names that open the reference of items.
    pub fn item_links(&mut self, ui: &mut Ui, ids: &[String]) {
        let db = self.db.clone();
        let mut open = None;
        ui.horizontal_wrapped(|ui| {
            for id in ids {
                if let Some(tex) = self.images.file(self.icon(id), 64) {
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(vec2(22.0, 22.0)).corner_radius(4));
                }
                let link = ui.add(egui::Button::new(RichText::new(db.item(id)).color(Color32::from_rgb(0xff, 0xbe, 0x87))).frame(false));
                if link.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Где найти и сколько стоит").clicked() {
                    open = Some(id.clone());
                }
            }
        });
        if let Some(id) = open {
            self.show_item(&id);
        }
    }

    /// Conditions for taking the quest, the way quest guides list them.
    pub fn requirements_block(&mut self, ui: &mut Ui, t: &Task) {
        let db = self.db.clone();
        let mut jump = None;
        egui::Frame::new().fill(Color32::from_rgb(0x15, 0x1a, 0x1c)).stroke(Stroke::new(1.0, BORDER)).corner_radius(9).inner_margin(egui::Margin::symmetric(12, 9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("ТРЕБОВАНИЯ").font(bold(11.5)).color(MUTED));
            let line = |ui: &mut Ui, ok: Option<bool>, text: String| {
                ui.horizontal(|ui| {
                    let (mark, color) = match ok {
                        Some(true) => ("✓", GREEN),
                        Some(false) => ("✕", Color32::from_rgb(0xff, 0x8a, 0x80)),
                        None => ("•", MUTED),
                    };
                    ui.label(RichText::new(mark).color(color).font(bold(14.0)));
                    ui.add(egui::Label::new(text).wrap());
                });
            };
            line(ui, None, format!("Выдаёт: {}", db.trader(&t.r)));
            if t.l > 1 {
                line(ui, Some(self.profile.level >= t.l), format!("Уровень ЧВК: {} (у вас {})", t.l, self.profile.level));
            }
            for text in &t.reqs {
                line(ui, None, text.clone());
            }
            match t.fac.as_str() {
                "" | "Any" => {}
                side => line(ui, None, format!("Только для {side}")),
            }
            if t.kap {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("◆").color(GOLD).font(bold(14.0)));
                    ui.label(RichText::new("Требуется для Коллекционера (Каппа)").color(GOLD));
                });
            }
            let before: Vec<usize> = t.req.iter().filter_map(|r| db.index.get(&r.0).copied()).collect();
            if !before.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted("Предыдущие квесты:"));
                    for i in before {
                        let other = &db.all[i];
                        let done = self.profile.is_done(&other.id);
                        let text = RichText::new(format!("{}«{}»", if done { "✓ " } else { "" }, other.n)).color(if done { GREEN } else { TEXT });
                        if ui.add(egui::Button::new(text).frame(false)).on_hover_text("Открыть задание").clicked() {
                            jump = Some(i);
                        }
                    }
                });
            }
        });
        if let Some(i) = jump {
            self.jump(i);
        }
    }
}

/// What the catalogue knows about taking the quest.
pub fn requirements(db: &Db, t: &Task) -> Vec<String> {
    let mut out = vec![format!("торговец {}", db.trader(&t.r))];
    out.push(if t.l > 1 { format!("уровень ЧВК {}", t.l) } else { "уровень ЧВК любой".into() });
    match t.fac.as_str() {
        "" | "Any" => {}
        side => out.push(format!("только {side}")),
    }
    let before = t.req.iter().filter(|r| db.index.contains_key(&r.0)).count();
    if before > 0 {
        out.push(format!("предыдущих заданий {before}"));
    }
    out.extend(t.reqs.iter().cloned());
    if t.kap {
        out.push("◆ требуется для Коллекционера (Каппа)".into());
    }
    out
}

fn status_ok(status: Status, p: &Profile, t: &Task, party: bool) -> bool {
    match status {
        Status::All => true,
        Status::Live => p.is_live(&t.id),
        Status::Todo => !p.is_done(&t.id),
        Status::Done => p.is_done(&t.id),
        Status::Ready => p.ready(t) && !p.is_done(&t.id),
        Status::Kappa => t.kap,
        Status::Party => party,
    }
}

impl App {
    fn rebuild_rows(&mut self) {
        let key = format!("{:?}|{}|{}|{}|{:?}|{}", self.page, self.q, self.f_trader, self.f_map, self.f_status, self.rev);
        if key == self.rows_key {
            return;
        }
        self.rows_key = key;
        let db = self.db.clone();
        let q = norm(self.q.trim());
        let range = match self.page {
            Page::Hideout => db.quests..db.all.len(),
            Page::Pinned => 0..db.all.len(),
            _ => 0..db.quests,
        };
        self.rows = range
            .filter(|&i| {
                let t = &db.all[i];
                (self.page != Page::Pinned || self.profile.pinned(&t.id))
                    && (self.f_trader.is_empty() || t.r == self.f_trader)
                    && (self.f_map.is_empty() || t.m.contains(&self.f_map))
                    && status_ok(self.f_status, &self.profile, t, self.profile.party.iter().any(|m| m.has(&t.id)))
                    && (q.is_empty() || self.haystack[i].contains(&q) || self.profile.notes.get(&t.id).is_some_and(|n| norm(n).contains(&q)))
            })
            .collect();
        if !self.cur.is_some_and(|c| self.rows.contains(&c)) {
            self.cur = self.rows.first().copied();
        }
    }

    pub fn search_box(&mut self, ui: &mut Ui, hint: &str, width: f32) {
        let resp = ui.add(egui::TextEdit::singleline(&mut self.q).hint_text(hint).desired_width(width));
        if std::mem::take(&mut self.focus_search) {
            resp.request_focus();
        }
        if resp.changed() {
            self.loot_limit = 60;
        }
    }

    fn filters(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        ui.horizontal_wrapped(|ui| {
            let hint = if self.page == Page::Quests { "Поиск по названию, цели, предмету…  Ctrl+K" } else { "Поиск по названию…  Ctrl+K" };
            self.search_box(ui, hint, 300.0);
            if self.page != Page::Hideout {
                let trader = if self.f_trader.is_empty() { "Все торговцы" } else { db.trader(&self.f_trader) };
                egui::ComboBox::from_id_salt("trader").selected_text(trader).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.f_trader, String::new(), "Все торговцы");
                    for (id, name) in &db.traders {
                        ui.selectable_value(&mut self.f_trader, id.clone(), name);
                    }
                });
                let map = db.maps.get(&self.f_map).map_or("Все карты", |m| m.n.as_str());
                egui::ComboBox::from_id_salt("map").selected_text(map).width(150.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.f_map, String::new(), "Все карты");
                    for (id, m) in &db.maps {
                        ui.selectable_value(&mut self.f_map, id.clone(), &m.n);
                    }
                });
            }
            let mut options = vec![(Status::All, "Все статусы"), (Status::Live, "Активные"), (Status::Todo, "Не выполнено"), (Status::Done, "Выполнено")];
            if self.page != Page::Hideout {
                options.extend([(Status::Ready, "По уровню и цепочке"), (Status::Kappa, "Каппа")]);
                if !self.profile.party.is_empty() {
                    options.push((Status::Party, "Задания пати"));
                }
            }
            let current = options.iter().find(|o| o.0 == self.f_status).map_or("Все статусы", |o| o.1);
            egui::ComboBox::from_id_salt("status").selected_text(current).width(170.0).show_ui(ui, |ui| {
                for (value, label) in options {
                    ui.selectable_value(&mut self.f_status, value, label);
                }
            });
            if self.page == Page::Quests {
                let on = self.f_status == Status::Live;
                let text = RichText::new(format!("● В работе · {}", self.live_count())).color(GREEN);
                if ui.add(egui::Button::new(text).selected(on)).clicked() {
                    self.f_status = if on { Status::All } else { Status::Live };
                    self.q.clear();
                    self.f_trader.clear();
                    self.f_map.clear();
                }
            }
            if ui.add(egui::Button::new(muted("Сброс")).frame(false)).clicked() {
                self.go(self.page);
                self.f_status = Status::All;
            }
        });
        ui.add_space(6.0);
    }

    pub fn quests_page(&mut self, ui: &mut Ui) {
        self.filters(ui);
        self.rebuild_rows();
        let db = self.db.clone();
        if self.rows.is_empty() {
            ui.add_space(26.0);
            let only_live = self.page == Page::Quests && self.f_status == Status::Live && self.q.is_empty() && self.f_trader.is_empty() && self.f_map.is_empty();
            ui.label(muted(if self.page == Page::Pinned && self.q.is_empty() {
                "В избранном пусто. Отметьте задание звёздочкой."
            } else if only_live {
                "Активных заданий нет. Они появятся сами, когда игра запишет их в журнал, или отметьте задание кнопкой «Взять в работу»."
            } else {
                "Ничего не найдено. Проверьте фильтры."
            }));
            if only_live && primary(ui, "Показать все задания").clicked() {
                self.f_status = Status::All;
            }
            return;
        }
        // Arrow keys move through the list when no field is being edited.
        if ui.ctx().memory(|m| m.focused().is_none()) && self.viewer.is_none() {
            let step = ui.input(|i| i.key_pressed(Key::ArrowDown) as i32 - i.key_pressed(Key::ArrowUp) as i32);
            if step != 0 {
                let at = self.cur.and_then(|c| self.rows.iter().position(|&r| r == c)).unwrap_or(0) as i32;
                self.cur = Some(self.rows[(at + step).clamp(0, self.rows.len() as i32 - 1) as usize]);
                self.scroll_to_cur = true;
            }
        }
        let list_width = (ui.available_width() * 0.44).clamp(330.0, 560.0);
        egui::Panel::left("quest-list").exact_size(list_width).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 })).show(ui, |ui| {
            let done = self.rows.iter().filter(|&&i| self.profile.is_done(&db.all[i].id)).count();
            ui.horizontal(|ui| {
                ui.label(muted(format!("Найдено · {}", self.rows.len())));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(muted(format!("{done} выполнено"))));
            });
            let mut area = egui::ScrollArea::vertical().id_salt("list").auto_shrink([false, false]);
            let spacing = ui.spacing().item_spacing.y;
            if std::mem::take(&mut self.scroll_to_cur) {
                if let Some(at) = self.cur.and_then(|c| self.rows.iter().position(|&r| r == c)) {
                    area = area.vertical_scroll_offset((at as f32 * (ROW + spacing) - 2.0 * ROW).max(0.0));
                }
            }
            let rows = self.rows.clone();
            area.show_rows(ui, ROW, rows.len(), |ui, range| {
                for at in range {
                    self.card(ui, rows[at]);
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(13)).show(ui, |ui| {
            if let Some(i) = self.cur {
                egui::ScrollArea::vertical().id_salt(("detail", i)).auto_shrink([false, false]).show(ui, |ui| self.detail(ui, i));
            }
        });
    }

    fn card(&mut self, ui: &mut Ui, i: usize) {
        let db = self.db.clone();
        let t = &db.all[i];
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
        let selected = self.cur == Some(i);
        let fill = if selected { SELECTED } else if resp.hovered() { Color32::from_rgb(0x22, 0x29, 0x2b) } else { PANEL };
        let stroke = Stroke::new(1.0, if selected { Color32::from_rgb(0xa6, 0xc4, 0x5f) } else { BORDER });
        let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        p.rect(rect.shrink(0.5), CornerRadius::same(12), fill, stroke, egui::StrokeKind::Inside);
        let mut x = rect.left() + 13.0;
        if !t.h {
            let pic = Rect::from_min_size(pos2(x, rect.top() + 10.0), vec2(46.0, 50.0));
            p.rect_filled(pic, CornerRadius::same(6), Color32::from_rgb(0x27, 0x2e, 0x32));
            if let Some(tex) = self.images.file(self.icon(&t.r), 96) {
                egui::Image::new(&tex).corner_radius(6).paint_at(ui, pic);
            }
            x += 58.0;
        }
        let star = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(34.0, 34.0));
        let text = p.with_clip_rect(Rect::from_min_max(rect.min, pos2(star.left() - 4.0, rect.bottom())).intersect(ui.clip_rect()));
        let top = if t.h { "Улучшение".to_string() } else { format!("{} · ур. {}", db.trader(&t.r), t.l) };
        let r = text.text(pos2(x, rect.top() + 9.0), Align2::LEFT_TOP, top, font(12.5), MUTED);
        if t.kap {
            text.text(pos2(r.right() + 8.0, rect.top() + 9.0), Align2::LEFT_TOP, "◆ Каппа", font(12.5), GOLD);
        }
        let (done, live) = (self.profile.is_done(&t.id), self.profile.is_live(&t.id));
        let mut nx = x;
        if done || live {
            let mark = text.text(pos2(x, rect.top() + 26.0), Align2::LEFT_TOP, if done { "✓" } else { "●" }, bold(15.0), GREEN);
            nx = mark.right() + 6.0;
        }
        text.text(pos2(nx, rect.top() + 26.0), Align2::LEFT_TOP, &t.n, bold(15.0), TEXT);
        let bottom = if t.h { format!("{} позиций", t.a.len()) } else { db.maps_of(t) };
        let r = text.text(pos2(x, rect.top() + 48.0), Align2::LEFT_TOP, bottom, font(12.5), MUTED);
        let mates = self.mates_with(&t.id);
        if !mates.is_empty() {
            text.text(pos2(r.right() + 10.0, rect.top() + 48.0), Align2::LEFT_TOP, format!("Пати · {}", mates.join(", ")), font(12.5), PARTY);
        }
        let pinned = self.profile.pinned(&t.id);
        let star_resp = ui.interact(star, ui.scope_id().with(("pin", i)), Sense::click());
        let color = if pinned { GREEN } else if star_resp.hovered() { TEXT } else { MUTED };
        p.text(star.center(), Align2::CENTER_CENTER, if pinned { "★" } else { "☆" }, font(20.0), color);
        if star_resp.clicked() {
            self.profile.pin.insert(t.id.clone(), !pinned);
            self.touch();
        } else if resp.clicked() {
            self.cur = Some(i);
        }
    }

    fn task_chip(&mut self, ui: &mut Ui, i: usize) {
        let t = &self.db.all[i];
        let label = format!("{}{}", if self.profile.is_done(&t.id) { "✓ " } else { "" }, t.n);
        if chip(ui, label).clicked() {
            self.jump(i);
        }
    }

    /// One row of items to collect, with its counter.
    pub fn need_row(&mut self, ui: &mut Ui, ti: usize, ni: usize, show_task: bool) {
        let db = self.db.clone();
        let t = &db.all[ti];
        let need = &t.a[ni];
        let key = Profile::obj_key(&t.id, need.idx);
        ui.horizontal(|ui| {
            let (pic, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            if let Some(tex) = self.images.file(self.icon(&need.ids[0]), 96) {
                egui::Image::new(&tex).corner_radius(6).paint_at(ui, pic);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.profile.is_done(&t.id) {
                    ui.label(RichText::new("✓").color(GREEN));
                } else {
                    let have = self.profile.amount(&key, need.n);
                    let mut value = have;
                    if chip(ui, "+").clicked() {
                        value = (have + 1).min(need.n);
                    }
                    ui.label(format!("/ {}", num_ru(need.n as f64)));
                    ui.add(egui::DragValue::new(&mut value).range(0..=need.n).speed(0.2));
                    if chip(ui, "−").clicked() {
                        value = have.saturating_sub(1);
                    }
                    if value != have {
                        self.profile.counts.insert(key.clone(), value);
                        self.touch();
                    }
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    if need.ids.len() == 1 {
                        if ui.add(egui::Button::new(db.item(&need.ids[0])).frame(false).wrap()).on_hover_text("Где взять и сколько стоит").clicked() {
                            self.show_item(&need.ids[0]);
                        }
                    } else {
                        egui::CollapsingHeader::new(format!("Любой из {} вариантов", need.ids.len())).id_salt(("alt", ti, ni)).show(ui, |ui| {
                            self.item_links(ui, &need.ids);
                        });
                    }
                    if need.fir {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            crate::ui_extra::found_in_raid(ui.painter(), r.center(), 8.0);
                            ui.label(muted("найдено в рейде"));
                        });
                    }
                    if show_task && ui.add(egui::Button::new(muted(&t.n)).frame(false)).clicked() {
                        self.jump(ti);
                    }
                });
            });
        });
        separator(ui);
    }

    fn hero(&mut self, ui: &mut Ui, t: &Task) {
        let db = self.db.clone();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 184.0), Sense::hover());
        let brief = t.shots.first().is_some_and(|s| s.file.starts_with("brief-"));
        let path = if t.h {
            None
        } else if brief || t.shots.is_empty() {
            (!t.art.is_empty()).then(|| self.asset(&t.art))
        } else {
            Some(self.asset(&t.shots[0].file))
        };
        let path = path.or_else(|| t.m.first().and_then(|m| db.maps.get(m)).map(|m| self.icon(&m.k)));
        let p = ui.painter().with_clip_rect(rect);
        let round = CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 };
        p.rect_filled(rect, round, Color32::from_rgb(0x12, 0x16, 0x18));
        if let Some(tex) = path.and_then(|path| self.images.file(path, 1100)) {
            egui::Image::new(&tex).uv(cover_uv(tex.resolution_vec2(), rect)).corner_radius(round).paint_at(ui, rect);
        }
        // Darken towards the bottom so the title stays readable.
        for k in 0..6 {
            let top = rect.top() + rect.height() * (0.25 + 0.125 * k as f32);
            p.rect_filled(Rect::from_min_max(pos2(rect.left(), top), rect.max), 0.0, Color32::from_black_alpha(46));
        }
        let small = if t.h { "УБЕЖИЩЕ".to_string() } else { format!("{}   /   УР. {}   /   {} XP", db.trader(&t.r).to_uppercase(), t.l, num_ru(t.x as f64)) };
        p.text(pos2(rect.left() + 20.0, rect.bottom() - 54.0), Align2::LEFT_BOTTOM, small, font(12.5), Color32::WHITE);
        let job = egui::text::LayoutJob::simple(t.n.clone(), bold(24.0), Color32::WHITE, rect.width() - 40.0);
        let galley = p.layout_job(job);
        p.galley(pos2(rect.left() + 20.0, rect.bottom() - 16.0 - galley.size().y.min(60.0)), galley, Color32::WHITE);
    }

    fn thumbs(&mut self, ui: &mut Ui, t: &Task, files: &[std::path::PathBuf], size: egui::Vec2, offset: usize) {
        for (k, path) in files.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(0x27, 0x2e, 0x32));
            if let Some(tex) = self.images.file(path.clone(), 320) {
                egui::Image::new(&tex).uv(cover_uv(tex.resolution_vec2(), rect)).corner_radius(8).paint_at(ui, rect);
            }
            if resp.hovered() {
                ui.painter().rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.5, GREEN), egui::StrokeKind::Inside);
            }
            if resp.on_hover_cursor(egui::CursorIcon::ZoomIn).clicked() {
                self.open_viewer(t, offset + k);
            }
        }
    }

    fn guide(&mut self, ui: &mut Ui, i: usize) {
        let db = self.db.clone();
        let t = &db.all[i];
        let (done, live) = (self.profile.is_done(&t.id), self.profile.is_live(&t.id));
        ui.horizontal_wrapped(|ui| {
            if !done {
                let label = if live { RichText::new("● Активно").color(GREEN) } else { RichText::new("Взять в работу") };
                if ui.add(egui::Button::new(label).selected(live)).clicked() {
                    self.set_state(&t.id, if live { State::Idle } else { State::Active });
                }
            }
            let manual = self.profile.manual.get(&t.id).copied().unwrap_or(false);
            if let Some(h) = self.profile.history.get(&t.id) {
                let source = if manual { "Вручную" } else if live { "По журналу · вероятно активно" } else { "По журналу" };
                ui.label(muted(format!("{source} · {}", &h.1[..h.1.len().min(10)])));
                if manual && chip(ui, "По журналу").clicked() {
                    self.set_state(&t.id, State::Auto);
                }
            }
        });
        let mates = self.mates_with(&t.id).join(", ");
        if !mates.is_empty() {
            ui.label(RichText::new(format!("В пати задание активно у: {mates}")).color(PARTY));
        }
        self.requirements_block(ui, t);
        if !done && !self.profile.ready(t) {
            let blockers = self.profile.blockers(t, &db);
            ui.horizontal_wrapped(|ui| {
                let mut why = Vec::new();
                if t.l > self.profile.level {
                    why.push(format!("нужен уровень {}", t.l));
                }
                if !blockers.is_empty() {
                    why.push(format!("не выполнено этапов перед ним · {}", blockers.len()));
                }
                ui.label(RichText::new(format!("Заблокировано · {}", why.join(", "))).color(GOLD));
                for &b in blockers.iter().take(3) {
                    self.task_chip(ui, b);
                }
                if chip(ui, "Показать в дереве").clicked() {
                    self.show_in_tree(i);
                }
            });
        } else if chip(ui, "Показать в дереве").clicked() {
            self.show_in_tree(i);
        }
        separator(ui);
        ui.horizontal_wrapped(|ui| {
            let files: Vec<_> = t.shots.iter().take(3).map(|s| self.asset(&s.file)).collect();
            self.thumbs(ui, t, &files, vec2(132.0, 74.0), 0);
            if !t.shots.is_empty() && chip(ui, format!("Смотреть · {}", t.shots.len())).clicked() {
                self.open_viewer(t, 0);
            }
        });
        if t.shots.first().is_some_and(|s| s.file.starts_with("brief-")) {
            ui.label(muted(if t.shots.iter().any(|s| !s.file.starts_with("brief-")) { "Памятки и игровые ориентиры" } else { "Памятки" }));
        }
        let walk = egui::Frame::new().fill(Color32::from_rgb(0x13, 0x18, 0x19)).corner_radius(10).inner_margin(12);
        walk.show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(RichText::new(format!("Прохождение · {}", t.o.len())).color(GREEN).font(bold(14.0))).id_salt(("walk", i)).default_open(true).show(ui, |ui| {
                ui.label(muted(format!("План по условиям задания · {} · ур. {}", db.trader(&t.r), t.l)));
                if let Some(tip) = db.tips.get(&t.k) {
                    ui.add(egui::Label::new(tip).wrap());
                    separator(ui);
                }
                if !t.keys.is_empty() {
                    ui.label("Подготовьте ключи:");
                    self.item_links(ui, &t.keys);
                }
                if !t.fails.is_empty() {
                    ui.add(egui::Label::new(RichText::new(format!("Условия провала · {}", t.fails.join(" • "))).color(GOLD)).wrap());
                }
                for (j, o) in t.o.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        ui.label(RichText::new(format!("{:02}", j + 1)).color(GREEN).font(bold(14.0)));
                        ui.vertical(|ui| {
                            ui.add(egui::Label::new(format!("{}{}", o.text, if o.optional { " · необязательно" } else { "" })).wrap());
                            for h in hints(&db, t, j) {
                                ui.add(egui::Label::new(RichText::new(h).color(Color32::from_rgb(0xb5, 0xc3, 0xc6))).wrap());
                            }
                            if let Some((map, _)) = o.points.first() {
                                if chip(ui, RichText::new("⌖ Открыть цель").color(GREEN)).clicked() {
                                    self.open_map(map, Some(i), Some(j), None);
                                }
                            }
                        });
                    });
                    separator(ui);
                }
                ui.add(egui::Label::new(format!("После выполнения обязательных целей откройте задание у торговца «{}» и заберите награду.", db.trader(&t.r))).wrap());
            });
        });
        // Crafts and barters for the items to hand in.
        let mut ways: Vec<String> = Vec::new();
        let mut unlocks: Vec<Option<usize>> = Vec::new();
        for need in &t.a {
            for id in &need.ids {
                for (craft, place, count, mats, unlock) in db.ways.get(id).map(|w| w.as_slice()).unwrap_or(&[]) {
                    if !craft && need.fir {
                        continue;
                    }
                    let mats: Vec<String> = mats.iter().map(|(m, n, tool)| format!("{} × {}{}", db.item(m), num_ru(*n), if tool.unwrap_or(false) { " (инструмент)" } else { "" })).collect();
                    let text = format!("{} × {count}\n{} · {place}\n{}", db.item(id), if *craft { "Крафт" } else { "Бартер" }, mats.join(" • "));
                    if !ways.contains(&text) {
                        ways.push(text);
                        unlocks.push(unlock.as_ref().and_then(|u| db.index.get(u).copied()));
                    }
                }
            }
        }
        if !ways.is_empty() {
            walk.show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::CollapsingHeader::new(RichText::new(format!("Как получить · {} вариантов", ways.len())).color(GREEN).font(bold(14.0))).id_salt(("ways", i)).show(ui, |ui| {
                    ui.label(muted("За один цикл или обмен. Для рейдовых целей бартер скрыт. Проверьте доступность и статус результата в игре."));
                    for (text, unlock) in ways.iter().zip(&unlocks) {
                        ui.add(egui::Label::new(text).wrap());
                        if let Some(u) = unlock {
                            if chip(ui, format!("После «{}»", db.all[*u].n)).clicked() {
                                self.jump(*u);
                            }
                        }
                        separator(ui);
                    }
                });
            });
        }
        let mut loot: Vec<&String> = Vec::new();
        for id in t.a.iter().flat_map(|a| &a.ids) {
            if !loot.contains(&id) && db.maps.values().any(|m| m.loot.contains_key(id)) {
                loot.push(id);
            }
        }
        if !loot.is_empty() {
            walk.show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::CollapsingHeader::new(RichText::new(format!("Где искать лут · {}", loot.len())).color(GREEN).font(bold(14.0))).id_salt(("loot", i)).show(ui, |ui| {
                    for id in loot {
                        self.item_links(ui, std::slice::from_ref(id));
                        ui.horizontal_wrapped(|ui| {
                            for (mid, m) in &db.maps {
                                let Some(points) = m.loot.get(id).filter(|_| db.plans.contains_key(&m.plan)) else { continue };
                                if chip(ui, format!("{} · {}", m.n, points.len())).clicked() {
                                    self.open_map(mid, Some(i), None, Some(id.clone()));
                                }
                            }
                        });
                        separator(ui);
                    }
                });
            });
        }
    }

    fn detail(&mut self, ui: &mut Ui, i: usize) {
        let db = self.db.clone();
        let t = &db.all[i];
        self.hero(ui, t);
        egui::Frame::new().inner_margin(egui::Margin::symmetric(21, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.map.is_some() && chip(ui, RichText::new("← Вернуться на карту").color(GREEN)).clicked() {
                self.show_map = true;
            }
            let done = self.profile.is_done(&t.id);
            ui.horizontal(|ui| {
                let clicked = if done { ui.add(egui::Button::new(RichText::new("✓ Выполнено · отменить").color(GREEN)).fill(SELECTED)).clicked() } else { primary(ui, "Отметить выполненным").clicked() };
                if clicked {
                    self.set_state(&t.id, if done { State::Idle } else { State::Done });
                }
                // Straight to the map: maps with this quest's points first.
                let mut quick: Vec<&String> = Vec::new();
                for id in t.o.iter().flat_map(|o| o.points.iter().map(|p| &p.0)).chain(t.m.iter()) {
                    if !quick.contains(&id) && db.maps.get(id).is_some_and(|m| db.plans.contains_key(&m.plan)) {
                        quick.push(id);
                    }
                }
                for id in quick.into_iter().take(3) {
                    let label = RichText::new(format!("⌖ {}", db.maps[id].n)).color(GREEN).font(bold(14.0));
                    if ui.add(egui::Button::new(label).fill(SELECTED)).on_hover_text("Открыть карту с точками этого задания").clicked() {
                        self.open_map(id, Some(i), None, None);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let pinned = self.profile.pinned(&t.id);
                    let star = RichText::new(if pinned { "★" } else { "☆" }).size(20.0).color(if pinned { GREEN } else { MUTED });
                    if ui.add(egui::Button::new(star).frame(false)).clicked() {
                        self.profile.pin.insert(t.id.clone(), !pinned);
                        self.touch();
                    }
                });
            });
            if !t.h {
                self.guide(ui, i);
            }
            if !t.req.is_empty() {
                h4(ui, "Предыдущие этапы");
                ui.horizontal_wrapped(|ui| {
                    for (id, statuses) in &t.req {
                        if let Some(&r) = db.index.get(id) {
                            self.task_chip(ui, r);
                        }
                        if statuses != &["complete"] {
                            let names: Vec<&str> = statuses.iter().map(|s| match s.as_str() {
                                "active" => "В процессе",
                                "failed" => "Провалено",
                                "complete" => "Выполнено",
                                other => other,
                            }).collect();
                            ui.label(muted(names.join(" / ")));
                        }
                    }
                });
            }
            if !t.o.is_empty() {
                let finished = (0..t.o.len()).filter(|&j| done || self.profile.obj_done(&t.id, j)).count();
                h4(ui, &format!("Цели · {finished} / {}", t.o.len()));
                for (j, o) in t.o.iter().enumerate() {
                    let checked = self.profile.obj_done(&t.id, j);
                    ui.horizontal(|ui| {
                        if done {
                            ui.label(RichText::new("✓").color(GREEN));
                        } else {
                            let mut value = checked;
                            if ui.checkbox(&mut value, "").changed() {
                                self.profile.obj.insert(Profile::obj_key(&t.id, j), value);
                                self.touch();
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if let Some((map, _)) = o.points.first() {
                                if chip(ui, RichText::new(format!("⌖ {}", o.points.len())).color(GREEN)).clicked() {
                                    self.open_map(map, Some(i), Some(j), None);
                                }
                            }
                            let mates: Vec<&str> = self.profile.party.iter().filter(|m| m.has(&t.id) && m.objective_done(&t.id, j)).map(|m| m.name.as_str()).collect();
                            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                let mut text = RichText::new(format!("{}{}", o.text, if o.optional { " (необязательно)" } else { "" }));
                                if checked || done {
                                    text = text.strikethrough().color(Color32::from_rgb(0x89, 0x93, 0x86));
                                }
                                ui.add(egui::Label::new(text).wrap());
                                if !mates.is_empty() {
                                    ui.label(RichText::new(format!("Уже сделали: {}", mates.join(", "))).color(PARTY).size(12.5));
                                }
                            });
                        });
                    });
                    separator(ui);
                }
            }
            if !t.a.is_empty() {
                h4(ui, "Собрать");
                for ni in 0..t.a.len() {
                    self.need_row(ui, i, ni, false);
                }
            }
            if !t.keys.is_empty() {
                h4(ui, "Ключи");
                self.item_links(ui, &t.keys);
            }
            if !t.m.is_empty() {
                h4(ui, "Карты");
                ui.horizontal_wrapped(|ui| {
                    for id in &t.m {
                        if let Some(m) = db.maps.get(id) {
                            if ui.button(&m.n).clicked() {
                                self.open_map(id, Some(i), None, None);
                            }
                        }
                    }
                });
            }
            h4(ui, "Ориентиры и снимки");
            if !t.h {
                ui.label(muted(if t.shots.is_empty() { "Карточка задания".to_string() } else { format!("Материалов · {} и карточка задания", t.shots.len()) }));
            }
            let mut files: Vec<_> = t.shots.iter().map(|s| self.asset(&s.file)).collect();
            if !t.art.is_empty() {
                files.push(self.asset(&t.art));
            }
            files.extend(self.store.photos(self.settings.profile, &t.id));
            egui::ScrollArea::horizontal().id_salt(("gallery", i)).show(ui, |ui| {
                ui.horizontal(|ui| self.thumbs(ui, t, &files, vec2(116.0, 78.0), 0));
                ui.add_space(8.0);
            });
            ui.horizontal_wrapped(|ui| {
                if chip(ui, "+ Фото").clicked() {
                    self.add_photo(&t.id);
                }
            });
            if !t.reward.is_empty() {
                h4(ui, "Награды · предметы");
                for (id, n) in &t.reward {
                    ui.horizontal(|ui| {
                        self.item_links(ui, std::slice::from_ref(id));
                        ui.label(muted(format!("× {}", num_ru(*n as f64))));
                    });
                }
            }
            if !db.next[i].is_empty() {
                h4(ui, "Следующие этапы");
                ui.horizontal_wrapped(|ui| {
                    for &n in &db.next[i] {
                        self.task_chip(ui, n);
                    }
                });
            }
            h4(ui, "Мои заметки");
            let mut note = self.profile.notes.get(&t.id).cloned().unwrap_or_default();
            let edit = egui::TextEdit::multiline(&mut note).hint_text("Маршрут, ключи, тайники…").desired_rows(3).desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                // Saved while typing, so nothing is lost when the card is redrawn.
                if note.is_empty() {
                    self.profile.notes.remove(&t.id);
                } else {
                    self.profile.notes.insert(t.id.clone(), note);
                }
                self.touch();
            }
        });
    }

    fn add_photo(&mut self, task: &str) {
        let Some(file) = rfd::FileDialog::new().set_title("Снимок для задания").add_filter("Изображения", &["png", "jpg", "jpeg", "webp"]).pick_file() else { return };
        let saved = crate::images::to_jpeg(&file).and_then(|jpeg| self.store.add_photo(self.settings.profile, task, &jpeg).map_err(|e| e.to_string()));
        match saved {
            Ok(_) => self.toast("Снимок добавлен."),
            Err(e) => self.toast(format!("Не удалось добавить снимок: {e}")),
        }
    }
}
