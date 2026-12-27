//! Hills and mountains, made in code (#87), or from a person's own height map: a sheet of ground over a square, and a picture
//! of it from above, with rock where it's steep.

use super::textures::noise;
use super::mesh::Builder;
use super::Shape;
use crate::trace::{Mat, Picture};
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

/// How many squares it has each way.
const ACROSS: usize = 176;
/// How many pixels its picture has each way.
const WIDE: usize = 768;
/// Facing up less than this, it's rock.
pub const ROCKY: f32 = 0.79;

/// Heights over a square, 0 to 1: rows from south to north.
pub struct Heights {
    pub w: usize,
    pub h: usize,
    pub at: Vec<f32>,
}

impl Heights {
    /// Between the four nearest, for 0 to 1 each way.
    fn look(&self, u: f32, v: f32) -> f32 {
        let (x, y) = (u.clamp(0.0, 1.0) * (self.w - 1) as f32, v.clamp(0.0, 1.0) * (self.h - 1) as f32);
        let (i, j) = (x as usize, y as usize);
        let of = |i: usize, j: usize| self.at[j.min(self.h - 1) * self.w + i.min(self.w - 1)];
        let (a, b) = (x - i as f32, y - j as f32);
        (of(i, j) * (1.0 - a) + of(i + 1, j) * a) * (1.0 - b) + (of(i, j + 1) * (1.0 - a) + of(i + 1, j + 1) * a) * b
    }
}

