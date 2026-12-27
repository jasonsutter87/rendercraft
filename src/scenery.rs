//! What SketchCraft puts round a model without its being geometry (#90): a landscape, and plants that grow from a small recipe
//! (both by rsiqueira there). The plants are the very ones the engine grows, in full detail. The landscape is our own version of
//! the engine's, laid out the same: where it has a flat slope, there are ridges with gullies, rock, and a sea with waves.

use crate::build::Triangles;
use crate::shapes::noise;
use crate::trace::{Corners, Kind, Mat, GROUND};
use glam::{Vec2, Vec3};
use sketchcraft::model::Model;
use sketchcraft::scenery::{landscape, plants, unread_plants, Landscape, Plant};
use std::collections::HashMap;
use std::f32::consts::TAU;

/// As many triangles as the model and its plants may have between them, and what the plants may have anyway.
const MOST: usize = 1_000_000;
const LEAST: usize = 200_000;
/// How far flat ground goes, in metres.
const FAR: f32 = 6000.0;

#[derive(Default)]
pub struct Scenery {
    pub land: Option<Landscape>,
    pub plants: Vec<Plant>,
    /// what's in the file that isn't drawn, to be told
    pub unknown: Vec<String>,
}

impl Scenery {
    pub fn of(m: &Model) -> Scenery {
        let mut unknown = vec![];
        if let Some(e) = m.environment.as_deref().filter(|e| !e.is_empty() && !sketchcraft::environment::KINDS.iter().any(|k| k.0 == *e) && !sketchcraft::scenery::LANDSCAPES.contains(e)) {
            let e: String = crate::safe::plain(e).chars().take(40).collect();
            unknown.push(format!("the surroundings \"{e}\""));
        }
        let unread = unread_plants(m);
        // (a recipe of a newer kind has another name: garden_v2)
        let newer = |k: &str| ["garden_v", "pine_crowns_v"].iter().any(|p| k.strip_prefix(p).is_some_and(|n| n != "1" && n.parse::<u32>().is_ok()));
        let old = |k: &str| k == "garden_v1" || k == "pine_crowns_v1";
        let of_later = m.instances.values().filter(|i| i.attrs.keys().any(|k| newer(k)) && !i.attrs.keys().any(|k| old(k))).count();
        if !unread.is_empty() {
            let why = unread[0].1;
            unknown.push(if unread.len() == 1 { format!("a plant ({why})") } else { format!("{} plants ({why})", unread.len()) });
        }
        if of_later > 0 {
            unknown.push(format!("{} from a newer SketchCraft", if of_later == 1 { "a plant".into() } else { format!("{of_later} plants") }));
        }
        Scenery { land: landscape(m), plants: plants(m), unknown }
    }

    /// Said to a person, if there's something that isn't drawn.
    pub fn say(unknown: &[String]) -> Option<String> {
        (!unknown.is_empty()).then(|| format!("This model has something RenderCraft doesn't know, so it isn't drawn: {}.", unknown.join(", ")))
    }
}

fn paint(mats: &mut Vec<Mat>, paints: &mut Vec<Option<String>>, m: Mat) -> u32 {
    mats.push(m);
    paints.push(None);
    mats.len() as u32 - 1
}

fn flat(out: &mut Triangles, p: [Vec3; 3], mat: u32, thing: u32) {
    let n = (p[1] - p[0]).cross(p[2] - p[0]);
    if let Some(n) = n.try_normalize() {
        out.push(p, mat, Corners { normals: [n; 3], uv: [Vec2::ZERO; 3] }, thing, u32::MAX);
    }
}

/// The plants, as detailed as they can all be. `thing`: the number of the first that's free.
pub fn grow(of: &[Plant], thing: u32, mats: &mut Vec<Mat>, paints: &mut Vec<Option<String>>, out: &mut Triangles) {
    // (as many at most for each kind, at each detail)
    let cost = |p: &Plant, detail: usize| match p.kind {
        "pine" => [70, 1_288, 4_228, 15_008][detail],
        "shrub" => [64, 1_472, 4_416, 13_248][detail],
        "maple" => [70, 686, 2_478, 7_182][detail],
        _ => [64, 1_280, 4_352, 43_680][detail],
    };
    let room = MOST.saturating_sub(out.tris.len()).max(LEAST);
    let detail = (0..4).rev().find(|d| of.iter().map(|p| cost(p, *d)).sum::<usize>() <= room).unwrap_or(0);
    let mut owners = HashMap::new();
    let which = |p: &Plant| {
        let next = thing + owners.len() as u32;
        *owners.entry(p.owner).or_insert(next)
    };
    leaves(of, detail, which, mats, paints, out);
}

