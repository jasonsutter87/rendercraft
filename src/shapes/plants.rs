//! Trees and shrubs: branches that fork and thin out, and separate leaves along the last of them.

use super::leaf::{self, Kind};
use super::mesh::{blob, seen_colour, stick, Builder};
use super::rng::Rng;
use super::{textures, Shape, MOST_ROUGH};
use crate::trace::{Mat, Picture};
use glam::{Quat, Vec3};

pub fn plant(id: &str) -> Option<Shape> {
    Some(match id {
        "tree-broadleaf" => grow(&BROADLEAF, 11),
        "tree-birch" => grow(&BIRCH, 21),
        "tree-olive" => grow(&OLIVE, 34),
        "tree-pine" => pine(&TALL_PINE, 51),
        "tree-pine-young" => pine(&YOUNG_PINE, 61),
        "hedge" => hedge(),
        "shrub" => grow(&SHRUB, 41),
        "plant-potted" => super::pots::potted(),
        "grass-ornamental" => super::pots::ornamental(),
        _ => return None,
    })
}

/// How the branches of one level are: by depth, 0 the trunk.
struct Level {
    len: f32,
    radius: f32,
    /// how many branches it forks into, along where `first..1` of its length is
    kids: (usize, usize),
    first: f32,
    /// the angle from its parent (degrees)
    angle: (f32, f32),
    /// pulled up (+) or down (-) as it goes
    up: f32,
    /// how much it wanders
    wander: f32,
    sides: usize,
}

struct Species {
    seed: u64,
    /// how much longer the first three levels are than the table says
    size: f32,
    levels: &'static [Level],
    /// the levels that carry leaves, and a leaf for each so many metres of them
    leaves_from: usize,
    spacing: f32,
    leaf: Kind,
    /// how glossy and how see-through its leaves are
    gloss: (f32, f32),
    veins: f32,
    /// linear colours the leaves vary between
    greens: [Vec3; 3],
    bark: Vec3,
    /// white birch bark and the like, instead of furrowed
    pale: bool,
    /// the flare at the foot of the trunk and how far a trunk twists
    flare: f32,
    twist: f32,
    /// the tilt of the first level
    outward: f32,
}

const BROADLEAF: Species = Species {
    size: 1.5,
    seed: 1,
    levels: &[
        Level { len: 2.9, radius: 0.26, kids: (5, 6), first: 0.9, angle: (16.0, 34.0), up: 0.3, wander: 0.08, sides: 12 },
        Level { len: 5.6, radius: 0.13, kids: (6, 7), first: 0.2, angle: (36.0, 58.0), up: 0.2, wander: 0.12, sides: 8 },
        Level { len: 3.4, radius: 0.06, kids: (5, 6), first: 0.15, angle: (36.0, 60.0), up: 0.12, wander: 0.15, sides: 5 },
        Level { len: 2.0, radius: 0.026, kids: (6, 7), first: 0.1, angle: (38.0, 65.0), up: 0.05, wander: 0.2, sides: 4 },
        Level { len: 1.5, radius: 0.011, kids: (0, 0), first: 0.12, angle: (38.0, 65.0), up: -0.02, wander: 0.24, sides: 3 },
    ],
    leaves_from: 3,
    spacing: 0.017,
    leaf: Kind { len: 0.2, wide: 0.7, stations: 1, droop: 0.28, widest: 0.38 },
    gloss: (0.5, 0.35),
    veins: 0.9,
    greens: [Vec3::new(0.035, 0.115, 0.018), Vec3::new(0.05, 0.14, 0.02), Vec3::new(0.075, 0.15, 0.022)],
    bark: Vec3::new(0.07, 0.055, 0.04),
    pale: false,
    flare: 0.7,
    twist: 0.0,
    outward: 0.0,
};

