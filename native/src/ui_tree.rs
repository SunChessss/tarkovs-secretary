//! The whole quest graph on one canvas.

use crate::app::*;
use crate::data::{norm, Db};
use egui::{pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2};

const NODE: Vec2 = vec2(188.0, 30.0);
const COL: f32 = 236.0;
const ROW: f32 = 38.0;

#[derive(Default)]
pub struct TreeView {
    built: bool,
    /// Top-left corner of every quest's box in world units.
    pos: Vec<Pos2>,
    heads: Vec<(Pos2, String)>,
    size: Vec2,
    /// Height of the part with chains; single quests lie below.
    chains: f32,
    zoom: f32,
    center: Vec2,
    fitted: bool,
    whole: bool,
    pub sel: Option<usize>,
    anc: Vec<bool>,
    desc: Vec<bool>,
    kappa_set: Vec<bool>,
    pub query: String,
    pub kappa: bool,
    jump: bool,
}

/// Quests that must be dealt with before this one.
pub fn parents(db: &Db, i: usize) -> Vec<usize> {
    db.all[i].req.iter().filter_map(|r| db.index.get(&r.0).copied()).filter(|&p| p < db.quests).collect()
}

pub fn spread(db: &Db, start: usize, up: bool, out: &mut [bool]) {
    let mut stack = vec![start];
    while let Some(i) = stack.pop() {
        let near = if up { parents(db, i) } else { db.next[i].iter().copied().filter(|&c| c < db.quests).collect() };
        for n in near {
            if !out[n] {
                out[n] = true;
                stack.push(n);
            }
        }
    }
}

/// Column of each quest: one more than its deepest prerequisite.
pub fn depths(db: &Db) -> Vec<usize> {
    fn go(db: &Db, i: usize, memo: &mut [Option<usize>], busy: &mut [bool]) -> usize {
        if let Some(d) = memo[i] {
            return d;
        }
        if busy[i] {
            return 0;
        }
        busy[i] = true;
        let d = parents(db, i).into_iter().map(|p| go(db, p, memo, busy) + 1).max().unwrap_or(0);
        busy[i] = false;
        memo[i] = Some(d);
        d
    }
    let mut memo = vec![None; db.quests];
    let mut busy = vec![false; db.quests];
    (0..db.quests).map(|i| go(db, i, &mut memo, &mut busy)).collect()
}

impl TreeView {
    fn build(&mut self, db: &Db) {
        let n = db.quests;
        let depth = depths(db);
        let linked: Vec<bool> = (0..n).map(|i| !parents(db, i).is_empty() || db.next[i].iter().any(|&c| c < n)).collect();
        let trader_rank = |i: usize| db.traders.get_index_of(&db.all[i].r).unwrap_or(99);
        self.pos = vec![pos2(0.0, 0.0); n];
        let columns = depth.iter().zip(&linked).filter(|(_, l)| **l).map(|(d, _)| d + 1).max().unwrap_or(1);
        let mut bottom = 0f32;
        for d in 0..columns {
            let mut ids: Vec<(f32, usize)> = (0..n)
                .filter(|&i| linked[i] && depth[i] == d)
                .map(|i| {
                    let ps = parents(db, i);
                    let wish = if ps.is_empty() { trader_rank(i) as f32 * 1e4 + db.all[i].l as f32 } else { ps.iter().map(|&p| self.pos[p].y).sum::<f32>() / ps.len() as f32 };
                    (wish, i)
                })
                .collect();
            ids.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let mut y = 34.0f32;
            for (wish, i) in ids {
                // Roots are stacked; later columns try to stay level with their parents.
                let at = if d == 0 { y } else { y.max(wish) };
                self.pos[i] = pos2(d as f32 * COL, at);
                y = at + ROW;
                bottom = bottom.max(y);
            }
        }
        self.heads.clear();
        self.heads.push((pos2(0.0, 0.0), "ЦЕПОЧКИ ЗАДАНИЙ · слева направо".into()));
        self.chains = bottom;
        let width = columns as f32 * COL - (COL - NODE.x);
        let per_row = ((width + (COL - NODE.x)) / (NODE.x + 12.0)).floor().max(1.0) as usize;
        let mut y = bottom + 46.0;
        self.heads.push((pos2(0.0, y), "ОДИНОЧНЫЕ ЗАДАНИЯ · не связаны с другими".into()));
        y += 34.0;
        for (tid, name) in &db.traders {
            let mut ids: Vec<usize> = (0..n).filter(|&i| !linked[i] && &db.all[i].r == tid).collect();
            if ids.is_empty() {
                continue;
            }
            ids.sort_by_key(|&i| (db.all[i].l, i));
            self.heads.push((pos2(0.0, y), format!("{name} · {}", ids.len())));
            y += 24.0;
            for (k, i) in ids.iter().enumerate() {
                self.pos[*i] = pos2((k % per_row) as f32 * (NODE.x + 12.0), y + (k / per_row) as f32 * ROW);
            }
            y += ids.len().div_ceil(per_row) as f32 * ROW + 14.0;
        }
        self.size = vec2(width, y);
        self.kappa_set = (0..n).map(|i| db.all[i].kap).collect();
        for i in 0..n {
            if db.all[i].kap {
                spread(db, i, true, &mut self.kappa_set);
            }
        }
        self.anc = vec![false; n];
        self.desc = vec![false; n];
        self.zoom = 1.0;
        self.built = true;
    }

