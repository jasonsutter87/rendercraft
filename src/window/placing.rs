//! Where things go in the model: what a ray from the camera meets, and where a light can hang or be dragged to.

use eframe::egui;
use crate::trace::{Fixture, Own, Scene};
use eframe::egui::Stroke;
use glam::Vec3;
use super::lens::Lens;

/// The light a ray from the camera meets first, if it's one; through glass, as one sees.
pub(super) fn fixture_at(s: &Scene, mut o: Vec3, d: Vec3) -> Option<&Fixture> {
    for _ in 0..8 {
        let (t, i) = s.bvh.hit(o, d)?;
        let tri = &s.bvh.tris[i];
        if let Some(f) = s.fixtures.get(s.part_of[tri.id as usize] as usize) {
            return Some(f);
        }
        if s.mats[tri.mat as usize].kind != crate::trace::Kind::Glass {
            return None;
        }
        o += d * (t + 1e-3);
    }
    None
}

/// The same place, if it's at the model or near it; otherwise as near to that as there is. The ground goes on for ever, and a
/// light that far off does nothing for what the picture is of.
pub(super) fn beside(s: &Scene, p: Vec3) -> Vec3 {
    let of = s.bvh.tris.iter().filter(|t| s.things[t.id as usize] != crate::trace::GROUND).flat_map(|t| [t.a, t.a + t.e1, t.a + t.e2]);
    let (lo, hi) = of.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
    if !lo.is_finite() {
        return p;
    }
    let near = Vec3::splat(((hi - lo).max_element() * 0.25).clamp(0.5, 5.0));
    p.clamp(lo - near, hi + near).with_z(p.z)
}

/// How far a panel is from what it's on.
pub(super) const OFF_WALL: f32 = 0.03;

/// What a ray meets, and which way that faces (this way).
pub(super) fn surface(s: &Scene, o: Vec3, d: Vec3) -> Option<(Vec3, Vec3)> {
    let (t, i) = s.bvh.hit(o, d)?;
    let n = s.bvh.tris[i].e1.cross(s.bvh.tris[i].e2).normalize_or(-d);
    Some((o + d * t, if n.dot(d) > 0.0 { -n } else { n }))
}

/// Across and up on something that faces so: their cross product is the way it faces.
pub fn along(faces: Vec3) -> [Vec3; 2] {
    let u = Vec3::Z.cross(faces).try_normalize().unwrap_or(Vec3::X);
    [u, faces.cross(u)]
}

pub(super) fn on_plane(o: Vec3, d: Vec3, at: Vec3, faces: Vec3) -> Option<Vec3> {
    let t = (at - o).dot(faces) / d.dot(faces);
    (t.is_finite() && t > 0.01).then(|| o + d * t)
}

/// The panel with two corners across from each other: its middle, and half its edges.
pub(super) fn between(a: Vec3, b: Vec3, [u, v]: [Vec3; 2]) -> (Vec3, [Vec3; 2]) {
    let side = |w: Vec3| {
        let long = (b - a).dot(w);
        // (never so thin that it can't be taken hold of)
        long.abs().clamp(0.05, 20.0) * if long < 0.0 { -1.0 } else { 1.0 }
    };
    let (x, y) = (side(u), side(v));
    (a + u * (x * 0.5) + v * (y * 0.5), [u * (x.abs() * 0.5), v * (y.abs() * 0.5)])
}

/// How far along a ray a panel is, if it's on it.
pub(super) fn on_panel(o: &Own, from: Vec3, d: Vec3) -> Option<f32> {
    let [u, v] = o.panel?;
    let p = on_plane(from, d, o.at, u.cross(v).normalize_or(Vec3::Z))?;
    let part = |w: Vec3| (p - o.at).dot(w).abs() / w.length_squared().max(1e-9);
    (part(u) <= 1.0 && part(v) <= 1.0).then(|| p.distance(from))
}

/// The box of a bulb, or of a spotlight's: round it, and never too small to hold.
pub(super) fn bulb_box(lens: &Lens, o: &Own) -> Option<egui::Rect> {
    let m = lens.shows(o.at)?;
    let beside = lens.shows(o.at + lens.right.normalize() * o.radius)?;
    Some(egui::Rect::from_center_size(m, egui::Vec2::splat(2.0 * m.distance(beside).max(15.0))))
}

/// What to pull to change its size, in the order of `Own::corners`.
pub(super) fn handles(lens: &Lens, o: &Own) -> Vec<egui::Pos2> {
    match o.corners() {
        Some(c) => c.into_iter().map(|c| lens.shows(c)).collect::<Option<_>>().unwrap_or_default(),
        None => bulb_box(lens, o).map_or(vec![], |b| vec![b.left_bottom(), b.right_bottom(), b.right_top(), b.left_top()]),
    }
}

pub(super) fn outline(ui: &egui::Ui, lens: &Lens, corners: &[Vec3; 4], line: Stroke) {
    if let Some(p) = corners.iter().map(|c| lens.shows(*c)).collect::<Option<Vec<_>>>() {
        ui.painter().add(egui::Shape::closed_line(p, line));
    }
}

/// Where to hang a light that shines on `on`, seen along `to`: over it, or leaning as little as it must for nothing to be in
/// the way.
pub(super) fn hang(s: &Scene, on: Vec3, to: Vec3) -> Vec3 {
    let back = -to.with_z(0.0).normalize_or(Vec3::Y);
    let side = back.cross(Vec3::Z);
    let from = on - to * 0.02;
    let ways = [Vec3::ZERO, back * 0.5, side * 0.5, side * -0.5, back, side, -side, back * 1.5].map(|lean| (Vec3::Z + lean).normalize());
    let room = |way: Vec3| s.bvh.hit(from, way).map_or(f32::MAX, |h| h.0) - 0.15;
    // (high enough to light more than a dot)
    let good = ways.into_iter().map(|w| (w, room(w))).find(|(w, far)| far * w.z > 1.5);
    let (way, far) = good.or_else(|| ways.into_iter().map(|w| (w, room(w))).max_by(|a, b| a.1.total_cmp(&b.1))).unwrap_or((Vec3::Z, 1.0));
    from + way * far.clamp(0.1, 2.2 / way.z)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use crate::trace::Camera;

    #[test]
    fn a_lamp_is_found_where_it_is_seen() {
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        let c: Camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        let s = crate::build::scene(&crate::model::read(&m, c.eye.as_dvec3()));
        let space = egui::Rect::from_min_size(egui::pos2(40.0, 60.0), egui::vec2(900.0, 700.0));
        let lens = Lens::of(&c, space, 1.3);
        for name in ["Floor lamp", "Table lamp"] {
            let f = s.fixtures.iter().find(|f| f.name == name).unwrap();
            let p = lens.shows((f.lo + f.hi) * 0.5).unwrap();
            assert!(space.contains(p));
            assert_eq!(fixture_at(&s, c.eye, lens.ray(p)).map(|f| f.key), Some(f.key));
            // its pole or foot too
            let below = lens.shows(((f.lo + f.hi) * 0.5).with_z(f.lo.z - 0.15)).unwrap();
            assert_eq!(fixture_at(&s, c.eye, lens.ray(below)).map(|f| f.key), Some(f.key), "{name}");
        }
        assert!(fixture_at(&s, c.eye, lens.ray(space.center())).is_none());
        assert!(lens.shows(c.eye - lens.fwd).is_none());
    }
}
