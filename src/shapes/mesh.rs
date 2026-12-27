//! Triangles as they're made: a shape grows in a `Builder`, and `Shape` is what comes out.

use super::Shape;
use crate::trace::{Mat, Picture};
use glam::{Vec2, Vec3};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct Builder {
    pub tris: Vec<[Vec3; 3]>,
    pub normals: Vec<[Vec3; 3]>,
    pub uv: Vec<[Vec2; 3]>,
    pub mat: Vec<u32>,
}

impl Builder {
    pub fn tri(&mut self, p: [Vec3; 3], n: [Vec3; 3], uv: [Vec2; 3], mat: u32) {
        self.tris.push(p);
        self.normals.push(n);
        self.uv.push(uv);
        self.mat.push(mat);
    }

    /// A triangle with its own flat face, and no picture.
    pub fn flat(&mut self, p: [Vec3; 3], mat: u32) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Z);
        self.tri(p, [n; 3], [Vec2::ZERO; 3], mat);
    }

    /// A quad of four corners in order round it, smooth with the normals given.
    pub fn quad(&mut self, p: [Vec3; 4], n: [Vec3; 4], uv: [Vec2; 4], mat: u32) {
        self.tri([p[0], p[1], p[2]], [n[0], n[1], n[2]], [uv[0], uv[1], uv[2]], mat);
        self.tri([p[0], p[2], p[3]], [n[0], n[2], n[3]], [uv[0], uv[2], uv[3]], mat);
    }

    /// A tube along a line of points, a radius at each. Its picture goes round (`across` times) and along (`per_metre` for
    /// each metre). Closed at the end if `cap`.
    pub fn tube(&mut self, pts: &[Vec3], radii: &[f32], sides: usize, mat: u32, (across, per_metre): (f32, f32), cap: bool) {
        if pts.len() < 2 {
            return;
        }
        let tangent = |i: usize| (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Z);
        let mut e1 = {
            let t = tangent(0);
            t.cross(if t.z.abs() < 0.9 { Vec3::Z } else { Vec3::X }).normalize()
        };
        let mut rings: Vec<(Vec<Vec3>, Vec<Vec3>, f32)> = vec![];
        let mut along = 0.0;
        for i in 0..pts.len() {
            let t = tangent(i);
            // (carried along the line, so a ring doesn't twist)
            e1 = (e1 - t * e1.dot(t)).normalize_or(e1);
            let e2 = t.cross(e1);
            if i > 0 {
                along += pts[i].distance(pts[i - 1]);
            }
            let dirs: Vec<Vec3> = (0..=sides).map(|j| {
                let a = j as f32 / sides as f32 * std::f32::consts::TAU;
                e1 * a.cos() + e2 * a.sin()
            }).collect();
            let ps = dirs.iter().map(|d| pts[i] + *d * radii[i]).collect();
            rings.push((ps, dirs, along));
        }
        for w in rings.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            for j in 0..sides {
                let uv = |ring: &(Vec<Vec3>, Vec<Vec3>, f32), j: usize| Vec2::new(j as f32 / sides as f32 * across, ring.2 * per_metre);
                self.tri([a.0[j], a.0[j + 1], b.0[j]], [a.1[j], a.1[j + 1], b.1[j]], [uv(a, j), uv(a, j + 1), uv(b, j)], mat);
                self.tri([a.0[j + 1], b.0[j + 1], b.0[j]], [a.1[j + 1], b.1[j + 1], b.1[j]], [uv(a, j + 1), uv(b, j + 1), uv(b, j)], mat);
            }
        }
        if cap {
            let last = rings.last().unwrap();
            let c = *pts.last().unwrap();
            let n = tangent(pts.len() - 1);
            for j in 0..sides {
                self.tri([c, last.0[j], last.0[j + 1]], [n; 3], [Vec2::ZERO; 3], mat);
            }
        }
    }

    /// Everything put the other way round, and moved.
    pub fn place(&mut self, from: usize, turn: glam::Mat3, by: Vec3) {
        for i in from..self.tris.len() {
            self.tris[i] = self.tris[i].map(|p| turn * p + by);
            self.normals[i] = self.normals[i].map(|n| (turn * n).normalize_or(Vec3::Z));
        }
    }

    /// Leaves out all that came after the first `n` triangles.
    pub fn cut(&mut self, n: usize) {
        self.tris.truncate(n);
        self.normals.truncate(n);
        self.uv.truncate(n);
        self.mat.truncate(n);
    }

    pub fn len(&self) -> usize {
        self.tris.len()
    }

    /// The lowest and highest corner.
    pub fn span(&self) -> (Vec3, Vec3) {
        self.tris.iter().flatten().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
    }

    pub fn into_shape(self, mats: Vec<Mat>, pictures: Vec<Picture>, rough: Vec<([Vec3; 3], Vec3)>) -> Shape {
        Shape { tris: self.tris, normals: self.normals, uv: self.uv, mat: self.mat, mats, pictures, rough }
    }
}