/// What it's the shape of.
pub enum Form<'a> {
    Hill,
    Ridge,
    Mountain,
    Volcano,
    Crater,
    Map(&'a Heights),
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Noise 0 to 1, of several sizes: lumps, `n` of them across.
fn lumps(p: Vec2, n: f32, seed: u32) -> f32 {
    let q = (p + 1.0) * 0.5 * n;
    (0..5).map(|o| { let k = (1 << o) as f32; noise(q.x * k, q.y * k, (4096, 4096), seed + o) / k }).sum::<f32>() / 1.9375
}

/// Noise 0 to 1 with sharp crests, and valleys that run down from them: what's high is rougher than what's low.
fn crests(p: Vec2, n: f32, seed: u32) -> f32 {
    let bent = p + (Vec2::new(lumps(p, 3.0, seed + 40), lumps(p, 3.0, seed + 60)) - 0.5) * 0.35;
    let q = (bent + 2.0) * 0.5 * n;
    let (mut sum, mut all, mut high) = (0.0, 0.0, 1.0);
    for o in 0..6 {
        let k = (1 << o) as f32;
        let r = 1.0 - (2.0 * noise(q.x * k, q.y * k, (4096, 4096), seed + o) - 1.0).abs();
        sum += r * r * high / k;
        all += 1.0 / k;
        high = (r * r * 1.4).min(1.0);
    }
    sum / all
}

/// How high it is at a place, -1 to 1 each way, before it's stretched to its height.
fn height(form: &Form, p: Vec2, seed: u32) -> f32 {
    let r = p.length();
    match form {
        Form::Hill => {
            let r = r * (0.86 + 0.28 * lumps(p, 2.0, seed));
            (1.0 - smooth(0.0, 1.0, r)) * (0.9 + 0.2 * lumps(p, 5.0, seed + 10))
        }
        Form::Ridge => {
            // (its crest winds a little, and goes up and down)
            let off = p.y + (lumps(Vec2::new(p.x, 0.0), 3.0, seed) - 0.5) * 0.5;
            let side = (1.0 - off.abs() / 0.62).max(0.0);
            let ends = 1.0 - smooth(0.45, 1.0, p.x.abs());
            side.powf(1.15) * ends * (0.55 + 0.75 * crests(p, 4.0, seed + 20))
        }
        Form::Mountain => (1.0 - r).max(0.0).powf(1.15) * (0.4 + 1.1 * crests(p, 2.6, seed)) + 0.12 * (1.0 - smooth(0.2, 1.0, r)) * crests(p, 6.0, seed + 9),
        Form::Volcano => {
            let cone = ((-3.1 * r).exp() - (-3.1_f32).exp()).max(0.0);
            let turn = p.y.atan2(p.x) / TAU + 0.5;
            // (gullies run down its sides, and the top has fallen in)
            let gully = noise(turn * 23.0, r * 2.0, (23, 4096), seed) * 0.6 + noise(turn * 47.0, r * 4.0, (47, 4096), seed + 1) * 0.4;
            let top = 0.13 * (0.9 + 0.2 * lumps(p, 6.0, seed + 5));
            let rim = (-3.1 * top).exp() - (-3.1_f32).exp();
            if r < top { rim * (0.72 + 0.28 * (r / top).powi(2)) } else { cone * (1.0 - 0.16 * gully * smooth(top, top + 0.15, r)) }
        }
        Form::Crater => {
            let r = r * (0.93 + 0.14 * lumps(p, 3.0, seed));
            let rim = if r < 0.55 { smooth(0.12, 0.55, r).powf(1.4) } else { (1.0 - smooth(0.55, 1.0, r)).powf(1.6) };
            (rim * (0.8 + 0.4 * lumps(p, 6.0, seed + 3))).max(0.02 * (1.0 - smooth(0.6, 1.0, r)))
        }
        Form::Map(h) => h.look((p.x + 1.0) * 0.5, (p.y + 1.0) * 0.5),
    }
}

/// Ground of this shape: `wide` metres each way and `tall` high, standing on z = 0 with its middle at the origin. `soft`: how
/// gently its edge comes down to the ground, 0 to 1. `earth`: what isn't rock is bare earth, and not grass.
pub fn land(form: &Form, wide: f32, tall: f32, soft: f32, seed: u32, earth: bool) -> Shape {
    let seed = seed.wrapping_mul(977) % 1_000_000;
    let n = ACROSS + 1;
    let own = matches!(form, Form::Map(_));
    let place = |i: usize| i as f32 / ACROSS as f32 * 2.0 - 1.0;
    let mut at = vec![0.0; n * n];
    crate::denoise::each(at.chunks_mut(n).collect(), |j, row| {
        for (i, h) in row.iter_mut().enumerate() {
            let p = Vec2::new(place(i), place(j));
            // (a map is square, and what's made here is round)
            let out = if own { p.abs().max_element() } else { p.length() };
            *h = height(form, p, seed).max(0.0) * (1.0 - smooth(1.0 - 0.04 - 0.9 * soft, 1.0, out));
        }
    });
    let top = at.iter().copied().fold(0.0, f32::max);
    // (a map says itself how high its highest place is)
    let by = if own { 1.0 } else { 1.0 / top.max(1e-6) };
    at.iter_mut().for_each(|h| *h *= by);
    let whole = Heights { w: n, h: n, at };

    let step = wide / ACROSS as f32;
    let h = |i: usize, j: usize| whole.at[j.min(ACROSS) * n + i.min(ACROSS)] * tall;
    let point = |i: usize, j: usize| Vec3::new((i as f32 / ACROSS as f32 - 0.5) * wide, (j as f32 / ACROSS as f32 - 0.5) * wide, h(i, j));
    let faces = |i: usize, j: usize| {
        let (a, b) = (i.saturating_sub(1), j.saturating_sub(1));
        let (c, d) = ((i + 1).min(ACROSS), (j + 1).min(ACROSS));
        Vec3::new((h(a, j) - h(c, j)) / ((c - a) as f32 * step), (h(i, b) - h(i, d)) / ((d - b) as f32 * step), 1.0).normalize()
    };
    let uv = |i: usize, j: usize| Vec2::new(i as f32, j as f32) / ACROSS as f32;
    let mut b = Builder::default();
    for j in 0..ACROSS {
        for i in 0..ACROSS {
            let all = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            // (nothing where it's flat on the ground)
            if all.iter().any(|(i, j)| h(*i, *j) > 1e-4) {
                b.quad(all.map(|(i, j)| point(i, j)), all.map(|(i, j)| faces(i, j)), all.map(|(i, j)| uv(i, j)), 0);
            }
        }
    }

    // its colours, from above
    let slope = |u: f32, v: f32| {
        let e = 0.6 / ACROSS as f32;
        let d = |a: f32, b: f32| (a - b) * tall / (2.0 * e * wide);
        Vec3::new(d(whole.look(u - e, v), whole.look(u + e, v)), d(whole.look(u, v - e), whole.look(u, v + e)), 1.0).normalize().z
    };
    let gentle = if earth { [Vec3::new(0.20, 0.135, 0.082), Vec3::new(0.29, 0.21, 0.135)] } else { [Vec3::new(0.055, 0.088, 0.028), Vec3::new(0.105, 0.135, 0.045)] };
    let rock = [Vec3::new(0.13, 0.12, 0.108), Vec3::new(0.31, 0.29, 0.262)];
    let mut px = vec![Vec3::ZERO; WIDE * WIDE];
    crate::denoise::each(px.chunks_mut(WIDE).collect(), |y, row| {
        for (x, c) in row.iter_mut().enumerate() {
            // (a picture's first row is its top)
            let (u, v) = ((x as f32 + 0.5) / WIDE as f32, 1.0 - (y as f32 + 0.5) / WIDE as f32);
            let p = Vec2::new(u, v) * 2.0 - 1.0;
            let (big, fine) = (lumps(p, 7.0, seed + 70), lumps(p, 90.0, seed + 80));
            let steep = smooth(ROCKY + 0.05, ROCKY - 0.07, slope(u, v) + (fine - 0.5) * 0.16 + (big - 0.5) * 0.08);
            // (rock lies in beds)
            let bed = noise(whole.look(u, v) * 38.0 + big * 4.0, 0.5, (4096, 4096), seed + 90);
            let soil = gentle[0].lerp(gentle[1], (big * 0.6 + fine * 0.6 - 0.1).clamp(0.0, 1.0));
            *c = soil.lerp(rock[0].lerp(rock[1], (bed * 0.55 + fine * 0.75 - 0.15).clamp(0.0, 1.0)), steep);
        }
    });

    // a coarser one for the sketch
    let few = 20;
    let q = |i: usize, j: usize| point(i * ACROSS / few, j * ACROSS / few);
    let mut rough = vec![];
    for (i, j) in (0..few).flat_map(|j| (0..few).map(move |i| (i, j))) {
        for t in [[q(i, j), q(i + 1, j), q(i + 1, j + 1)], [q(i, j), q(i + 1, j + 1), q(i, j + 1)]] {
            if t.iter().any(|p| p.z > 1e-4) {
                let up = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z).z;
                rough.push((t, if up < ROCKY { rock[1] } else { gentle[1] }));
            }
        }
    }
    b.into_shape(vec![Mat { color: Vec3::ONE, rough: 0.95, picture: Some(0), ..Default::default() }], vec![Picture { w: WIDE as u32, h: WIDE as u32, px }], rough)
}
