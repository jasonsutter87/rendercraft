//! A plant in a pot, and a clump of ornamental grass.

use super::leaf::{self, Kind};
use super::mesh::{blob, cluster, seen_colour, Builder};
use super::rng::Rng;
use super::{textures, Shape, MOST_ROUGH};
use crate::trace::Mat;
use glam::{Quat, Vec2, Vec3};

/// A tapered pot, turned from a profile of (radius, height) pairs.
fn pot(b: &mut Builder, profile: &[(f32, f32)], sides: usize, mat: u32) {
    for w in profile.windows(2) {
        let ((r0, z0), (r1, z1)) = (w[0], w[1]);
        let slope = Vec2::new(z1 - z0, r0 - r1).normalize_or(Vec2::X);
        for j in 0..sides {
            let a = |j: usize| j as f32 / sides as f32 * std::f32::consts::TAU;
            let at = |r: f32, z: f32, j: usize| Vec3::new(a(j).cos() * r, a(j).sin() * r, z);
            let n = |j: usize| Vec3::new(a(j).cos() * slope.x, a(j).sin() * slope.x, slope.y).normalize();
            b.quad([at(r0, z0, j), at(r0, z0, j + 1), at(r1, z1, j + 1), at(r1, z1, j)], [n(j), n(j + 1), n(j + 1), n(j)], [Vec2::ZERO; 4], mat);
        }
    }
}

/// A fiddle-leaf fig in a white pot: a few stems, big glossy leaves that droop a little.
pub fn potted() -> Shape {
    let mut b = Builder::default();
    let mut rng = Rng::of("plant-potted");
    // 0 pot, 1 soil, 2 stem, 3.. leaves
    let rim = 0.2;
    pot(&mut b, &[(0.13, 0.0), (0.16, 0.02), (0.2, 0.2), (rim, 0.34), (rim - 0.012, 0.34), (rim - 0.016, 0.31)], 32, 0);
    for j in 0..32 {
        let a = |j: usize| j as f32 / 32.0 * std::f32::consts::TAU;
        let at = |r: f32, j: usize| Vec3::new(a(j).cos() * r, a(j).sin() * r, 0.3);
        b.flat([Vec3::new(0.0, 0.0, 0.3), at(rim - 0.016, j), at(rim - 0.016, j + 1)], 1);
    }
    // (the pot's own triangles are wound as the profile goes; the soil is seen from above)
    let kind = Kind { len: 0.3, wide: 0.72, stations: 3, droop: 0.45, widest: 0.62 };
    let stems = 3;
    for s in 0..stems {
        let a = s as f32 / stems as f32 * std::f32::consts::TAU + rng.range(-0.3, 0.3);
        let lean = Vec3::new(a.cos(), a.sin(), 0.0) * rng.range(0.03, 0.09);
        let height = rng.range(0.85, 1.2);
        let pts: Vec<Vec3> = (0..=8).map(|i| {
            let t = i as f32 / 8.0;
            Vec3::new(0.0, 0.0, 0.3 + t * height) + lean * (t * t * 3.0) + Vec3::new((t * 5.0 + s as f32).sin(), (t * 4.0 + s as f32).cos(), 0.0) * 0.012
        }).collect();
        let radii: Vec<f32> = (0..=8).map(|i| 0.011 * (1.0 - 0.45 * i as f32 / 8.0)).collect();
        b.tube(&pts, &radii, 6, 2, (1.0, 1.0), true);
        let mut phase = rng.range(0.0, 6.28);
        for i in 0..14 {
            let t = 0.3 + i as f32 / 14.0 * 0.7;
            let k = ((t * 8.0).floor() as usize).min(7);
            let p = pts[k].lerp(pts[k + 1], (t * 8.0).fract());
            phase += 2.399963 + rng.range(-0.2, 0.2);
            let out = Vec3::new(phase.cos(), phase.sin(), 0.0);
            let along = (out + Vec3::Z * rng.range(0.15, 0.55)).normalize();
            let size = rng.range(0.75, 1.15) * (1.15 - 0.45 * (t - 0.3));
            leaf::add(&mut b, &kind, p, along, (Vec3::Z + out * 0.3 + rng.unit() * 0.15).normalize(), size, 3 + rng.below(3) as u32);
        }
    }
    let leaf_pic = textures::leaf(1.0);
    let avg = leaf_pic.px.iter().map(|c| c.x).sum::<f32>() / leaf_pic.px.len() as f32;
    let mut mats = vec![
        Mat { color: Vec3::splat(0.62), rough: 0.35, ..Default::default() },
        Mat { color: Vec3::new(0.03, 0.02, 0.015), rough: 1.0, ..Default::default() },
        Mat { color: Vec3::new(0.09, 0.07, 0.04), rough: 0.7, ..Default::default() },
    ];
    for c in [Vec3::new(0.03, 0.1, 0.02), Vec3::new(0.04, 0.12, 0.025), Vec3::new(0.026, 0.09, 0.025)] {
        mats.push(Mat { color: c / avg, rough: 0.3, through: 0.25, sheen: 0.05, picture: Some(0), ..Default::default() });
    }
    let pictures = vec![leaf_pic];
    let seen: Vec<Vec3> = mats.iter().map(|m| seen_colour(m, &pictures)).collect();
    let colours: Vec<Vec3> = b.mat.iter().map(|m| seen[*m as usize]).collect();
    let mut rough = cluster(&b.tris, &colours, MOST_ROUGH);
    rough.truncate(MOST_ROUGH);
    b.into_shape(mats, pictures, rough)
}

