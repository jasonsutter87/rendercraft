//! Nothing real has a perfectly sharp edge. Boxes in a model are drawn with the edges rounded, so they catch the light, and
//! cushions are drawn plump. The model itself isn't changed.

use glam::{DMat3, DVec3, Vec3};

/// One side of a box as it is drawn: which of the faces given it stands in for, and its triangles with their normals.
pub struct Patch {
    pub of: usize,
    pub triangles: Vec<([DVec3; 3], [Vec3; 3])>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    /// so wide a rounding (metres)
    Round(f64),
    /// cloth over filling
    Plump,
}

struct Box3 {
    middle: DVec3,
    /// its axes, as columns
    axes: DMat3,
    half: DVec3,
}

/// A face: the loop around it (about its normal), the holes in it (the other way about), and its normal.
pub type Face<'a> = (&'a [DVec3], &'a [Vec<DVec3>], DVec3);

/// The box these faces make, if that's what they are: all square to each other, and filling it.
/// Cushions are often a box with a smaller one on top, so cloth may leave some of it empty.
fn as_box(faces: &[Face], filled: f64) -> Option<Box3> {
    if !(6..=14).contains(&faces.len()) {
        return None;
    }
    let z = faces.first()?.2.try_normalize()?;
    let x = faces.iter().map(|f| f.2).find(|n| n.dot(z).abs() < 0.01)?.try_normalize()?;
    let axes = DMat3::from_cols(x, z.cross(x), z);
    let square = |n: DVec3| (axes.transpose() * n).abs().max_element() > 0.9995;
    if !faces.iter().all(|f| f.2.try_normalize().is_some_and(square)) {
        return None;
    }
    let (mut lo, mut hi, mut volume) = (DVec3::INFINITY, DVec3::NEG_INFINITY, 0.0);
    let from = faces[0].0.first()?;
    for outer in faces.iter().flat_map(|f| std::iter::once(f.0).chain(f.1.iter().map(Vec::as_slice))) {
        for p in outer {
            let q = axes.transpose() * *p;
            (lo, hi) = (lo.min(q), hi.max(q));
        }
        // (of the cones from one point to every face)
        for w in outer.get(1..)?.windows(2) {
            volume += (outer[0] - from).dot((w[0] - from).cross(w[1] - from)) / 6.0;
        }
    }
    let size = hi - lo;
    (size.min_element() > 1e-4 && volume / size.element_product() > filled && volume / size.element_product() < 1.0001).then(|| Box3 { middle: axes * ((lo + hi) * 0.5), axes, half: size * 0.5 })
}

/// Where to cut a side of half-length `h` with `r` of it rounded at each end: `round` pieces in the rounding, `flat` between.
fn cuts(h: f64, r: f64, round: usize, flat: usize) -> Vec<f64> {
    let mut out: Vec<f64> = (0..round).map(|i| -h + r * (1.0 - (std::f64::consts::FRAC_PI_4 * (1.0 - i as f64 / round as f64)).tan())).collect();
    out.extend((0..=flat).map(|i| (r - h) + 2.0 * (h - r) * i as f64 / flat as f64));
    out.extend((0..round).map(|i| h - r * (1.0 - (std::f64::consts::FRAC_PI_4 * (i + 1) as f64 / round as f64).tan())));
    out
}

/// The same box with soft edges, if these faces are one. `seed`: so that no two cushions have the same creases.
pub fn soften(faces: &[Face], edge: Edge, seed: u64) -> Option<Vec<Patch>> {
    let b = as_box(faces, if edge == Edge::Plump { 0.8 } else { 0.999 })?;
    let thin = b.half.min_element();
    let r = match edge {
        Edge::Round(r) => r.min(thin * 0.4),
        Edge::Plump => (thin * 0.5).min(0.045),
    };
    // a cushion bulges where it's broadest, and stays within the box it was drawn as
    let t = b.half.to_array().iter().position(|h| *h == thin).unwrap_or(2);
    let bulge = if edge == Edge::Plump { (thin * 0.3).min(0.03) } else { 0.0 };
    let a = (seed % 628) as f64 / 100.0;
    let shape = |p: DVec3| -> DVec3 {
        let inner = b.half - r;
        let core = p.clamp(-inner, inner);
        let mut q = core + (p - core).normalize_or_zero() * r;
        if bulge > 0.0 {
            let (u, v) = ((t + 1) % 3, (t + 2) % 3);
            let (x, y) = (q[u] / b.half[u], q[v] / b.half[v]);
            let full = ((1.0 - x * x) * (1.0 - y * y)).max(0.0).powf(0.6);
            // gentle creases, a hand's width apart
            let crease = 0.12 * ((q[u] * 21.0 + a).sin() * (q[v] * 17.0 + a * 1.7).sin() + 0.6 * (q[u] * 9.0 - q[v] * 13.0 + a * 2.3).sin());
            q[t] *= 1.0 - bulge / thin * (1.0 - full * (0.8 + crease));
        }
        q
    };
    let (round, flat) = if edge == Edge::Plump { (4, 10) } else { (2, 1) };
    let mut out = Vec::new();
    for axis in 0..3 {
        for side in [-1.0, 1.0] {
            let n = b.axes.col(axis) * side;
            let of = faces.iter().enumerate().filter(|(_, f)| f.2.dot(n) > 0.9).max_by(|a, b| area(a.1 .0).total_cmp(&area(b.1 .0)))?.0;
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let at = |x: f64, y: f64| {
                let mut p = DVec3::ZERO;
                (p[axis], p[u], p[v]) = (b.half[axis] * side, x.clamp(-b.half[u], b.half[u]), y.clamp(-b.half[v], b.half[v]));
                shape(p)
            };
            let (xs, ys) = (cuts(b.half[u], r, round, flat), cuts(b.half[v], r, round, flat));
            let e = r * 0.02;
            let corner = |x: f64, y: f64| {
                let n = (at(x + e, y) - at(x - e, y)).cross(at(x, y + e) - at(x, y - e)) * side;
                (b.middle + b.axes * at(x, y), (b.axes * n).normalize_or(b.axes.col(axis) * side).as_vec3())
            };
            let grid: Vec<Vec<(DVec3, Vec3)>> = xs.iter().map(|x| ys.iter().map(|y| corner(*x, *y)).collect()).collect();
            let mut triangles = Vec::with_capacity(2 * (xs.len() - 1) * (ys.len() - 1));
            for i in 1..xs.len() {
                for j in 1..ys.len() {
                    let q = [grid[i - 1][j - 1], grid[i][j - 1], grid[i][j], grid[i - 1][j]];
                    for [a, b, c] in if side > 0.0 { [[0, 1, 2], [0, 2, 3]] } else { [[0, 2, 1], [0, 3, 2]] } {
                        triangles.push(([q[a].0, q[b].0, q[c].0], [q[a].1, q[b].1, q[c].1]));
                    }
                }
            }
            out.push(Patch { of, triangles });
        }
    }
    Some(out)
}