const BIRCH: Species = Species {
    size: 1.2,
    seed: 2,
    levels: &[
        Level { len: 5.5, radius: 0.105, kids: (9, 11), first: 0.3, angle: (25.0, 40.0), up: 0.22, wander: 0.05, sides: 10 },
        Level { len: 2.8, radius: 0.034, kids: (5, 6), first: 0.2, angle: (30.0, 48.0), up: 0.1, wander: 0.12, sides: 6 },
        Level { len: 1.9, radius: 0.014, kids: (4, 5), first: 0.15, angle: (30.0, 55.0), up: -0.12, wander: 0.15, sides: 4 },
        Level { len: 1.3, radius: 0.006, kids: (4, 5), first: 0.15, angle: (30.0, 60.0), up: -0.35, wander: 0.2, sides: 3 },
        Level { len: 0.9, radius: 0.0032, kids: (0, 0), first: 0.2, angle: (30.0, 60.0), up: -0.6, wander: 0.2, sides: 3 },
    ],
    leaves_from: 2,
    spacing: 0.055,
    leaf: Kind { len: 0.062, wide: 0.7, stations: 1, droop: 0.2, widest: 0.3 },
    gloss: (0.55, 0.3),
    veins: 0.6,
    greens: [Vec3::new(0.05, 0.14, 0.02), Vec3::new(0.07, 0.17, 0.025), Vec3::new(0.1, 0.18, 0.03)],
    bark: Vec3::new(0.55, 0.53, 0.48),
    pale: true,
    flare: 0.35,
    twist: 0.0,
    outward: 0.0,
};

const OLIVE: Species = Species {
    size: 1.7,
    seed: 3,
    levels: &[
        Level { len: 1.0, radius: 0.2, kids: (5, 6), first: 0.75, angle: (22.0, 40.0), up: 0.35, wander: 0.18, sides: 12 },
        Level { len: 1.9, radius: 0.1, kids: (5, 6), first: 0.25, angle: (28.0, 48.0), up: 0.2, wander: 0.25, sides: 8 },
        Level { len: 1.5, radius: 0.045, kids: (5, 6), first: 0.2, angle: (30.0, 55.0), up: 0.12, wander: 0.22, sides: 5 },
        Level { len: 1.7, radius: 0.018, kids: (6, 7), first: 0.12, angle: (30.0, 60.0), up: 0.05, wander: 0.2, sides: 3 },
        Level { len: 1.4, radius: 0.007, kids: (0, 0), first: 0.15, angle: (30.0, 60.0), up: 0.0, wander: 0.2, sides: 3 },
    ],
    leaves_from: 3,
    spacing: 0.02,
    leaf: Kind { len: 0.095, wide: 0.24, stations: 1, droop: 0.15, widest: 0.5 },
    gloss: (0.4, 0.3),
    veins: 0.1,
    greens: [Vec3::new(0.12, 0.17, 0.10), Vec3::new(0.16, 0.21, 0.13), Vec3::new(0.09, 0.14, 0.07)],
    bark: Vec3::new(0.1, 0.085, 0.07),
    pale: false,
    flare: 1.1,
    twist: 0.9,
    outward: 0.25,
};

const SHRUB: Species = Species {
    size: 1.25,
    seed: 4,
    levels: &[
        Level { len: 0.75, radius: 0.012, kids: (3, 4), first: 0.25, angle: (25.0, 45.0), up: 0.35, wander: 0.14, sides: 4 },
        Level { len: 0.5, radius: 0.0065, kids: (3, 4), first: 0.2, angle: (30.0, 55.0), up: 0.2, wander: 0.18, sides: 3 },
        Level { len: 0.32, radius: 0.0035, kids: (2, 3), first: 0.2, angle: (30.0, 60.0), up: 0.1, wander: 0.2, sides: 3 },
        Level { len: 0.2, radius: 0.002, kids: (0, 0), first: 0.2, angle: (30.0, 60.0), up: 0.0, wander: 0.2, sides: 3 },
    ],
    leaves_from: 1,
    spacing: 0.058,
    leaf: Kind { len: 0.06, wide: 0.55, stations: 2, droop: 0.22, widest: 0.4 },
    gloss: (0.35, 0.3),
    veins: 0.7,
    greens: [Vec3::new(0.022, 0.085, 0.02), Vec3::new(0.03, 0.105, 0.024), Vec3::new(0.045, 0.12, 0.03)],
    bark: Vec3::new(0.06, 0.045, 0.03),
    pale: false,
    flare: 0.0,
    twist: 0.0,
    outward: 0.0,
};

