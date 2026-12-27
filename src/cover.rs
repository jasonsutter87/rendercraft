//! Grass and planting over a surface of the model (#85): the one a person clicked, whatever its outline, up and down slopes.
//! It's made of the same tiles as a lawn is. Each lies along the ground under it; at an edge, or where the ground bends,
//! only the parts of a tile that belong there are used.

use crate::props::{chance, shape, tile, TILE_PARTS};
use crate::setup::usual;
use crate::shapes::ROCKY;
use crate::trace::placed::{self, Copy};
use crate::trace::{Scene, GROUND};
use glam::{Affine3A, Mat3A, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// As many surfaces as can be covered.
pub const MOST_COVERS: usize = 32;
/// The most tiles on one: past it, they're made bigger.
const MOST_TILES: f32 = 8_000.0;
/// Nothing grows on what's steeper than this (how much of its facing is up): some 65 degrees.
const STEEP: f32 = 0.42;
/// Nothing grows where something is this close overhead (metres): under a floor, or in a room.
const OVERHEAD: f32 = 2.5;
/// How far from the place that was clicked a hill is covered (metres): a mountain has no edge to stop at.
const ROUND: f32 = 40.0;
/// How far off the plane of its middle the ground may be for a tile to lie on it whole.
const FLAT: f32 = 0.03;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mix {
    #[default]
    Lawn,
    Meadow,
    Groundcover,
    Forest,
}

impl Mix {
    pub const ALL: [Mix; 4] = [Mix::Lawn, Mix::Meadow, Mix::Groundcover, Mix::Forest];

    pub fn name(self) -> &'static str {
        match self {
            Mix::Lawn => "Lawn",
            Mix::Meadow => "Meadow",
            Mix::Groundcover => "Groundcover",
            Mix::Forest => "Forest floor",
        }
    }

    /// The tile that's everywhere, and one that's in it here and there. (Two of different heights side by side would show as
    /// squares.)
    fn tiles(self, tall: f32) -> (u32, Option<u32>) {
        match self {
            Mix::Lawn => (u32::from(tall > 1.6), None),
            Mix::Meadow => (2, Some(3)),
            Mix::Groundcover => (4, None),
            Mix::Forest => (5, None),
        }
    }

    /// What stands among it, and how likely one is in each square metre.
    fn among(self) -> &'static [(&'static str, f32)] {
        match self {
            Mix::Lawn => &[],
            Mix::Meadow => &[("grass-ornamental", 0.05)],
            Mix::Groundcover => &[("shrub", 0.03)],
            Mix::Forest => &[("shrub", 0.08), ("grass-ornamental", 0.05)],
        }
    }

    /// Its colour in the sketch.
    fn green(self) -> [f32; 3] {
        match self {
            Mix::Lawn => [0.55, 0.66, 0.42],
            Mix::Meadow => [0.62, 0.68, 0.40],
            Mix::Groundcover => [0.42, 0.58, 0.38],
            Mix::Forest => [0.52, 0.46, 0.34],
        }
    }
}

/// A surface that's covered.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Cover {
    /// a place on it: where it was clicked
    pub at: Vec3,
    #[serde(default)]
    pub mix: Mix,
    /// how thick it grows, 0 (hardly any) to 1
    #[serde(default = "one")]
    pub thick: f32,
    /// how tall: 1 is as it usually is
    #[serde(default = "one")]
    pub tall: f32,
    /// another number, another arrangement
    #[serde(default)]
    pub seed: u32,
    /// not drawn, for now
    #[serde(default)]
    pub hidden: bool,
}

fn one() -> f32 {
    1.0
}

/// The surface: its triangles, and which of them are over each part of the plan.
struct Field {
    tris: Vec<[Vec3; 3]>,
    lo: Vec2,
    hi: Vec2,
    cell: f32,
    across: usize,
    cells: Vec<Vec<u32>>,
}

