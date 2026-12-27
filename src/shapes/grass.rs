//! A square metre of grass that tiles: blades are scattered round a torus (what leaves one edge comes back at the other), so
//! copies set side by side, each turned by any quarter turn, show no seam and no rows.

use super::leaf;
use super::mesh::{blob, Builder};
use super::rng::Rng;
use super::{textures, Shape};
use crate::trace::Mat;
use glam::{Vec2, Vec3};

/// How many densities each kind comes in: a whole lawn is of one of them. (Tiles of two side by side show as squares.)
pub const DENSITIES: u32 = 10;

/// How many different tiles there are: four kinds, each in all the densities. `which` is `kind + 4 * density`, and wraps.
pub const GRASS_TILES: u32 = 4 * DENSITIES;

/// The colour of the earth under grass, linear: a plain ground that is this dark between the blades looks like lawn.
pub const EARTH_UNDER_GRASS: Vec3 = Vec3::new(0.028, 0.04, 0.014);

/// How much of the full number of blades each density has: all of them at 0, a tenth at the last.
pub fn density(level: u32) -> f32 {
    1.0 - (level % DENSITIES) as f32 / DENSITIES as f32
}

/// Which density is as thick as this, from 0 (hardly any) to 1.
pub fn thinned(thick: f32) -> u32 {
    let much = 0.1 + 0.9 * thick.clamp(0.0, 1.0).powf(1.4);
    (((1.0 - much) * DENSITIES as f32).round() as u32).min(DENSITIES - 1)
}

struct Kind {
    blades: usize,
    /// metres: shortest and longest
    height: (f32, f32),
    width: (f32, f32),
    /// how much blades lean over
    lean: f32,
    clover: bool,
}

const KINDS: [Kind; 4] = [
    Kind { blades: 3000, height: (0.035, 0.065), width: (0.006, 0.009), lean: 0.45, clover: false },
    Kind { blades: 2400, height: (0.07, 0.12), width: (0.006, 0.009), lean: 0.6, clover: false },
    Kind { blades: 1800, height: (0.2, 0.4), width: (0.007, 0.011), lean: 0.9, clover: false },
    Kind { blades: 2700, height: (0.04, 0.075), width: (0.006, 0.009), lean: 0.45, clover: true },
];

/// Points spread evenly (no two nearer than `gap`) over the unit square, wrapping round at its edges.
fn scatter(rng: &mut Rng, count: usize, gap: f32) -> Vec<Vec2> {
    let cells = (1.0 / gap).floor().max(1.0) as i32;
    let mut grid: Vec<Vec<Vec2>> = vec![vec![]; (cells * cells) as usize];
    let mut out = vec![];
    for _ in 0..count * 40 {
        if out.len() >= count {
            break;
        }
        let p = Vec2::new(rng.f(), rng.f());
        let (cx, cy) = ((p.x * cells as f32) as i32, (p.y * cells as f32) as i32);
        let near = (-1..=1).any(|dy| (-1..=1).any(|dx| {
            grid[((cy + dy).rem_euclid(cells) * cells + (cx + dx).rem_euclid(cells)) as usize].iter().any(|q| {
                let d = (p - *q).abs();
                let d = Vec2::new(d.x.min(1.0 - d.x), d.y.min(1.0 - d.y));
                d.length_squared() < gap * gap
            })
        }));
        if !near {
            grid[(cy * cells + cx) as usize].push(p);
            out.push(p);
        }
    }
    out
}

/// A 1 m x 1 m patch centred on the origin. `which` = kind (0 short lawn, 1 longer lawn, 2 meadow, 3 lawn with clover) + 4 x
/// density (0 full, and a tenth less for each after it), and wraps round past `GRASS_TILES`.
pub fn grass_tile(which: u32) -> Shape {
    grass_part(which, None)
}

/// How many parts a tile is cut in, each way, to end where a surface does.
pub const TILE_PARTS: u32 = 4;

/// Does what grows here belong to this part of the tile? (Of all of them together, each blade is in one.)
fn within(part: Option<u32>, base: Vec3) -> bool {
    let k = |v: f32| (((v + 0.5) * TILE_PARTS as f32) as u32).min(TILE_PARTS - 1);
    part.is_none_or(|p| p == k(base.x) + TILE_PARTS * k(base.y))
}

