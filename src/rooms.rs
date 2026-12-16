//! Rooms drawn without a ceiling, so they can be looked into from above. Seen from inside, they get one; and a place to stand.

use crate::model::{self, Surface};
use crate::surfaces::{self, Kind};
use crate::trace::{self, Camera};
use crate::{build, sun};
use glam::{DVec2, DVec3, Vec3};
use sketchcraft::components::WFace;

pub struct Room {
    /// seen from above, in order about it
    outline: Vec<DVec3>,
    holes: Vec<Vec<DVec3>>,
    floor: f64,
    /// where its walls end
    pub top: f64,
}

const CEILING: [f32; 3] = [0.95, 0.945, 0.93];

/// The floors with walls round them and nothing overhead.
pub fn roofless(from: &model::Scene, scene: &trace::Scene) -> Vec<Room> {
    let kind = |s: &Surface| {
        let name = s.material.as_deref().unwrap_or_default();
        surfaces::kind_of(name, from.materials.get(name), s.color, &s.names)
    };
    let walls: Vec<(DVec3, DVec3)> = from.surfaces.iter().filter(|s| kind(s) == Kind::Plaster && s.normal.normalize_or_zero().z.abs() < 0.1).map(|s| span(&s.outer)).collect();
    let floors = from.surfaces.iter().filter(|s| s.normal.z > 0.0 && build::is_floor(s));
    let rooms = floors.filter_map(|s| {
        let (lo, hi) = span(&s.outer);
        let floor = hi.z;
        // a wall of this floor: beside it, standing on it or near it, and as high as walls are
        let beside = |w: &&(DVec3, DVec3)| w.0.x < hi.x + 0.5 && w.1.x > lo.x - 0.5 && w.0.y < hi.y + 0.5 && w.1.y > lo.y - 0.5;
        let top = walls.iter().filter(beside).filter(|w| (w.0.z - floor).abs() < 0.5 && (1.9..6.5).contains(&(w.1.z - floor))).map(|w| w.1.z).fold(f64::NEG_INFINITY, f64::max);
        if !top.is_finite() {
            return None;
        }
        let room = Room { outline: s.outer.clone(), holes: s.holes.clone(), floor, top };
        let spots = room.spots(12);
        let open = spots.iter().filter(|p| scene.bvh.hit(p.with_z(top - 0.06).as_vec3(), Vec3::new(0.01, 0.02, 1.0).normalize()).is_none()).count();
        let round = |p: &DVec3| (0..24).filter(|i| scene.bvh.hit(p.with_z((floor + top) * 0.5 + 0.4).as_vec3(), sun::toward(*i as f32 * 15.0 + 3.0, 0.0)).is_some()).count();
        let walled: usize = spots.iter().map(round).sum();
        (!spots.is_empty() && open * 10 >= spots.len() * 8 && walled * 2 >= spots.len() * 24).then_some(room)
    });
    rooms.collect()
}

fn span(p: &[DVec3]) -> (DVec3, DVec3) {
    p.iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

fn inside(p: DVec2, poly: &[DVec3]) -> bool {
    let mut c = false;
    for (a, b) in poly.iter().zip(poly.iter().cycle().skip(1)) {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

impl Room {
    /// Places on the floor, `n` along its longer side.
    fn spots(&self, n: usize) -> Vec<DVec3> {
        let (lo, hi) = span(&self.outline);
        let step = (hi - lo).truncate().max_element() / n as f64;
        let all = (0..n * n).map(|i| lo + DVec3::new((i % n) as f64 + 0.5, (i / n) as f64 + 0.5, 0.0) * step);
        all.filter(|p| inside(p.truncate(), &self.outline) && !self.holes.iter().any(|h| inside(p.truncate(), h))).map(|p| p.with_z(self.floor)).collect()
    }

    /// The floor's outline, at the top of the walls and far enough out to lie on them.
    pub fn ceiling(&self) -> Surface {
        let z = self.top + 0.002;
        let p = &self.outline;
        let n = p.len();
        let out = |a: DVec3, b: DVec3| {
            let d = (b - a).truncate().normalize_or_zero();
            DVec2::new(d.y, -d.x)
        };
        // (a floor's outline runs counter-clockwise seen from above, so outward is to the right)
        let grown: Vec<DVec3> = (0..n).map(|i| {
            let (a, b) = (out(p[(i + n - 1) % n], p[i]), out(p[i], p[(i + 1) % n]));
            let by = (a + b) / (1.0 + a.dot(b)).max(0.4);
            (p[i].truncate() + by * 0.1).extend(z)
        }).collect();
        // facing down
        let outer: Vec<DVec3> = grown.into_iter().rev().collect();
        let holes: Vec<Vec<DVec3>> = self.holes.iter().map(|h| h.iter().rev().map(|p| p.with_z(z)).collect()).collect();
        let face = WFace { owner: 0, group: None, face: None, outer: outer.clone(), holes: holes.clone(), normal: DVec3::NEG_Z, color: Some(CEILING), material: None, place: None, uv: None, vcol: None, uv2: None, cut: 0, tag: None };
        Surface { outer, holes, normal: DVec3::NEG_Z, names: vec!["Ceiling".into()], material: None, color: CEILING, face }
    }

    /// Where to stand, and which way to look, to see the most of it. `s`: with its ceiling on.
    pub fn view(&self, s: &trace::Scene) -> Option<Camera> {
        let fov = 46.0f32;
        let mut best: Option<(f32, Camera)> = None;
        for p in self.spots(16) {
            let eye = (p + DVec3::Z * 1.5).as_vec3();
            // room to stand: not in or on anything, nor up against it
            let free = |z: f32| (0..16).all(|i| s.bvh.hit(eye.with_z(p.z as f32 + z), sun::toward(i as f32 * 22.5, 0.0)).is_none_or(|h| h.0 > 0.45));
            if s.bvh.hit(eye, Vec3::NEG_Z).is_none_or(|h| h.0 < 1.4) || !free(1.5) || !free(0.8) {
                continue;
            }
            for turn in 0..24 {
                let fwd = sun::toward(turn as f32 * 15.0, -6.0);
                let c = Camera { eye, target: eye + fwd * 3.0, fov, lens: 0.0, focus: None };
                let score = worth(s, &c);
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, c));
                }
            }
        }
        best.map(|b| b.1)
    }
}