impl Field {
    /// The surface at a place: the triangle there, and all that join on to it, are of the same material and aren't too steep.
    fn at(s: &Scene, lands: &[Copy], at: Vec3) -> Option<Field> {
        // (on a hill that was put there, it's a part of it: only so far from the place, and not where it's rock)
        let hill = placed::hit(lands, at + Vec3::Z * 0.25, -Vec3::Z).filter(|h| h.0 < 0.5);
        if let Some((far, _, which, _)) = hill.filter(|h| s.bvh.hit(at + Vec3::Z * 0.25, -Vec3::Z).is_none_or(|m| h.0 <= m.0)) {
            let c = &lands[which];
            let tris = c.shape.bvh.tris.iter().map(|t| [t.a, t.a + t.e1, t.a + t.e2].map(|p| c.at.transform_point3(p)));
            let near = |t: &[Vec3; 3]| t.iter().any(|p| p.truncate().distance(at.truncate()) < ROUND) && (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero().z > ROCKY;
            let f = Field::of(tris.filter(near).collect())?;
            return f.height(at.truncate()).filter(|(z, _)| (at.z + 0.25 - far - z).abs() < 0.05).map(|_| f);
        }
        // (a click is on it as nearly as numbers go; a person may give it by hand)
        let (_, first) = s.bvh.hit(at + Vec3::Z * 0.25, -Vec3::Z).filter(|h| h.0 < 0.5)?;
        let first = &s.bvh.tris[first];
        let grows = |t: &crate::trace::Tri| t.mat == first.mat && s.things[t.id as usize] != GROUND && t.e1.cross(t.e2).normalize_or_zero().z.abs() > STEEP;
        if !grows(first) {
            return None;
        }
        let corner = |p: Vec3| (p * 1000.0).round().to_array().map(|v| v as i32);
        let all: Vec<[Vec3; 3]> = s.bvh.tris.iter().filter(|t| grows(t)).map(|t| [t.a, t.a + t.e1, t.a + t.e2]).collect();
        let mut meet: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for (i, t) in all.iter().enumerate() {
            t.iter().for_each(|p| meet.entry(corner(*p)).or_default().push(i as u32));
        }
        let begin = [first.a, first.a + first.e1, first.a + first.e2];
        let mut todo = vec![all.iter().position(|t| *t == begin)?];
        let mut taken = vec![false; all.len()];
        let mut tris = vec![];
        while let Some(i) = todo.pop() {
            if std::mem::replace(&mut taken[i], true) {
                continue;
            }
            tris.push(all[i]);
            // (each corner is only gone through once)
            for p in all[i] {
                todo.extend(meet.remove(&corner(p)).unwrap_or_default().into_iter().map(|j| j as usize).filter(|j| !taken[*j]));
            }
        }
        Field::of(tris)
    }

    fn of(tris: Vec<[Vec3; 3]>) -> Option<Field> {
        if tris.is_empty() {
            return None;
        }
        let (lo, hi) = tris.iter().flatten().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(lo, hi), p| (lo.min(p.truncate()), hi.max(p.truncate())));
        let cell = ((hi - lo).max_element() / 128.0).max(0.5);
        let across = ((hi.x - lo.x) / cell) as usize + 1;
        let mut cells = vec![vec![]; across * (((hi.y - lo.y) / cell) as usize + 1)];
        for (i, t) in tris.iter().enumerate() {
            let (a, b) = t.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| (a.min(p.truncate()), b.max(p.truncate())));
            let (a, b) = ((a - lo) / cell, (b - lo) / cell);
            for y in a.y as usize..=b.y as usize {
                for x in a.x as usize..=b.x as usize {
                    if let Some(c) = cells.get_mut(y * across + x) {
                        c.push(i as u32);
                    }
                }
            }
        }
        Some(Field { tris, lo, hi, cell, across, cells })
    }

    /// How high it is there, and how much higher for each metre east and north. None outside it.
    fn height(&self, p: Vec2) -> Option<(f32, Vec2)> {
        if p.cmplt(self.lo).any() || p.cmpgt(self.hi).any() {
            return None;
        }
        let c = ((p - self.lo) / self.cell).as_uvec2();
        let over = self.cells.get(c.y as usize * self.across + c.x as usize)?.iter().filter_map(|i| {
            let [a, b, c] = self.tris[*i as usize];
            let (u, v, w) = ((b - a).truncate(), (c - a).truncate(), p - a.truncate());
            let whole = u.perp_dot(v);
            let (s, t) = (w.perp_dot(v) / whole, u.perp_dot(w) / whole);
            (s >= -1e-4 && t >= -1e-4 && s + t <= 1.0 + 1e-4).then(|| {
                let n = (b - a).cross(c - a);
                (a.z + s * (b.z - a.z) + t * (c.z - a.z), -n.truncate() / n.z)
            })
        });
        over.max_by(|a, b| a.0.total_cmp(&b.0))
    }
}

