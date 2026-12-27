use super::sheet;
use super::*;
use super::grass::{density, thinned, DENSITIES, GRASS_TILES};
use crate::trace::Card;
use glam::Vec3;
use std::path::PathBuf;

/// Where the contact sheets go: the folder in SHAPES_OUT.
fn out() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var("SHAPES_OUT").ok()?);
    std::fs::create_dir_all(&dir).unwrap();
    Some(dir)
}

/// Which things to draw: the ids in SHAPES_ONLY (comma between), or everything of the group.
fn wanted(group: Group) -> Vec<&'static str> {
    let only = std::env::var("SHAPES_ONLY").unwrap_or_default();
    LIBRARY.iter().filter(|e| e.group == group && (only.is_empty() || only.split(',').any(|o| o == e.id))).map(|e| e.id).collect()
}

fn portraits(group: Group, ground: Vec3) {
    let (Some(dir), Ok(card)) = (out(), Card::open()) else { return println!("no folder or no graphics card: not drawn") };
    let (size, samples) = (std::env::var("SHAPES_SIZE").ok().and_then(|s| s.parse().ok()).unwrap_or(300), std::env::var("SHAPES_SAMPLES").ok().and_then(|s| s.parse().ok()).unwrap_or(48));
    for id in wanted(group) {
        let s = make(id).unwrap();
        sheet::portrait(&card, &s, size, samples, ground).save(dir.join(format!("{id}.png"))).unwrap();
    }
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_furniture() {
    portraits(Group::Furniture, Vec3::splat(0.3));
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_people() {
    portraits(Group::People, Vec3::splat(0.3));
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_plants() {
    portraits(Group::Plants, Vec3::new(0.06, 0.1, 0.03));
}

#[test]
#[ignore = "draws on the graphics card; set SHAPES_OUT to a folder"]
fn contact_sheet_of_plants_in_the_sketch() {
    let (Some(dir), Ok(card)) = (out(), Card::open()) else { return println!("no folder or no graphics card: not drawn") };
    for id in wanted(Group::Plants) {
        let r = make(id).unwrap().rough;
        let normal = |t: &[Vec3; 3]| [(t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z); 3];
        let s = Shape {
            tris: r.iter().map(|t| t.0).collect(),
            normals: r.iter().map(|t| normal(&t.0)).collect(),
            uv: vec![[glam::Vec2::ZERO; 3]; r.len()],
            mat: (0..r.len() as u32).collect(),
            mats: r.iter().map(|t| crate::trace::Mat { color: t.1, rough: 0.9, ..Default::default() }).collect(),
            pictures: vec![],
            rough: vec![],
        };
        sheet::portrait(&card, &s, 260, 24, Vec3::splat(0.3)).save(dir.join(format!("{id} in the sketch.png"))).unwrap();
    }
}

/// Everything in the library, made once for all the tests that look at it.
fn all() -> &'static Vec<(&'static Entry, Shape)> {
    static ALL: std::sync::OnceLock<Vec<(&'static Entry, Shape)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| LIBRARY.iter().map(|e| (e, make(e.id).unwrap_or_else(|| panic!("{} makes nothing", e.id)))).collect())
}

fn span(s: &Shape) -> (Vec3, Vec3) {
    sheet::span(s)
}

#[test]
fn every_id_in_the_library_makes_a_shape_and_ids_are_not_repeated() {
    let ids: std::collections::HashSet<_> = LIBRARY.iter().map(|e| e.id).collect();
    assert_eq!(ids.len(), LIBRARY.len());
    assert_eq!(all().len(), LIBRARY.len());
    assert!(make("no such thing").is_none());
}

#[test]
fn numbers_are_finite_and_normals_are_of_length_one() {
    for (e, s) in all() {
        for (i, t) in s.tris.iter().enumerate() {
            assert!(t.iter().all(|p| p.is_finite()), "{}: triangle {i} isn't finite", e.id);
            for n in s.normals[i] {
                assert!(n.is_finite() && (n.length() - 1.0).abs() < 1e-3, "{}: a normal of length {}", e.id, n.length());
            }
            assert!(s.uv[i].iter().all(|u| u.is_finite()));
        }
    }
}

#[test]
fn indexes_are_in_range_and_the_lists_are_as_long_as_each_other() {
    for (e, s) in all() {
        assert!(s.normals.len() == s.tris.len() && s.uv.len() == s.tris.len() && s.mat.len() == s.tris.len(), "{}", e.id);
        assert!(s.mat.iter().all(|m| (*m as usize) < s.mats.len()), "{}: a material is out of range", e.id);
        for m in &s.mats {
            for i in [m.picture, m.rough_map, m.metal_map, m.normal_map].into_iter().flatten() {
                assert!((i as usize) < s.pictures.len(), "{}: a picture is out of range", e.id);
            }
        }
    }
}

#[test]
fn things_stand_on_the_ground_and_are_a_sensible_height() {
    for (e, s) in all() {
        let (lo, hi) = span(s);
        assert!(lo.z > -0.003 && lo.z < 0.03, "{} starts at z = {}", e.id, lo.z);
        let height = hi.z - lo.z;
        assert!(height > e.height * 0.7 && height < e.height * 1.4, "{} is {height} m, expected about {}", e.id, e.height);
    }
}

#[test]
fn shapes_keep_to_their_budgets_and_have_a_small_stand_in() {
    for (e, s) in all() {
        assert!(!s.tris.is_empty() && s.tris.len() <= e.budget, "{} has {} triangles of {}", e.id, s.tris.len(), e.budget);
        assert!(!s.rough.is_empty() && s.rough.len() <= MOST_ROUGH, "{} has a stand-in of {}", e.id, s.rough.len());
        assert!(s.rough.iter().all(|(t, c)| t.iter().all(|p| p.is_finite()) && c.is_finite()));
    }
}

#[test]
fn a_tree_in_the_sketch_stands_on_a_whole_trunk() {
    for kind in ["tree-pine", "tree-pine-young", "tree-broadleaf", "tree-birch", "tree-olive"] {
        let s = make(kind).unwrap();
        let bark = s.rough[0].1;
        let wood: Vec<_> = s.rough.iter().filter(|t| t.1 == bark).map(|t| t.0).collect();
        let crown = s.rough.iter().filter(|t| t.1 != bark).flat_map(|t| t.0).map(|p| p.z).fold(f32::MAX, f32::min);
        // no gap from the ground to the crown
        for i in 0..20 {
            let z = 0.01 + crown.max(0.3) * i as f32 / 20.0;
            assert!(wood.iter().any(|t| t.iter().any(|p| p.z <= z) && t.iter().any(|p| p.z >= z)), "{kind} has a gap in its trunk at {z}");
        }
        // and one sees its outside
        let t = wood[0];
        let (n, middle) = ((t[1] - t[0]).cross(t[2] - t[0]), (t[0] + t[1] + t[2]) / 3.0);
        assert!(n.dot(middle.with_z(0.0)) > 0.0, "{kind} is inside out");
    }
}

#[test]
fn a_shape_is_the_same_each_time_it_is_made() {
    for (e, s) in all() {
        let again = make(e.id).unwrap();
        assert!(s.tris == again.tris && s.normals == again.normals && s.mat == again.mat, "{} came out differently", e.id);
    }
    assert!(grass_tile(5).tris == grass_tile(5).tris);
    assert!(walking("person-man", 0.3).unwrap().tris == walking("person-man", 0.3).unwrap().tris);
}

#[test]
fn a_grass_tile_is_small_even_all_round_and_leaves_no_bare_edge() {
    for which in 0..GRASS_TILES {
        let g = grass_tile(which);
        assert!(g.tris.len() as f32 >= 8_000.0 * density(which / 4) && g.tris.len() <= 15_000, "tile {which} has {} triangles", g.tris.len());
        let (lo, hi) = span(&g);
        assert!(lo.z > -0.001 && hi.z < 0.5);
        // (blades lean over an edge, but a tile's roots are in its square)
        assert!(g.tris.iter().all(|t| t[0].x.abs() < 0.5 + 0.45 && t[0].y.abs() < 0.5 + 0.45));
        // blades are evenly spread, wrapping at the edges: no cell of a coarse grid is much emptier than the rest
        // (with fewer blades it takes bigger cells to tell)
        let n = if density(which / 4) > 0.45 { 8 } else { 3 };
        let mut cells = vec![0u32; n * n];
        for t in g.tris.iter().filter(|t| t[0].z < 0.002) {
            let (x, y) = ([t[0].x, t[0].y].map(|v| (((v + 0.5) * n as f32).max(0.0) as usize).min(n - 1))).into();
            cells[y * n + x] += 1;
        }
        let mean = cells.iter().sum::<u32>() as f32 / (n * n) as f32;
        assert!(cells.iter().all(|c| *c as f32 > mean * 0.4 && (*c as f32) < mean * 1.9), "tile {which}: {cells:?}");
    }
    assert!(thinned(1.0) == 0 && thinned(0.0) == DENSITIES - 1 && (0..20).all(|i| thinned(i as f32 / 20.0) >= thinned((i + 1) as f32 / 20.0)));
    // the same one comes back for the number past the last
    assert!(grass_tile(0).tris == grass_tile(GRASS_TILES).tris);
}

#[test]
fn a_walk_ends_where_it_began() {
    for e in LIBRARY.iter().filter(|e| e.walks) {
        let (a, b) = (walking(e.id, 0.0).unwrap(), walking(e.id, 1.0).unwrap());
        assert!(a.tris == b.tris, "{}", e.id);
        let (p, q) = (people::walking_ankles(e.id, 0.0).unwrap(), people::walking_ankles(e.id, 0.999).unwrap());
        assert!(p[0].distance(q[0]) < 0.02 * STRIDE && p[1].distance(q[1]) < 0.02 * STRIDE, "{}: {p:?} {q:?}", e.id);
        // the other leg is half a loop behind
        let (h, m) = (people::walking_ankles(e.id, 0.5).unwrap(), people::walking_ankles(e.id, 0.0).unwrap());
        assert!((h[0].y - m[1].y).abs() < 1e-4 && (h[1].y - m[0].y).abs() < 1e-4, "{}", e.id);
    }
    assert!(walking("person-child", 0.0).is_none() && walking("tree-birch", 0.0).is_none());
}

#[test]
fn a_foot_on_the_ground_does_not_slide() {
    for e in LIBRARY.iter().filter(|e| e.walks) {
        // (the left foot is down for the first 0.6 of the loop, the right for 0.5 to 1.1)
        let step = |leg: usize, from: f32, to: f32| {
            let (a, b) = (people::walking_ankles(e.id, from).unwrap()[leg], people::walking_ankles(e.id, to).unwrap()[leg]);
            // seen from the body, the ground goes backward (+y) by the stride for each loop
            assert!((b.y - a.y - STRIDE * (to - from)).abs() < 1e-3, "{} leg {leg}: {from} to {to} moved {}", e.id, b.y - a.y);
            assert!((b.z - a.z).abs() < 1e-4 && (b.x - a.x).abs() < 1e-4);
        };
        step(0, 0.02, 0.55);
        step(0, 0.2, 0.3);
        step(1, 0.52, 1.05);
        step(1, 0.7, 0.9);
        // and the foot in the air is off the ground
        assert!(people::walking_ankles(e.id, 0.8).unwrap()[0].z > people::walking_ankles(e.id, 0.3).unwrap()[0].z + 0.03);
    }
}

#[test]
fn a_walking_figure_stands_on_the_ground_in_every_phase() {
    for e in LIBRARY.iter().filter(|e| e.walks) {
        for i in 0..8 {
            let s = walking(e.id, i as f32 / 8.0).unwrap();
            let (lo, hi) = span(&s);
            assert!(lo.z > -0.003 && lo.z < 0.02, "{} phase {i}: lowest {}", e.id, lo.z);
            assert!(hi.z > e.height * 0.85 && hi.z < e.height * 1.1, "{} phase {i}: highest {}", e.id, hi.z);
            assert!(s.tris.len() <= e.budget);
        }
    }
}

#[test]
fn a_sitting_figure_has_its_seat_at_forty_five_centimetres() {
    for id in ["person-man-sitting", "person-woman-sitting"] {
        let s = make(id).unwrap();
        // the underside of the thighs, where it sits
        let under = s.tris.iter().flatten().filter(|p| p.x.abs() < 0.12 && p.y > -0.2 && p.y < 0.05 && p.z > 0.2).map(|p| p.z).fold(f32::MAX, f32::min);
        assert!((under - 0.45).abs() < 0.03, "{id}: sits at {under}");
    }
}

#[test]
#[ignore = "prints how many triangles each thing has and how long it took"]
fn report_sizes_and_times() {
    for e in LIBRARY {
        let t = std::time::Instant::now();
        let s = make(e.id).unwrap();
        let (lo, hi) = span(&s);
        println!("{:<22} {:>7} triangles {:>4} stand-in {:>6.0} ms  size {:.2} x {:.2} x {:.2}", e.id, s.tris.len(), s.rough.len(), t.elapsed().as_secs_f64() * 1000.0, hi.x - lo.x, hi.y - lo.y, hi.z - lo.z);
    }
    for which in [0, 4, 8, 2, 6, 10, 3] {
        let t = std::time::Instant::now();
        let s = grass_tile(which);
        println!("grass tile {:<11} {:>7} triangles {:>4} stand-in {:>6.0} ms", which, s.tris.len(), s.rough.len(), t.elapsed().as_secs_f64() * 1000.0);
    }
    for phase in [0.0, 0.3] {
        let t = std::time::Instant::now();
        let s = walking("person-man-broad", phase).unwrap();
        println!("walking broad {phase:<8} {:>7} triangles {:>6.0} ms", s.tris.len(), t.elapsed().as_secs_f64() * 1000.0);
    }
}

#[test]
fn the_parts_of_a_tile_make_up_the_whole() {
    use super::{grass_part, groundcover_part, litter_part, TILE_PARTS};
    let kinds: [fn(Option<u32>) -> super::Shape; 4] = [|p| grass_part(2, p), |p| grass_part(7, p), |p| groundcover_part(0, p), |p| litter_part(1, p)];
    for make in kinds {
        let whole = make(None).tris.len();
        assert!(whole > 1000 && whole < 40_000, "{whole}");
        assert_eq!((0..TILE_PARTS * TILE_PARTS).map(|p| make(Some(p)).tris.len()).sum::<usize>(), whole);
    }
}