/// The same, or only what grows in one part of it, where it is in the whole.
pub fn grass_part(which: u32, part: Option<u32>) -> Shape {
    let which = which % GRASS_TILES;
    let (kind, level) = (&KINDS[(which % 4) as usize], which / 4);
    let mut rng = Rng::new(0x6A55 + which as u64);
    let blades = (kind.blades as f32 * density(level)) as usize;
    let mut b = Builder::default();
    let spots = scatter(&mut rng, blades, 0.62 / (blades as f32).sqrt());
    for (i, s) in spots.iter().enumerate() {
        // (the tile is centred: the unit square runs -0.5 to 0.5)
        let base = Vec3::new(s.x - 0.5, s.y - 0.5, 0.0);
        let before = b.len();
        let h = rng.range(kind.height.0, kind.height.1);
        let w = rng.range(kind.width.0, kind.width.1);
        let a = rng.range(0.0, std::f32::consts::TAU);
        let out = Vec3::new(a.cos(), a.sin(), 0.0);
        let lean = rng.f() * kind.lean;
        // the blade rises, then bends over to lean the way it was going
        let at = |t: f32| base + out * (h * lean * t * t * 0.8) + Vec3::Z * (h * (t - 0.25 * lean * t * t));
        let ts = [0.0, 0.34, 0.68];
        let side = out.cross(Vec3::Z).normalize();
        let width = |t: f32| w * (1.0 - 0.45 * t);
        let tip = at(1.0);
        let facing = |t: f32| (at((t + 0.05).min(1.0)) - at((t - 0.05).max(0.0))).cross(side).normalize_or(out);
        let m = 1 + (i * 7 + rng.below(3)) as u32 % 5;
        let nrm = |n: Vec3, s: f32| (n + side * s * 0.45).normalize();
        let corner = |t: f32, s: f32| at(t) + side * (width(t) * s);
        for k in 0..2 {
            let (t0, t1) = (ts[k], ts[k + 1]);
            b.quad(
                [corner(t0, -1.0), corner(t1, -1.0), corner(t1, 1.0), corner(t0, 1.0)],
                [nrm(facing(t0), -1.0), nrm(facing(t1), -1.0), nrm(facing(t1), 1.0), nrm(facing(t0), 1.0)],
                [Vec2::new(0.5, t0), Vec2::new(0.5, t1), Vec2::new(0.5, t1), Vec2::new(0.5, t0)],
                m,
            );
        }
        let t = ts[2];
        b.tri([corner(t, -1.0), tip, corner(t, 1.0)], [nrm(facing(t), -1.0), facing(1.0), nrm(facing(t), 1.0)], [Vec2::new(0.5, t), Vec2::new(0.5, 1.0), Vec2::new(0.5, t)], m);
        if !within(part, base) {
            b.cut(before);
        }
    }
    if kind.clover {
        for _ in 0..(90.0 * density(level)) as usize {
            let p = Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.range(0.012, 0.03));
            let r = rng.range(0.012, 0.02);
            let before = b.len();
            let spin = rng.range(0.0, std::f32::consts::TAU);
            for k in 0..3 {
                let a = spin + k as f32 * std::f32::consts::TAU / 3.0;
                let (c, e) = (Vec3::new(a.cos(), a.sin(), 0.0), Vec3::new(-a.sin(), a.cos(), 0.0));
                let lift = Vec3::Z * 0.004;
                b.flat([p, p + c * r * 0.5 + e * r * 0.7 + lift, p + c * r * 1.6 + lift * 2.0], 6);
                b.flat([p, p + c * r * 1.6 + lift * 2.0, p + c * r * 0.5 - e * r * 0.7 + lift], 6);
            }
            if !within(part, p) {
                b.cut(before);
            }
        }
    }
    let blade = textures::blade();
    let green = |r, g, bl| Mat { color: Vec3::new(r, g, bl) / 0.7, rough: 0.55, through: 0.4, picture: Some(0), ..Default::default() };
    let mats = vec![
        Mat::default(),
        green(0.05, 0.13, 0.02),
        green(0.065, 0.15, 0.025),
        green(0.04, 0.11, 0.025),
        green(0.09, 0.16, 0.03),
        green(0.14, 0.17, 0.04),
        Mat { color: Vec3::new(0.05, 0.14, 0.04), rough: 0.5, through: 0.3, ..Default::default() },
    ];
    // the stand-in: a low slab the colour of the grass
    let mut rough = vec![];
    let top = (kind.height.0 + kind.height.1) * 0.5 * 0.7;
    let c = Vec3::new(0.05, 0.12, 0.03);
    let q = |x: f32, y: f32| Vec3::new(x, y, top);
    rough.push(([q(-0.5, -0.5), q(0.5, -0.5), q(0.5, 0.5)], c));
    rough.push(([q(-0.5, -0.5), q(0.5, 0.5), q(-0.5, 0.5)], c));
    let _ = blob;
    b.into_shape(mats, vec![blade], rough)
}