/// How big its tiles are, and how many there are each way. (A long, thin one has few in its area, but many along it.)
fn tiles(size: Vec2) -> (f32, Vec2) {
    let across = (size.x * size.y / MOST_TILES).sqrt().max(size.max_element() / MOST_TILES).max(1.0);
    (across, (size / across).ceil().max(Vec2::ONE))
}

impl Cover {
    pub fn new(at: Vec3, mix: Mix) -> Cover {
        Cover { at, mix, thick: 1.0, tall: 1.0, seed: 0, hidden: false }
    }

    pub fn sane(&self) -> bool {
        self.at.to_array().into_iter().all(usual) && (0.0..=1.0).contains(&self.thick) && (0.1..=10.0).contains(&self.tall)
    }

    /// Is there a surface there that can be covered?
    pub fn fits(&self, s: &Scene, lands: &[Copy]) -> bool {
        Field::at(s, lands, self.at).is_some()
    }

    /// Is it on the same surface as another?
    pub fn same(&self, other: &Cover, s: &Scene, lands: &[Copy]) -> bool {
        let near = |f: Field| f.height(other.at.truncate()).is_some_and(|(z, _)| (z - other.at.z).abs() < 0.05);
        Field::at(s, lands, self.at).is_some_and(near)
    }

    /// All that grows on it.
    pub fn copies(&self, s: &Scene, lands: &[Copy]) -> Vec<Copy> {
        let Some(f) = Field::at(s, lands, self.at).filter(|_| !self.hidden) else { return vec![] };
        let (across, n) = tiles(f.hi - f.lo);
        let roll = |i: i32, j: i32, which: u32| chance(i, j, which.wrapping_add(self.seed.wrapping_mul(1009)));
        let open = |p: Vec2| {
            let (z, slope) = f.height(p)?;
            s.bvh.hit(p.extend(z + 0.03), Vec3::Z).is_none_or(|(t, _)| t > OVERHEAD).then_some((z, slope))
        };
        let thin = crate::shapes::thinned(self.thick);
        let mut out = vec![];
        for (j, i) in (0..n.y as i32).flat_map(|j| (0..n.x as i32).map(move |i| (j, i))) {
            let middle = f.lo + (Vec2::new(i as f32, j as f32) + 0.5) * across;
            let turn = Quat::from_rotation_z((roll(i, j, 1) * 4.0).floor() * std::f32::consts::FRAC_PI_2);
            let tint = Vec3::ONE - Vec3::new(0.16, 0.10, 0.18) * roll(i, j, 2);
            // lying along the ground that's `z` high and slopes so at `p`; what grows still grows straight up
            let lie = |p: Vec2, (z, slope): (f32, Vec2)| {
                let lean = Mat3A::from_cols(Vec3::new(across, 0.0, slope.x * across).into(), Vec3::new(0.0, across, slope.y * across).into(), Vec3::new(0.0, 0.0, self.tall).into());
                Affine3A { matrix3: lean * Mat3A::from_quat(turn), translation: middle.extend(z + slope.dot(middle - p)).into() }
            };
            // each part of the tile: where it's in the world, and the ground there
            let parts: Vec<(u32, Vec2, Option<(f32, Vec2)>)> = (0..TILE_PARTS * TILE_PARTS).map(|k| {
                let own = (Vec2::new((k % TILE_PARTS) as f32, (k / TILE_PARTS) as f32) + 0.5) / TILE_PARTS as f32 - 0.5;
                let p = middle + (turn * own.extend(0.0)).truncate() * across;
                (k, p, open(p))
            }).collect();
            let (all, some) = self.mix.tiles(self.tall);
            for which in std::iter::once(all).chain(some.filter(|_| roll(i, j, 3) < 0.4)).map(|k| k + 6 * thin) {
                let whole = f.height(middle).filter(|(z, slope)| parts.iter().all(|(_, p, g)| g.is_some_and(|g| (g.0 - z - slope.dot(*p - middle)).abs() < FLAT)));
                if let Some(g) = whole {
                    out.extend(tile(which, None).map(|shape| Copy { shape, at: lie(middle, g), tint }));
                } else {
                    for (k, p, g) in &parts {
                        out.extend(g.and_then(|g| Some(Copy { shape: tile(which, Some(*k))?, at: lie(*p, g), tint })));
                    }
                }
            }
            for (m, (kind, often)) in self.mix.among().iter().enumerate() {
                let m = 20 + 5 * m as u32;
                if roll(i, j, m) < often * across * across * self.thick {
                    let p = middle + (Vec2::new(roll(i, j, m + 1), roll(i, j, m + 2)) - 0.5) * across;
                    if let (Some((z, _)), Some(shape)) = (open(p), shape(kind)) {
                        let size = Vec3::splat(0.4 + 0.5 * roll(i, j, m + 3));
                        out.push(Copy { shape, at: Affine3A::from_scale_rotation_translation(size, Quat::from_rotation_z(roll(i, j, m + 4) * std::f32::consts::TAU), p.extend(z)), tint });
                    }
                }
            }
        }
        out
    }

