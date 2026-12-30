//! Loot list, map atlas, profiles and settings, first-run setup.

use crate::app::*;
use crate::data::{norm, Db};
use crate::party;
use crate::profile::{Custom, Profile};
use crate::ui_extra::Tile;
use crate::worker::Cmd;
use egui::{vec2, Color32, CornerRadius, RichText, Sense, Stroke, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn card<R>(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui) -> R) -> R {
    let out = egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(strong(title, 17.0));
        ui.add_space(4.0);
        body(ui)
    });
    ui.add_space(10.0);
    out.inner
}

fn open_folder(path: &Path) {
    std::fs::create_dir_all(path).ok();
    std::process::Command::new("explorer").arg(path).spawn().ok();
}

fn path_text(path: &Option<PathBuf>) -> String {
    path.as_ref().map_or("не выбрана".into(), |p| p.display().to_string())
}

pub fn haystack(db: &Db) -> Vec<String> {
    db.all
        .iter()
        .map(|t| {
            let mut parts = vec![t.n.clone(), t.k.clone(), db.trader(&t.r).to_string(), db.maps_of(t)];
            parts.extend(t.o.iter().map(|o| o.text.clone()));
            parts.extend(t.a.iter().flat_map(|a| a.ids.iter().map(|i| db.item(i).into_owned())));
            norm(&parts.join("\n"))
        })
        .collect()
}