fn area(p: &[DVec3]) -> f64 {
    p.windows(2).fold(DVec3::ZERO, |sum, w| sum + (w[0] - p[0]).cross(w[1] - p[0])).length()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_faces(size: DVec3, turn: DMat3) -> Vec<(Vec<DVec3>, DVec3)> {
        let mut out = vec![];
        for axis in 0..3 {
            for side in [0.0, 1.0] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let mut loop_: Vec<DVec3> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].iter().map(|(x, y)| {
                    let mut p = DVec3::ZERO;
                    (p[axis], p[u], p[v]) = (side * size[axis], x * size[u], y * size[v]);
                    turn * p
                }).collect();
                if side == 0.0 {
                    loop_.reverse();
                }
                out.push((loop_, turn.col(axis) * (side * 2.0 - 1.0)));
            }
        }
        out
    }
    fn lent(f: &[(Vec<DVec3>, DVec3)]) -> Vec<Face<'_>> {
        f.iter().map(|(p, n)| (&p[..], &[][..], *n)).collect()
    }

    #[test]
    fn a_softened_box_is_closed_faces_out_and_stays_in_its_place() {
        let size = DVec3::new(0.6, 0.5, 0.18);
        let turn = DMat3::from_rotation_z(0.4);
        let f = box_faces(size, turn);
        for edge in [Edge::Round(0.003), Edge::Plump] {
            let patches = soften(&lent(&f), edge, 7).unwrap();
            assert_eq!(patches.len(), 6);
            let mut volume = 0.0;
            let mut sides = std::collections::HashMap::new();
            for (t, n) in patches.iter().flat_map(|p| &p.triangles) {
                volume += t[0].dot(t[1].cross(t[2])) / 6.0;
                let flat = (t[1] - t[0]).cross(t[2] - t[0]).normalize().as_vec3();
                assert!(n.iter().all(|n| n.dot(flat) > 0.7), "{edge:?}: {n:?} on {flat}");
                let key = t.map(|p| (p * 1e6).round().as_i64vec3());
                for i in 0..3 {
                    let (a, b) = (key[i], key[(i + 1) % 3]);
                    *sides.entry(if a.to_array() < b.to_array() { (a, b) } else { (b, a) }).or_insert(0) += if a.to_array() < b.to_array() { 1 } else { -1 };
                }
                for p in t {
                    let q = turn.transpose() * *p;
                    assert!(q.cmpge(DVec3::splat(-1e-9)).all() && q.cmple(size + 1e-9).all(), "{edge:?}: {q}");
                }
            }
            assert!(sides.values().all(|n| *n == 0), "{edge:?} has a gap");
            let kept = volume / size.element_product();
            assert!(if edge == Edge::Plump { (0.7..0.97).contains(&kept) } else { (0.999..1.0).contains(&kept) }, "{edge:?} keeps {kept}");
        }
    }

    #[test]
    fn only_boxes_are_softened() {
        let mut f = box_faces(DVec3::ONE, DMat3::IDENTITY);
        assert!(soften(&lent(&f[..5]), Edge::Plump, 0).is_none());
        f[0].0[0].x -= 0.3;
        f[0].1 = DVec3::new(-1.0, 0.2, 0.0);
        assert!(soften(&lent(&f), Edge::Round(0.003), 0).is_none());
    }
}