/// What pines are made of: needles, in bundles, and reddish bark. (They don't fork as the others do: see `pine`.)
const PINE: Species = Species {
    size: 1.0,
    seed: 5,
    levels: &[],
    leaves_from: 0,
    spacing: 0.016,
    leaf: Kind { len: 0.2, wide: 0.1, stations: 1, droop: 0.12, widest: 0.5 },
    gloss: (0.45, 0.15),
    veins: 0.0,
    greens: [Vec3::new(0.022, 0.062, 0.018), Vec3::new(0.035, 0.085, 0.022), Vec3::new(0.055, 0.105, 0.028)],
    bark: Vec3::new(0.095, 0.055, 0.035),
    pale: false,
    flare: 0.4,
    twist: 0.0,
    outward: 0.0,
};

const HEDGE: Species = Species { seed: 6, leaf: Kind { len: 0.045, wide: 0.62, stations: 1, droop: 0.15, widest: 0.45 }, gloss: (0.4, 0.25), veins: 0.5, greens: [Vec3::new(0.02, 0.07, 0.014), Vec3::new(0.028, 0.092, 0.018), Vec3::new(0.045, 0.12, 0.024)], bark: Vec3::new(0.05, 0.04, 0.028), ..PINE };

struct Pine {
    height: f32,
    radius: f32,
    /// how far up the lowest branches are
    from: f32,
    /// how many rings of branches, and how many in each
    rings: usize,
    each: usize,
    /// how long a branch is, by how far up the crown it is (0 to 1)
    long: fn(f32) -> f32,
    /// how steeply they rise, at the bottom and at the top
    rise: (f32, f32),
    /// how much its branches differ, and how long its needles are
    uneven: f32,
    needle: f32,
}

/// An old one: a tall bare trunk, and a loose crown.
const TALL_PINE: Pine = Pine { height: 13.2, radius: 0.21, from: 0.42, rings: 11, each: 3, long: |t| 0.6 + 2.5 * (std::f32::consts::PI * (0.22 + 0.74 * t)).sin().max(0.0), rise: (0.0, 1.0), uneven: 0.55, needle: 1.25 };
/// A young one, a cone down to the ground.
const YOUNG_PINE: Pine = Pine { height: 4.7, radius: 0.065, from: 0.05, rings: 16, each: 5, long: |t| 0.06 + 1.3 * (1.0 - t).powf(0.85), rise: (0.12, 1.3), uneven: 0.22, needle: 0.7 };

fn pine(of: &Pine, seed: u64) -> Shape {
    let mut g = Grower { sp: &PINE, b: Builder::default(), rng: Rng::new(seed * 7919), leaves: vec![], limbs: vec![] };
    // the trunk, not quite straight
    let bend = g.rng.unit() * of.height * 0.018;
    let trunk = |t: f32| Vec3::new(bend.x, bend.y, 0.0) * (t * 5.0).sin() + Vec3::Z * (t * of.height);
    let pts: Vec<Vec3> = (0..=14).map(|i| trunk((i as f32 / 14.0).powf(1.2))).collect();
    let radii: Vec<f32> = pts.iter().map(|p| of.radius * (1.0 - 0.93 * p.z / of.height) * (1.0 + PINE.flare * (-p.z / 0.35).exp())).collect();
    g.b.tube(&pts, &radii, 10, 0, ((std::f32::consts::TAU * of.radius / 0.5).round().max(1.0), 1.0 / 0.9), true);
    g.limbs.push((pts, radii));
    let mut golden = 0.0;
    for ring in 0..of.rings {
        for _ in 0..of.each {
            let t = ((ring as f32 + g.rng.range(0.0, 1.0)) / of.rings as f32).min(1.0);
            let up = of.from + (0.985 - of.from) * t;
            golden += 2.399963 + g.rng.range(-0.6, 0.6);
            let out = Vec3::new(golden.cos(), golden.sin(), 0.0);
            let len = (of.long)(t) * g.rng.range(1.0 - of.uneven, 1.0 + 0.4 * of.uneven);
            let rise = of.rise.0 + (of.rise.1 - of.rise.0) * t + g.rng.range(-0.3, 0.3) * of.uneven;
            limb(&mut g, trunk(up), (out + Vec3::Z * rise).normalize(), len, (0.012 * len + 0.004).min(of.radius * 0.5), 0, of.needle);
        }
    }
    let top = trunk(1.0);
    tuft(&mut g, top, Vec3::Z, of.needle, 46);
    g.finish()
}

