//! The story section: chapters with steps, hand-kept progress and a way to the map.

use crate::app::*;
use crate::data::Chapter;
use crate::profile::Profile;
use egui::{Color32, RichText, Stroke, Ui};

/// Steps written as «…или» are other ways to do the step before them.
fn is_alt(text: &str) -> bool {
    text.starts_with('…')
}

/// Done and all steps of a chapter; alternatives count as one.
pub fn progress(p: &Profile, c: &Chapter) -> (usize, usize) {
    let (mut done, mut all, mut open) = (0, 0, false);
    for (j, s) in c.steps.iter().enumerate() {
        let hit = p.story_done(&c.id, j);
        if is_alt(&s.t) && all > 0 {
            if hit && open {
                done += 1;
                open = false;
            }
        } else {
            all += 1;
            open = !hit;
            done += hit as usize;
        }
    }
    (done, all)
}

impl App {
    pub fn story_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        if db.story.is_empty() {
            ui.label(muted("Данных о сюжете нет: в папке assets/data не найден story.json."));
            return;
        }
        self.story_sel = self.story_sel.min(db.story.len() - 1);
        egui::Panel::left("story-list").exact_size(330.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 12, top: 0, bottom: 0 })).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for (i, c) in db.story.iter().enumerate() {
                    let (done, all) = progress(&self.profile, c);
                    let on = i == self.story_sel;
                    let (state, color) = if done == all { ("Пройдено", GREEN) } else if done > 0 { ("В работе", GOLD) } else { ("Не начато", MUTED) };
                    let branch = c.id.starts_with("bilet-") || c.id == "kompromat";
                    let frame = egui::Frame::new().fill(if on { SELECTED } else { PANEL }).stroke(Stroke::new(1.0, if on { GREEN } else { BORDER })).corner_radius(10).inner_margin(10).outer_margin(egui::Margin { left: if branch { 16 } else { 0 }, right: 0, top: 0, bottom: 6 });
                    let r = frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(&c.n).font(bold(14.5)).color(TEXT)).wrap().selectable(false));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(state).color(color).size(12.0));
                            ui.label(muted(format!("{done} / {all}")).size(12.0));
                        });
                        let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 3.0), egui::Sense::hover());
                        ui.painter().rect_filled(bar, 2, BORDER);
                        let mut fill = bar;
                        fill.set_width(bar.width() * done as f32 / all.max(1) as f32);
                        ui.painter().rect_filled(fill, 2, color);
                    }).response;
                    if r.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.story_sel = i;
                    }
                }
            });
        });
        egui::CentralPanel::default().frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(13).inner_margin(20)).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt(("story", self.story_sel)).auto_shrink([false, false]).show(ui, |ui| self.chapter(ui, self.story_sel));
        });
    }

    fn chapter(&mut self, ui: &mut Ui, ci: usize) {
        let db = self.db.clone();
        let c = &db.story[ci];
        let (done, all) = progress(&self.profile, c);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&c.n).font(bold(24.0)).color(TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if done > 0 && chip(ui, "Сбросить").clicked() {
                    for j in 0..c.steps.len() {
                        self.profile.story.remove(&Profile::obj_key(&c.id, j));
                    }
                    self.touch();
                }
                if done < all && chip(ui, RichText::new("✓ Глава пройдена").color(GREEN)).clicked() {
                    // Alternatives stay as they are: only the main way is ticked.
                    let mut open = false;
                    for (j, s) in c.steps.iter().enumerate() {
                        let hit = self.profile.story_done(&c.id, j);
                        if is_alt(&s.t) {
                            open &= !hit;
                        } else {
                            if open {
                                self.profile.story.insert(Profile::obj_key(&c.id, j - 1 - c.steps[..j].iter().rev().take_while(|s| is_alt(&s.t)).count()), true);
                            }
                            open = !hit;
                        }
                    }
                    if open {
                        let last = c.steps.len() - 1 - c.steps.iter().rev().take_while(|s| is_alt(&s.t)).count();
                        self.profile.story.insert(Profile::obj_key(&c.id, last), true);
                    }
                    self.touch();
                }
            });
        });
        ui.label(RichText::new(format!("Сюжет · шагов {done} / {all}")).color(if done == all { GREEN } else { MUTED }));
        ui.add_space(8.0);
        egui::Frame::new().fill(BG).stroke(Stroke::new(1.0, BORDER)).corner_radius(10).inner_margin(12).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("КАК НАЧИНАЕТСЯ").font(bold(11.5)).color(MUTED));
            ui.add(egui::Label::new(RichText::new(&c.start).color(TEXT)).wrap());
            for (title, ids) in [("Перед этим", &c.prev), ("Дальше", &c.next)] {
                if ids.is_empty() {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(muted(title));
                    for id in ids {
                        if let Some(k) = db.story.iter().position(|o| &o.id == id) {
                            let (d, a) = progress(&self.profile, &db.story[k]);
                            let mark = if d == a { "✓ " } else { "" };
                            if chip(ui, RichText::new(format!("{mark}{}", db.story[k].n)).color(if d == a { GREEN } else { TEXT })).clicked() {
                                self.story_sel = k;
                            }
                        }
                    }
                });
            }
            if !c.note.is_empty() {
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(&c.note).color(GOLD)).wrap());
            }
        });
        if !c.items.is_empty() {
            h4(ui, "Понадобится");
            self.item_links(ui, &c.items);
        }
        h4(ui, "Шаги");
        let mut n = 0;
        for (j, s) in c.steps.iter().enumerate() {
            let alt = is_alt(&s.t);
            n += !alt as usize;
            let checked = self.profile.story_done(&c.id, j);
            ui.horizontal(|ui| {
                ui.add_space(if alt { 26.0 } else { 0.0 });
                let mut value = checked;
                if ui.checkbox(&mut value, "").changed() {
                    self.profile.story.insert(Profile::obj_key(&c.id, j), value);
                    self.touch();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(m) = db.maps.get(&s.map) {
                        // Green: the place is known; grey: only the location.
                        let (sign, color, tip) = match (s.p.is_some(), s.exact) {
                            (true, true) => ("⌖", GREEN, "Показать дверь на карте"),
                            (true, false) => ("⌖ ≈", GREEN, "Показать район на карте: место примерное"),
                            _ => ("▦", MUTED, "Открыть карту локации: точного места в данных нет"),
                        };
                        if chip(ui, RichText::new(format!("{sign} {}", m.n)).color(color)).on_hover_text(tip).clicked() {
                            self.open_story_map(ci, j);
                        }
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        let text = if alt { s.t.clone() } else { format!("{n}. {}", s.t) };
                        ui.add(egui::Label::new(RichText::new(text).font(font(14.5)).color(if checked { MUTED } else { TEXT })).wrap());
                        if !s.h.is_empty() {
                            ui.add(egui::Label::new(muted(&s.h).size(12.5)).wrap());
                        }
                    });
                });
            });
            ui.add_space(5.0);
        }
        ui.add_space(8.0);
        ui.add(egui::Label::new(muted("Игра не пишет сюжетные события в журналы, поэтому шаги отмечаются вручную. Зелёная метка ведёт к двери или району на карте, серая открывает локацию без точки.").size(12.0).color(Color32::from_gray(120))).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::StoryStep;

    #[test]
    fn alternatives_count_as_one_step() {
        let step = |t: &str| StoryStep { t: t.into(), ..Default::default() };
        let c = Chapter { id: "c".into(), steps: vec![step("Найти записку"), step("…или в другой комнате"), step("Поговорить")], ..Default::default() };
        let mut p = Profile::default();
        assert_eq!(progress(&p, &c), (0, 2));
        p.story.insert(Profile::obj_key("c", 1), true);
        assert_eq!(progress(&p, &c), (1, 2));
        p.story.insert(Profile::obj_key("c", 0), true);
        p.story.insert(Profile::obj_key("c", 2), true);
        assert_eq!(progress(&p, &c), (2, 2));
    }
}
