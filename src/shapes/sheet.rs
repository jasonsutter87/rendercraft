//! Draws shapes to look at (tests only): a scene of placed copies on a ground, rendered on the graphics card, and tiles of
//! them joined into one contact sheet.

use super::Shape;
use crate::trace::{Bvh, Camera, Card, Coats, Corners, Dials, Light, Mat, Picture, Scene, Tri, GROUND};
use crate::{look, studio};
use glam::{Mat3, Vec2, Vec3};
use image::RgbImage;

/// A scene of copies of shapes (each turned about z by an angle and moved), on a ground of this colour.
pub fn scene_of(copies: &[(&Shape, Vec3, f32)], ground: Vec3) -> Scene {
    let mut tris: Vec<Tri> = vec![];
    let mut corners: Vec<Corners> = vec![];
    let mut mats: Vec<Mat> = vec![];
    let mut pictures: Vec<Picture> = vec![];
    let mut things = vec![];
    for (n, (s, at, yaw)) in copies.iter().enumerate() {
        let (m0, p0) = (mats.len() as u32, pictures.len() as u32);
        let turn = Mat3::from_rotation_z(*yaw);
        for (i, t) in s.tris.iter().enumerate() {
            let [a, b, c] = t.map(|p| turn * p + *at);
            tris.push(Tri { a, e1: b - a, e2: c - a, mat: m0 + s.mat[i], id: corners.len() as u32 });
            corners.push(Corners { normals: s.normals[i].map(|n| turn * n), uv: s.uv[i] });
            things.push(n as u32);
        }
        mats.extend(s.mats.iter().map(|m| {
            let up = |i: Option<u32>| i.map(|i| i + p0);
            Mat { picture: up(m.picture), rough_map: up(m.rough_map), metal_map: up(m.metal_map), normal_map: up(m.normal_map), ..m.clone() }
        }));
        pictures.extend(s.pictures.iter().map(|p| Picture { w: p.w, h: p.h, px: p.px.clone() }));
    }
    mats.push(Mat { color: ground, rough: 0.9, ..Default::default() });
    let g = mats.len() as u32 - 1;
    let at = |x: f32, y: f32| Vec3::new(x, y, 0.0) * 4000.0;
    for t in [[at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0)], [at(-1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]] {
        tris.push(Tri { a: t[0], e1: t[1] - t[0], e2: t[2] - t[0], mat: g, id: corners.len() as u32 });
        corners.push(Corners { normals: [Vec3::Z; 3], uv: [Vec2::ZERO; 3] });
        things.push(GROUND);
    }
    let n = mats.len();
    Scene { lamps: vec![], lamp_of: vec![], fixtures: vec![], part_of: vec![u32::MAX; tris.len()], bvh: Bvh::build(tris), things, corners, paint: vec![None; n], mats, pictures, sketch: Default::default() }
}

pub fn sun() -> Light {
    Light::default()
}

/// Overcast, as the weather setting makes it.
pub fn overcast() -> Light {
    let mut l = Light::default();
    l.clouds = 0.7;
    l.grey = 1.0;
    l.sun_strength *= 0.1;
    l.sun_size += 7.0;
    l.sky *= 1.8;
    l
}

pub fn camera(eye: Vec3, target: Vec3, fov: f32) -> Camera {
    Camera { eye, target, fov, lens: 0.0, focus: None, shape: crate::trace::Shape::Usual, cut: None }
}

/// One picture of a scene.
pub fn draw(card: &Card, scene: &Scene, cam: &Camera, light: &Light, size: [u32; 2], samples: u32) -> RgbImage {
    let env = card.environment(None).unwrap();
    let up = card.upload(scene, &env).unwrap();
    card.recoat(&up, scene, &Coats::default()).unwrap();
    card.relight(&up, scene, &Dials::default()).unwrap();
    let by = studio::meter(card, &up, cam, &Light { haze: 0.0, ..light.clone() }, size).unwrap();
    let mut job = card.start(&up, cam, light, &studio::shot(size, by.exposure)).unwrap();
    job.add(samples).unwrap();
    let sums = job.sums().unwrap();
    studio::develop(&sums, 1.0, light.dark, Some(by), &look::Post::default())
}

/// Tiles side by side.
pub fn join(tiles: &[RgbImage]) -> RgbImage {
    let (w, h) = (tiles.iter().map(|t| t.width()).sum::<u32>(), tiles.iter().map(|t| t.height()).max().unwrap_or(1));
    let mut out = RgbImage::new(w, h);
    let mut x = 0;
    for t in tiles {
        image::imageops::replace(&mut out, t, x as i64, 0);
        x += t.width();
    }
    out
}

/// The box round a shape.
pub fn span(s: &Shape) -> (Vec3, Vec3) {
    s.tris.iter().flatten().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

/// Four pictures of a shape: from the front and a side in sun, from behind in sun, and in overcast; all close.
pub fn portrait(card: &Card, s: &Shape, size: u32, samples: u32, ground: Vec3) -> RgbImage {
    let (lo, hi) = span(s);
    let (mid, r) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
    let scene = scene_of(&[(s, Vec3::ZERO, 0.0)], ground);
    let view = |yaw: f32, rise: f32, light: &Light| {
        let d = Vec3::new(yaw.sin(), -yaw.cos(), rise).normalize();
        let cam = camera(mid + d * r * 3.0, mid, 30.0);
        draw(card, &scene, &cam, light, [size, size], samples)
    };
    join(&[view(0.6, 0.25, &sun()), view(2.2, 0.25, &sun()), view(-0.9, 0.2, &overcast()), view(0.0, 0.05, &sun())])
}
