//! What a person puts in a scene beside the model: people, plants, furniture, and grass over an area. The model's own file is
//! left alone; these are kept with its materials and lights on this computer.

use crate::cover::{Cover, MOST_COVERS};
use crate::rows::{Row, MOST_ROWS};
use crate::woods::{Wood, MOST_WOODS};
use crate::land::{self, Land, MOST_LANDS};
use crate::setup::usual;
use crate::shapes;
use crate::trace::placed::{self, Copy, Shape};
use crate::trace::{Corners, Scene, Tri, GROUND};
use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// As many things as can be placed one by one, and as many lawns.
pub const MOST_PROPS: usize = 2_000;
pub const MOST_LAWNS: usize = 16;
/// The most of a lawn that's covered, in tiles of a metre: past it, it's thinned out to a wider spacing.
const MOST_TILES: usize = 20_000;
/// The most triangles in all the models of a person's own that are used: past it, no more of them are drawn.
const MOST_OWN: usize = 10_000_000;
/// How big a thing can be made, and how small.
pub const SIZES: std::ops::RangeInclusive<f32> = 0.1..=10.0;

/// One thing from the library, where it was put.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Prop {
    /// which of the library (`shapes::LIBRARY`), or of a person's own (`own`)
    pub kind: String,
    /// where it stands
    pub at: Vec3,
    /// turned so far (degrees), anticlockwise from above; at 0 its front is to the south (-Y)
    #[serde(default)]
    pub turn: f32,
    /// 1 is as big as it is
    #[serde(default = "one")]
    pub scale: f32,
    /// where it walks in a film, one place after the other, from where it stands (only those that can: `Entry::walks`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub walk: Vec<Vec3>,
    /// how fast (metres a second)
    #[serde(default = "pace")]
    pub pace: f32,
    /// not drawn, for now
    #[serde(default)]
    pub hidden: bool,
}

/// An easy walk, and how slow and how fast one can be.
fn pace() -> f32 {
    1.3
}
pub const PACES: std::ops::RangeInclusive<f32> = 0.3..=3.0;
/// The most places one can walk to.
pub const MOST_STEPS: usize = 100;
/// How many poses there are in a whole loop of a walk (two steps).
const POSES: f32 = 24.0;

fn one() -> f32 {
    1.0
}

/// Grass over a level piece of ground, from one corner to the one across from it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Lawn {
    pub from: Vec3,
    pub to: Vec3,
    /// how thick it grows, 0 (hardly any) to 1 (a full lawn)
    #[serde(default = "one")]
    pub thick: f32,
    /// how long it is: 1 is an ordinary lawn's
    #[serde(default = "one")]
    pub tall: f32,
    /// small plants among it, 0 (none) to 1 (a meadow)
    #[serde(default)]
    pub plants: f32,
    /// not drawn, for now
    #[serde(default)]
    pub hidden: bool,
}

/// All of it.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Props {
    pub set: Vec<Prop>,
    pub lawns: Vec<Lawn>,
    /// surfaces of the model that are covered
    pub covers: Vec<Cover>,
    /// plants along paths
    pub rows: Vec<Row>,
    /// hills and mountains
    pub lands: Vec<Land>,
    /// trees and shrubs over an area, in layers: each layer has one of each mix
    pub woods: Vec<Wood>,
    /// how much the plants move in a film, 0 (not at all) to 1
    pub breeze: f32,
    /// in a film: how far into it this is (seconds). Not kept.
    #[serde(skip)]
    pub now: Option<f32>,
}

/// Lawns, covered surfaces, rows and woods, with the hills they're on, and what grew in them.
pub type Grown = ((Vec<Lawn>, Vec<Cover>, Vec<Row>, Vec<Land>, Vec<Wood>), Vec<Copy>);

fn place(v: Vec3) -> bool {
    v.to_array().into_iter().all(usual)
}

