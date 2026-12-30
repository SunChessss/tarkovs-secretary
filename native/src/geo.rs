//! Projection of world coordinates onto plans and assignment of points to floors.

use crate::data::{Plan, P3};

/// Position on the plan as fractions of its width and height (0..1 inside the plan).
pub fn xy(plan: &Plan, x: f64, z: f64) -> (f64, f64) {
    if let Some([size, a, b, c, d, h, r]) = plan.tile {
        let ang = r.to_radians();
        let u = x * ang.cos() - z * ang.sin();
        let v = x * ang.sin() + z * ang.cos();
        let k = 2f64.powf(h) / size;
        return ((u * a + b) * k / plan.cols as f64, (-v * c + d) * k / 8.0);
    }
    let [[l, top], [right, bottom]] = plan.bounds;
    if plan.rot == 90.0 {
        ((bottom - z) / (bottom - top), (l - x) / (l - right))
    } else {
        ((l - x) / (l - right), (z - top) / (bottom - top))
    }
}

/// Width divided by height of the plan image.
pub fn aspect(plan: &Plan) -> f64 {
    if plan.tile.is_some() {
        return plan.cols as f64 / 8.0;
    }
    let [[a, b], [d, e]] = plan.bounds;
    let ratio = ((a - d) / (b - e)).abs();
    if plan.rot == 90.0 {
        1.0 / ratio
    } else {
        ratio
    }
}

/// Indices of overlay layers (floors) that contain the point.
/// An empty result means the base layer.
pub fn floors_of(plan: &Plan, p: P3) -> Vec<usize> {
    let [x, z, y] = p;
    let inside = |b: &[[f64; 2]; 2]| {
        x >= b[0][0].min(b[1][0]) && x <= b[0][0].max(b[1][0]) && z >= b[0][1].min(b[1][1]) && z <= b[0][1].max(b[1][1])
    };
    plan.layers
        .iter()
        .enumerate()
        .filter(|(_, l)| {
            l.extents.iter().any(|e| y >= e.height[0] && y < e.height[1] && e.bounds.as_ref().is_none_or(|bs| bs.iter().any(inside)))
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn has_floors(plan: &Plan) -> bool {
    plan.layers.iter().any(|l| !l.extents.is_empty())
}

/// Whether a point with the given floors is off the currently shown layer.
pub fn off_level(plan: &Plan, floors: &[usize], layer: usize) -> bool {
    if !has_floors(plan) {
        return false;
    }
    if floors.is_empty() {
        layer != 0 && !plan.layers[layer].extents.is_empty()
    } else {
        !floors.contains(&layer)
    }
}

pub fn floor_name(name: &str) -> &str {
    match name {
        "Ground_Level" | "Ground_Floor" => "Земля",
        "First_Floor" => "1 этаж",
        "Second_Floor" => "2 этаж",
        "Third_Floor" => "3 этаж",
        "Fourth_Floor" => "4 этаж",
        "Fifth_Floor" => "5 этаж",
        "Basement" => "Подвал",
        "Underground_Level" => "Подземный",
        "Bunkers" => "Бункеры",
        other => other,
    }
}

/// Planar distance in metres.
pub fn dist(a: P3, b: P3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Db;
    use std::path::Path;

    fn db() -> Db {
        Db::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/data")).unwrap()
    }

    #[test]
    fn customs_dorm_room_is_on_the_second_floor() {
        let db = db();
        let plan = &db.plans["customs"];
        let second = plan.layers.iter().position(|l| l.name == "Second_Floor").unwrap();
        // A point inside the dorms bounds at second-floor height.
        assert_eq!(floors_of(plan, [200.0, 150.0, 4.0]), vec![second]);
        assert!(floors_of(plan, [200.0, 150.0, 0.8]).is_empty(), "ground level");
        assert!(floors_of(plan, [-300.0, -300.0, 4.0]).is_empty(), "outside any building");
        assert!(off_level(plan, &[second], 0) && !off_level(plan, &[second], second));
        assert!(!off_level(plan, &[], 0) && off_level(plan, &[], second));
    }

    #[test]
    fn projection_stays_inside_for_known_points() {
        let db = db();
        for t in db.quests() {
            for o in &t.o {
                for (mid, p) in &o.points {
                    let plan = &db.plans[&db.maps[mid].plan];
                    let (x, y) = xy(plan, p[0], p[1]);
                    assert!(x.is_finite() && y.is_finite());
                    assert!((-0.6..1.6).contains(&x) && (-0.6..1.6).contains(&y), "{} {x} {y}", t.n);
                }
            }
        }
        assert!((aspect(&db.plans["customs"]) - 1070.0 / 544.0).abs() < 1e-9);
    }
}
