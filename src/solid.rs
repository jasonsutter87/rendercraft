//! Which glass is solid (#95): a vase, a bottle, a glass block. Light bends in those, and their colour deepens with how thick
//! they are; a window's pane is drawn as one thin sheet, which looks the same and is faster.

use crate::trace::{Corners, Tri};
use glam::Vec3;
use std::collections::HashMap;

/// Glass with less than this from side to side is a pane, in metres.
const PANE: f32 = 0.03;
/// Something hollow with thin walls (a vase) is solid glass if it's no longer than this. Anything longer is a building's.
const LONGEST: f32 = 1.2;
/// How far solid glass is drawn in on every side, so that it doesn't share its bottom with the table it stands on: light on
/// its way out would meet only one of the two.
const IN: f32 = 0.0006;
/// More triangles of glass than this aren't gone through.
const MOST: usize = 2_000_000;

/// Finds the solid ones among the triangles `glass` (places in `tris`), turns them to face out, and draws them in a little.
/// `metre`: how long a metre is in the numbers of the model.
pub fn find(tris: &mut [Tri], corners: &mut [Corners], glass: &[usize], metre: f32) -> Vec<usize> {
    if glass.is_empty() || glass.len() > MOST {
        return vec![];
    }
    // corners at the same place are the same corner
    let grid = 1e4 / metre;
    let mut spots: HashMap<[i64; 3], u32> = HashMap::new();
    let ends: Vec<[u32; 3]> = glass.iter().map(|&i| {
        let t = &tris[i];
        [t.a, t.a + t.e1, t.a + t.e2].map(|p| {
            let next = spots.len() as u32;
            *spots.entry((p * grid).to_array().map(|v| v.round() as i64)).or_insert(next)
        })
    }).collect();
    let mut edges: HashMap<(u32, u32), Vec<(u32, bool)>> = HashMap::new();
    for (n, e) in ends.iter().enumerate() {
        for (a, b) in [(e[0], e[1]), (e[1], e[2]), (e[2], e[0])] {
            edges.entry((a.min(b), a.max(b))).or_default().push((n as u32, a < b));
        }
    }
    let mut seen = vec![false; glass.len()];
    let mut solid = vec![];
    for start in 0..glass.len() {
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        // all that hangs together, each turned the way its neighbour is
        let (mut piece, mut closed) = (vec![(start, false)], true);
        let mut turned: HashMap<usize, bool> = HashMap::from([(start, false)]);
        let mut at = 0;
        while at < piece.len() {
            let (n, over) = piece[at];
            at += 1;
            let e = ends[n];
            for (a, b) in [(e[0], e[1]), (e[1], e[2]), (e[2], e[0])] {
                let both = &edges[&(a.min(b), a.max(b))];
                // (not gone past: a file can hang any number of them on one edge, and it isn't solid anyway)
                if both.len() != 2 || a == b {
                    closed = false;
                    continue;
                }
                for &(o, up) in both.iter().filter(|o| o.0 as usize != n) {
                    let o = o as usize;
                    // (two that go the same way along the edge they share face opposite ways)
                    let must = over ^ (up == (a < b));
                    match turned.get(&o) {
                        Some(t) => closed &= *t == must,
                        None => {
                            turned.insert(o, must);
                            seen[o] = true;
                            piece.push((o, must));
                        }
                    }
                }
            }
        }
        if !closed || piece.len() < 4 {
            continue;
        }
        let all = || piece.iter().map(|&(n, over)| (&tris[glass[n]], if over { -1.0 } else { 1.0 }));
        let (lo, hi) = all().flat_map(|(t, _)| [t.a, t.a + t.e1, t.a + t.e2]).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let middle = (lo + hi) * 0.5;
        let volume: f32 = all().map(|(t, s)| s * (t.a - middle).dot(t.e1.cross(t.e2)) / 6.0).sum();
        let area: f32 = all().map(|(t, _)| t.e1.cross(t.e2).length() * 0.5).sum();
        // from side to side, the way its biggest triangle faces
        let Some(facing) = all().map(|(t, _)| t.e1.cross(t.e2)).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).and_then(Vec3::try_normalize) else { continue };
        let (near, far) = all().flat_map(|(t, _)| [t.a, t.a + t.e1, t.a + t.e2]).map(|p| facing.dot(p - middle)).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let walls = 2.0 * volume.abs() / area.max(f32::MIN_POSITIVE);
        if far - near < PANE * metre || (walls < PANE * metre && (hi - lo).max_element() > LONGEST * metre) {
            continue;
        }
        let small = Vec3::ONE - Vec3::splat(2.0 * IN * metre) / (hi - lo).max(Vec3::splat(PANE * metre * 0.5));
        for (n, over) in piece {
            let t = &mut tris[glass[n]];
            (t.a, t.e1, t.e2) = (middle + (t.a - middle) * small, t.e1 * small, t.e2 * small);
            if over ^ (volume < 0.0) {
                (t.e1, t.e2) = (t.e2, t.e1);
                let c = &mut corners[t.id as usize];
                c.normals.swap(1, 2);
                c.uv.swap(1, 2);
            }
            solid.push(glass[n]);
        }
    }
    solid
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A box as triangles, some of them turned the wrong way.
    pub fn boxed(lo: Vec3, hi: Vec3, tris: &mut Vec<Tri>, corners: &mut Vec<Corners>) {
        let p = |i: usize| Vec3::new([lo.x, hi.x][i & 1], [lo.y, hi.y][i >> 1 & 1], [lo.z, hi.z][i >> 2]);
        for (n, f) in [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].into_iter().enumerate() {
            for [a, b, c] in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
                let (b, c) = if n % 2 == 1 { (c, b) } else { (b, c) };
                let (e1, e2) = (p(b) - p(a), p(c) - p(a));
                tris.push(Tri { a: p(a), e1, e2, mat: 0, id: corners.len() as u32 });
                corners.push(Corners { normals: [e1.cross(e2).normalize(); 3], uv: Default::default() });
            }
        }
    }

    #[test]
    fn a_hundred_thousand_on_one_edge_are_soon_done_with() {
        let mut t: Vec<Tri> = (0..100_000).map(|i| Tri { a: Vec3::ZERO, e1: Vec3::Z, e2: Vec3::new(1.0 + i as f32 * 0.01, 1.0, 0.0), mat: 0, id: i }).collect();
        let mut c: Vec<Corners> = t.iter().map(|_| Corners { normals: [Vec3::X; 3], uv: Default::default() }).collect();
        let glass: Vec<usize> = (0..t.len()).collect();
        let since = std::time::Instant::now();
        assert!(find(&mut t, &mut c, &glass, 1.0).is_empty() && since.elapsed().as_secs() < 10, "{:?}", since.elapsed());
        println!("the fan took {:?}", since.elapsed());
    }

    #[test]
    fn a_block_is_solid_and_a_pane_is_not() {
        let found = |all: &[(Vec3, Vec3)], leave: usize, metre: f32| {
            let (mut t, mut c) = (vec![], vec![]);
            all.iter().for_each(|b| boxed(b.0 * metre, b.1 * metre, &mut t, &mut c));
            t.truncate(t.len() - leave);
            let glass: Vec<usize> = (0..t.len()).collect();
            let solid = find(&mut t, &mut c, &glass, metre);
            (solid.len(), t)
        };
        let block = (Vec3::ZERO, Vec3::new(0.2, 0.1, 0.3));
        let pane = (Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.012, 2.0));
        for metre in [1.0, 1000.0] {
            let (n, t) = found(&[block, pane], 0, metre);
            assert_eq!(n, 12);
            // all of them face out now, and it stands a hair above what's under it
            let middle = block.1 * 0.5 * metre;
            assert!(t[..12].iter().all(|t| t.e1.cross(t.e2).dot(t.a - middle) > 0.0));
            assert!(t[..12].iter().all(|t| t.a.z > 0.0 && t.a.z < 0.3 * metre));
            assert_eq!(t[12].a, pane.0 * metre);
        }
        // one that's open, and a pane that lies aslant is still a pane
        assert_eq!(found(&[block], 1, 1.0).0, 0);
        let (mut t, mut c) = (vec![], vec![]);
        boxed(pane.0, pane.1, &mut t, &mut c);
        let q = glam::Quat::from_rotation_z(0.7);
        t.iter_mut().for_each(|t| (t.a, t.e1, t.e2) = (q * t.a, q * t.e1, q * t.e2));
        assert!(find(&mut t, &mut c, &(0..12).collect::<Vec<_>>(), 1.0).is_empty());
    }
}