impl Props {
    /// Puts more beside what's there. (A breeze that's asked for is the one there is.)
    pub fn add(&mut self, more: Props) {
        self.set.extend(more.set);
        self.lawns.extend(more.lawns);
        self.covers.extend(more.covers);
        self.rows.extend(more.rows);
        self.lands.extend(more.lands);
        more.woods.into_iter().for_each(|w| _ = self.plant(w));
        if more.breeze > 0.0 {
            self.breeze = more.breeze;
        }
    }

    /// Puts a wood in its layer, in place of the same mix there. Which it is.
    pub fn plant(&mut self, w: Wood) -> usize {
        let there = self.woods.iter().position(|o| (o.layer, o.mix) == (w.layer, w.mix));
        match there {
            Some(i) => self.woods[i] = w,
            None => self.woods.push(w),
        }
        there.unwrap_or(self.woods.len() - 1)
    }

    /// Could a person have meant all of it? (A kind that isn't known is kept, not drawn: a later version may have made it.)
    pub fn sane(&self) -> bool {
        let prop = |p: &Prop| p.kind.len() <= 100 && place(p.at) && usual(p.turn) && SIZES.contains(&p.scale) && p.walk.len() <= MOST_STEPS && p.walk.iter().all(|w| place(*w)) && PACES.contains(&p.pace);
        let lawn = |l: &Lawn| place(l.from) && place(l.to) && [l.thick, l.plants].iter().all(|v| (0.0..=1.0).contains(v)) && (0.1..=10.0).contains(&l.tall);
        self.woods.len() <= MOST_WOODS && self.woods.iter().all(Wood::sane) && self.woods.iter().enumerate().all(|(i, w)| self.woods[..i].iter().all(|o| (o.layer, o.mix) != (w.layer, w.mix))) && (0.0..=1.0).contains(&self.breeze) && self.set.len() <= MOST_PROPS && self.lawns.len() <= MOST_LAWNS && self.set.iter().all(prop) && self.lawns.iter().all(lawn) && self.covers.len() <= MOST_COVERS && self.covers.iter().all(Cover::sane) && self.rows.len() <= MOST_ROWS && self.rows.iter().all(Row::sane) && self.lands.len() <= MOST_LANDS && self.lands.iter().all(Land::sane)
    }

    /// Everything there is to draw, in this scene.
    #[cfg(test)]
    pub fn copies(&self, s: &Scene) -> Vec<Copy> {
        self.each(s).into_iter().map(|c| c.1).collect()
    }

    /// The same, each with which it's of: the things in their order, then the lawns, the covered
    /// surfaces and the rows (each with all that grows in it), the hills, and the woods.
    pub fn each(&self, s: &Scene) -> Vec<(u32, Copy)> {
        let mut grown = self.grown(s);
        self.sway(grown.iter_mut().map(|c| &mut c.1));
        let after = self.set.len() + self.lawns.len() + self.covers.len() + self.rows.len();
        let lands = land::each(&self.lands).into_iter().map(|(i, c)| ((after + i) as u32, c));
        self.things().into_iter().chain(grown).chain(lands).collect()
    }

    /// Does any of it move in a film?
    pub fn moves(&self) -> bool {
        self.set.iter().any(Prop::walks) || self.breeze > 0.0 && (!self.woods.is_empty() || !self.lawns.is_empty() || !self.covers.is_empty() || !self.rows.is_empty() || self.set.iter().any(Prop::grows))
    }

    /// The same, as it is this far into a film.
    pub fn at_time(&self, t: f32) -> Props {
        Props { now: self.moves().then_some(t), ..self.clone() }
    }

