//! Pictures of loot containers, drawn from simple shapes after the way the objects look in the game.

use egui::{pos2, vec2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke};

fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

struct Pen<'a> {
    p: &'a Painter,
    r: Rect,
    k: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.r.min + vec2(x, y) * self.r.size()
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32, round: u8, fill: u32) {
        self.p.rect_filled(Rect::from_min_max(self.at(x0, y0), self.at(x1, y1)), CornerRadius::same(round), rgb(fill).gamma_multiply(self.k));
    }
    fn line(&self, pts: &[(f32, f32)], w: f32, c: u32) {
        self.p.line(pts.iter().map(|&(x, y)| self.at(x, y)).collect(), Stroke::new(w * self.r.width() / 22.0, rgb(c).gamma_multiply(self.k)));
    }
    fn poly(&self, pts: &[(f32, f32)], fill: u32) {
        self.p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| self.at(x, y)).collect(), rgb(fill).gamma_multiply(self.k), Stroke::NONE));
    }
    fn dot(&self, x: f32, y: f32, rad: f32, fill: u32) {
        self.p.circle_filled(self.at(x, y), rad * self.r.width(), rgb(fill).gamma_multiply(self.k));
    }
    fn ring(&self, x: f32, y: f32, rad: f32, w: f32, c: u32) {
        self.p.circle_stroke(self.at(x, y), rad * self.r.width(), Stroke::new(w * self.r.width() / 22.0, rgb(c).gamma_multiply(self.k)));
    }
    /// A box seen from the front: body, lid line and two latches.
    fn case(&self, x0: f32, y0: f32, x1: f32, y1: f32, body: u32, trim: u32) {
        self.rect(x0, y0, x1, y1, 2, body);
        self.line(&[(x0, y0 + (y1 - y0) * 0.32), (x1, y0 + (y1 - y0) * 0.32)], 1.2, trim);
        for x in [x0 + (x1 - x0) * 0.25, x0 + (x1 - x0) * 0.75] {
            self.rect(x - 0.035, y0 + (y1 - y0) * 0.22, x + 0.035, y0 + (y1 - y0) * 0.44, 1, trim);
        }
    }
    fn cross(&self, x: f32, y: f32, s: f32, c: u32) {
        self.rect(x - s * 0.3, y - s, x + s * 0.3, y + s, 0, c);
        self.rect(x - s, y - s * 0.3, x + s, y + s * 0.3, 0, c);
    }
    /// A body lying on the ground: head, torso, limbs.
    fn body(&self, cloth: u32, skin: u32) {
        self.dot(0.24, 0.42, 0.11, skin);
        self.poly(&[(0.34, 0.30), (0.66, 0.34), (0.66, 0.58), (0.34, 0.56)], cloth);
        self.line(&[(0.66, 0.40), (0.88, 0.30)], 2.6, cloth);
        self.line(&[(0.66, 0.52), (0.90, 0.64)], 2.6, cloth);
        self.line(&[(0.44, 0.56), (0.36, 0.78)], 2.2, cloth);
        self.line(&[(0.46, 0.31), (0.56, 0.14)], 2.2, cloth);
    }
    fn mound(&self) {
        self.poly(&[(0.04, 0.86), (0.22, 0.62), (0.50, 0.54), (0.78, 0.62), (0.96, 0.86)], 0x6b4f32);
        self.line(&[(0.04, 0.86), (0.96, 0.86)], 1.4, 0x3d2d1c);
    }
    fn crate_box(&self, wood: u32, dark: u32) {
        self.rect(0.12, 0.26, 0.88, 0.82, 1, wood);
        for y in [0.44, 0.63] {
            self.line(&[(0.12, y), (0.88, y)], 1.0, dark);
        }
        self.rect(0.12, 0.26, 0.22, 0.82, 0, dark);
        self.rect(0.78, 0.26, 0.88, 0.82, 0, dark);
    }
}

