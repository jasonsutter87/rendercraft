//! Small pictures made in code: bark, and leaves with their veins. Each tiles round, so it can go on a tube.

use crate::trace::Picture;
use glam::Vec3;

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x85EB_CA6B) ^ (y as u32).wrapping_mul(0xC2B2_AE35) ^ seed.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth noise 0..1 that repeats every `px` by `py` steps.
pub fn noise(u: f32, v: f32, (px, py): (i32, i32), seed: u32) -> f32 {
    let (x, y) = (u.floor(), v.floor());
    let (fx, fy) = (u - x, v - y);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let at = |dx: i32, dy: i32| hash((x as i32 + dx).rem_euclid(px), (y as i32 + dy).rem_euclid(py), seed);
    let (a, b) = (at(0, 0) + (at(1, 0) - at(0, 0)) * sx, at(0, 1) + (at(1, 1) - at(0, 1)) * sx);
    a + (b - a) * sy
}

pub fn gray(w: u32, h: u32, f: impl Fn(f32, f32) -> f32) -> Picture {
    let px = (0..w * h).map(|i| Vec3::splat(f((i % w) as f32 / w as f32, (i / w) as f32 / h as f32).clamp(0.0, 1.0))).collect();
    Picture { w, h, px }
}

/// Furrowed bark, lengthwise.
pub fn bark() -> Picture {
    gray(64, 128, |u, v| {
        let a = noise(u * 7.0, v * 2.0, (7, 2), 1);
        let b = noise(u * 17.0, v * 5.0, (17, 5), 2);
        let ridge = 1.0 - (a - 0.5).abs() * 2.0;
        let crack = if (a - 0.5).abs() < 0.04 { 0.55 } else { 1.0 };
        (0.45 + 0.4 * ridge * ridge + 0.25 * b) * crack * 0.95
    })
}

/// Pale bark with dark dashes across it.
pub fn birch() -> Picture {
    gray(64, 128, |u, v| {
        let a = noise(u * 5.0, v * 22.0, (5, 22), 3);
        let b = noise(u * 12.0, v * 40.0, (12, 40), 4);
        let mark = if a > 0.72 { 0.16 + 0.3 * (1.0 - a) } else { 1.0 };
        let fine = 0.85 + 0.15 * noise(u * 9.0, v * 6.0, (9, 6), 5);
        (mark * fine * (0.9 + 0.1 * b)).min(1.0)
    })
}

/// A leaf seen from above, across (0 to 1) and along: a pale midrib, veins running out and up, darker edges.
pub fn leaf(veins: f32) -> Picture {
    gray(32, 64, |u, v| {
        let across = (u - 0.5).abs() * 2.0;
        let rib = (1.0 - across * 14.0).max(0.0) * 0.28;
        let slant = ((across * 7.0 - v * 6.0) * std::f32::consts::PI).cos() * 0.5 + 0.5;
        let vein = slant.powi(6) * veins * (1.0 - across * 0.5);
        let edge = 1.0 - across.powi(4) * 0.22;
        let patch = 0.92 + 0.08 * noise(u * 4.0, v * 8.0, (4, 8), 7);
        ((0.78 + rib + vein * 0.22) * edge * patch).min(1.0)
    })
}

/// Up a blade of grass: darker at the foot, lighter toward the tip.
pub fn blade() -> Picture {
    let px = (0..16).map(|i| Vec3::splat(0.35 + 0.65 * (i as f32 / 15.0).powf(0.7))).collect();
    Picture { w: 1, h: 16, px }
}