    /// What's drawn for it in the sketch: the surface itself, green, and just above where it was.
    pub fn stand_in(&self, s: &Scene, lands: &[Copy]) -> Vec<([Vec3; 3], [f32; 3])> {
        Field::at(s, lands, self.at).filter(|_| !self.hidden).map_or(vec![], |f| f.tris.iter().map(|t| (t.map(|p| p + Vec3::Z * 0.01), self.mix.green())).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Bvh, Mat, Tri};

    /// A slope up to the east (1 in 2) with a corner missing, a wall at its top, a flat bit joined on, and a low roof over a
    /// part of it.
    fn hill() -> Scene {
        let mut tris = vec![];
        let mut quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], mat| {
            let [a, b, c, d] = [a, b, c, d].map(Vec3::from);
            for [a, b, c] in [[a, b, c], [a, c, d]] {
                tris.push(Tri { a, e1: b - a, e2: c - a, mat, id: tris.len() as u32 });
            }
        };
        quad([0.0, 0.0, 0.0], [10.0, 0.0, 5.0], [10.0, 6.0, 5.0], [0.0, 6.0, 0.0], 0);
        quad([10.0, 0.0, 5.0], [10.0, 6.0, 5.0], [10.0, 6.0, 9.0], [10.0, 0.0, 9.0], 0);
        quad([-4.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 6.0, 0.0], [-4.0, 6.0, 0.0], 0);
        quad([-4.0, 0.0, 1.0], [-2.0, 0.0, 1.0], [-2.0, 6.0, 1.0], [-4.0, 6.0, 1.0], 1);
        // not joined on
        quad([20.0, 0.0, 0.0], [24.0, 0.0, 0.0], [24.0, 6.0, 0.0], [20.0, 6.0, 0.0], 0);
        let n = tris.len();
        Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![0; n], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX; n], corners: vec![], mats: vec![Mat::default(), Mat::default()], paint: vec![], pictures: vec![] }
    }

    #[test]
    fn a_thinner_lawn_is_as_thin_all_over() {
        let s = hill();
        for thick in [0.0, 0.3, 0.5, 0.8, 1.0] {
            let c = Cover { thick, ..Cover::new(Vec3::new(2.0, 2.0, 1.0), Mix::Lawn) };
            let all = c.copies(&s, &[]);
            let thin = crate::shapes::thinned(thick);
            // (whole tiles, and parts of them at the edges, all of the one density)
            let own: Vec<_> = std::iter::once(None).chain((0..TILE_PARTS * TILE_PARTS).map(Some)).filter_map(|k| tile(6 * thin, k)).collect();
            assert!(!all.is_empty() && all.iter().all(|c| own.iter().any(|o| std::sync::Arc::ptr_eq(o, &c.shape))), "{thick}");
        }
    }

    #[test]
    fn it_goes_up_a_slope_to_its_edges_and_not_past_them() {
        let s = hill();
        let c = Cover::new(Vec3::new(5.0, 3.0, 2.5), Mix::Meadow);
        assert!(c.fits(&s, &[]) && c.sane());
        let all = c.copies(&s, &[]);
        let feet: Vec<Vec3> = all.iter().map(|c| {
            let of = c.shape.bvh.tris.iter().map(|t| t.a).min_by(|a, b| a.z.total_cmp(&b.z)).unwrap();
            c.at.transform_point3(of)
        }).collect();
        assert!(feet.len() > 60 && all.iter().all(Copy::sound), "{}", feet.len());
        for p in &feet {
            // on the slope or the flat bit, at the height of the ground there, and not under the roof
            assert!((-2.3..10.2).contains(&p.x) && (-0.2..6.2).contains(&p.y), "{p}");
            assert!((p.z - (p.x * 0.5).max(0.0)).abs() < 0.12, "{p}");
        }
        assert!(feet.iter().any(|p| p.x > 9.0) && feet.iter().any(|p| p.x < -1.0));
        // the same again, and another way with another seed
        assert!(all.iter().zip(c.copies(&s, &[])).all(|(a, b)| a.at == b.at));
        assert!(all.iter().zip(Cover { seed: 1, ..c.clone() }.copies(&s, &[])).any(|(a, b)| a.at != b.at));
        assert_eq!(c.stand_in(&s, &[]).len(), 4);
        for mix in Mix::ALL {
            assert!(!Cover { mix, ..c.clone() }.copies(&s, &[]).is_empty());
        }
    }

    #[test]
    fn a_long_thin_surface_has_no_more_tiles_than_another() {
        let (a, b, c) = (Vec3::ZERO, Vec3::X * 4e6, Vec3::new(4e6, 0.1, 0.0));
        let mut s = hill();
        s.bvh = Bvh::build(vec![Tri { a, e1: b - a, e2: c - a, mat: 0, id: 0 }]);
        let f = Field::at(&s, &[], Vec3::new(3e6, 0.05, 0.0)).unwrap();
        let (across, n) = tiles(f.hi - f.lo);
        assert!(n.x * n.y <= MOST_TILES * 2.0 && across > 1.0, "{n}");
    }

    #[test]
    fn a_wall_or_nothing_at_all_is_not_covered() {
        let s = hill();
        assert!(!Cover::new(Vec3::new(10.0, 3.0, 7.0), Mix::Lawn).fits(&s, &[]));
        assert!(Cover::new(Vec3::new(50.0, 3.0, 7.0), Mix::Lawn).copies(&s, &[]).is_empty());
        assert!(!Cover { tall: 0.0, ..Cover::new(Vec3::ONE, Mix::Lawn) }.sane() && !Cover::new(Vec3::NAN, Mix::Lawn).sane());
    }
}