/// Draw the picture of a container kind inside the square.
pub fn draw(p: &Painter, r: Rect, name: &str, dim: bool) {
    let d = Pen { p, r, k: if dim { 0.55 } else { 1.0 } };
    match name {
        "Куртка" => {
            d.poly(&[(0.30, 0.16), (0.70, 0.16), (0.78, 0.86), (0.22, 0.86)], 0x5d6b3a);
            d.poly(&[(0.30, 0.16), (0.22, 0.86), (0.06, 0.70), (0.14, 0.26)], 0x4c5830);
            d.poly(&[(0.70, 0.16), (0.86, 0.26), (0.94, 0.70), (0.78, 0.86)], 0x4c5830);
            d.line(&[(0.38, 0.16), (0.50, 0.36), (0.62, 0.16)], 1.6, 0xd9dfc4);
            d.line(&[(0.50, 0.36), (0.50, 0.86)], 1.2, 0x2c3319);
            d.rect(0.58, 0.56, 0.72, 0.68, 0, 0x7d8b52);
        }
        "Спортивная сумка" | "Медсумка" => {
            let (body, trim) = if name == "Медсумка" { (0xb8433a, 0xf2e9e4) } else { (0x3b6ea8, 0xdfe9f5) };
            d.line(&[(0.30, 0.42), (0.36, 0.20), (0.64, 0.20), (0.70, 0.42)], 1.8, 0x1b1f22);
            d.rect(0.08, 0.38, 0.92, 0.80, 5, body);
            d.line(&[(0.14, 0.50), (0.86, 0.50)], 1.2, trim);
            if name == "Медсумка" {
                d.cross(0.50, 0.66, 0.09, trim);
            } else {
                d.rect(0.42, 0.58, 0.58, 0.70, 1, trim);
            }
        }
        "Выдвижной ящик" => {
            d.rect(0.20, 0.10, 0.80, 0.90, 1, 0x8d949a);
            for y in [0.37, 0.63] {
                d.line(&[(0.20, y), (0.80, y)], 1.2, 0x3a3f44);
            }
            for y in [0.235, 0.50, 0.765] {
                d.line(&[(0.40, y), (0.60, y)], 1.8, 0x23272a);
            }
        }
        "Ящик для инструментов" => {
            d.line(&[(0.34, 0.36), (0.34, 0.20), (0.66, 0.20), (0.66, 0.36)], 2.0, 0x24282b);
            d.case(0.10, 0.36, 0.90, 0.82, 0xc0392b, 0x2a1512);
        }
        "Деревянный ящик" => {
            d.crate_box(0xa9773f, 0x6a4520);
            d.line(&[(0.22, 0.26), (0.78, 0.82)], 1.0, 0x6a4520);
        }
        "Оружейный кофр" => d.case(0.16, 0.22, 0.84, 0.82, 0x66735f, 0x23291f),
        "Большой оружейный кофр" => d.case(0.04, 0.36, 0.96, 0.72, 0x66735f, 0x23291f),
        "Черный оружейный ящик" => {
            d.case(0.05, 0.30, 0.95, 0.78, 0x2a2d30, 0x9aa1a6);
            d.line(&[(0.05, 0.30), (0.95, 0.30), (0.95, 0.78), (0.05, 0.78), (0.05, 0.30)], 1.0, 0x9aa1a6);
        }
        "Зеленый оружейный ящик" => {
            d.case(0.08, 0.18, 0.92, 0.86, 0x3f6b3a, 0x16260f);
            d.dot(0.50, 0.66, 0.07, 0xd7e6c9);
        }
        "Системный блок" => {
            d.rect(0.28, 0.08, 0.72, 0.92, 1, 0xcfd3d6);
            d.rect(0.34, 0.16, 0.66, 0.24, 0, 0x3b4146);
            d.rect(0.34, 0.30, 0.66, 0.38, 0, 0x3b4146);
            d.dot(0.50, 0.56, 0.05, 0x39c56b);
            for y in [0.72, 0.79] {
                d.line(&[(0.36, y), (0.64, y)], 1.0, 0x7d858b);
            }
        }
        "Кассовый аппарат" | "Банковский кассовый аппарат" => {
            let body = if name == "Кассовый аппарат" { 0x8e969c } else { 0xc9a646 };
            d.rect(0.30, 0.12, 0.74, 0.34, 1, 0x1f2a24);
            d.line(&[(0.36, 0.23), (0.68, 0.23)], 1.4, 0x5fe08a);
            d.poly(&[(0.20, 0.38), (0.80, 0.38), (0.88, 0.66), (0.12, 0.66)], body);
            for (x, y) in [(0.34, 0.47), (0.50, 0.47), (0.66, 0.47), (0.32, 0.57), (0.50, 0.57), (0.68, 0.57)] {
                d.dot(x, y, 0.033, 0x20252a);
            }
            d.rect(0.08, 0.68, 0.92, 0.88, 1, 0x4a5157);
            d.line(&[(0.40, 0.78), (0.60, 0.78)], 1.6, 0x15181a);
        }
        "Гранатный ящик" => {
            d.case(0.10, 0.36, 0.90, 0.86, 0x4b5d33, 0x1c2412);
            d.dot(0.50, 0.24, 0.12, 0x3d4a2a);
            d.rect(0.46, 0.06, 0.54, 0.14, 0, 0x9aa37e);
            d.line(&[(0.54, 0.08), (0.66, 0.16)], 1.4, 0x9aa37e);
        }
        "Патронный ящик" => {
            d.case(0.10, 0.40, 0.90, 0.86, 0x57613c, 0x1f2414);
            for x in [0.34, 0.50, 0.66] {
                d.rect(x - 0.045, 0.16, x + 0.045, 0.36, 1, 0xc99a3c);
                d.poly(&[(x - 0.045, 0.16), (x + 0.045, 0.16), (x, 0.06)], 0xb5683a);
            }
        }
        "Труп дикого" => d.body(0x7a5a3a, 0xd9b99a),
        "Труп бойца ЧВК" => d.body(0x4d6a7d, 0xd9b99a),
        "Труп гражданского" => d.body(0x9aa0a6, 0xd9b99a),
        "Труп лаборанта" => d.body(0xf0f2f4, 0xd9b99a),
        "Закопанная бочка" => {
            d.rect(0.30, 0.20, 0.70, 0.74, 3, 0x3d7fb5);
            for y in [0.34, 0.52] {
                d.line(&[(0.30, y), (0.70, y)], 1.4, 0x1e4466);
            }
            d.mound();
        }
        "Закопанный ящик" => {
            d.rect(0.28, 0.34, 0.72, 0.74, 1, 0x596b3c);
            d.line(&[(0.28, 0.46), (0.72, 0.46)], 1.2, 0x232b15);
            d.mound();
            d.line(&[(0.80, 0.12), (0.62, 0.50)], 1.6, 0xb98a55);
            d.poly(&[(0.58, 0.46), (0.68, 0.50), (0.60, 0.62)], 0xa9b0b5);
        }
        "Ящик техснабжения" => {
            d.crate_box(0x7a838a, 0x42484d);
            d.ring(0.50, 0.54, 0.12, 2.4, 0xe8ecef);
            d.dot(0.50, 0.54, 0.04, 0xe8ecef);
        }
        "Ящик с продовольствием" => {
            d.crate_box(0x8c9a55, 0x4c562b);
            d.rect(0.40, 0.40, 0.60, 0.70, 2, 0xe6d8a8);
            d.line(&[(0.40, 0.50), (0.60, 0.50)], 1.2, 0xb5683a);
        }
        "Ящик медобеспечения" | "Медукладка" => {
            if name == "Медукладка" {
                d.line(&[(0.38, 0.32), (0.38, 0.20), (0.62, 0.20), (0.62, 0.32)], 1.8, 0x2a2d30);
                d.rect(0.16, 0.32, 0.84, 0.80, 3, 0xe9edf0);
            } else {
                d.crate_box(0xe9edf0, 0xaab2b8);
            }
            d.cross(0.50, 0.56, 0.13, 0xd0352b);
        }
        "Пластиковый чемодан" => {
            d.line(&[(0.38, 0.28), (0.38, 0.14), (0.62, 0.14), (0.62, 0.28)], 1.8, 0x2a2d30);
            d.rect(0.14, 0.28, 0.86, 0.86, 4, 0x4f5a66);
            for x in [0.32, 0.50, 0.68] {
                d.line(&[(x, 0.34), (x, 0.80)], 1.0, 0x2c333a);
            }
        }
        "Сейф" | "Банковский сейф" => {
            let body = if name == "Сейф" { 0x6f777e } else { 0x8a7a45 };
            d.rect(0.14, 0.10, 0.86, 0.90, 2, body);
            d.rect(0.22, 0.18, 0.78, 0.82, 1, 0x30363b);
            d.ring(0.46, 0.50, 0.13, 2.0, 0xe1e5e8);
            d.line(&[(0.46, 0.50), (0.54, 0.42)], 1.6, 0xe1e5e8);
            d.rect(0.68, 0.40, 0.73, 0.60, 0, 0xe1e5e8);
        }
        "Схрон Штурмана" => {
            d.crate_box(0x5b4a2e, 0x2e2415);
            d.ring(0.40, 0.50, 0.08, 2.2, 0xf2c94c);
            d.line(&[(0.48, 0.50), (0.74, 0.50)], 2.2, 0xf2c94c);
            d.line(&[(0.66, 0.50), (0.66, 0.62)], 2.0, 0xf2c94c);
        }
        _ => {
            d.crate_box(0x8a8f94, 0x4a4f54);
        }
    }
}

/// A container mark on the map: a dark plate with the picture; a gold rim marks the kinds that may hold the item looked for.
pub fn badge(p: &Painter, c: Pos2, size: f32, name: &str, gold: bool, lit: bool, dim: bool) -> Rect {
    let r = Rect::from_center_size(c, vec2(size, size));
    let rim = if lit { Color32::WHITE } else if gold { rgb(0xffd65a) } else { rgb(0x596168) };
    p.rect(r, CornerRadius::same(6), rgb(0x161b1e).gamma_multiply(if dim { 0.8 } else { 1.0 }), Stroke::new(if gold || lit { 2.0 } else { 1.2 }, rim), egui::StrokeKind::Outside);
    draw(p, r.shrink(size * 0.09), name, dim);
    r
}

/// The picture as a widget, for lists.
pub fn icon(ui: &mut egui::Ui, name: &str, size: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(5), rgb(0x161b1e));
    draw(ui.painter(), r.shrink(size * 0.08), name, false);
    let _ = pos2(0.0, 0.0);
}