fn leaves(of: &[Plant], detail: usize, mut thing: impl FnMut(&Plant) -> u32, mats: &mut Vec<Mat>, paints: &mut Vec<Option<String>>, out: &mut Triangles) {
    let mut known: HashMap<([u8; 3], bool), u32> = HashMap::new();
    for p in of {
        sketchcraft::deadline::poll();
        let (thing, leafy) = (thing(p), !matches!(p.kind, "rock" | "moss"));
        p.triangles(detail, &mut |t, c| {
            let mat = *known.entry((c, leafy)).or_insert_with(|| {
                let color = crate::build::linear(c.map(|v| f32::from(v) / 255.0));
                paint(mats, paints, Mat { color, rough: if leafy { 0.5 } else { 0.95 }, through: if leafy { 0.3 } else { 0.0 }, ..Default::default() })
            });
            flat(out, t.map(|p| p.as_vec3()), mat, thing);
        });
    }
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Noise of several sizes, 0 to 1, with sharp crests or without.
fn rough(p: Vec2, sharp: bool, seed: u32) -> f32 {
    let (mut sum, mut all) = (0.0_f32, 0.0_f32);
    for o in 0..6 {
        let (k, fade) = ((1 << o) as f32, (2.4_f32).powi(o as i32));
        let n: f32 = noise(p.x * k + 500.0, p.y * k + 500.0, (1 << 20, 1 << 20), seed + o);
        let n = if sharp { (1.0 - (2.0 * n - 1.0).abs()).powi(2) } else { n };
        sum += n / fade;
        all += 1.0 / fade;
    }
    sum / all
}

/// How high the hills are at a place, when a building is 1 wide: three rows of them, one behind the other, as high as
/// SketchCraft's.
fn hill(p: Vec2, coast: bool, alpine: bool) -> f32 {
    let (r, a) = (p.length(), p.x.atan2(p.y));
    // (the sea is to the south)
    let open = if coast { smooth(1.85, 1.45, a.abs()) } else { 1.0 };
    (0..3).map(|j| {
        let radius = [2.2, 3.8, 6.8][j];
        let tall = if alpine { [0.17, 0.32, 0.48][j] } else { [0.07, 0.115, 0.16][j] };
        let shift = j as f32 * 2.7;
        let crest = 0.74 + 0.18 * (a * 5.0 + shift).sin() + 0.12 * (a * 11.0 - shift).sin();
        let slope = smooth(0.61, 1.0, r / radius) * smooth(1.55, 1.02, r / radius);
        let lumps = if alpine { 0.62 + 0.62 * rough(p * 0.62, true, 7) } else { 0.75 + 0.5 * rough(p * 1.2, false, 7) };
        radius * tall * crest * slope * lumps * open
    }).fold(0.0, f32::max)
}

/// Where the grass ends to the south, when a building is 1 wide.
fn shore(x: f32) -> f32 {
    let bend = 0.039 * (5.0 * x).sin() + 0.041 * (2.0 * x).cos();
    -0.68 + bend * smooth(5.0, 4.0, x.abs())
}

/// The landscape round the building. `grass`: which of `mats` the ground is made of, and how big its picture is.
pub fn lay(land: &Landscape, (grass, size): (u32, [f32; 2]), mats: &mut Vec<Mat>, paints: &mut Vec<Option<String>>, out: &mut Triangles) {
    let (span, middle) = (land.span as f32, land.origin.as_vec3());
    let (coast, alpine) = (land.kind == "coast", land.kind == "mountains");
    let at = |p: Vec3| middle + p * span;
    let far = (FAR / span).max(20.0);
    let uv = |p: Vec3| Vec2::new(p.x * span / size[0], p.y * span / size[1]);
    let mut put = |out: &mut Triangles, p: [Vec3; 3], n: [Vec3; 3], mat: u32| {
        if (p[1] - p[0]).cross(p[2] - p[0]).length() > 1e-9 {
            out.push(p.map(at), mat, Corners { normals: n, uv: p.map(uv) }, GROUND, u32::MAX);
        }
    };
    let mut strip = |out: &mut Triangles, a: &[Vec3], b: &[Vec3], mat: u32| {
        for i in 1..a.len() {
            for t in [[a[i - 1], b[i - 1], b[i]], [b[i], a[i], a[i - 1]]] {
                put(out, t, [Vec3::Z; 3], mat);
            }
        }
    };

    // the flat ground, and the sea if there is one
    if coast {
        let xs: Vec<f32> = [-far].into_iter().chain((-64..=64).map(|i| i as f32 * 0.08)).chain([far]).collect();
        let row = |off: f32, z: f32| -> Vec<Vec3> { xs.iter().map(|x| Vec3::new(*x, shore(*x) - off, z)).collect() };
        let level = |y: f32, z: f32| -> Vec<Vec3> { xs.iter().map(|x| Vec3::new(*x, y, z)).collect() };
        let sand = paint(mats, paints, Mat { color: Vec3::new(0.50, 0.38, 0.23), rough: 0.95, ..Default::default() });
        let wet = paint(mats, paints, Mat { color: Vec3::new(0.24, 0.17, 0.10), rough: 0.35, ..Default::default() });
        let shoal = paint(mats, paints, Mat { color: Vec3::new(0.09, 0.27, 0.26), rough: 1.0, ..Default::default() });
        let deep = paint(mats, paints, Mat { color: Vec3::new(0.012, 0.055, 0.085), rough: 1.0, ..Default::default() });
        let water = paint(mats, paints, Mat { kind: Kind::Glass, color: Vec3::new(0.55, 0.85, 0.85), rough: 0.0, ripple: 0.4, caustics: 0.6, ..Default::default() });
        let rows = [level(far, 0.0), row(0.0, 0.0), row(0.17, -0.034), row(0.23, -0.043), row(0.55, -0.075), row(1.1, -0.16), level(-far, -0.17)];
        for (i, mat) in [grass, sand, wet, shoal, shoal, deep].into_iter().enumerate() {
            strip(out, &rows[i], &rows[i + 1], mat);
        }
        strip(out, &row(0.19, -0.04), &level(-far, -0.04), water);
    } else {
        let edge = |y: f32| [Vec3::new(-far, y, 0.0), Vec3::new(far, y, 0.0)];
        strip(out, &edge(far), &edge(-far), grass);
    }

    // the hills: rings of points, closer together near by
    const ROUND: usize = 640;
    const RINGS: usize = 150;
    let place = |i: usize, j: usize| {
        let (a, r) = (TAU * (i % ROUND) as f32 / ROUND as f32, 1.3 * (10.6_f32 / 1.3).powf(j as f32 / RINGS as f32));
        Vec2::new(a.sin(), a.cos()) * r
    };
    let point = |i: usize, j: usize| { let p = place(i, j); p.extend(hill(p, coast, alpine) - 0.002) };
    let points: Vec<Vec3> = (0..=RINGS).flat_map(|j| (0..ROUND).map(move |i| (i, j))).map(|(i, j)| point(i, j)).collect();
    let normals: Vec<Vec3> = points.iter().map(|p| {
        let e = 0.012;
        let h = |x: f32, y: f32| hill(Vec2::new(p.x + x, p.y + y), coast, alpine);
        Vec3::new(h(-e, 0.0) - h(e, 0.0), h(0.0, -e) - h(0.0, e), 2.0 * e).normalize()
    }).collect();
    let shades = |mats: &mut Vec<Mat>, paints: &mut Vec<Option<String>>, lo: Vec3, hi: Vec3, rough: f32| -> [u32; 4] { std::array::from_fn(|i| paint(mats, paints, Mat { color: lo.lerp(hi, i as f32 / 3.0), rough, ..Default::default() })) };
    let green = if alpine { [Vec3::new(0.030, 0.060, 0.030), Vec3::new(0.070, 0.105, 0.045)] } else { [Vec3::new(0.050, 0.090, 0.028), Vec3::new(0.115, 0.150, 0.050)] };
    let green = shades(mats, paints, green[0], green[1], 1.0);
    let rock = shades(mats, paints, Vec3::new(0.10, 0.10, 0.10), Vec3::new(0.27, 0.26, 0.24), 0.95);
    let snow = shades(mats, paints, Vec3::new(0.68, 0.72, 0.78), Vec3::splat(0.86), 0.7);
    for j in 0..RINGS {
        for i in 0..ROUND {
            let of = |i: usize, j: usize| j * ROUND + i % ROUND;
            let q = [of(i, j), of(i, j + 1), of(i + 1, j + 1), of(i + 1, j)];
            if q.iter().all(|k| points[*k].z <= 0.0) {
                continue;
            }
            for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                let (p, n) = (t.map(|k| points[k]), t.map(|k| normals[k]));
                let mid = (p[0] + p[1] + p[2]) / 3.0;
                let up = (n[0] + n[1] + n[2]).z / 3.0;
                let mottled = rough(mid.truncate() * 9.0, false, 90);
                let shade = ((mottled - 0.25) * 8.0).clamp(0.0, 3.0) as usize;
                // (snow lies high up where it isn't too steep, rock shows where it is)
                let mat = if alpine && mid.z > 0.75 + 0.9 * mottled && up > 0.52 {
                    snow[shade]
                } else if alpine && (up < 0.74 + 0.12 * mottled || mid.z > 1.1) || up < 0.72 {
                    rock[shade]
                } else {
                    green[shade]
                };
                put(out, p, n, mat);
            }
        }
    }

    // the trees between, where SketchCraft has its own: a trunk, and a crown of the engine's own leaves
    let by_chance = |i: u32, n: u32| noise(i as f32, n as f32, (1 << 20, 1 << 20), 3);
    let bark = paint(mats, paints, Mat { color: Vec3::new(0.10, 0.070, 0.048), rough: 1.0, ..Default::default() });
    let mut boughs = vec![];
    for i in 0..64u32 {
        let a = (by_chance(i, 31) - 0.5) * if coast { 3.6 } else { TAU };
        let foot = Vec3::new(a.sin(), a.cos(), 0.0) * (0.85 + 0.45 * by_chance(i, 12));
        let (tall, needles) = (0.055 + by_chance(i, 46) * 0.13, alpine || i % 3 == 1);
        // (each bough: how far out, how high and how wide, for a tree 1 high)
        let crown: Vec<(f32, f32, f32)> = if needles { (0..7).map(|k| { let up = k as f32 / 6.0; (0.05, 0.22 + 0.66 * up, 0.25 * (1.12 - up)) }).collect() } else { vec![(0.13, 0.55, 0.24), (0.13, 0.60, 0.23), (0.12, 0.56, 0.24), (0.0, 0.70, 0.27)] };
        for (k, (off, up, wide)) in crown.into_iter().enumerate() {
            let turn = TAU * (by_chance(i, 60) + k as f32 / 3.0);
            let middle = at(foot + Vec3::new(turn.cos() * off, turn.sin() * off, up) * tall);
            let place = glam::DMat4::from_scale_rotation_translation(glam::DVec3::splat(f64::from(wide * tall * span)), Default::default(), middle.as_dvec3());
            boughs.push(Plant { owner: 0, kind: if needles { "pine" } else { "shrub" }, seed: i * 16 + k as u32, place });
        }
        let ring = |k: usize, z: f32, r: f32| foot + Vec3::new((TAU * k as f32 / 6.0).cos() * r, (TAU * k as f32 / 6.0).sin() * r, z) * tall;
        for k in 0..6 {
            let q = [ring(k, 0.0, 0.028), ring(k + 1, 0.0, 0.028), ring(k + 1, 0.72, 0.010), ring(k, 0.72, 0.010)].map(at);
            flat(out, [q[0], q[1], q[2]], bark, GROUND);
            flat(out, [q[0], q[2], q[3]], bark, GROUND);
        }
    }
    leaves(&boughs, 1, |_| GROUND, mats, paints, out);
}