/// A branch of a pine: it bends up to the light, forks into smaller ones along its outer part, and the last of them end in tufts.
fn limb(g: &mut Grower, from: Vec3, dir: Vec3, len: f32, thick: f32, depth: usize, needle: f32) {
    let wander = g.rng.unit() * 0.12;
    let at = |s: f32| from + dir * (len * s) + (Vec3::Z * 0.2 + wander) * (len * s * s);
    let way: Vec<Vec3> = (0..=3).map(|i| at(i as f32 / 3.0)).collect();
    g.b.tube(&way, &[1.0, 0.75, 0.5, 0.25].map(|v| v * thick), if depth == 0 { 5 } else { 3 }, u32::from(depth > 0), (1.0, 1.1), false);
    let end = (at(1.0) - at(0.9)).normalize_or(dir);
    if depth == 2 || len < 0.22 {
        tuft(g, at(1.0), end, needle, 30);
        tuft(g, at(0.55), end, needle, 14);
        return;
    }
    let forks = ((len * if depth == 0 { 3.4 } else { 5.0 }).ceil() as usize).clamp(3, 9);
    for k in 0..forks {
        let s = 0.3 + 0.66 * (k as f32 + g.rng.f()) / forks as f32;
        let side = end.cross(Vec3::Z).normalize_or(Vec3::X) * if k % 2 == 0 { 1.0 } else { -1.0 };
        let d = (end * 0.8 + side * g.rng.range(0.3, 1.0) + Vec3::Z * g.rng.range(-0.05, 0.75)).normalize();
        let long = len * g.rng.range(0.24, 0.42) * (1.25 - 0.5 * s);
        limb(g, at(s), d, long, thick * 0.45, depth + 1, needle);
    }
    tuft(g, at(1.0), end, needle, 34);
}

/// Needles all round the end of a twig, forward and out.
fn tuft(g: &mut Grower, at: Vec3, dir: Vec3, size: f32, count: usize) {
    for _ in 0..count {
        let along = (dir * 0.55 + g.rng.unit()).normalize_or(dir);
        let base = at - dir * (g.rng.f() * 0.12 * size);
        let (long, m) = (size * g.rng.range(0.75, 1.2), 2 + g.rng.below(LEAF_COLOURS as usize) as u32);
        let up = Vec3::Z + g.rng.unit() * 0.6;
        leaf::add(&mut g.b, &PINE.leaf, base, along, up, long, m);
        g.leaves.push((base + along * PINE.leaf.len * long * 0.5, m));
    }
}

