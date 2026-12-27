//! Furniture from SketchCraft's Warehouse (CC0), opened and built as any model is, so it has soft edges and wood grain.

use super::mesh::{cluster, seen_colour};
use super::{Shape, MOST_ROUGH};
use glam::{DVec3, Mat3, Vec2, Vec3};

/// (id, the file, a quarter turn count to bring its front to -Y)
const FILES: &[(&str, &str, u32)] = &[
    ("sofa", include_str!("../../assets/props/sofa.sketchcraft"), 0),
    ("armchair", include_str!("../../assets/props/armchair.sketchcraft"), 0),
    ("desk-chair", include_str!("../../assets/props/desk-chair.sketchcraft"), 0),
    ("coffee-table", include_str!("../../assets/props/coffee-table.sketchcraft"), 0),
    ("desk", include_str!("../../assets/props/desk.sketchcraft"), 0),
    ("dining-table", include_str!("../../assets/props/conference-table--small.sketchcraft"), 0),
    ("bookshelf", include_str!("../../assets/props/bookshelf.sketchcraft"), 0),
    ("rug", include_str!("../../assets/props/rug.sketchcraft"), 0),
    ("bed", include_str!("../../assets/props/bed.sketchcraft"), 0),
    ("bench-outdoor", include_str!("../../assets/props/park-bench.sketchcraft"), 0),
];

pub fn piece(id: &str) -> Option<Shape> {
    let (_, text, turns) = FILES.iter().find(|f| f.0 == id)?;
    open(text, id, *turns)
}

fn open(text: &str, name: &str, turns: u32) -> Option<Shape> {
    let model = sketchcraft::library::parse_model(text, name).ok()?.0;
    of_model(&model, Mat3::from_rotation_z(turns as f32 * std::f32::consts::FRAC_PI_2), 1.0)
}

/// A model as a shape, turned (its front should be -Y), made so many times as big, and set down on z = 0 with its middle over
/// the origin. None if there's nothing to see in it.
pub fn of_model(model: &sketchcraft::model::Model, turn: Mat3, scale: f32) -> Option<Shape> {
    let read = crate::model::read(model, DVec3::ZERO);
    let scene = crate::build::scene_without_ground(&read, scale);
    let mut by_id: Vec<_> = scene.bvh.tris.iter().collect();
    by_id.sort_by_key(|t| t.id);
    let (mut tris, mut normals): (Vec<[Vec3; 3]>, Vec<[Vec3; 3]>) = by_id.iter().map(|t| {
        let c = &scene.corners[t.id as usize];
        ([t.a, t.a + t.e1, t.a + t.e2].map(|p| turn * p * scale), c.normals.map(|n| turn * n))
    }).unzip();
    let uv: Vec<[Vec2; 3]> = by_id.iter().map(|t| scene.corners[t.id as usize].uv).collect();
    let mat: Vec<u32> = by_id.iter().map(|t| t.mat).collect();
    let (lo, hi) = tris.iter().flatten().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    if !(lo.is_finite() && hi.is_finite()) || tris.is_empty() {
        return None;
    }
    let by = Vec3::new(-(lo.x + hi.x) * 0.5, -(lo.y + hi.y) * 0.5, -lo.z);
    for t in &mut tris {
        *t = t.map(|p| p + by);
    }
    for n in &mut normals {
        *n = n.map(|n| n.normalize_or(Vec3::Z));
    }
    // (once for each material: it looks at the whole of a picture)
    let seen: Vec<Vec3> = scene.mats.iter().map(|m| seen_colour(m, &scene.pictures)).collect();
    let colours: Vec<Vec3> = mat.iter().map(|m| seen[*m as usize]).collect();
    let rough = cluster(&tris, &colours, MOST_ROUGH);
    Some(Shape { tris, normals, uv, mat, mats: scene.mats, pictures: scene.pictures, rough })
}
