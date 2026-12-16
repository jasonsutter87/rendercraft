//! From a model's surfaces to what the tracer draws: triangles and materials.

use crate::model;
use crate::trace::{Bvh, Corners, Kind, Mat, Picture, Scene, Tri};
use glam::{DVec3, Vec2, Vec3};
use sketchcraft::texmap::{decode_capped, FaceMap};
use std::collections::HashMap;

pub fn linear(c: [f32; 3]) -> Vec3 {
    Vec3::from(c.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }))
}

#[derive(Default)]
struct Pictures {
    list: Vec<Picture>,
    by_name: HashMap<String, Option<u32>>,
}

impl Pictures {
    /// The picture in a data: URL, kept once under `name`. `color`: its numbers are sRGB, not plain measures.
    fn add(&mut self, name: String, data: &str, color: bool) -> Option<u32> {
        if let Some(i) = self.by_name.get(&name) {
            return *i;
        }
        let i = match decode_capped(data) {
            Ok(img) => {
                let px = img.pixels().map(|p| p.0.map(|v| v as f32 / 255.0)).map(|p| if color { linear(p) } else { p.into() }).collect();
                self.list.push(Picture { w: img.width(), h: img.height(), px });
                Some(self.list.len() as u32 - 1)
            }
            Err(e) => {
                eprintln!("the picture of {name} was left out: {e}");
                None
            }
        };
        self.by_name.insert(name, i);
        i
    }
}

fn mat(s: &model::Surface, from: &model::Scene, pics: &mut Pictures) -> Mat {
    let name = s.material.as_deref().unwrap_or_default();
    let m = from.materials.get(name);
    let picture = m.and_then(|m| m.texture.as_ref()).and_then(|t| pics.add(name.to_string(), &t.data, true));
    let maps = m.and_then(|m| m.maps.as_ref()).filter(|_| picture.is_some());
    let mut map = |what: &str, data: Option<&String>| data.and_then(|d| pics.add(format!("{name} ({what})"), d, false));
    let rough_map = map("roughness", maps.and_then(|k| k.roughness.as_ref()));
    let metal_map = map("metalness", maps.and_then(|k| k.metalness.as_ref()));
    let normal_map = map("normal", maps.and_then(|k| k.normal.as_ref()));
    let glow = m.and_then(|m| m.emission).unwrap_or(0.0);
    let lower = name.to_lowercase();
    Mat {
        kind: if m.is_some_and(|m| m.glass == Some(true)) || lower.contains("glass") {
            Kind::Glass
        } else if glow > 0.0 {
            Kind::Light
        } else {
            Kind::Solid
        },
        color: if picture.is_some() { Vec3::ONE } else { linear(s.color) },
        rough: m.and_then(|m| m.roughness).unwrap_or(if rough_map.is_some() { 1.0 } else { 0.6 }),
        metal: m.and_then(|m| m.metalness).unwrap_or(if metal_map.is_some() { 1.0 } else { 0.0 }),
        glow: glow * 10.0,
        through: 0.0,
        sheen: 0.0,
        picture,
        rough_map,
        metal_map,
        normal_map,
        bumps: maps.map_or(1.0, |k| k.normal_strength),
    }
}

pub fn scene(from: &model::Scene) -> Scene {
    let mut pics = Pictures::default();
    let mut mats = Vec::new();
    let mut by_look: HashMap<(Option<&str>, [u32; 3]), u32> = HashMap::new();
    let (mut tris, mut corners) = (Vec::new(), Vec::new());
    let mut ground_z = f32::MAX;
    for s in &from.surfaces {
        let i = *by_look.entry((s.material.as_deref(), s.color.map(f32::to_bits))).or_insert_with(|| {
            mats.push(mat(s, from, &mut pics));
            mats.len() as u32 - 1
        });
        let lay = s.material.as_ref().and_then(|n| from.materials.get(n)).and_then(|m| m.texture.as_ref()).map(|t| FaceMap::of(t, &s.face));
        for t in sketchcraft::geom::triangulate(&s.outer, &s.holes, s.normal) {
            let [a, b, c] = t.map(|p: DVec3| p.as_vec3());
            ground_z = ground_z.min(a.z).min(b.z).min(c.z);
            let Some(n) = (b - a).cross(c - a).try_normalize() else { continue };
            let uv = t.map(|p| lay.as_ref().map_or(Vec2::ZERO, |l| Vec2::from(l.uv_in(t, p).map(|v| v as f32))));
            tris.push(Tri { a, e1: b - a, e2: c - a, mat: i, id: corners.len() as u32 });
            corners.push(Corners { normals: [n; 3], uv });
        }
    }
    Scene { bvh: Bvh::build(tris), corners, mats, pictures: pics.list, ground_z: if ground_z == f32::MAX { 0.0 } else { ground_z } }
}