    /// Leans what grows in a lawn with the breeze, which goes over it in waves.
    fn sway<'a>(&self, all: impl Iterator<Item = &'a mut Copy>) {
        if let Some(t) = self.now.filter(|_| self.breeze > 0.0) {
            all.for_each(|c| {
                let tall = c.shape.extent().1.z * c.at.z_axis.length();
                c.at = if tall > 0.8 { stirred(c.at, self.breeze, t, tall) } else { leant(c.at, self.breeze, t, 0.35, 5.5) };
            });
        }
    }

    fn things(&self) -> Vec<(u32, Copy)> {
        let one = |(i, p): (usize, &Prop)| self.thing(p).map(|c| (i as u32, c));
        self.set.iter().enumerate().filter_map(one).collect()
    }

    /// One of the things, as it is now.
    fn thing(&self, p: &Prop) -> Option<Copy> {
        if p.hidden {
            return None;
        }
        let mut c = Copy { shape: shape(&p.kind)?, at: p.stands(), tint: Vec3::ONE };
        let Some(t) = self.now else { return Some(c) };
        if p.walks() {
            let (at, pose) = p.walked(t);
            c.at = at;
            if let Some(n) = pose {
                c.shape = made(&format!("{} walking {n}", p.kind), || shapes::walking(&p.kind, n as f32 / POSES))?.whole.clone();
            }
        } else if p.grows() && self.breeze > 0.0 {
            c.at = stirred(c.at, self.breeze, t, c.extent().1.z - p.at.z);
        }
        Some(c)
    }

    fn grown(&self, s: &Scene) -> Vec<(u32, Copy)> {
        let lands = &land::copies(&self.lands);
        let lawn = |(i, l): (usize, &Lawn)| l.copies(s).into_iter().map(move |c| ((self.set.len() + i) as u32, c));
        let after = self.set.len() + self.lawns.len();
        let cover = |(i, c): (usize, &Cover)| c.copies(s, lands).into_iter().map(move |c| ((after + i) as u32, c));
        let row = |(i, r): (usize, &Row)| r.copies(s, lands).into_iter().map(move |c| ((after + self.covers.len() + i) as u32, c));
        let wood = |(i, w): (usize, &Wood)| w.copies(s, lands).into_iter().map(move |c| ((after + self.covers.len() + self.rows.len() + self.lands.len() + i) as u32, c));
        self.lawns.iter().enumerate().flat_map(lawn).chain(self.covers.iter().enumerate().flat_map(cover)).chain(self.rows.iter().enumerate().flat_map(row)).chain(self.woods.iter().enumerate().flat_map(wood)).collect()
    }

    /// `copies`, with what grew last time in this scene used again if the lawns are the same: finding where grass can stand
    /// takes a while, and a thing that's dragged about is placed anew many times a second.
    pub fn copies_after(&self, s: &Scene, last: &mut Grown) -> Vec<Copy> {
        if last.0 .0 != self.lawns || last.0 .1 != self.covers || last.0 .2 != self.rows || last.0 .3 != self.lands || last.0 .4 != self.woods {
            *last = ((self.lawns.clone(), self.covers.clone(), self.rows.clone(), self.lands.clone(), self.woods.clone()), self.grown(s).into_iter().map(|c| c.1).collect());
        }
        let mut grown = last.1.clone();
        self.sway(grown.iter_mut());
        self.things().into_iter().map(|c| c.1).chain(grown).chain(land::copies(&self.lands)).collect()
    }

    /// Puts what stood on the hills there were, or on the open ground, on those there are now.
    pub fn follow(&mut self, s: &Scene, was: &[Land]) {
        let (was, now) = (land::copies(was), land::copies(&self.lands));
        let things = self.set.iter_mut().flat_map(|p| std::iter::once(&mut p.at).chain(&mut p.walk));
        for p in things.chain(self.covers.iter_mut().map(|c| &mut c.at)).chain(self.rows.iter_mut().flat_map(|r| &mut r.path)) {
            *p = land::follow(s, &was, &now, *p);
        }
    }
}

impl Props {
    /// The nearest of the things (not the grass) a ray meets: how far, and which.
    pub fn hit(&self, o: Vec3, d: Vec3) -> Option<(f32, usize)> {
        let (which, all): (Vec<usize>, Vec<Copy>) = self.set.iter().enumerate().filter_map(|(i, p)| Some((i, self.thing(p)?))).unzip();
        placed::hit(&all, o, d).map(|h| (h.0, which[h.2]))
    }