/// The colour a material looks to be from far off: its own, times the average of its picture.
pub fn seen_colour(m: &Mat, pictures: &[Picture]) -> Vec3 {
    let Some(p) = m.picture.and_then(|i| pictures.get(i as usize)).filter(|p| !p.px.is_empty()) else { return m.color };
    m.color * (p.px.iter().copied().sum::<Vec3>() / p.px.len() as f32)
}

/// A stand-in with at most `most` triangles: corners that fall in the same cell of a grid are made one, and the grid is
/// coarsened until it's few enough. Each triangle keeps the colour its first one had.
pub fn cluster(tris: &[[Vec3; 3]], colours: &[Vec3], most: usize) -> Vec<([Vec3; 3], Vec3)> {
    if tris.is_empty() {
        return vec![];
    }
    let (lo, hi) = tris.iter().flatten().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let mut cell = ((hi - lo).max_element() / 24.0).max(1e-3);
    loop {
        let out = cluster_at(tris, colours, lo, cell);
        if out.len() <= most || cell > (hi - lo).max_element() * 2.0 {
            return out.into_iter().take(most).collect();
        }
        cell *= 1.2;
    }
}

fn cluster_at(tris: &[[Vec3; 3]], colours: &[Vec3], lo: Vec3, cell: f32) -> Vec<([Vec3; 3], Vec3)> {
    let mut ids: HashMap<[i32; 3], usize> = HashMap::new();
    let mut sums: Vec<(Vec3, f32)> = vec![];
    let key = |p: Vec3| ((p - lo) / cell).floor().to_array().map(|v| v as i32);
    let mut corner = |p: Vec3| {
        let i = *ids.entry(key(p)).or_insert_with(|| {
            sums.push((Vec3::ZERO, 0.0));
            sums.len() - 1
        });
        sums[i].0 += p;
        sums[i].1 += 1.0;
        i
    };
    let mut seen: BTreeSet<[usize; 3]> = BTreeSet::new();
    let mut out: Vec<([usize; 3], Vec3)> = vec![];
    for (t, c) in tris.iter().zip(colours) {
        let k = t.map(&mut corner);
        if k[0] == k[1] || k[1] == k[2] || k[0] == k[2] {
            continue;
        }
        let mut sorted = k;
        sorted.sort_unstable();
        if seen.insert(sorted) {
            out.push((k, *c));
        }
    }
    out.into_iter().map(|(k, c)| (k.map(|i| sums[i].0 / sums[i].1), c)).collect()
}

/// A trunk or a limb for a stand-in: a tube along these points, in at most `parts` straight pieces.
pub fn stick(into: &mut Vec<([Vec3; 3], Vec3)>, pts: &[Vec3], radii: &[f32], colour: Vec3, sides: usize, parts: usize) {
    if pts.len() < 2 {
        return;
    }
    let parts = parts.min(pts.len() - 1);
    let way = (pts[pts.len() - 1] - pts[0]).normalize_or(Vec3::Z);
    let e1 = way.cross(if way.z.abs() < 0.9 { Vec3::Z } else { Vec3::X }).normalize_or(Vec3::Y);
    let e2 = way.cross(e1);
    let point = |i: usize, j: usize| {
        let (k, a) = (i * (pts.len() - 1) / parts, j as f32 / sides as f32 * std::f32::consts::TAU);
        let p = pts[k] + (e1 * a.cos() + e2 * a.sin()) * radii[k];
        p.with_z(p.z.max(0.0))
    };
    for (i, j) in (0..parts).flat_map(|i| (0..sides).map(move |j| (i, j))) {
        let (a, b, c, d) = (point(i, j), point(i, j + 1), point(i + 1, j + 1), point(i + 1, j));
        into.extend([([a, b, c], colour), ([a, c, d], colour)]);
    }
}

/// A rounded blob of triangles, for a stand-in: `rings` bands from pole to pole.
pub fn blob(into: &mut Vec<([Vec3; 3], Vec3)>, at: Vec3, radii: Vec3, colour: Vec3, rings: usize) {
    let sides = rings * 2;
    let point = |i: usize, j: usize| {
        let (a, b) = (i as f32 / rings as f32 * std::f32::consts::PI, j as f32 / sides as f32 * std::f32::consts::TAU);
        at + Vec3::new(a.sin() * b.cos(), a.sin() * b.sin(), a.cos()) * radii
    };
    for i in 0..rings {
        for j in 0..sides {
            let (a, b, c, d) = (point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1));
            if i > 0 {
                into.push(([a, b, d], colour));
            }
            if i + 1 < rings {
                into.push(([b, c, d], colour));
            }
        }
    }
}