/// How many leaves of low plants, and of fallen ones, are on a square metre at its thickest.
const LOW_PLANTS: usize = 420;
const FALLEN: usize = 1100;

fn leafy(b: Builder, colours: &[Vec3], rough: f32, through: f32) -> Shape {
    let picture = textures::leaf(0.6);
    let bright = picture.px.iter().map(|c| c.x).sum::<f32>() / picture.px.len() as f32;
    let mats = colours.iter().map(|c| Mat { color: *c / bright, rough, through, picture: Some(0), ..Default::default() }).collect();
    let q = |x: f32, y: f32| Vec3::new(x, y, 0.03);
    let slab = vec![([q(-0.5, -0.5), q(0.5, -0.5), q(0.5, 0.5)], colours[0]), ([q(-0.5, -0.5), q(0.5, 0.5), q(-0.5, 0.5)], colours[0])];
    b.into_shape(mats, vec![picture], slab)
}

/// A metre of low, leafy plants that cover the ground, or a part of it. `level`: how thick, as grass has it.
pub fn groundcover_part(level: u32, part: Option<u32>) -> Shape {
    let mut rng = Rng::new(0x9C0 + u64::from(level));
    let kind = leaf::Kind { len: 0.05, wide: 0.72, stations: 1, droop: 0.25, widest: 0.42 };
    let mut b = Builder::default();
    let n = (LOW_PLANTS as f32 * density(level)) as usize;
    for s in scatter(&mut rng, n, 0.62 / (n as f32).sqrt()) {
        let base = Vec3::new(s.x - 0.5, s.y - 0.5, 0.0);
        let (before, spin, high) = (b.len(), rng.range(0.0, std::f32::consts::TAU), rng.range(0.03, 0.11));
        for k in 0..7 {
            // (round its stem, the lower ones further out)
            let (a, up) = (spin + k as f32 * 2.399963, k as f32 / 7.0);
            let out = Vec3::new(a.cos(), a.sin(), 0.0);
            let at = base + out * 0.02 * (1.0 - up) + Vec3::Z * (high * (0.35 + 0.65 * up));
            let (size, m) = (rng.range(0.7, 1.25), rng.below(4) as u32);
            leaf::add(&mut b, &kind, at, out + Vec3::Z * rng.range(-0.1, 0.4), Vec3::Z + rng.unit() * 0.3, size, m);
        }
        if !within(part, base) {
            b.cut(before);
        }
    }
    leafy(b, &[Vec3::new(0.038, 0.10, 0.016), Vec3::new(0.05, 0.125, 0.02), Vec3::new(0.07, 0.14, 0.024), Vec3::new(0.03, 0.085, 0.016)], 0.45, 0.3)
}

/// A metre of fallen leaves, as under trees, or a part of it.
pub fn litter_part(level: u32, part: Option<u32>) -> Shape {
    let mut rng = Rng::new(0xFA11 + u64::from(level));
    let kind = leaf::Kind { len: 0.075, wide: 0.6, stations: 1, droop: -0.25, widest: 0.45 };
    let mut b = Builder::default();
    for _ in 0..(FALLEN as f32 * density(level)) as usize {
        let base = Vec3::new(rng.f() - 0.5, rng.f() - 0.5, rng.range(0.004, 0.035));
        let (before, a) = (b.len(), rng.range(0.0, std::f32::consts::TAU));
        let along = Vec3::new(a.cos(), a.sin(), rng.range(-0.05, 0.25));
        let (size, m) = (rng.range(0.6, 1.3), rng.below(5) as u32);
        leaf::add(&mut b, &kind, base, along, Vec3::Z + rng.unit() * 0.45, size, m);
        if !within(part, base) {
            b.cut(before);
        }
    }
    leafy(b, &[Vec3::new(0.13, 0.075, 0.035), Vec3::new(0.19, 0.105, 0.04), Vec3::new(0.09, 0.055, 0.03), Vec3::new(0.22, 0.14, 0.055), Vec3::new(0.10, 0.09, 0.035)], 0.8, 0.12)
}