    /// What's drawn for them in the sketch: something simple for each, and a green sheet for grass (for a surface of
    /// the model that's covered, in this scene).
    pub fn stand_ins(&self, s: Option<&Scene>) -> Vec<([Vec3; 3], [f32; 3])> {
        let mut out = vec![];
        for p in self.set.iter().filter(|p| !p.hidden) {
            if out.len() > MOST_STAND_INS {
                break;
            }
            let Some(m) = any(&p.kind) else { continue };
            let at = self.now.filter(|_| p.walks()).map_or_else(|| p.stands(), |t| p.walked(t).0);
            out.extend(m.rough.iter().map(|(t, c)| (t.map(|v| at.transform_point3(v)), *c)));
        }
        for l in self.lawns.iter().filter(|l| !l.hidden) {
            let (lo, hi) = (l.from.min(l.to), l.from.max(l.to));
            // (above the ground, and under any floor)
            let p = |x: f32, y: f32| Vec3::new(x, y, lo.z - 0.001);
            let green = [0.55, 0.66, 0.42];
            out.extend([([p(lo.x, lo.y), p(hi.x, lo.y), p(hi.x, hi.y)], green), ([p(lo.x, lo.y), p(hi.x, hi.y), p(lo.x, hi.y)], green)]);
        }
        out.extend(land::stand_ins(&self.lands));
        let lands = &land::copies(&self.lands);
        for c in &self.covers {
            out.extend(s.map_or(vec![], |s| c.stand_in(s, lands)));
        }
        for c in s.map_or(vec![], |s| self.rows.iter().flat_map(|r| r.stand_ins(s, lands)).chain(self.woods.iter().flat_map(|w| w.stand_ins(s, lands))).collect::<Vec<_>>()) {
            if out.len() > MOST_STAND_INS {
                break;
            }
            out.extend(c);
        }
        out
    }
}

/// Past this many triangles in the sketch, the rest of the things aren't in it: it has to stay quick.
const MOST_STAND_INS: usize = 600_000;

impl Prop {
    pub fn new(kind: &str, at: Vec3) -> Prop {
        Prop { kind: kind.into(), at, turn: 0.0, scale: 1.0, walk: vec![], pace: pace(), hidden: false }
    }

    fn entry(&self) -> Option<&'static shapes::Entry> {
        shapes::LIBRARY.iter().find(|e| e.id == self.kind)
    }

    /// Can it walk?
    pub fn can_walk(&self) -> bool {
        self.entry().is_some_and(|e| e.walks)
    }

    /// Has it somewhere to walk to?
    pub fn walks(&self) -> bool {
        !self.walk.is_empty() && self.can_walk()
    }

    pub fn grows(&self) -> bool {
        self.entry().is_some_and(|e| e.group == shapes::Group::Plants)
    }

    /// Where it is this long into its walk, and which of the poses it's in (None: it's there, and stands).
    fn walked(&self, t: f32) -> (Affine3A, Option<u32>) {
        let way: Vec<Vec3> = std::iter::once(self.at).chain(self.walk.iter().copied()).collect();
        let all: f32 = way.windows(2).map(|w| w[0].distance(w[1])).sum();
        let along = |mut d: f32| {
            for w in way.windows(2) {
                let len = w[0].distance(w[1]);
                if d <= len {
                    return w[0].lerp(w[1], (d / len.max(1e-6)).max(0.0));
                }
                d -= len;
            }
            way[way.len() - 1]
        };
        let gone = self.pace * t.max(0.0);
        let d = gone.min(all);
        // (facing from a little behind to a little ahead, so that it comes round a corner and doesn't snap)
        let round = 0.35_f32.min(all * 0.5);
        let to = (along((d + round).min(all)) - along((d - round).max(0.0))).truncate();
        let turn = if to.length() > 1e-4 { to.x.atan2(-to.y) } else { self.turn.to_radians() };
        let at = Affine3A::from_scale_rotation_translation(Vec3::splat(self.scale), Quat::from_rotation_z(turn), along(d));
        // (a small one takes smaller steps)
        let pose = (d / (shapes::STRIDE * self.scale)).fract() * POSES;
        (at, (gone < all).then_some(pose.round() as u32 % POSES as u32))
    }

    /// From its own space to the world.
    pub fn stands(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(Vec3::splat(self.scale), Quat::from_rotation_z(self.turn.to_radians()), self.at)
    }
}