/// A clump of arching blades with a few feathery plumes standing over it.
pub fn ornamental() -> Shape {
    let mut b = Builder::default();
    let mut rng = Rng::of("grass-ornamental");
    let blades = 220;
    for i in 0..blades {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let from = Vec3::new(a.cos(), a.sin(), 0.0) * rng.range(0.0, 0.1) * rng.f().sqrt() * 2.0;
        let len = rng.range(0.55, 1.05) * (1.0 - 0.25 * (from.length() / 0.2));
        let out = Vec3::new(a.cos(), a.sin(), 0.0);
        let arch = rng.range(0.4, 1.1);
        let width = rng.range(0.008, 0.014);
        let n = 7;
        let pts: Vec<Vec3> = (0..=n).map(|k| {
            let t = k as f32 / n as f32;
            // rises, then leans over under its own weight
            from + out * (len * arch * t * t * 0.9) + Vec3::Z * (len * (t - 0.45 * t * t * arch))
        }).collect();
        let tang = |k: usize| (pts[(k + 1).min(n)] - pts[k.saturating_sub(1)]).normalize();
        let side = out.cross(Vec3::Z).normalize();
        let m = (i % 3) as u32 + 1;
        let w = |k: usize| width * (1.0 - (k as f32 / n as f32).powf(2.2)).max(0.0);
        for k in 0..n {
            let (t0, t1) = (tang(k), tang(k + 1));
            let (n0, n1) = (t0.cross(side).normalize(), t1.cross(side).normalize());
            let cup = 0.4;
            let nrm = |nn: Vec3, s: f32| (nn + side * s * cup).normalize();
            let v = |k: usize| k as f32 / n as f32;
            let corner = |k: usize, s: f32| pts[k] + side * (w(k) * s);
            b.quad(
                [corner(k, -1.0), corner(k + 1, -1.0), corner(k + 1, 1.0), corner(k, 1.0)],
                [nrm(n0, -1.0), nrm(n1, -1.0), nrm(n1, 1.0), nrm(n0, 1.0)],
                [Vec2::new(0.0, v(k)), Vec2::new(0.0, v(k + 1)), Vec2::new(1.0, v(k + 1)), Vec2::new(1.0, v(k))],
                m,
            );
        }
    }
    // plumes: a thin stem, and a soft head of many fine strands
    let plumes = 26;
    for _ in 0..plumes {
        let a = rng.range(0.0, std::f32::consts::TAU);
        let out = Vec3::new(a.cos(), a.sin(), 0.0);
        let h = rng.range(1.0, 1.35);
        let lean = rng.range(0.05, 0.3);
        let stem: Vec<Vec3> = (0..=5).map(|k| {
            let t = k as f32 / 5.0;
            out * (lean * t * t) + Vec3::Z * (h * t)
        }).collect();
        b.tube(&stem, &[0.0035, 0.0032, 0.003, 0.0028, 0.0025, 0.002], 4, 4, (1.0, 1.0), true);
        let top = *stem.last().unwrap();
        for _ in 0..16 {
            let d = (Vec3::Z * 1.0 + out * rng.range(0.1, 0.6) + rng.unit() * 0.25).normalize();
            let l = rng.range(0.09, 0.2);
            let c = d.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X) * 0.0035;
            let tip = top + d * l;
            b.flat([top - c, top + c, tip], 4);
            b.flat([top + c, top - c, tip], 4);
        }
    }
    let blade = textures::blade();
    let mats = vec![
        Mat::default(),
        Mat { color: Vec3::new(0.08, 0.16, 0.035), rough: 0.5, through: 0.4, picture: Some(0), ..Default::default() },
        Mat { color: Vec3::new(0.12, 0.17, 0.04), rough: 0.5, through: 0.4, picture: Some(0), ..Default::default() },
        Mat { color: Vec3::new(0.2, 0.17, 0.06), rough: 0.5, through: 0.4, picture: Some(0), ..Default::default() },
        Mat { color: Vec3::new(0.32, 0.26, 0.15), rough: 0.7, through: 0.5, ..Default::default() },
    ];
    let pictures = vec![blade];
    let mut rough = vec![];
    blob(&mut rough, Vec3::new(0.0, 0.0, 0.45), Vec3::new(0.7, 0.7, 0.45), Vec3::new(0.08, 0.14, 0.04), 6);
    blob(&mut rough, Vec3::new(0.0, 0.0, 1.0), Vec3::new(0.35, 0.35, 0.25), Vec3::new(0.3, 0.25, 0.15), 5);
    b.into_shape(mats, pictures, rough)
}
