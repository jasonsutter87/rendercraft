//! Woods and borders (#120): trees and shrubs over an area, in three layers as a picture is composed. The foreground frames it
//! from close to the camera, the middle is round what's looked at, and the background is behind that. Each is set out from where
//! the camera was at the time, and stays there when the camera goes elsewhere. They grow on open ground, lawns and soil only:
//! not on paths, not in the house and not up against its walls.

use crate::props::{chance, rough, shape};
use crate::setup::usual;
use crate::surfaces::words;
use crate::trace::placed::Copy;
use crate::trace::{Camera, Scene, GROUND};
use glam::{Affine3A, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

/// As many as there can be: one of each mix in each layer.
pub const MOST_WOODS: usize = 6;
pub const WOOD_SIZES: RangeInclusive<f32> = 0.3..=2.0;
/// The most plants in one: a tree is only kept once on the graphics card, but each that's seen takes time.
const MOST_PLANTS: usize = 1_500;
/// How much wider than half as high a picture is taken to be: what frames it stands at its sides.
const ASPECT: f32 = 1.5;
/// How far above the open ground something may be that counts as it (metres).
const LOW: f32 = 1.5;
/// Nothing grows on what's steeper than this (how much of its facing is up).
const STEEP: f32 = 0.5;
/// What plants grow in, by the words in the name of its material.
const SOIL: [&str; 14] = ["lawn", "grass", "ground", "soil", "dirt", "mulch", "earth", "terrain", "meadow", "field", "garden", "moss", "turf", "topsoil"];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    /// close to the camera, at the sides of the picture
    Foreground,
    /// round what's looked at, leaving it to be seen
    Middle,
    /// behind it
    Background,
}

impl Layer {
    pub const ALL: [Layer; 3] = [Layer::Foreground, Layer::Middle, Layer::Background];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Foreground => "Foreground",
            Layer::Middle => "Middle",
            Layer::Background => "Background",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Growth {
    #[default]
    Forest,
    ShrubBorder,
}

/// What grows together: which, how likely it is beside the others, and how much room there has to be round it (metres).
type Kinds = &'static [(&'static str, f32, f32)];
const TREES: Kinds = &[("tree-broadleaf", 0.42, 3.0), ("tree-birch", 0.18, 2.2), ("tree-pine", 0.22, 2.5), ("tree-pine-young", 0.18, 1.6)];
const UNDER: Kinds = &[("shrub", 0.8, 0.7), ("grass-ornamental", 0.2, 0.6)];
const BORDER: Kinds = &[("shrub", 0.62, 0.7), ("grass-ornamental", 0.30, 0.6), ("tree-olive", 0.08, 1.8)];

impl Growth {
    pub const ALL: [Growth; 2] = [Growth::Forest, Growth::ShrubBorder];