/// A metre of clipped hedge, east to west: set end to end, they make one.
fn hedge() -> Shape {
    let mut g = Grower { sp: &HEDGE, b: Builder::default(), rng: Rng::new(71 * 7919), leaves: vec![], limbs: vec![] };
    let half = Vec3::new(0.5, 0.29, 0.58);
    let middle = Vec3::Z * half.z;
    // (dark inside, so that one doesn't see through it)
    let c = |x: f32, y: f32, z: f32| middle + Vec3::new(x * (half.x - 0.05), y * (half.y - 0.07), z * (half.z - 0.07) - 0.07);
    for ([p, q, r, s], n) in [
        ([c(-1.0, -1.0, -1.0), c(1.0, -1.0, -1.0), c(1.0, -1.0, 1.0), c(-1.0, -1.0, 1.0)], -Vec3::Y),
        ([c(1.0, 1.0, -1.0), c(-1.0, 1.0, -1.0), c(-1.0, 1.0, 1.0), c(1.0, 1.0, 1.0)], Vec3::Y),
        ([c(-1.0, -1.0, 1.0), c(1.0, -1.0, 1.0), c(1.0, 1.0, 1.0), c(-1.0, 1.0, 1.0)], Vec3::Z),
        ([c(-1.0, 1.0, -1.0), c(-1.0, -1.0, -1.0), c(-1.0, -1.0, 1.0), c(-1.0, 1.0, 1.0)], -Vec3::X),
        ([c(1.0, -1.0, -1.0), c(1.0, 1.0, -1.0), c(1.0, 1.0, 1.0), c(1.0, -1.0, 1.0)], Vec3::X),
    ] {
        g.b.quad([p, q, r, s], [n; 4], [glam::Vec2::splat(0.3); 4], 2);
    }
    for (n, u, v, count) in [(-Vec3::Y, Vec3::X, Vec3::Z, 3600), (Vec3::Y, Vec3::X, Vec3::Z, 3600), (Vec3::Z, Vec3::X, Vec3::Y, 2000), (-Vec3::X, Vec3::Y, Vec3::Z, 1900), (Vec3::X, Vec3::Y, Vec3::Z, 1900)] {
        for _ in 0..count {
            let deep = g.rng.f() * g.rng.f() * 0.08;
            let p = middle + (n + u * g.rng.range(-1.0, 1.0) + v * g.rng.range(-1.0, 1.0)) * half - n * deep;
            let along = (g.rng.unit() + n * 0.35 + Vec3::Z * 0.3).normalize_or(Vec3::Z);
            let (size, m) = (g.rng.range(0.7, 1.25), 2 + g.rng.below(LEAF_COLOURS as usize) as u32);
            let up = n + g.rng.unit() * 0.7;
            leaf::add(&mut g.b, &HEDGE.leaf, p, along, up, size, m);
            g.leaves.push((p, m));
        }
    }
    let mut s = g.finish();
    // (in the sketch it's a plain block, as it's clipped)
    let green = seen_colour(&s.mats[2 + LEAF_COLOURS as usize / 2], &s.pictures);
    let p = |x: f32, y: f32, z: f32| Vec3::new(x * half.x, y * half.y, (z + 1.0) * half.z);
    let sides = [[(-1.0, -1.0), (1.0, -1.0)], [(1.0, -1.0), (1.0, 1.0)], [(1.0, 1.0), (-1.0, 1.0)], [(-1.0, 1.0), (-1.0, -1.0)]];
    s.rough = sides.iter().flat_map(|[a, b]| {
        let q = [p(a.0, a.1, -1.0), p(b.0, b.1, -1.0), p(b.0, b.1, 1.0), p(a.0, a.1, 1.0)];
        [([q[0], q[1], q[2]], green), ([q[0], q[2], q[3]], green)]
    }).chain([([p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0)], green * 1.25), ([p(-1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], green * 1.25)]).collect();
    s
}

struct Grower<'a> {
    sp: &'a Species,
    b: Builder,
    rng: Rng,
    /// where the leaves are, and which of their colours
    leaves: Vec<(Vec3, u32)>,
    /// the trunk and big limbs, for the stand-in: where each goes, and how thick it is there
    limbs: Vec<(Vec<Vec3>, Vec<f32>)>,
}

const LEAF_COLOURS: u32 = 6;

fn grow(sp: &'static Species, seed: u64) -> Shape {
    let mut g = Grower { sp, b: Builder::default(), rng: Rng::new(seed * 7919 + sp.seed), leaves: vec![], limbs: vec![] };
    if sp.levels[0].radius < 0.02 {
        // a shrub: many stems from one root
        for i in 0..18 {
            let a = i as f32 * 2.399963 + g.rng.range(-0.3, 0.3);
            let tilt = g.rng.range(0.12, 0.65);
            let dir = Vec3::new(a.cos() * tilt.sin(), a.sin() * tilt.sin(), tilt.cos());
            let at = Vec3::new(a.cos(), a.sin(), 0.0) * g.rng.range(0.0, 0.1);
            g.branch(at, dir, 0, 1.0, 1.0);
        }
    } else {
        g.branch(Vec3::ZERO, Vec3::Z, 0, 1.0, 1.0);
    }
    g.finish()
}