impl App {
    pub fn loot_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        ui.horizontal_wrapped(|ui| {
            self.search_box(ui, "Предмет или задание…  Ctrl+K", 280.0);
            for (mode, label) in [
                (LootMode::Left, "Осталось собрать"),
                (LootMode::Sum, "Сводно по предметам"),
                (LootMode::Quests, "Задания"),
                (LootMode::Hideout, "Убежище"),
                (LootMode::Raid, "Найти в рейде"),
                (LootMode::Kappa, "◆ Каппа"),
                (LootMode::Pinned, "Избранное"),
                (LootMode::Mine, "Свои"),
                (LootMode::Full, "Всё"),
            ] {
                if ui.add(egui::Button::new(label).selected(self.f_loot == mode)).clicked() {
                    self.f_loot = mode;
                    self.loot_limit = 60;
                }
            }
        });
        ui.add_space(6.0);
        let q = norm(self.q.trim());
        let mode = self.f_loot;
        let p = &self.profile;
        let mut rows: Vec<(usize, usize)> = Vec::new();
        if mode != LootMode::Mine {
            for (ti, t) in db.all.iter().enumerate() {
                let done = p.is_done(&t.id);
                if (done && mode != LootMode::Full) || (mode == LootMode::Quests && t.h) || (mode == LootMode::Hideout && !t.h) || (mode == LootMode::Pinned && !p.pinned(&t.id)) || (mode == LootMode::Kappa && !t.kap) {
                    continue;
                }
                for (ni, need) in t.a.iter().enumerate() {
                    if mode == LootMode::Raid && !need.fir {
                        continue;
                    }
                    let have = p.amount(&Profile::obj_key(&t.id, need.idx), need.n);
                    if matches!(mode, LootMode::Left | LootMode::Sum) && have >= need.n {
                        continue;
                    }
                    if !q.is_empty() && !norm(&t.n).contains(&q) && !need.ids.iter().any(|i| norm(&db.item(i)).contains(&q)) {
                        continue;
                    }
                    rows.push((ti, ni));
                }
            }
        }
        let customs: Vec<usize> = if matches!(mode, LootMode::Left | LootMode::Mine | LootMode::Full) {
            (0..p.custom.len()).filter(|&i| {
                let c = &p.custom[i];
                (q.is_empty() || norm(&c.n).contains(&q)) && (mode != LootMode::Left || p.amount(&c.id, c.max) < c.max)
            }).collect()
        } else {
            Vec::new()
        };
        // Tiles follow the order in which quests open: chain depth, then level; the hideout comes after.
        let depth = crate::ui_tree::depths(&db);
        rows.sort_by_key(|&(ti, ni)| {
            let t = &db.all[ti];
            if t.h { (1, t.l as usize, 0, ti, ni) } else { (0, depth[ti], t.l, ti, ni) }
        });
        let mut tiles: Vec<Tile> = customs.into_iter().map(Tile::Custom).collect();
        if mode == LootMode::Sum {
            let mut sums: Vec<(String, u64, u64, usize, bool)> = Vec::new();
            for &(ti, ni) in &rows {
                let t = &db.all[ti];
                let need = &t.a[ni];
                let have = self.profile.amount(&Profile::obj_key(&t.id, need.idx), need.n);
                match sums.iter_mut().find(|s| s.0 == need.ids[0]) {
                    Some(s) => {
                        s.1 += need.n;
                        s.2 += have;
                        s.3 += 1;
                        s.4 |= need.fir;
                    }
                    None => sums.push((need.ids[0].clone(), need.n, have, 1, need.fir)),
                }
            }
            tiles.extend(sums.into_iter().map(|s| Tile::Sum(s.0, s.1, s.2, s.3, s.4)));
        } else {
            tiles.extend(rows.iter().map(|&(ti, ni)| Tile::Need(ti, ni)));
        }
        if tiles.is_empty() {
            ui.add_space(20.0);
            ui.label(muted(if mode == LootMode::Mine { "Своих предметов пока нет. Добавьте их кнопкой «+ Свой предмет»." } else { "По этому фильтру собирать нечего." }));
            return;
        }
        ui.label(muted(format!("Позиций · {} · в порядке открытия заданий", tiles.len())));
        self.tile_grid(ui, &tiles, "loot");
    }

    pub fn custom_ui(&mut self, ctx: &egui::Context) {
        if !self.custom_open {
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("custom")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.label(strong("Свой предмет", 17.0));
            ui.add(egui::TextEdit::singleline(&mut self.custom_name).hint_text("Название").desired_width(f32::INFINITY));
            ui.horizontal(|ui| {
                ui.label("Сколько нужно");
                ui.add(egui::DragValue::new(&mut self.custom_max).range(1..=9999));
            });
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = self.custom_name.trim().to_string();
                if ui.add_enabled(!name.is_empty(), egui::Button::new(RichText::new("Добавить").color(Color32::from_rgb(0x14, 0x19, 0x12))).fill(GREEN)).clicked() {
                    let id = format!("custom-{}", chrono::Local::now().timestamp_millis());
                    self.profile.custom.push(Custom { n: name, max: self.custom_max.max(1), id });
                    self.custom_name.clear();
                    self.custom_max = 1;
                    self.touch();
                    close = true;
                }
                if ui.button("Отмена").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.custom_open = false;
        }
    }

    pub fn atlas_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let width = 300.0;
            let per_row = ((ui.available_width() + 12.0) / (width + 12.0)).floor().max(1.0) as usize;
            let ids: Vec<&String> = db.maps.keys().collect();
            for chunk in ids.chunks(per_row) {
                ui.horizontal_top(|ui| {
                    for &id in chunk {
                        let m = &db.maps[id];
                        let has_plan = db.plans.contains_key(&m.plan);
                        let live = db.quests().iter().filter(|t| self.profile.is_live(&t.id) && t.m.contains(id)).count();
                        let icon = self.icon(&m.k);
                        egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(10).show(ui, |ui| {
                            ui.set_width(width - 20.0);
                            let (rect, resp) = ui.allocate_exact_size(vec2(width - 20.0, 150.0), Sense::click());
                            ui.painter().rect_filled(rect, CornerRadius::same(8), Color32::from_rgb(0x12, 0x16, 0x18));
                            if let Some(tex) = self.images.file(icon, 640) {
                                egui::Image::new(&tex).uv(cover_uv(tex.resolution_vec2(), rect)).corner_radius(8).paint_at(ui, rect);
                            }
                            ui.label(strong(&m.n, 16.0));
                            ui.label(muted(format!("{} мин · игроков {}{}", m.time, m.players, if live > 0 { format!(" · в работе {live}") } else { String::new() })));
                            ui.label(muted(format!("Выходов {} · замков {}", m.ex.len(), m.locks.len())));
                            let open = if has_plan { primary(ui, "Открыть карту").clicked() } else { ui.add_enabled(false, egui::Button::new("Плана нет")).clicked() };
                            if has_plan && (open || resp.clicked()) {
                                self.open_map(id, None, None, None);
                            }
                        });
                    }
                });
                ui.add_space(6.0);
            }
        });
    }

    fn switch_profile(&mut self, n: u8) {
        self.save_now();
        self.settings.profile = n;
        self.store.save_settings(&self.settings).ok();
        let (profile, error) = self.store.load(n);
        self.profile = profile;
        if let Some(e) = error {
            self.toast_for(e, 20.0);
        }
        self.store.backup(n, "").ok();
        self.map = None;
        self.notice = None;
        self.rev += 1;
        self.watcher.cmd.send(Cmd::Rescan).ok();
    }

    fn pick_logs(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Папка Logs игры").pick_folder() else { return };
        if !crate::logs::valid_logs(&dir) {
            self.toast("В этой папке нет сеансов игры. Нужна папка Logs внутри папки Escape from Tarkov.");
            return;
        }
        self.settings.logs_dir = Some(dir);
        self.logs_source = "выбрано вручную".into();
        self.store.save_settings(&self.settings).ok();
        self.send_paths();
    }

    fn auto_logs(&mut self) {
        match crate::logs::detect_logs() {
            Some((dir, how)) => {
                self.settings.logs_dir = Some(dir);
                self.logs_source = format!("найдено автоматически · {how}");
                self.store.save_settings(&self.settings).ok();
                self.send_paths();
                self.toast("Папка Logs найдена.");
            }
            None => self.toast("Игру найти не удалось. Укажите папку Logs вручную."),
        }
    }

    fn pick_backup(&mut self) {
        let Some(file) = rfd::FileDialog::new().set_title("Копия профиля").add_filter("Копия профиля", &["json"]).pick_file() else { return };
        let parsed = std::fs::read_to_string(&file).map_err(|e| format!("файл не читается ({e})")).and_then(|text| Profile::parse(&text));
        match parsed {
            Ok(p) => self.confirm = Some(Confirm::Import(Box::new(p))),
            Err(e) => self.toast_for(format!("Не удалось восстановить профиль: {e}"), 12.0),
        }
    }

    fn export(&mut self) {
        let name = format!("secretary-profile-{}-{}.json", self.settings.profile, chrono::Local::now().format("%Y-%m-%d"));
        let Some(file) = rfd::FileDialog::new().set_title("Сохранить копию профиля").set_file_name(name).add_filter("Копия профиля", &["json"]).save_file() else { return };
        match std::fs::write(&file, self.store.export(self.settings.profile, &self.profile)) {
            Ok(()) => self.toast(format!("Копия сохранена · {}", file.display())),
            Err(e) => self.toast(format!("Не удалось сохранить копию: {e}")),
        }
    }

    /// Replace the bundled data with a checked pack; a broken pack is never installed.
    fn load_pack(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Папка пакета данных").pick_folder() else { return };
        let db = match Db::load(&dir) {
            Ok(db) => db,
            Err(e) => return self.toast_for(format!("Пакет не подходит и не установлен: {e}"), 12.0),
        };
        let target = self.store.pack_dir();
        let copied = std::fs::create_dir_all(&target).and_then(|_| {
            for entry in std::fs::read_dir(&dir)?.flatten() {
                if entry.path().extension().is_some_and(|e| e == "json") {
                    std::fs::copy(entry.path(), target.join(entry.file_name()))?;
                }
            }
            Ok(())
        });
        if let Err(e) = copied {
            std::fs::remove_dir_all(&target).ok();
            return self.toast(format!("Не удалось установить пакет: {e}"));
        }
        let mut db = db;
        db.pack = true;
        self.use_db(db);
        self.toast("Пакет данных установлен.");
    }

    fn drop_pack(&mut self) {
        std::fs::remove_dir_all(self.store.pack_dir()).ok();
        match Db::load(&self.home.join("assets").join("data")) {
            Ok(db) => {
                self.use_db(db);
                self.toast("Возвращены встроенные данные.");
            }
            Err(e) => self.toast(format!("Встроенные данные не читаются: {e}")),
        }
    }

    fn use_db(&mut self, db: Db) {
        self.haystack = haystack(&db);
        self.db = Arc::new(db);
        self.map = None;
        self.show_map = false;
        self.tree = Default::default();
        self.cur = None;
        self.rev += 1;
        self.watcher.cmd.send(Cmd::Rescan).ok();
    }

    /// Synchronisation through a relay: create a group or join one by its code.
    fn group_ui(&mut self, ui: &mut Ui) {
        use crate::sync::{Group, Status};
        if self.profile.party_group.is_empty() {
            ui.add(egui::Label::new(muted("Группа: задания напарников обновляются сами через сервер-посредник. Один игрок создаёт группу и отправляет код остальным; адрес сервера нужен только ему — он записан в коде.")).wrap());
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.group_input).hint_text("Код группы · TSG1-…").desired_width(ui.available_width() - 130.0));
                if ui.add_enabled(!self.group_input.trim().is_empty(), egui::Button::new("Войти")).clicked() {
                    match Group::parse(&self.group_input) {
                        Ok(group) => {
                            self.profile.party_group = group.code();
                            self.group_input.clear();
                            self.syncer.reset();
                            self.touch();
                            self.toast(format!("Вы в группе · сервер {}", group.server));
                        }
                        Err(e) => self.toast_for(e, 9.0),
                    }
                }
            });
            ui.horizontal(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut self.settings.party_server).hint_text("Адрес сервера · 203.0.113.5:8787").desired_width(ui.available_width() - 160.0));
                if field.lost_focus() {
                    self.store.save_settings(&self.settings).ok();
                }
                if ui.add_enabled(!self.settings.party_server.trim().is_empty(), egui::Button::new("Создать группу")).clicked() {
                    match Group::create(&self.settings.party_server) {
                        Ok(group) => {
                            self.store.save_settings(&self.settings).ok();
                            self.profile.party_group = group.code();
                            self.syncer.reset();
                            self.touch();
                            ui.ctx().copy_text(group.code());
                            self.toast("Группа создана, код скопирован — отправьте его напарникам");
                        }
                        Err(e) => self.toast_for(e, 9.0),
                    }
                }
            });
            return;
        }
        let server = Group::parse(&self.profile.party_group).map(|g| g.server).unwrap_or_default();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("● Группа").color(PARTY).font(bold(14.0)));
            match &self.syncer.status {
                Status::Idle => ui.label(muted("соединение…")),
                Status::Ok(at, 0) => ui.label(muted(format!("на связи · {at} · вы пока одни"))),
                Status::Ok(at, n) => ui.label(muted(format!("на связи · {at} · напарников {n}"))),
                Status::Failed(e) => ui.label(RichText::new(format!("нет связи: {e}")).color(GOLD)),
            };
        });
        ui.label(muted(format!("Сервер {server}. Ему передаются имя, активные задания и отмеченные цели.")));
        ui.horizontal(|ui| {
            if primary(ui, "Скопировать код группы").clicked() {
                ui.ctx().copy_text(self.profile.party_group.clone());
                self.toast("Код группы скопирован");
            }
            if ui.button("Выйти из группы").clicked() {
                self.leave_group();
                self.toast("Вы вышли из группы");
            }
        });
    }

    fn party_card(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        self.group_ui(ui);
        separator(ui);
        ui.add(egui::Label::new(muted("Без сервера: вы копируете свой код и отправляете напарникам, они — вам. В коде только активные задания и отмеченные цели, без личных данных. Обновляйте код, когда прогресс изменился.")).wrap());
        ui.horizontal(|ui| {
            ui.label("Моё имя");
            if ui.add(egui::TextEdit::singleline(&mut self.profile.party_name).hint_text("Как вас увидят напарники").desired_width(180.0).char_limit(12)).changed() {
                self.touch();
            }
            if primary(ui, "Скопировать мой код").clicked() {
                ui.ctx().copy_text(self.party_code());
                self.toast(format!("Код скопирован · активных заданий {}", self.live_count()));
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.party_input).hint_text("Вставьте код напарника · TS1-…").desired_width(ui.available_width() - 130.0));
            if ui.add_enabled(!self.party_input.trim().is_empty(), egui::Button::new("Добавить")).clicked() {
                let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
                let added = party::decode(&self.party_input, &db, &now).and_then(|mate| {
                    let name = mate.name.clone();
                    let count = mate.quests.len();
                    self.profile.add_mate(mate).map(|_| (name, count))
                });
                match added {
                    Ok((name, count)) => {
                        self.party_input.clear();
                        self.touch();
                        self.toast(format!("{name} · активных заданий {count}"));
                    }
                    Err(e) => self.toast_for(e, 9.0),
                }
            }
        });
        if self.profile.party.is_empty() {
            ui.label(muted(format!("Напарников пока нет. Можно добавить до {}.", party::MATES_MAX)));
        }
        let mut remove = None;
        for (i, mate) in self.profile.party.iter().enumerate() {
            let shared = mate.quests.iter().filter(|q| self.profile.is_live(&q.0)).count();
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("● {}", mate.name)).color(PARTY).font(bold(14.0)));
                let source = if mate.id.is_empty() { "код от" } else { "группа ·" };
                ui.label(muted(format!("заданий {} · общих с вами {shared} · {source} {}", mate.quests.len(), mate.at)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if chip(ui, "Убрать").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            let mate = self.profile.party.remove(i);
            self.touch();
            self.toast_undo(format!("{} убран из пати", mate.name), Undo::Mate(i, mate));
        }
        if !self.profile.party.is_empty() {
            ui.label(muted("Задания напарников видны в списке (фильтр «Задания пати»), в дереве и на карте в режиме «Активные»."));
        }
    }

    pub fn profiles_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(1180.0);
            ui.columns(2, |cols| {
                let ui = &mut cols[0];
                card(ui, "Профили", |ui| {
                    ui.horizontal(|ui| {
                        for n in 1..=3u8 {
                            let on = self.settings.profile == n;
                            if ui.add(egui::Button::new(strong(format!("Профиль {n}"), 14.0)).selected(on).min_size(vec2(110.0, 36.0))).clicked() && !on {
                                self.switch_profile(n);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Журналы игры обновляют");
                        let mut sync = self.settings.sync_profile;
                        egui::ComboBox::from_id_salt("sync").selected_text(format!("Профиль {sync}")).show_ui(ui, |ui| {
                            for n in 1..=3u8 {
                                ui.selectable_value(&mut sync, n, format!("Профиль {n}"));
                            }
                        });
                        if sync != self.settings.sync_profile {
                            self.settings.sync_profile = sync;
                            self.store.save_settings(&self.settings).ok();
                            self.watcher.cmd.send(Cmd::Rescan).ok();
                        }
                    });
                    ui.label(muted("Учитываются только записи обычного режима (не PvE) того игрового профиля, к которому привязан этот профиль."));
                    if let Some(pid) = &self.profile.pid {
                        ui.label(muted(format!("Привязан к игровому профилю …{}", &pid[pid.len().saturating_sub(6)..])));
                    }
                });
                card(ui, "Копии и восстановление", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if primary(ui, "Сохранить копию…").clicked() {
                            self.export();
                        }
                        if ui.button("Восстановить из файла…").clicked() {
                            self.pick_backup();
                        }
                        if ui.button("Папка автокопий").clicked() {
                            open_folder(&self.store.backups_dir());
                        }
                        if ui.add(egui::Button::new(RichText::new("Сбросить профиль").color(GOLD))).clicked() {
                            self.confirm = Some(Confirm::Reset);
                        }
                    });
                    ui.add(egui::Label::new(muted("Автокопия делается раз в день и перед сбросом, восстановлением и началом заново; хранятся последние 20 на профиль. Файл копии подходит и от прежней версии RAID.")).wrap());
                });
                card(ui, "Пати · до 4 напарников", |ui| self.party_card(ui));

                let ui = &mut cols[1];
                card(ui, "Игра", |ui| {
                    ui.label(muted("Папка журналов (Logs)"));
                    ui.add(egui::Label::new(path_text(&self.settings.logs_dir)).wrap());
                    if !self.logs_source.is_empty() {
                        ui.label(muted(&self.logs_source));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Выбрать…").clicked() {
                            self.pick_logs();
                        }
                        if ui.button("Найти автоматически").clicked() {
                            self.auto_logs();
                        }
                        if ui.button("Проверить сейчас").clicked() {
                            self.watcher.cmd.send(Cmd::Rescan).ok();
                        }
                    });
                    ui.label(RichText::new(&self.sync_text).color(if self.sync_bad { GOLD } else { GREEN }).size(13.0));
                    separator(ui);
                    ui.label(muted("Папка снимков игры — по ней определяется позиция в рейде"));
                    ui.add(egui::Label::new(self.screens_dir().display().to_string()).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Выбрать…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().set_title("Папка снимков игры").pick_folder() {
                                self.settings.screens_dir = Some(dir);
                                self.store.save_settings(&self.settings).ok();
                                self.send_paths();
                            }
                        }
                        if self.settings.screens_dir.is_some() && ui.button("По умолчанию").clicked() {
                            self.settings.screens_dir = None;
                            self.store.save_settings(&self.settings).ok();
                            self.send_paths();
                        }
                    });
                    if ui.checkbox(&mut self.settings.auto_open, "Открывать карту при начале рейда").changed() {
                        self.store.save_settings(&self.settings).ok();
                    }
                });
                card(ui, "Данные", |ui| {
                    ui.label(format!("Снимок данных от {} · заданий {} · {}", db.meta.date, db.quests, if db.pack { "установленный пакет" } else { "встроенные" }));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Установить пакет данных…").clicked() {
                            self.load_pack();
                        }
                        if db.pack && ui.button("Вернуть встроенные").clicked() {
                            self.drop_pack();
                        }
                    });
                    ui.add(egui::Label::new(muted("Пакет — папка с файлами данных, собранная командой tools/prepare.py --pack. Перед установкой он проверяется целиком; повреждённый пакет не заменит рабочие данные.")).wrap());
                });
                card(ui, "Обновления", |ui| {
                    use crate::update::State;
                    let state = self.updater.state();
                    let mb = |b: u64| b as f64 / 1_048_576.0;
                    let (text, color) = match &state {
                        _ if !self.updater.managed() => ("Сборка разработчика: обновление отключено.".to_string(), MUTED),
                        State::Idle => ("Проверка ещё не выполнялась.".to_string(), MUTED),
                        State::Checking => ("Проверяю…".to_string(), MUTED),
                        State::Latest => ("Установлена последняя версия.".to_string(), GREEN),
                        State::Loading { version, done, total } => (format!("Загружаю версию {version}: {:.0} из {:.0} МБ", mb(*done), mb(*total)), GOLD),
                        State::Unpacking { version } => (format!("Распаковываю версию {version}…"), GOLD),
                        State::Ready { version, .. } => (format!("Версия {version} загружена. Она установится при следующем запуске."), GOLD),
                        State::Failed(e) => (format!("Не получилось: {e}"), GOLD),
                    };
                    ui.label(format!("Tarkov's Secretary {}", env!("CARGO_PKG_VERSION")));
                    ui.add(egui::Label::new(RichText::new(text).color(color).size(13.0)).wrap());
                    if let State::Ready { notes, .. } = &state {
                        if !notes.is_empty() {
                            ui.add(egui::Label::new(muted(notes)).wrap());
                        }
                    }
                    ui.horizontal_wrapped(|ui| {
                        if matches!(state, State::Ready { .. }) {
                            if ui.button("Перезапустить и установить").clicked() {
                                self.restart_for_update(ui.ctx());
                            }
                        } else if self.updater.managed() && ui.button("Проверить сейчас").clicked() {
                            self.updater.start(ui.ctx());
                        }
                    });
                    if ui.checkbox(&mut self.settings.updates, "Проверять и загружать обновления при запуске").changed() {
                        self.store.save_settings(&self.settings).ok();
                    }
                    ui.add(egui::Label::new(muted("Загружаются только изменившиеся части. Файлы проверяются по контрольной сумме, старые заменяются целиком, временная папка удаляется. Профили и настройки не затрагиваются.")).wrap());
                });
                card(ui, "Диагностика", |ui| {
                    let d = self.watcher.diag.lock().map(|d| d.clone()).unwrap_or_default();
                    let shown = |s: &str| if s.is_empty() { "—".to_string() } else { s.to_string() };
                    let lines = [
                        ("Версия", format!("Tarkov's Secretary {}", env!("CARGO_PKG_VERSION"))),
                        ("Последняя проверка журналов", format!("{} · {} мс", shown(&d.scan_at), d.scan_ms)),
                        ("Последний сеанс", shown(&d.session)),
                        ("Последнее событие задания", shown(&d.last_event)),
                        ("Рейд", shown(&d.raid)),
                        ("Снимки позиции", shown(&d.shots)),
                        ("Ошибка", shown(&d.error)),
                        ("Изображения в памяти", format!("{} МБ", self.images.memory() >> 20)),
                        ("Папка данных профиля", self.store.dir.display().to_string()),
                    ];
                    egui::Grid::new("diag").num_columns(2).spacing(vec2(14.0, 5.0)).show(ui, |ui| {
                        for (name, value) in &lines {
                            ui.label(muted(*name));
                            ui.add(egui::Label::new(value).wrap());
                            ui.end_row();
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Скопировать отчёт").clicked() {
                            // Folder paths can contain the Windows user name, so they stay out of the report.
                            let text: Vec<String> = lines.iter().take(8).map(|(n, v)| format!("{n}: {v}")).collect();
                            ui.ctx().copy_text(text.join("\n"));
                            self.toast("Отчёт скопирован. Путей к папкам и идентификаторов в нём нет.");
                        }
                        if ui.button("Открыть папку данных").clicked() {
                            open_folder(&self.store.dir);
                        }
                        if ui.button("Первичная настройка").clicked() {
                            self.setup_open = true;
                        }
                    });
                });
            });
        });
    }

    pub fn setup_ui(&mut self, ctx: &egui::Context) {
        let mut done = false;
        egui::Modal::new(egui::Id::unique("setup")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(strong("Добро пожаловать в Tarkov's Secretary", 22.0));
            ui.add(egui::Label::new("Три коротких шага — и задания будут отмечаться сами.").wrap());
            h4(ui, "1 · Журналы игры");
            match &self.settings.logs_dir {
                Some(dir) => {
                    ui.label(RichText::new(format!("✓ {}", dir.display())).color(GREEN));
                    if !self.logs_source.is_empty() {
                        ui.label(muted(&self.logs_source));
                    }
                }
                None => {
                    ui.label(RichText::new("Игру найти не удалось — укажите папку Logs внутри папки Escape from Tarkov.").color(GOLD));
                }
            }
            ui.horizontal(|ui| {
                if ui.button("Выбрать папку…").clicked() {
                    self.pick_logs();
                }
                if ui.button("Найти автоматически").clicked() {
                    self.auto_logs();
                }
            });
            h4(ui, "2 · Позиция на карте");
            ui.add(egui::Label::new(format!("Сделайте снимок в рейде клавишей снимка экрана игры — программа прочитает координаты из имени файла и покажет вас на карте. Папка снимков: {}", self.screens_dir().display())).wrap());
            h4(ui, "3 · Прогресс из прежней версии");
            ui.add(egui::Label::new("В прежней версии (RAID 3) откройте «Профили» → «Скачать копию», затем выберите этот файл здесь. Шаг можно пропустить и сделать позже в разделе «Профили».").wrap());
            if ui.button("Выбрать файл копии…").clicked() {
                self.pick_backup();
            }
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Готово").clicked() {
                    done = true;
                }
            });
        });
        if done {
            self.setup_open = false;
            self.settings.setup_done = true;
            self.store.save_settings(&self.settings).ok();
        }
    }
}