/// Pushed over by a breeze, by up to `most` of its height, `speed` how fast it comes and goes (radians a second): its foot
/// stays where it is.
fn leant(at: Affine3A, breeze: f32, t: f32, most: f32, speed: f32) -> Affine3A {
    let foot = Vec3::from(at.translation);
    let phase = speed * t - (foot.x + 0.4 * foot.y) * 0.8;
    // (two waves that don't keep step, so it isn't a pendulum)
    let by = breeze * most * (0.35 + 0.45 * phase.sin() + 0.2 * (phase * 1.73 + foot.y).sin());
    let lean = glam::Mat3::from_cols(Vec3::X, Vec3::Y, Vec3::new(by, by * 0.4, 1.0));
    Affine3A { matrix3: glam::Mat3A::from(lean) * at.matrix3, translation: at.translation }
}

/// A shrub or a tree, this tall, in a breeze: a big one gives less, and slower.
fn stirred(at: Affine3A, breeze: f32, t: f32, tall: f32) -> Affine3A {
    let slow = tall.max(1.0).sqrt();
    leant(at, breeze, t, 0.1 / slow * 0.6, 4.0 / slow)
}

/// A number from 0 to 1 that is always the same for the same place in a lawn.
pub fn chance(x: i32, y: i32, which: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ which.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

impl Lawn {
    pub fn new(a: Vec3, b: Vec3) -> Lawn {
        Lawn { from: a.min(b), to: a.max(b).with_z(a.z.min(b.z)), thick: 1.0, tall: 1.0, plants: 0.0, hidden: false }
    }

    /// The tiles of it. None where something of the model stands: grass doesn't come up through a floor.
    fn copies(&self, s: &Scene) -> Vec<Copy> {
        let (lo, hi) = (self.from.min(self.to), self.from.max(self.to));
        let size = (hi - lo).truncate();
        if self.hidden || size.min_element() < 0.05 {
            return vec![];
        }
        // (whole tiles, squeezed a little to end where the lawn does; a very big one gets bigger tiles)
        let across = (size.x * size.y / MOST_TILES as f32).sqrt().max(size.max_element() / MOST_TILES as f32).max(1.0);
        let n = (size / across).round().max(glam::Vec2::ONE);
        let tile = size / n;
        let top = s.extent().1.z.max(hi.z) + 1.0;
        let open = |x: f32, y: f32| {
            let from = Vec3::new(x, y, top);
            s.bvh.hit(from, -Vec3::Z).is_none_or(|(t, i)| s.things[s.bvh.tris[i].id as usize] == GROUND || top - t < lo.z + 0.02)
        };
        let thin = shapes::thinned(self.thick);
        let mut out = vec![];
        for j in 0..n.y as i32 {
            for i in 0..n.x as i32 {
                let middle = Vec3::new(lo.x + (i as f32 + 0.5) * tile.x, lo.y + (j as f32 + 0.5) * tile.y, lo.z);
                let clear = [[0.0, 0.0], [-0.45, -0.45], [0.45, -0.45], [-0.45, 0.45], [0.45, 0.45]].iter().all(|[a, b]| open(middle.x + a * tile.x, middle.y + b * tile.y));
                if !clear {
                    continue;
                }
                let turn = Quat::from_rotation_z((chance(i, j, 1) * 4.0).floor() * std::f32::consts::FRAC_PI_2);
                // (squeezed in the lawn's own directions, after it's turned)
                let at = Affine3A::from_scale_rotation_translation(Vec3::new(tile.x, tile.y, self.tall), Quat::IDENTITY, middle) * Affine3A::from_quat(turn);
                // no two patches of grass are quite one green
                let tint = Vec3::ONE - Vec3::new(0.16, 0.10, 0.18) * chance(i, j, 2);
                let clover = chance(i, j, 3) < self.plants;
                let kind = if clover { 2 + u32::from(chance(i, j, 11) < 0.5) } else { u32::from(self.tall > 1.6) };
                out.extend(grass(kind + 4 * thin).map(|shape| Copy { shape, at, tint }));
                if chance(i, j, 4) < self.plants {
                    let off = Vec3::new(chance(i, j, 5) - 0.5, chance(i, j, 6) - 0.5, 0.0) * Vec3::new(tile.x, tile.y, 0.0) * 0.8;
                    if let Some(shape) = shape(SCATTERED[(chance(i, j, 7) * SCATTERED.len() as f32) as usize % SCATTERED.len()]) {
                        let size = Vec3::splat(0.35 + 0.35 * chance(i, j, 8));
                        out.push(Copy { shape, at: Affine3A::from_scale_rotation_translation(size, Quat::from_rotation_z(chance(i, j, 9) * std::f32::consts::TAU), middle + off), tint });
                    }
                }
            }
        }
        out
    }
}

/// What stands in for one of the library in the sketch, in its own space.
pub fn rough(kind: &str) -> Vec<([Vec3; 3], [f32; 3])> {
    any(kind).map_or(vec![], |m| m.rough.clone())
}

/// A shape as the tracer has it, and what stands in for it in the sketch: triangles, with a colour each as on a screen.
struct Made {
    whole: Arc<Shape>,
    rough: Vec<([Vec3; 3], [f32; 3])>,
}

/// The shapes made so far, by what they're called: each is made once, the first time it's wanted, and shared after that.
static MADE: Mutex<Option<HashMap<String, Arc<Made>>>> = Mutex::new(None);

fn made(name: &str, make: impl FnOnce() -> Option<shapes::Shape>) -> Option<Arc<Made>> {
    let mut all = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_default();
    if let Some(m) = all.get(name) {
        return Some(m.clone());
    }
    // (a name that's nothing isn't kept: they come from people's files, which could have any number of them)
    let s = make()?;
    let rough = rough_of(&s);
    let m = Arc::new(Made { whole: Arc::new(ready(s)), rough });
    all.insert(name.into(), m.clone());
    Some(m)
}

/// One of the library, or of a person's own. (Those can take a while to make, and others don't wait for it.)
fn any(kind: &str) -> Option<Arc<Made>> {
    if crate::own::Which::of(kind).is_none() {
        return made(kind, || shapes::make(kind));
    }
    let (there, all) = {
        let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        let made = made.get_or_insert_default();
        (made.get(kind).cloned(), made.iter().filter(|(k, _)| k.starts_with("own/")).map(|(_, m)| m.whole.bvh.tris.len()).sum::<usize>())
    };
    there.or_else(|| {
        // (a scene from a stranger could bring hundreds of heavy ones, each in every size)
        if all > MOST_OWN {
            return None;
        }
        let s = crate::own::make(kind)?;
        made(kind, || Some(s))
    })
}

/// What stands in for a shape in the sketch, its colours as on a screen.
pub fn rough_of(s: &shapes::Shape) -> Vec<([Vec3; 3], [f32; 3])> {
    let screen = |c: f32| if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    s.rough.iter().map(|(t, c)| (*t, c.to_array().map(screen))).collect()
}

/// As the tracer wants it.
pub fn ready(s: shapes::Shape) -> Shape {
    let tris = s.tris.iter().zip(&s.mat).enumerate().map(|(i, ([a, b, c], mat))| Tri { a: *a, e1: *b - *a, e2: *c - *a, mat: *mat, id: i as u32 }).collect();
    let corners = s.normals.into_iter().zip(s.uv).map(|(normals, uv)| Corners { normals, uv }).collect();
    Shape::new(tris, corners, s.mats, s.pictures)
}

/// What's scattered in a lawn that has small plants.
const SCATTERED: [&str; 2] = ["grass-ornamental", "shrub"];

/// One of the library, ready to draw. None if there's none called that.
pub fn shape(kind: &str) -> Option<Arc<Shape>> {
    Some(any(kind)?.whole.clone())
}

pub use shapes::TILE_PARTS;

/// A tile to cover a surface with, or one part of it: a kind (0 to 3 as grass has them, 4 groundcover, 5 fallen leaves) and
/// 6 times how thin it is (see `shapes::thinned`).
pub fn tile(which: u32, part: Option<u32>) -> Option<Arc<Shape>> {
    let (kind, level) = (which % 6, which / 6 % shapes::DENSITIES);
    let make = || Some(match kind {
        4 => shapes::groundcover_part(level, part),
        5 => shapes::litter_part(level, part),
        k => shapes::grass_part(k + 4 * level, part),
    }).filter(|s| !s.tris.is_empty());
    Some(made(&format!("tile {kind} {level} {part:?}"), make)?.whole.clone())
}

fn grass(which: u32) -> Option<Arc<Shape>> {
    Some(made(&format!("grass {which}"), || Some(shapes::grass_tile(which)))?.whole.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn room() -> Scene {
        crate::build::scene(&crate::model::read(&crate::model::open(Path::new("scene/room.sketchcraft")).unwrap(), glam::DVec3::ZERO))
    }

    #[test]
    fn grass_goes_round_a_building_and_not_up_through_its_floor() {
        let s = room();
        let (lo, hi) = s.extent();
        let l = Lawn::new((lo - Vec3::new(6.0, 6.0, 0.0)).with_z(lo.z), (hi + Vec3::new(6.0, 6.0, 0.0)).with_z(lo.z));
        let all = l.copies(&s);
        let middle = (lo + hi) * 0.5;
        assert!(all.len() > 100, "{}", all.len());
        assert!(all.iter().all(|c| (Vec3::from(c.at.translation) - middle).truncate().abs().max_element() > 1.0), "grass in the middle of the room");
        // the same every time, and sound
        assert!(all.iter().zip(l.copies(&s)).all(|(a, b)| a.at == b.at && a.tint == b.tint && a.sound()));
        // kept from one time to the next, and grown anew when the lawn is another
        let (mut props, mut kept) = (Props { set: vec![Prop::new("rug", Vec3::ZERO)], lawns: vec![l.clone()], ..Default::default() }, Grown::default());
        assert!(props.copies_after(&s, &mut kept).len() == all.len() + 1);
        props.set.clear();
        assert!(props.copies_after(&s, &mut kept).len() == all.len());
        props.lawns.clear();
        assert!(props.copies_after(&s, &mut kept).is_empty());
        // thinner is thinner, a big one is no more than it can be, and one of no size is nothing
        let blades = |thick: f32| Lawn { thick, ..l.clone() }.copies(&s).iter().map(|c| c.shape.bvh.tris.len()).sum::<usize>();
        assert!(blades(1.0) > blades(0.6) && blades(0.6) > blades(0.2) && blades(0.2) > 0);
        assert!(Lawn::new(Vec3::splat(-900.0), Vec3::splat(900.0)).copies(&s).len() <= MOST_TILES + 1000);
        assert!(Lawn::new(Vec3::ZERO, Vec3::ZERO).copies(&s).is_empty());
        // nor is one that's hardly wide at all, but as long as a file can say
        let strip = Lawn::new(Vec3::new(0.0, 900.0, 0.0), Vec3::new(9e6, 900.06, 0.0));
        assert!(Props { lawns: vec![strip.clone()], ..Default::default() }.sane());
        let n = strip.copies(&s).len();
        assert!(n <= MOST_TILES * 2, "{n}");
    }

    #[test]
    fn everything_in_the_library_is_quick_to_make() {
        for e in shapes::LIBRARY {
            let since = std::time::Instant::now();
            let s = shape(e.id).unwrap_or_else(|| panic!("there's no {}", e.id));
            let took = since.elapsed();
            eprintln!("{}: {} triangles, {took:.1?}", e.id, s.bvh.tris.len());
            // (well under a second in the app; the tests are built slower, and may be run beside much else)
            assert!(took.as_secs() < 15, "{} took {took:?}", e.id);
        }
    }

    #[test]
    fn what_nobody_could_have_placed_is_not_sane() {
        let p = Prop::new("shrub", Vec3::ONE);
        let with = |p: Prop| Props { set: vec![p], ..Default::default() }.sane();
        assert!(with(p.clone()) && with(Prop { kind: "from a later version".into(), ..p.clone() }));
        assert!(!with(Prop { scale: 0.0, ..p.clone() }) && !with(Prop { at: Vec3::NAN, ..p.clone() }) && !with(Prop { turn: f32::INFINITY, ..p.clone() }) && !with(Prop { kind: "x".repeat(200), ..p.clone() }));
        assert!(!Props { set: vec![p; MOST_PROPS + 1], ..Default::default() }.sane());
        let l = Lawn::new(Vec3::ZERO, Vec3::ONE);
        assert!(!Props { lawns: vec![Lawn { thick: 2.0, ..l.clone() }], ..Default::default() }.sane() && !Props { lawns: vec![l; MOST_LAWNS + 1], ..Default::default() }.sane());
    }

    #[test]
    fn a_thing_is_found_where_it_stands_and_one_not_known_is_left_out() {
        let props = Props { set: vec![Prop::new("nothing here is called this", Vec3::ZERO), Prop::new("sofa", Vec3::new(0.0, 5.0, 0.0))], ..Default::default() };
        let (t, i) = props.hit(Vec3::new(0.0, 0.0, 0.3), Vec3::Y).unwrap();
        assert!(i == 1 && (3.5..5.5).contains(&t), "{t}");
        assert_eq!(props.copies(&room()).len(), 1);
        assert!(!props.stand_ins(None).is_empty());
    }

    #[test]
    fn a_person_walks_along_and_then_stands() {
        let walker = Prop { walk: vec![Vec3::new(4.0, 0.0, 0.0), Vec3::new(4.0, 3.0, 0.0)], pace: 1.0, ..Prop::new("person-man", Vec3::ZERO) };
        let at = |t: f32| Vec3::from(walker.walked(t).0.translation);
        assert!(at(0.0).length() < 1e-5 && at(2.0).distance(Vec3::X * 2.0) < 1e-4 && at(5.0).distance(Vec3::new(4.0, 1.0, 0.0)) < 1e-4);
        assert!(at(60.0).distance(Vec3::new(4.0, 3.0, 0.0)) < 1e-4 && walker.walked(60.0).1.is_none() && walker.walked(3.0).1.is_some());
        // its front is where it's going, and it doesn't snap round the corner
        let front = |t: f32| walker.walked(t).0.transform_vector3(-Vec3::Y);
        assert!(front(1.0).distance(Vec3::X) < 1e-4 && front(6.0).distance(Vec3::Y) < 1e-4);
        assert!((0..70).all(|i| front(i as f32 * 0.1).dot(front(i as f32 * 0.1 + 0.05)) > 0.95));
        // a picture shows it standing; a film, walking
        let still = Props { set: vec![walker], ..Default::default() };
        assert!(still.moves() && still.now.is_none());
        let walking = still.at_time(1.0);
        assert!(!Arc::ptr_eq(&still.things()[0].1.shape, &walking.things()[0].1.shape) && walking != still);
        // a sofa doesn't walk, whatever a file says
        assert!(!Props { set: vec![Prop { walk: vec![Vec3::ONE], ..Prop::new("sofa", Vec3::ZERO) }], ..Default::default() }.moves());
    }

    #[test]
    fn plants_lean_in_a_breeze_and_keep_their_feet() {
        let p = Props { set: vec![Prop::new("shrub", Vec3::new(2.0, 1.0, 0.5)), Prop::new("sofa", Vec3::ZERO)], breeze: 1.0, ..Default::default() };
        let (a, b, still) = (p.at_time(0.0).things(), p.at_time(0.7).things(), p.things());
        assert!(a[0].1.at.matrix3 != b[0].1.at.matrix3 && a[1].1.at == still[1].1.at && b[0].1.sound());
        assert!(a[0].1.at.translation == still[0].1.at.translation);
        let top = Vec3::Z;
        assert!((0..100).all(|i| p.at_time(i as f32 * 0.1).things()[0].1.at.transform_vector3(top).distance(top) < 0.2));
        assert!(!Props { breeze: 0.0, ..p.clone() }.moves() && !Props { breeze: 2.0, ..p }.sane());
    }
}