fn rotate_about(v: Vec3, axis: Vec3, by: f32) -> Vec3 {
    Quat::from_axis_angle(axis, by) * v
}

impl Grower<'_> {
    /// One branch from `at` going `dir`, then its children. `scale`: how big against the level's own; `thickest`: no thicker
    /// than the branch it grows from.
    fn branch(&mut self, at: Vec3, dir: Vec3, depth: usize, scale: f32, thickest: f32) {
        let lv = &self.sp.levels[depth];
        let len = lv.len * if depth < 3 { self.sp.size } else { 1.0 } * scale * self.rng.range(0.82, 1.15);
        let r0 = (lv.radius * scale.sqrt()).min(thickest);
        let n = if depth >= 4 { 2 } else { ((len / (0.45 + 0.9 * lv.radius.sqrt())).ceil() as usize).clamp(3, 12) };
        let mut pts = vec![at];
        let mut d = dir;
        let mut axis_twist = self.rng.range(0.0, std::f32::consts::TAU);
        for i in 0..n {
            let mut w = self.rng.unit() * lv.wander;
            if self.sp.twist > 0.0 && depth == 0 {
                axis_twist += 0.55 * self.sp.twist;
                w += Vec3::new(axis_twist.cos(), axis_twist.sin(), 0.0) * 0.3 * self.sp.twist;
            }
            d = (d + w + Vec3::Z * lv.up * 0.5).normalize();
            // (a trunk's rings are closer at its foot, where it flares)
            let at = |i: usize| if depth == 0 { (i as f32 / n as f32).powf(1.4) } else { i as f32 / n as f32 };
            let next = pts[i] + d * len * (at(i + 1) - at(i));
            pts.push(next.max(Vec3::new(f32::MIN, f32::MIN, 0.0)));
        }
        let taper = |t: f32| 1.0 - 0.62 * t;
        let flare = |p: Vec3| if depth == 0 { 1.0 + self.sp.flare * (-p.z / 0.35).exp() } else { 1.0 };
        let radii: Vec<f32> = (0..=n).map(|i| r0 * taper(i as f32 / n as f32) * flare(pts[i])).collect();
        let (bark, twig) = (0u32, 1u32);
        let across = ((std::f32::consts::TAU * r0 / 0.5).round()).max(1.0);
        self.b.tube(&pts, &radii, lv.sides, if depth <= 1 { bark } else { twig }, (across, 1.0 / 0.9), depth < 4);
        // (of a shrub only its stems)
        if depth == 0 || depth == 1 && self.sp.levels[0].radius >= 0.02 {
            self.limbs.push((pts.clone(), radii.clone()));
        }
        let mut golden = self.rng.range(0.0, std::f32::consts::TAU);
        // children
        let kids = if lv.kids.1 > 0 { lv.kids.0 + self.rng.below(lv.kids.1 - lv.kids.0 + 1) } else { 0 };
        let next = depth + 1;
        if next < self.sp.levels.len() {
            for k in 0..kids {
                let t = if depth == 0 && k < 4 { 1.0 } else { lv.first + (1.0 - lv.first) * (k as f32 + self.rng.f()) / kids as f32 };
                let (i, f) = ((t * n as f32).floor().min(n as f32 - 1.0) as usize, (t * n as f32).fract());
                let (p, q) = (pts[i].lerp(pts[i + 1], f), (pts[i + 1] - pts[i]).normalize());
                let e1 = q.cross(if q.z.abs() < 0.9 { Vec3::Z } else { Vec3::X }).normalize();
                golden += 2.399963 + self.rng.range(-0.4, 0.4);
                let spread = self.rng.range(self.sp.levels[next].angle.0, self.sp.levels[next].angle.1).to_radians();
                let out = rotate_about(e1, q, golden);
                let mut cd = (q * spread.cos() + out * spread.sin()).normalize();
                if depth == 0 && t >= 1.0 {
                    cd = (cd + out * self.sp.outward).normalize();
                }
                let shrink = (1.0 - 0.45 * t).max(0.35);
                self.branch(p, cd, next, scale * shrink, radii[i] * 0.8);
            }
        }
        // the leading shoot goes on, and leaves are along the last levels
        if depth >= self.sp.leaves_from {
            self.leaves_along(&pts, d);
        }
    }

    fn leaves_along(&mut self, pts: &[Vec3], end: Vec3) {
        let sp = self.sp;
        let mut owed = self.rng.range(0.0, sp.spacing);
        let mut phase = self.rng.range(0.0, 6.28);
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = a.distance(b);
            let dir = (b - a) / len.max(1e-6);
            let mut s = owed;
            while s < len {
                let p = a + dir * s;
                phase += 2.399963;
                self.one_leaf(p, dir, phase);
                s += sp.spacing * self.rng.range(0.7, 1.3);
            }
            owed = s - len;
        }
        // one at the tip, straight on
        let tip = *pts.last().unwrap();
        self.one_leaf(tip, end, phase + 1.0);
    }

    fn one_leaf(&mut self, p: Vec3, dir: Vec3, phase: f32) {
        let sp = self.sp;
        let e1 = dir.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
        let out = rotate_about(e1, dir, phase);
        let along = (out * 0.8 + dir * 0.45 + Vec3::Z * self.rng.range(-0.1, 0.25)).normalize();
        let up = (Vec3::Z * 1.0 + self.rng.unit() * 0.55 + out * 0.15).normalize();
        let size = self.rng.range(0.7, 1.3);
        let m = 2 + self.rng.below(LEAF_COLOURS as usize) as u32;
        leaf::add(&mut self.b, &sp.leaf, p, along, up, size, m);
        self.leaves.push((p + along * sp.leaf.len * 0.5, m));
    }

    fn finish(mut self) -> Shape {
        let sp = self.sp;
        let mut pictures: Vec<Picture> = vec![if sp.pale { textures::birch() } else { textures::bark() }, textures::leaf(sp.veins)];
        let avg = |p: &Picture| p.px.iter().map(|c| c.x).sum::<f32>() / p.px.len() as f32;
        let (bark_avg, leaf_avg) = (avg(&pictures[0]), avg(&pictures[1]));
        let bumps = crate::materials::bumps(&pictures[0], [0.5, 0.9], 0.012);
        pictures.push(bumps);
        let mut mats = vec![
            Mat { color: sp.bark / bark_avg, rough: 0.9, picture: Some(0), normal_map: Some(2), ..Default::default() },
            Mat { color: sp.bark * 1.1, rough: 0.9, ..Default::default() },
        ];
        let mut rng = Rng::new(sp.seed + 99);
        for i in 0..LEAF_COLOURS {
            let t = i as f32 / (LEAF_COLOURS - 1) as f32 * 2.0;
            let base = if t < 1.0 { sp.greens[0].lerp(sp.greens[1], t) } else { sp.greens[1].lerp(sp.greens[2], t - 1.0) };
            let jitter = Vec3::new(rng.range(0.9, 1.1), rng.range(0.95, 1.05), rng.range(0.85, 1.15));
            mats.push(Mat { color: base * jitter / leaf_avg, rough: sp.gloss.0, through: sp.gloss.1, sheen: 0.08, picture: Some(1), ..Default::default() });
        }
        // the stand-in: trunk and big limbs, and the crown as a few soft lumps
        let mut rough = vec![];
        // (a shrub's are thin, and a few of them will do)
        let most = if sp.levels.first().is_some_and(|l| l.radius < 0.02) { 6 } else { 14 };
        for (i, (pts, radii)) in self.limbs.iter().enumerate().take(most) {
            let (sides, parts) = if i == 0 { (6, 5) } else { (3, 2) };
            stick(&mut rough, pts, radii, sp.bark, sides, parts);
        }
        let seen: Vec<Vec3> = mats.iter().map(|m| seen_colour(m, &pictures)).collect();
        if sp.seed == PINE.seed {
            cones(&mut rough, &self.limbs[0].0, &self.leaves, &seen);
        } else {
            crown(&mut rough, &self.leaves, &seen);
        }
        // (a flared trunk's rings are tipped, and the lowest dips into the ground)
        for p in self.b.tris.iter_mut().flatten() {
            p.z = p.z.max(0.0);
        }
        self.b.into_shape(mats, pictures, rough)
    }
}