#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A house 10 m by 6, on a plot with these plants: (what it's called, the recipe).
    fn plot(environment: &str, plants: &[(&str, &str)]) -> Model {
        let wall = |id: u64| json!({ "next_id": id + 9, "vertices": { "1": { "p": [-5, -3, 0] }, "2": { "p": [5, -3, 0] }, "3": { "p": [5, 3, 3] }, "4": { "p": [-5, 3, 3] } }, "edges": {}, "faces": { "5": { "outer": [1, 2, 3, 4], "material": "shade" } }, "groups": {}, "materials": { "shade": { "color": [1, 1, 1], "lamp": { "lumens": 800, "kelvin": 2700 } } } });
        let mut m = wall(1);
        m["definitions"] = json!({ "1": { "name": "anchor", "model": { "next_id": 9, "vertices": { "1": { "p": [0, 0, -9] }, "2": { "p": [0.1, 0, 0] }, "3": { "p": [0, 0.1, 0] } }, "edges": {}, "faces": { "4": { "outer": [1, 2, 3] } }, "groups": {}, "materials": {} } } });
        m["instances"] = plants.iter().enumerate().map(|(i, (name, recipe))| ((100 + i).to_string(), json!({ "def": 1, "name": "", "transform": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 8 + i, 0, 0, 1], "attrs": { *name: recipe } }))).collect::<serde_json::Map<_, _>>().into();
        m["environment"] = environment.into();
        serde_json::from_value(m).unwrap()
    }

    const PINE: (&str, &str) = ("pine_crowns_v1", r#"{"seed":8,"pads":[[0,0,2,0.5],[0.4,0,1.5,0.5]]}"#);

    fn built(m: &Model) -> crate::trace::Scene {
        crate::build::scene(&crate::model::read(m, glam::DVec3::ZERO))
    }

    #[test]
    fn plants_grow_where_they_stand_and_the_same_seed_is_the_same_plant() {
        let bare = built(&plot("", &[]));
        let (a, b) = (built(&plot("", &[PINE, ("garden_v1", r#"{"seed":4,"kind":"rock"}"#)])), built(&plot("", &[PINE, ("garden_v1", r#"{"seed":4,"kind":"rock"}"#)])));
        assert!(a.bvh.tris.len() > bare.bvh.tris.len() + 25_000, "{}", a.bvh.tris.len());
        assert!(a.bvh.tris.iter().zip(&b.bvh.tris).all(|(a, b)| a.a == b.a && a.mat == b.mat));
        // the pine is one thing, the rock another, and neither is a material to be picked
        let of = |s: &crate::trace::Scene| s.things.iter().copied().filter(|t| *t != GROUND).collect::<std::collections::HashSet<_>>().len();
        assert_eq!(of(&a), of(&bare) + 4); // (and what they grow on)
        assert_eq!(a.paints().len(), bare.paints().len() + 1);
        let (_, i) = a.bvh.hit(Vec3::new(8.0, -9.0, 2.0), Vec3::Y).unwrap();
        assert!(a.mats[a.bvh.tris[i].mat as usize].through > 0.0);
    }

    #[test]
    fn too_many_plants_are_drawn_with_less_in_them() {
        let pads: Vec<String> = (0..12).map(|i| format!("[0,0,{i},0.5]")).collect();
        let big = format!(r#"{{"seed":1,"pads":[{}]}}"#, pads.join(","));
        let s = built(&plot("", &vec![("pine_crowns_v1", big.as_str()); 60]));
        assert!(s.bvh.tris.len() < MOST + 20_000, "{}", s.bvh.tris.len());
    }

    #[test]
    fn a_landscape_lies_round_the_building_and_under_it() {
        for kind in sketchcraft::scenery::LANDSCAPES {
            let s = built(&plot(kind, &[]));
            let down = |x: f32, y: f32| {
                let (t, i) = s.bvh.hit(Vec3::new(x, y, 500.0), -Vec3::Z).unwrap();
                (500.0 - t, &s.mats[s.bvh.tris[i].mat as usize], s.things[s.bvh.tris[i].id as usize])
            };
            assert!(down(0.0, 5.5).0.abs() < 0.01 && down(0.0, 5.5).2 == GROUND, "{kind}");
            let tallest = (0..90).map(|i| Vec2::from_angle(i as f32 * 0.035) * 60.0).map(|p| down(p.x, p.y).0).fold(0.0, f32::max);
            assert!(tallest > if kind == "mountains" { 15.0 } else { 4.0 }, "{kind}: {tallest}");
            let south = down(3.0, -40.0);
            assert_eq!(south.1.kind == Kind::Glass && south.1.ripple > 0.0, kind == "coast");
            // it isn't part of the model: the views fit the house as before
            assert!(s.extent().1.x < 6.0);
        }
    }

    #[test]
    fn what_is_not_known_is_told() {
        let told = |m: &Model| Scenery::say(&Scenery::of(m).unknown);
        assert_eq!(told(&plot("mountains", &[PINE])), None);
        assert_eq!(told(&plot("studio", &[])), None);
        let odd = told(&plot("moonbase", &[("garden_v2", "{}"), ("garden_v1", r#"{"seed":1,"kind":"triffid"}"#), ("pine_crowns_v1", "")])).unwrap();
        assert!(odd.contains("\"moonbase\"") && odd.contains("2 plants (") && odd.contains("a plant from a newer SketchCraft"), "{odd}");
    }

    #[test]
    fn a_lamp_in_lumens_is_as_bright_as_a_bulb_of_as_many() {
        let s = built(&plot("", &[]));
        let m = s.mats.iter().find(|m| m.kind == Kind::Light).unwrap();
        // what it sends out all round, against a bulb's: a face sends pi times its brightness and size
        let area = 10.0 * (6.0_f32 * 6.0 + 3.0 * 3.0).sqrt();
        let out = crate::look::luminance(m.color) * m.glow * area * std::f32::consts::PI;
        let bulb = crate::look::luminance(crate::trace::WARM) * crate::trace::BULB * 4.0 * std::f32::consts::PI;
        assert!((out / bulb - 1.0).abs() < 0.05, "{out} {bulb}");
        assert!(m.color.x > m.color.z);
    }
}
