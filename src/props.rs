//! What a person puts in a scene beside the model: people, plants, furniture, and grass over an area. The model's own file is
//! left alone; these are kept with its materials and lights on this computer.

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
/// How big a thing can be made, and how small.
pub const SIZES: std::ops::RangeInclusive<f32> = 0.1..=10.0;

/// One thing from the library, where it was put.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Prop {
    /// which of the library (`shapes::LIBRARY`)
    pub kind: String,
    /// where it stands
    pub at: Vec3,
    /// turned so far (degrees), anticlockwise from above; at 0 its front is to the south (-Y)
    #[serde(default)]
    pub turn: f32,
    /// 1 is as big as it is
    #[serde(default = "one")]
    pub scale: f32,
}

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
}

/// All of it.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Props {
    pub set: Vec<Prop>,
    pub lawns: Vec<Lawn>,
}

/// Lawns, and what grew in them.
pub type Grown = (Vec<Lawn>, Vec<Copy>);

fn place(v: Vec3) -> bool {
    v.to_array().into_iter().all(usual)
}

impl Props {
    /// Could a person have meant all of it? (A kind that isn't known is kept, not drawn: a later version may have made it.)
    pub fn sane(&self) -> bool {
        let prop = |p: &Prop| p.kind.len() <= 100 && place(p.at) && usual(p.turn) && SIZES.contains(&p.scale);
        let lawn = |l: &Lawn| place(l.from) && place(l.to) && [l.thick, l.plants].iter().all(|v| (0.0..=1.0).contains(v)) && (0.1..=10.0).contains(&l.tall);
        self.set.len() <= MOST_PROPS && self.lawns.len() <= MOST_LAWNS && self.set.iter().all(prop) && self.lawns.iter().all(lawn)
    }

    /// Everything there is to draw, in this scene.
    #[cfg(test)]
    pub fn copies(&self, s: &Scene) -> Vec<Copy> {
        self.each(s).into_iter().map(|c| c.1).collect()
    }

    /// The same, each with which it's of: the things in their order, then the lawns (each with all that grows in it).
    pub fn each(&self, s: &Scene) -> Vec<(u32, Copy)> {
        self.things().into_iter().chain(self.grown(s)).collect()
    }

    fn things(&self) -> Vec<(u32, Copy)> {
        let one = |(i, p): (usize, &Prop)| Some((i as u32, Copy { shape: shape(&p.kind)?, at: p.stands(), tint: Vec3::ONE }));
        self.set.iter().enumerate().filter_map(one).collect()
    }

    fn grown(&self, s: &Scene) -> Vec<(u32, Copy)> {
        let lawn = |(i, l): (usize, &Lawn)| l.copies(s).into_iter().map(move |c| ((self.set.len() + i) as u32, c));
        self.lawns.iter().enumerate().flat_map(lawn).collect()
    }

    /// `copies`, with what grew last time in this scene used again if the lawns are the same: finding where grass can stand
    /// takes a while, and a thing that's dragged about is placed anew many times a second.
    pub fn copies_after(&self, s: &Scene, last: &mut Grown) -> Vec<Copy> {
        if last.0 != self.lawns {
            *last = (self.lawns.clone(), self.grown(s).into_iter().map(|c| c.1).collect());
        }
        self.things().into_iter().map(|c| c.1).chain(last.1.iter().cloned()).collect()
    }
}

impl Props {
    /// The nearest of the things (not the grass) a ray meets: how far, and which.
    pub fn hit(&self, o: Vec3, d: Vec3) -> Option<(f32, usize)> {
        let (which, all): (Vec<usize>, Vec<Copy>) = self.set.iter().enumerate().filter_map(|(i, p)| Some((i, Copy { shape: shape(&p.kind)?, at: p.stands(), tint: Vec3::ONE }))).unzip();
        placed::hit(&all, o, d).map(|h| (h.0, which[h.2]))
    }