/// The crown as ellipsoids: leaves are gathered into cells of a grid, each cell drawn as a lump the size of its leaves. The
/// cells are made bigger until there's room for all of them, so that no part of the crown is left out.
fn crown(into: &mut Vec<([Vec3; 3], Vec3)>, leaves: &[(Vec3, u32)], seen: &[Vec3]) {
    if leaves.is_empty() {
        return;
    }
    let (lo, hi) = leaves.iter().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), l| (lo.min(l.0), hi.max(l.0)));
    let mut cell = ((hi - lo).max_element() / 4.0).max(0.2);
    // (a lump of 4 rings is 48 triangles)
    let room = MOST_ROUGH.saturating_sub(into.len()) / 48;
    let lumps = loop {
        let mut cells: std::collections::BTreeMap<[i32; 3], (Vec3, Vec3, f32, Vec3)> = Default::default();
        for (p, m) in leaves {
            let c = cells.entry(((*p - lo) / cell).floor().to_array().map(|v| v as i32)).or_default();
            *c = (c.0 + *p, c.1 + *p * *p, c.2 + 1.0, c.3 + seen[*m as usize]);
        }
        // (a few leaves at the edge of a cell aren't a lump)
        let few = leaves.len() as f32 / cells.len() as f32 * 0.12;
        cells.retain(|_, c| c.2 >= few);
        if cells.len() <= room || cell > (hi - lo).max_element() * 2.0 {
            break cells;
        }
        cell *= 1.1;
    };
    for (sum, squares, n, colour) in lumps.into_values().take(room) {
        let mean = sum / n;
        let sd = (squares / n - mean * mean).max(Vec3::ZERO).map(f32::sqrt);
        blob(into, mean, (sd * 2.0).max(Vec3::splat(cell * 0.3)), colour / n, 4);
    }
}

