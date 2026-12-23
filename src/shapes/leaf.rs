//! One leaf: a few triangles with a pale midrib's worth of curve in its shading, and a picture of its veins.

use super::mesh::Builder;
use glam::{Vec2, Vec3};

#[derive(Clone, Copy)]
pub struct Kind {
    /// metres, and how wide it is for its length
    pub len: f32,
    pub wide: f32,
    /// rows of corners along it: 1 is a diamond of two triangles, 2 is four, and so on
    pub stations: usize,
    /// how far its tip droops, as a part of its length
    pub droop: f32,
    /// where it is widest (0 base to 1 tip) and how round it is at the base
    pub widest: f32,
}

/// How wide a leaf is at `s` along it, 0 to 1 of its widest.
fn outline(k: &Kind, s: f32) -> f32 {
    let t = if s < k.widest { s / k.widest } else { (1.0 - s) / (1.0 - k.widest) };
    (t.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin().powf(0.8)
}

/// A leaf growing from `base`, pointing along `along`, its face toward `up` (they need not be at right angles). `size`: how
/// much bigger than the kind says.
pub fn add(b: &mut Builder, k: &Kind, base: Vec3, along: Vec3, up: Vec3, size: f32, mat: u32) {
    let a = along.normalize_or(Vec3::X);
    let n = (up - a * up.dot(a)).normalize_or(Vec3::Z);
    let left = n.cross(a);
    let (len, half) = (k.len * size, k.len * size * k.wide * 0.5);
    let at = |s: f32, side: f32| {
        let w = outline(k, s) * half * side;
        // (it curls up at the edges, and droops toward the tip)
        base + a * (s * len) + left * w - n * (k.droop * s * s * len) + n * (w.abs() * 0.15)
    };
    let norm = |s: f32, side: f32| (n - a * (k.droop * 2.0 * s) + left * (side * 0.35)).normalize_or(n);
    let uv = |s: f32, side: f32| Vec2::new(0.5 - side * 0.5, s);
    let ss: Vec<f32> = (1..=k.stations).map(|i| i as f32 / (k.stations + 1) as f32 * 0.92 + 0.0).collect();
    let base_pt = (at(0.0, 0.0), norm(0.0, 0.0), uv(0.0, 0.0));
    let tip = (at(1.0, 0.0), norm(1.0, 0.0), uv(1.0, 0.0));
    let row = |s: f32| [(at(s, -1.0), norm(s, -1.0), uv(s, -1.0)), (at(s, 1.0), norm(s, 1.0), uv(s, 1.0))];
    let first = row(ss[0]);
    // (right, then left, as the leaf is seen from above)
    b.tri([base_pt.0, first[0].0, first[1].0], [base_pt.1, first[0].1, first[1].1], [base_pt.2, first[0].2, first[1].2], mat);
    for w in ss.windows(2) {
        let (p, q) = (row(w[0]), row(w[1]));
        b.quad([p[0].0, q[0].0, q[1].0, p[1].0], [p[0].1, q[0].1, q[1].1, p[1].1], [p[0].2, q[0].2, q[1].2, p[1].2], mat);
    }
    let last = row(*ss.last().unwrap());
    b.tri([last[0].0, tip.0, last[1].0], [last[0].1, tip.1, last[1].1], [last[0].2, tip.2, last[1].2], mat);
}