/// How much there is to see: many different things, none right in front, and not the open side of the room.
fn worth(s: &trace::Scene, c: &Camera) -> f32 {
    let (w, h) = (24, 14);
    let mut seen = std::collections::HashMap::new();
    let mut score = 0.0;
    for d in sun::rays(c, 16.0 / 9.0, w, h) {
        let (mut o, mut far, mut glass) = (c.eye, 0.0, false);
        loop {
            let Some((t, i)) = s.bvh.hit(o, d) else {
                score -= if glass { 0.0 } else { 1.5 };
                break;
            };
            let tri = &s.bvh.tris[i];
            far += t;
            if s.mats[tri.mat as usize].kind == trace::Kind::Glass && far < 50.0 {
                glass = true;
                o += d * (t + 1e-3);
                continue;
            }
            match s.things[tri.id as usize] {
                trace::GROUND => score -= if glass { 0.0 } else { 1.5 },
                thing => *seen.entry(thing).or_insert(0.0f32) += if far < 0.9 { 0.0 } else { 1.0 },
            }
            if far < 0.9 {
                score -= 1.0;
            }
            break;
        }
    }
    score + seen.values().map(|n| n.sqrt()).sum::<f32>() * 1.5
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room 4 by 5 m with a window in one wall, made of slabs; `roof`: with a lid on.
    fn room(roof: bool) -> model::Scene {
        let mut f = vec![];
        let mut slab = |name: &str, lo: [f64; 3], hi: [f64; 3]| {
            for axis in 0..3 {
                for side in [0, 1] {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut outer: Vec<DVec3> = [(0, 0), (1, 0), (1, 1), (0, 1)].iter().map(|(x, y)| {
                        let mut p = DVec3::ZERO;
                        (p[axis], p[u], p[v]) = ([lo, hi][side][axis], [lo, hi][*x][u], [lo, hi][*y][v]);
                        p
                    }).collect();
                    let mut normal = DVec3::ZERO;
                    normal[axis] = side as f64 * 2.0 - 1.0;
                    if side == 0 {
                        outer.reverse();
                    }
                    let face = WFace { owner: f.len() as u32, group: None, face: None, outer: outer.clone(), holes: vec![], normal, color: None, material: None, place: None, uv: None, vcol: None, uv2: None, cut: 0, tag: None };
                    f.push(Surface { outer, holes: vec![], normal, names: vec![name.into()], material: None, color: [0.8; 3], face });
                }
            }
        };
        slab("Floor", [0.0, 0.0, -0.1], [4.0, 5.0, 0.0]);
        slab("Wall back", [0.0, 5.0, 0.0], [4.0, 5.1, 2.6]);
        slab("Wall left", [-0.1, 0.0, 0.0], [0.0, 5.0, 2.6]);
        slab("Wall right", [4.0, 0.0, 0.0], [4.1, 5.0, 2.6]);
        slab("Cabinet", [0.2, 4.5, 0.0], [3.0, 5.0, 0.9]);
        if roof {
            slab("Roof", [-0.2, -0.2, 2.6], [4.2, 5.2, 2.8]);
        }
        model::Scene { surfaces: f, materials: Default::default(), soft: vec![] }
    }

    #[test]
    fn a_room_without_a_ceiling_gets_one() {
        let mut from = room(false);
        let rooms = roofless(&from, &build::scene(&from));
        assert_eq!(rooms.len(), 1);
        let c = rooms[0].ceiling();
        let (lo, hi) = span(&c.outer);
        assert!((lo - DVec3::new(-0.1, -0.1, 2.602)).length() < 1e-9 && (hi - DVec3::new(4.1, 5.1, 2.602)).length() < 1e-9, "{lo} {hi}");
        from.surfaces.push(c);
        let closed = build::scene(&from);
        assert!(roofless(&from, &closed).is_empty());
        // it stands inside, and looks away from the side that has no wall
        let v = rooms[0].view(&closed).unwrap();
        assert!(v.eye.x > 0.4 && v.eye.x < 3.6 && v.target.y > v.eye.y, "{v:?}");
    }

    #[test]
    fn a_room_with_a_roof_is_left_alone() {
        let from = room(true);
        assert!(roofless(&from, &build::scene(&from)).is_empty());
    }
}