/// A pine's crown: cones one on another, each as wide as the branches are there.
fn cones(into: &mut Vec<([Vec3; 3], Vec3)>, trunk: &[Vec3], leaves: &[(Vec3, u32)], seen: &[Vec3]) {
    const CONES: usize = 5;
    const SIDES: usize = 9;
    let (lo, hi) = leaves.iter().fold((f32::MAX, f32::MIN), |(lo, hi), l| (lo.min(l.0.z), hi.max(l.0.z)));
    let high = (hi - lo) / CONES as f32;
    let middle = |z: f32| trunk.iter().min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs())).map_or(Vec3::ZERO, |p| p.with_z(z));
    for k in 0..CONES {
        let foot = lo + high * k as f32;
        let mut here: Vec<f32> = vec![];
        let mut colour = Vec3::ZERO;
        for (p, m) in leaves.iter().filter(|l| l.0.z >= foot && l.0.z <= foot + high) {
            here.push((*p - middle(p.z)).truncate().length());
            colour += seen[*m as usize];
        }
        if here.is_empty() {
            continue;
        }
        colour /= here.len() as f32;
        here.sort_by(f32::total_cmp);
        let wide = here[here.len() * 9 / 10];
        // (each goes up into the one above it)
        let (base, tip) = (middle(foot), middle((foot + high * 1.7).min(hi)));
        let edge = |j: usize| {
            let a = (j % SIDES) as f32 / SIDES as f32 * std::f32::consts::TAU + k as f32 * 0.35;
            base + Vec3::new(a.cos(), a.sin(), 0.0) * wide
        };
        for j in 0..SIDES {
            into.push(([edge(j), edge(j + 1), tip], colour));
            into.push(([edge(j + 1), edge(j), base], colour * 0.7));
        }
    }
}