    fn select(&mut self, db: &Db, i: Option<usize>) {
        self.sel = i;
        self.anc = vec![false; db.quests];
        self.desc = vec![false; db.quests];
        if let Some(i) = i {
            spread(db, i, true, &mut self.anc);
            spread(db, i, false, &mut self.desc);
        }
    }
}

impl App {
    pub fn show_in_tree(&mut self, i: usize) {
        if i >= self.db.quests {
            return;
        }
        let db = self.db.clone();
        self.go(Page::Tree);
        if !self.tree.built {
            self.tree.build(&db);
        }
        self.tree.select(&db, Some(i));
        self.tree.jump = true;
    }

    pub fn tree_page(&mut self, ui: &mut Ui) {
        let db = self.db.clone();
        if !self.tree.built {
            self.tree.build(&db);
        }
        let n = db.quests;
        let done: Vec<bool> = (0..n).map(|i| self.profile.is_done(&db.all[i].id)).collect();
        let live: Vec<bool> = (0..n).map(|i| self.profile.is_live(&db.all[i].id)).collect();
        let ready: Vec<bool> = (0..n).map(|i| self.profile.ready(&db.all[i])).collect();
        let party: Vec<bool> = (0..n).map(|i| self.profile.party.iter().any(|m| m.has(&db.all[i].id))).collect();
        let q = norm(self.tree.query.trim());
        let found: Vec<usize> = if q.is_empty() { Vec::new() } else { (0..n).filter(|&i| self.haystack[i].contains(&q)).collect() };

        let mut fit = false;
        ui.horizontal_wrapped(|ui| {
            let search = ui.add(egui::TextEdit::singleline(&mut self.tree.query).hint_text("Найти задание в дереве…  Ctrl+K").desired_width(260.0));
            if std::mem::take(&mut self.focus_search) {
                search.request_focus();
            }
            if search.changed() || (search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                let q = norm(self.tree.query.trim());
                if let Some(first) = (!q.is_empty()).then(|| (0..n).find(|&i| self.haystack[i].contains(&q))).flatten() {
                    self.tree.select(&db, Some(first));
                    self.tree.jump = true;
                }
            }
            if !q.is_empty() {
                ui.label(muted(format!("Найдено · {}", found.len())));
            }
            ui.checkbox(&mut self.tree.kappa, RichText::new("◆ Путь к Каппе").color(GOLD));
            if ui.button("−").clicked() {
                self.tree.zoom = (self.tree.zoom * 0.75).max(0.05);
                self.tree.fitted = true;
            }
            if ui.button("+").clicked() {
                self.tree.zoom = (self.tree.zoom * 1.35).min(2.5);
                self.tree.fitted = true;
            }
            if ui.button("Всё дерево").clicked() {
                fit = true;
            }
            for (text, color) in [("✓ выполнено", Color32::from_rgb(0x7f, 0xa0, 0x58)), ("● в работе", GREEN), ("доступно", TEXT), ("закрыто", MUTED), ("● пати", PARTY)] {
                ui.label(RichText::new(text).color(color).size(12.5));
            }
        });
        if self.tree.kappa {
            let total = self.tree.kappa_set.iter().filter(|k| **k).count();
            let left = (0..n).filter(|&i| self.tree.kappa_set[i] && !done[i]).count();
            ui.label(RichText::new(format!("Для Каппы нужно заданий · {total}, осталось · {left}. Остальные приглушены.")).color(GOLD).size(13.0));
        }

        if self.tree.sel.is_some() {
            egui::Panel::right("tree-info").exact_size(310.0).resizable(false).show_separator_line(false).frame(egui::Frame::new().fill(PANEL).stroke(Stroke::new(1.0, BORDER)).corner_radius(12).inner_margin(14).outer_margin(egui::Margin { left: 12, right: 0, top: 6, bottom: 0 })).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.tree_info(ui, &done, &live, &ready));
            });
        }
        let t = &mut self.tree;
        let (resp, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let view = resp.rect;
        painter.rect_filled(view, CornerRadius::same(10), Color32::from_rgb(0x0d, 0x10, 0x12));
        let painter = painter.with_clip_rect(view);
        if fit {
            t.fitted = false;
            t.whole = true;
        }
        // Keep fitting until the player moves the view, so a window resize at start-up is followed.
        if !t.fitted {
            let fit = t.whole;
            if fit || t.sel.is_none() {
                // Start with all chains in view; single quests are a scroll below.
                let target = if fit { t.size } else { vec2(t.size.x, t.chains) };
                t.zoom = ((view.width() - 30.0) / target.x).min((view.height() - 30.0) / target.y).clamp(0.05, 1.0);
                t.center = target / 2.0;
            }
        }
        if std::mem::take(&mut t.jump) {
            if let Some(i) = t.sel {
                t.center = t.pos[i].to_vec2() + NODE / 2.0;
                t.zoom = t.zoom.max(0.85);
                t.fitted = true;
            }
        }
        if let Some(pointer) = resp.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = pinch * (scroll * 0.0035).exp();
            if (factor - 1.0).abs() > 1e-4 {
                let under = t.center + (pointer - view.center()) / t.zoom;
                t.zoom = (t.zoom * factor).clamp(0.05, 2.5);
                t.fitted = true;
                t.center = under - (pointer - view.center()) / t.zoom;
            }
        }
        if resp.dragged() {
            t.center -= resp.drag_delta() / t.zoom;
            t.fitted = true;
        }
        t.center = t.center.clamp(vec2(0.0, 0.0), t.size);
        let (zoom, center) = (t.zoom, t.center);
        let to_screen = |p: Pos2| view.center() + (p.to_vec2() - center) * zoom;
        let lit = |i: usize| t.sel == Some(i) || t.anc[i] || t.desc[i];
        let dimmed = |i: usize| (t.sel.is_some() && !lit(i)) || (t.kappa && !t.kappa_set[i]) || (!q.is_empty() && t.sel.is_none() && !found.contains(&i));

        for (at, text) in &t.heads {
            let p = to_screen(*at);
            if p.y > view.top() - 30.0 && p.y < view.bottom() {
                painter.text(pos2(p.x.max(view.left() + 10.0), p.y), Align2::LEFT_TOP, text, bold((13.0 * zoom).clamp(10.0, 15.0)), MUTED);
            }
        }
        // Links first, so boxes cover their ends.
        for i in 0..n {
            for &c in db.next[i].iter().filter(|&&c| c < n) {
                let a = to_screen(t.pos[i] + vec2(NODE.x, NODE.y / 2.0));
                let b = to_screen(t.pos[c] + vec2(0.0, NODE.y / 2.0));
                if !view.intersects(Rect::from_two_pos(a, b).expand(2.0)) {
                    continue;
                }
                let strong = lit(i) && lit(c);
                let color = if strong {
                    if done[i] { Color32::from_rgb(0x7f, 0xa0, 0x58) } else { GREEN }
                } else if dimmed(i) || dimmed(c) {
                    Color32::from_rgb(0x22, 0x28, 0x2a)
                } else if done[i] {
                    Color32::from_rgb(0x4c, 0x60, 0x38)
                } else {
                    Color32::from_rgb(0x4a, 0x54, 0x58)
                };
                let bend = ((b.x - a.x) * 0.5).max(8.0);
                let curve = egui::epaint::CubicBezierShape::from_points_stroke([a, a + vec2(bend, 0.0), b - vec2(bend, 0.0), b], false, Color32::TRANSPARENT, Stroke::new(if strong { 2.0 } else { 1.0 }, color));
                painter.add(curve);
            }
        }
        let hover = resp.hover_pos();
        let mut hit = None;
        let text_size = 12.5 * zoom;
        for i in 0..n {
            let r = Rect::from_min_size(to_screen(t.pos[i]), NODE * zoom);
            if !view.intersects(r) {
                continue;
            }
            let task = &db.all[i];
            let (mut fill, mut line, mut ink) = if done[i] {
                (Color32::from_rgb(0x1f, 0x2a, 0x1b), Color32::from_rgb(0x4c, 0x60, 0x38), Color32::from_rgb(0x9d, 0xbb, 0x7a))
            } else if live[i] {
                (SELECTED, GREEN, GREEN)
            } else if ready[i] {
                (Color32::from_rgb(0x2a, 0x31, 0x35), Color32::from_rgb(0x6b, 0x77, 0x7b), TEXT)
            } else {
                (PANEL, BORDER, MUTED)
            };
            if dimmed(i) {
                fill = fill.gamma_multiply(0.45);
                line = line.gamma_multiply(0.4);
                ink = ink.gamma_multiply(0.35);
            }
            if t.sel == Some(i) {
                line = Color32::WHITE;
            }
            if hover.is_some_and(|h| r.contains(h)) {
                hit = Some(i);
                line = Color32::WHITE;
            }
            painter.rect(r, CornerRadius::same((6.0 * zoom) as u8), fill, Stroke::new(if t.sel == Some(i) { 2.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
            let mut right = r.right() - 5.0 * zoom;
            if task.kap {
                painter.circle_filled(pos2(right - 3.0 * zoom, r.center().y), 3.5 * zoom, if dimmed(i) { GOLD.gamma_multiply(0.4) } else { GOLD });
                right -= 10.0 * zoom;
            }
            if party[i] {
                painter.circle_filled(pos2(right - 3.0 * zoom, r.center().y), 3.5 * zoom, PARTY);
                right -= 10.0 * zoom;
            }
            if text_size >= 6.5 {
                let label = format!("{}{}", if done[i] { "✓ " } else if live[i] { "● " } else { "" }, task.n);
                let clip = Rect::from_min_max(r.min, pos2(right, r.bottom())).intersect(view);
                painter.with_clip_rect(clip).text(pos2(r.left() + 7.0 * zoom, r.center().y), Align2::LEFT_CENTER, label, font(text_size), ink);
            }
        }
        if let Some(i) = hit {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            let task = &db.all[i];
            resp.clone().on_hover_text(format!("{}\n{} · ур. {}", task.n, db.trader(&task.r), task.l));
            if resp.clicked() {
                t.select(&db, Some(i));
            }
            if resp.double_clicked() {
                self.jump(i);
            }
        } else if resp.clicked() {
            t.select(&db, None);
        }
    }

    fn tree_info(&mut self, ui: &mut Ui, done: &[bool], live: &[bool], ready: &[bool]) {
        let db = self.db.clone();
        let Some(i) = self.tree.sel else { return };
        let task = &db.all[i];
        let mut pick = None;
        ui.horizontal(|ui| {
            ui.label(muted(format!("{} · ур. {}{}", db.trader(&task.r), task.l, if task.kap { " · ◆ Каппа" } else { "" })));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if chip(ui, "×").clicked() {
                    pick = Some(None);
                }
            });
        });
        ui.add(egui::Label::new(strong(&task.n, 18.0)).wrap());
        let (state, color) = if done[i] { ("✓ Выполнено", GREEN) } else if live[i] { ("● В работе", GREEN) } else if ready[i] { ("Доступно", TEXT) } else { ("Закрыто", GOLD) };
        ui.label(RichText::new(state).color(color).font(bold(14.0)));
        let mates = self.mates_with(&task.id).join(", ");
        if !mates.is_empty() {
            ui.label(RichText::new(format!("В пати активно у: {mates}")).color(PARTY));
        }
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Открыть карточку").clicked() {
                self.jump(i);
            }
            if !task.m.is_empty() && task.o.iter().any(|o| !o.points.is_empty()) && ui.button("На карте").clicked() {
                let map = task.o.iter().find_map(|o| o.points.first()).map(|p| p.0.clone()).unwrap();
                self.open_map(&map, Some(i), None, None);
            }
        });
        if task.l > self.profile.level && !done[i] {
            ui.label(RichText::new(format!("Нужен уровень {} — у вас {}", task.l, self.profile.level)).color(GOLD));
        }
        let depth = depths(&db);
        let mut before: Vec<usize> = (0..db.quests).filter(|&k| self.tree.anc[k] && !done[k]).collect();
        before.sort_by_key(|&k| (depth[k], k));
        let total_before = self.tree.anc.iter().filter(|a| **a).count();
        h4(ui, "Условия выдачи");
        for line in crate::ui_quests::requirements(&db, task).into_iter().skip(1) {
            ui.add(egui::Label::new(format!("• {line}")).wrap());
        }
        h4(ui, &format!("Сначала выполнить · {} из {}", before.len(), total_before));
        if before.is_empty() {
            if total_before == 0 {
                ui.add(egui::Label::new(muted("Цепочки перед заданием нет.")).wrap());
            } else {
                ui.label(muted("Все предыдущие этапы выполнены."));
            }
        }
        for &k in &before {
            let other = &db.all[k];
            let mark = if live[k] { "● " } else if ready[k] { "" } else { "🔒 " };
            if ui.add(egui::Button::new(RichText::new(format!("{mark}{}", other.n)).color(if live[k] { GREEN } else if ready[k] { TEXT } else { MUTED })).frame(false)).on_hover_text(format!("{} · ур. {}", db.trader(&other.r), other.l)).clicked() {
                pick = Some(Some(k));
            }
        }
        let mut after: Vec<usize> = (0..db.quests).filter(|&k| self.tree.desc[k]).collect();
        after.sort_by_key(|&k| (depth[k], k));
        h4(ui, &format!("Откроет дальше · {}", after.len()));
        let direct: Vec<usize> = db.next[i].iter().copied().filter(|&c| c < db.quests).collect();
        for &k in after.iter().take(40) {
            let other = &db.all[k];
            let text = RichText::new(format!("{}{}{}", if done[k] { "✓ " } else { "" }, other.n, if other.kap { " ◆" } else { "" }));
            let text = if direct.contains(&k) { text.color(TEXT) } else { text.color(MUTED) };
            if ui.add(egui::Button::new(text).frame(false)).clicked() {
                pick = Some(Some(k));
            }
        }
        if after.len() > 40 {
            ui.label(muted(format!("…и ещё {}", after.len() - 40)));
        }
        ui.add_space(8.0);
        ui.label(muted("Двойной щелчок по заданию открывает его карточку."));
        if let Some(p) = pick {
            self.tree.select(&db, p);
            self.tree.jump = p.is_some();
        }
    }
}