    pub fn name(self) -> &'static str {
        match self {
            Growth::Forest => "Forest",
            Growth::ShrubBorder => "Shrub border",
        }
    }

    /// Each lot of plants, and how far apart they are at their thinnest and at their thickest (metres).
    fn lots(self) -> &'static [(Kinds, [f32; 2])] {
        match self {
            Growth::Forest => &[(TREES, [15.0, 4.2]), (UNDER, [11.0, 3.2])],
            Growth::ShrubBorder => &[(BORDER, [5.0, 1.1])],
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Wood {
    pub layer: Layer,
    #[serde(default)]
    pub mix: Growth,
    /// where the camera was, and what it looked at, on the ground: where the layers are
    pub eye: Vec3,
    pub at: Vec3,
    /// half of how wide it saw (degrees)
    pub wide: f32,
    /// from a few (0) to as many as there's room for (1)
    pub density: f32,
    /// from evenly (0) to in groups with gaps between, of different sizes (1)
    pub clumping: f32,
    /// 1 is as big as they are
    #[serde(default = "one")]
    pub size: f32,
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

/// What the camera looks at, near enough: what's in the middle of the picture, or its target if that's open sky or ground.
fn looked_at(c: &Camera, s: &Scene) -> Vec3 {
    let toward = (c.target - c.eye).normalize_or(Vec3::Y);
    let hit = s.bvh.hit(c.eye, toward).filter(|(_, i)| s.things[s.bvh.tris[*i].id as usize] != GROUND);
    hit.map_or(c.target, |(t, _)| c.eye + toward * t)
}

/// The open ground at a place, if something can grow there: the first thing under the sky.
fn soil(s: &Scene, lands: &[Copy], low: f32, p: Vec2, top: f32) -> Option<f32> {
    let hill = crate::land::height(lands, p);
    let Some((t, i)) = s.bvh.hit(p.extend(top), -Vec3::Z) else { return hill };
    let (z, tri) = (top - t, &s.bvh.tris[i]);
    if hill.is_some_and(|h| h >= z) {
        return hill;
    }
    let flat = tri.e1.cross(tri.e2).normalize_or_zero().z.abs() > STEEP;
    let grows = if s.things[tri.id as usize] == GROUND {
        z < low + LOW
    } else {
        // (its last word is what it is: "Lawn", "Garden soil", and not "Ground floor tiles" or "Garden wall")
        s.paint.get(tri.mat as usize).and_then(Option::as_ref).is_some_and(|n| words(n).last().is_some_and(|w| SOIL.contains(&w.as_str())))
    };
    (flat && grows).then_some(z)
}

/// Is there nothing of the model this near, at the height of a trunk and of the lower branches?
fn clear(s: &Scene, foot: Vec3, round: f32) -> bool {
    (0..12).all(|i| {
        let d = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 12.0).extend(0.0);
        [0.7, 2.8].iter().all(|up| s.bvh.hit(foot + Vec3::Z * *up, d).is_none_or(|(t, i)| t > round || s.things[s.bvh.tris[i].id as usize] == GROUND))
    })
}

impl Wood {
    pub fn new(layer: Layer, mix: Growth, c: &Camera, s: &Scene) -> Wood {
        let density = match (layer, mix) {
            (Layer::Background, Growth::Forest) => 0.75,
            (Layer::Middle, Growth::Forest) => 0.35,
            _ => 0.5,
        };
        Wood { layer, mix, eye: Vec3::ZERO, at: Vec3::ZERO, wide: 0.0, density, clumping: 0.5, size: 1.0, seed: 0, hidden: false }.set_out(c, s)
    }

    /// The same, for where the camera is now.
    pub fn set_out(self, c: &Camera, s: &Scene) -> Wood {
        let wide = ((c.fov.to_radians() * 0.5).tan() * ASPECT).atan().to_degrees();
        Wood { eye: c.eye, at: looked_at(c, s), wide, ..self }
    }

    pub fn sane(&self) -> bool {
        [self.eye, self.at].iter().flat_map(|p| p.to_array()).all(usual) && (0.0..=90.0).contains(&self.wide) && [self.density, self.clumping].iter().all(|v| (0.0..=1.0).contains(v)) && WOOD_SIZES.contains(&self.size)
    }

    pub fn name(&self) -> String {
        format!("{}: {}", self.layer.name(), self.mix.name().to_lowercase())
    }

    /// The middle of the area it's in, and how far it goes from there (metres).
    fn round(&self) -> (Vec2, f32) {
        match self.layer {
            Layer::Foreground => (self.eye.truncate(), 14.0),
            Layer::Middle => (self.at.truncate(), 24.0),
            Layer::Background => (self.at.truncate(), 80.0),
        }
    }

    /// Is a place in its layer? `tree`: something tall, that would hide what's behind it.
    fn holds(&self, p: Vec2, tree: bool) -> bool {
        let (eye, at) = (self.eye.truncate(), self.at.truncate());
        let way = (at - eye).normalize_or(Vec2::Y);
        let far = eye.distance(at);
        let (from_eye, from_at) = (p - eye, p - at);
        // how far off the middle of the picture it is (degrees), from the camera
        let aside = way.angle_to(from_eye.normalize_or(way)).to_degrees().abs();
        let round = self.round().1;
        match self.layer {
            Layer::Foreground => {
                // (at the sides of the picture: a trunk at its edge, and not in front of what's looked at)
                let near = if tree { 4.5 } else { 2.2 };
                (near..round.min(far * 0.8).max(near + 2.0)).contains(&from_eye.length()) && (self.wide * 0.66..self.wide * 1.3).contains(&aside)
            }
            Layer::Middle => {
                // (what's between the camera and it would hide it)
                let between = from_eye.dot(way) < far && aside < self.wide * if tree { 0.75 } else { 0.35 };
                from_at.length() < round && !between && from_eye.length() > if tree { 6.0 } else { 3.0 }
            }
            // (round the back of it, further than one sees to the sides)
            Layer::Background => from_at.length() < round && from_at.dot(way) > 12.0_f32.max(from_at.length() * 0.2) && from_eye.length() > 12.0,
        }
    }

    /// All that stands in it.
    pub fn copies(&self, s: &Scene, lands: &[Copy]) -> Vec<Copy> {
        self.plants(s, lands).into_iter().filter_map(|(kind, at, tint)| Some(Copy { shape: shape(kind)?, at, tint })).collect()
    }

    /// The same for the sketch: something simple for each.
    pub fn stand_ins(&self, s: &Scene, lands: &[Copy]) -> Vec<Vec<([Vec3; 3], [f32; 3])>> {
        self.plants(s, lands).into_iter().map(|(kind, at, _)| rough(kind).into_iter().map(|(t, c)| (t.map(|v| at.transform_point3(v)), c)).collect()).collect()
    }

    /// Which plants, and where.
    pub fn plants(&self, s: &Scene, lands: &[Copy]) -> Vec<(&'static str, Affine3A, Vec3)> {
        if self.hidden || !self.sane() {
            return vec![];
        }
        let (lo, hi) = s.bvh.tris.iter().flat_map(|t| [t.a.z, t.a.z + t.e1.z, t.a.z + t.e2.z]).fold((f32::MAX, f32::MIN), |(a, b), z| (a.min(z), b.max(z)));
        let top = if lo <= hi { hi + 1.0 } else { 1.0 };
        let (middle, round) = self.round();
        let mut out = vec![];
        for (lot, (kinds, apart)) in self.mix.lots().iter().enumerate() {
            // each layer, mix and lot has an arrangement of its own
            let own = (self.layer as u32 * 2 + self.mix as u32) * 2 + lot as u32;
            let roll = |i: i32, j: i32, which: u32| chance(i, j, which.wrapping_add(100 * (own + 1)).wrapping_add(self.seed.wrapping_mul(1009)));
            // (there's little room at the sides of the picture, and it takes a few of them to frame it)
            let close = if self.layer == Layer::Foreground { 0.6 } else { 1.0 };
            // (in groups they're closer together, and as many of the places stay empty)
            let gap = (apart[0] + (apart[1] - apart[0]) * self.density.sqrt()) * self.size.sqrt() * (1.0 - 0.28 * self.clumping) * close;
            // how full it is at a place, 0 to 1: gentle hills of it, some groups wide
            let full = |p: Vec2| {
                let q = p / (gap * 3.2);
                let (c, f) = (q.floor(), q - q.floor());
                let f = f * f * (3.0 - 2.0 * f);
                let at = |x: i32, y: i32| roll(c.x as i32 + x, c.y as i32 + y, 9);
                let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * f.x, at(0, 1) + (at(1, 1) - at(0, 1)) * f.x);
                a + (b - a) * f.y
            };
            let n = (round / gap).ceil() as i32;
            for (j, i) in (-n..=n).flat_map(|j| (-n..=n).map(move |i| (j, i))) {
                let stray = (Vec2::new(roll(i, j, 1), roll(i, j, 2)) - 0.5) * (0.35 + 0.6 * self.clumping);
                let p = middle + (Vec2::new(i as f32, j as f32) + stray) * gap;
                let fill = full(p);
                if fill < 0.5 * self.clumping {
                    continue;
                }
                let mut pick = roll(i, j, 3) * kinds.iter().map(|k| k.1).sum::<f32>();
                let (kind, _, room) = kinds.iter().find(|k| { pick -= k.1; pick <= 0.0 }).unwrap_or(&kinds[0]);
                let tree = kind.starts_with("tree");
                if !self.holds(p, tree) {
                    continue;
                }
                // (the biggest in the middle of a group)
                let differ = (roll(i, j, 4) * 2.0 - 1.0) * (0.12 + 0.2 * self.clumping) + (fill - 0.6) * 0.5 * self.clumping;
                let size = self.size * (1.0 + differ);
                let Some(z) = soil(s, lands, lo, p, top.max(crate::land::height(lands, p).unwrap_or(top))) else { continue };
                // (its foot on the ground whole, and not half on a path)
                let foot = 0.45 * room * size;
                let whole = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y].iter().all(|d| soil(s, lands, lo, p + *d * foot, top).is_some_and(|q| (q - z).abs() < foot.max(0.3) * 1.5));
                if !whole || !clear(s, p.extend(z), room * size) {
                    continue;
                }
                let tint = Vec3::ONE - Vec3::new(0.18, 0.10, 0.18) * roll(i, j, 6);
                out.push((*kind, Affine3A::from_scale_rotation_translation(Vec3::splat(size), Quat::from_rotation_z(roll(i, j, 5) * std::f32::consts::TAU), p.extend(z)), tint));
            }
        }
        // (too many: some of them all over, and not one end of it)
        if out.len() > MOST_PLANTS {
            let all = out.len();
            let mut i = 0;
            out.retain(|_| { i += 1; i * MOST_PLANTS / all != (i - 1) * MOST_PLANTS / all });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Bvh, Mat, Tri};

    /// Open ground, a house 10 m wide, and a path to it from the south.
    fn yard() -> Scene {
        let mut tris: Vec<Tri> = vec![];
        let mut things = vec![];
        let quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], mat: u32, thing: u32| {
            let [a, b, c, d] = [a, b, c, d].map(Vec3::from);
            [([a, b, c], mat, thing), ([a, c, d], mat, thing)]
        };
        let mut all = vec![];
        all.extend(quad([-900.0, -900.0, 0.0], [900.0, -900.0, 0.0], [900.0, 900.0, 0.0], [-900.0, 900.0, 0.0], 0, GROUND));
        all.extend(quad([-1.0, -60.0, 0.05], [1.0, -60.0, 0.05], [1.0, -5.0, 0.05], [-1.0, -5.0, 0.05], 1, 0));
        // (a lawn beside it, which is part of the model)
        all.extend(quad([1.0, -20.0, 0.05], [30.0, -20.0, 0.05], [30.0, -5.0, 0.05], [1.0, -5.0, 0.05], 2, 1));
        let (l, h) = (-5.0, 5.0);
        for (a, b) in [([l, l], [h, l]), ([h, l], [h, h]), ([h, h], [l, h]), ([l, h], [l, l])] {
            all.extend(quad([a[0], a[1], 0.0], [b[0], b[1], 0.0], [b[0], b[1], 6.0], [a[0], a[1], 6.0], 1, 2));
        }
        all.extend(quad([l, l, 6.0], [h, l, 6.0], [h, h, 6.0], [l, h, 6.0], 1, 2));
        for ([a, b, c], mat, thing) in all {
            tris.push(Tri { a, e1: b - a, e2: c - a, mat, id: tris.len() as u32 });
            things.push(thing);
        }
        let n = tris.len();
        let paint = vec![None, Some("Brick".into()), Some("Front lawn".into())];
        Scene { bvh: Bvh::build(tris), lamps: vec![], things, lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX; n], corners: vec![], mats: vec![Mat::default(); 3], paint, pictures: vec![] }
    }

    fn camera() -> Camera {
        Camera { eye: Vec3::new(6.0, -26.0, 1.6), target: Vec3::new(0.0, 0.0, 3.0), fov: 45.0, lens: 0.0, focus: None, shape: Default::default(), cut: None }
    }

    fn feet(w: &Wood, s: &Scene) -> Vec<Vec2> {
        w.plants(s, &[]).iter().map(|p| Vec3::from(p.1.translation).truncate()).collect()
    }

    #[test]
    fn nothing_grows_in_the_house_or_on_the_path() {
        let s = yard();
        let mut on_the_lawn = 0;
        for layer in Layer::ALL {
            for mix in Growth::ALL {
                for clumping in [0.0, 1.0] {
                    let w = Wood { density: 1.0, clumping, ..Wood::new(layer, mix, &camera(), &s) };
                    let all = feet(&w, &s);
                    assert!(w.sane() && all.len() > 5 && all.len() <= MOST_PLANTS, "{layer:?} {mix:?}: {}", all.len());
                    for p in &all {
                        assert!(p.x.abs() > 5.3 || p.y.abs() > 5.3, "{layer:?} {mix:?}: {p} is in the house");
                        assert!(p.x.abs() > 1.1 || p.y > -5.0 || p.y < -60.0, "{layer:?} {mix:?}: {p} is on the path");
                    }
                    on_the_lawn += all.iter().filter(|p| p.x > 1.0 && p.x < 30.0 && p.y > -20.0 && p.y < -5.0).count();
                }
            }
        }
        assert!(on_the_lawn > 5);
    }

    #[test]
    fn each_layer_is_where_a_picture_has_it() {
        let (s, c) = (yard(), camera());
        let eye = c.eye.truncate();
        // (it looks at the front of the house)
        let front = Wood::new(Layer::Middle, Growth::Forest, &c, &s);
        assert!((front.at.y + 5.0).abs() < 0.1, "{}", front.at);
        let way = (front.at.truncate() - eye).normalize();
        let of = |layer| feet(&Wood { density: 1.0, clumping: 0.0, ..Wood::new(layer, Growth::Forest, &c, &s) }, &s);
        assert!(of(Layer::Background).iter().all(|p| (p - front.at.truncate()).dot(way) > 11.9));
        assert!(of(Layer::Foreground).iter().all(|p| p.distance(eye) < 14.1 && way.angle_to((p - eye).normalize()).to_degrees().abs() > 15.0));
        assert!(of(Layer::Middle).iter().all(|p| p.distance(front.at.truncate()) < 24.1));
        // it stays where it was set out until it's set out again
        let there = Camera { eye: Vec3::new(-40.0, 0.0, 2.0), ..c };
        assert_ne!(front.clone().set_out(&there, &s).eye, front.eye);
    }

    #[test]
    fn denser_is_more_and_clumped_is_less_even() {
        let s = yard();
        let of = |density: f32, clumping: f32, seed: u32| feet(&Wood { density, clumping, seed, ..Wood::new(Layer::Background, Growth::Forest, &camera(), &s) }, &s);
        let n: Vec<usize> = [0.0, 0.3, 0.7, 1.0].map(|d| of(d, 0.5, 0).len()).into();
        assert!(n.windows(2).all(|w| w[0] < w[1]) && n[0] >= 5 && n[3] > 4 * n[0], "{n:?}");
        // how much the number of trees differs from one patch of 12 m to the next, beside how many there are
        let uneven = |all: Vec<Vec2>| {
            let mut patches = std::collections::HashMap::<(i32, i32), f32>::new();
            // (the patches that are in it whole)
            for j in 2..5 { for i in -3..3 { patches.insert((i, j), 0.0); } }
            all.iter().for_each(|p| if let Some(n) = patches.get_mut(&((p.x / 12.0).floor() as i32, (p.y / 12.0).floor() as i32)) { *n += 1.0; });
            let mean = patches.values().sum::<f32>() / patches.len() as f32;
            patches.values().map(|v| (v - mean).powi(2)).sum::<f32>() / patches.len() as f32 / mean
        };
        let mean = |clumping: f32| (0..6).map(|seed| uneven(of(1.0, clumping, seed))).sum::<f32>() / 6.0;
        let (even, natural) = (mean(0.0), mean(1.0));
        assert!(natural > even * 1.5, "{even} {natural}");
        // the same again, and another way with another seed
        assert!(of(0.5, 0.5, 0) == of(0.5, 0.5, 0) && of(0.5, 0.5, 0) != of(0.5, 0.5, 1));
    }

    #[test]
    fn what_nobody_could_have_meant_is_not_sane() {
        let w = Wood::new(Layer::Middle, Growth::Forest, &camera(), &yard());
        assert!(w.sane() && !Wood { density: 2.0, ..w.clone() }.sane() && !Wood { eye: Vec3::NAN, ..w.clone() }.sane() && !Wood { size: 0.0, ..w.clone() }.sane());
        assert!(Wood { hidden: true, ..w.clone() }.plants(&yard(), &[]).is_empty());
        // one mix is in a layer once, as planting leaves it: a file that says it twice makes it twice the work
        let with = |woods: Vec<Wood>| crate::props::Props { woods, ..Default::default() }.sane();
        assert!(with(vec![w.clone(), Wood { layer: Layer::Background, ..w.clone() }]));
        assert!(!with(vec![w.clone(), Wood { density: 1.0, ..w }]));
    }
}