    /// What's drawn for them in the sketch: something simple for each, and a green sheet for grass.
    pub fn stand_ins(&self) -> Vec<([Vec3; 3], [f32; 3])> {
        let mut out = vec![];
        for p in &self.set {
            if out.len() > MOST_STAND_INS {
                break;
            }
            let Some(m) = made(&p.kind, || shapes::make(&p.kind)) else { continue };
            let at = p.stands();
            out.extend(m.rough.iter().map(|(t, c)| (t.map(|v| at.transform_point3(v)), *c)));
        }
        for l in &self.lawns {
            let (lo, hi) = (l.from.min(l.to), l.from.max(l.to));
            // (above the ground, and under any floor)
            let p = |x: f32, y: f32| Vec3::new(x, y, lo.z - 0.001);
            let green = [0.55, 0.66, 0.42];
            out.extend([([p(lo.x, lo.y), p(hi.x, lo.y), p(hi.x, hi.y)], green), ([p(lo.x, lo.y), p(hi.x, hi.y), p(lo.x, hi.y)], green)]);
        }
        out
    }
}

/// Past this many triangles in the sketch, the rest of the things aren't in it: it has to stay quick.
const MOST_STAND_INS: usize = 600_000;

impl Prop {
    pub fn new(kind: &str, at: Vec3) -> Prop {
        Prop { kind: kind.into(), at, turn: 0.0, scale: 1.0 }
    }

    /// From its own space to the world.
    pub fn stands(&self) -> Affine3A {
        Affine3A::from_scale_rotation_translation(Vec3::splat(self.scale), Quat::from_rotation_z(self.turn.to_radians()), self.at)
    }
}

/// A number from 0 to 1 that is always the same for the same place in a lawn.
fn chance(x: i32, y: i32, which: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ which.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

impl Lawn {
    pub fn new(a: Vec3, b: Vec3) -> Lawn {
        Lawn { from: a.min(b), to: a.max(b).with_z(a.z.min(b.z)), thick: 1.0, tall: 1.0, plants: 0.0 }
    }

    /// The tiles of it. None where something of the model stands: grass doesn't come up through a floor.
    fn copies(&self, s: &Scene) -> Vec<Copy> {
        let (lo, hi) = (self.from.min(self.to), self.from.max(self.to));
        let size = (hi - lo).truncate();
        if size.min_element() < 0.05 {
            return vec![];
        }
        // (whole tiles, squeezed a little to end where the lawn does; a very big one gets bigger tiles)
        let across = (size.x * size.y / MOST_TILES as f32).sqrt().max(1.0);
        let n = (size / across).round().max(glam::Vec2::ONE);
        let tile = size / n;
        let top = s.extent().1.z.max(hi.z) + 1.0;
        let open = |x: f32, y: f32| {
            let from = Vec3::new(x, y, top);
            s.bvh.hit(from, -Vec3::Z).is_none_or(|(t, i)| s.things[s.bvh.tris[i].id as usize] == GROUND || top - t < lo.z + 0.02)
        };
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
                // (three densities are made; between them, some tiles are of one and some of the next, and below the least, some are bare)
                let sparse = (1.0 - self.thick) * 3.0 + chance(i, j, 10) - 0.5;
                if sparse < 2.5 {
                    let clover = chance(i, j, 3) < self.plants;
                    let kind = if clover { 2 + u32::from(chance(i, j, 11) < 0.5) } else { u32::from(self.tall > 1.6) };
                    out.extend(grass(kind + 4 * sparse.round().clamp(0.0, 2.0) as u32).map(|shape| Copy { shape, at, tint }));
                }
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
    let screen = |c: f32| if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    let rough = s.rough.iter().map(|(t, c)| (*t, c.to_array().map(screen))).collect();
    let m = Arc::new(Made { whole: Arc::new(ready(s)), rough });
    all.insert(name.into(), m.clone());
    Some(m)
}

/// As the tracer wants it.
fn ready(s: shapes::Shape) -> Shape {
    let tris = s.tris.iter().zip(&s.mat).enumerate().map(|(i, ([a, b, c], mat))| Tri { a: *a, e1: *b - *a, e2: *c - *a, mat: *mat, id: i as u32 }).collect();
    let corners = s.normals.into_iter().zip(s.uv).map(|(normals, uv)| Corners { normals, uv }).collect();
    Shape::new(tris, corners, s.mats, s.pictures)
}

/// What's scattered in a lawn that has small plants.
const SCATTERED: [&str; 2] = ["grass-ornamental", "shrub"];

/// One of the library, ready to draw. None if there's none called that.
fn shape(kind: &str) -> Option<Arc<Shape>> {
    Some(made(kind, || shapes::make(kind))?.whole.clone())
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
        let (mut props, mut kept) = (Props { set: vec![Prop::new("rug", Vec3::ZERO)], lawns: vec![l.clone()] }, Grown::default());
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
        assert!(!props.stand_ins().is_empty());
    }
}
