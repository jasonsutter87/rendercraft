//! Smooth bodies from rounded parts: each part is a distance field, they are blended into one, and the surface of the blend is
//! turned into triangles (surface nets), each corner moved onto the true surface and given the field's own direction as its normal.

use glam::{Mat3, Vec3};

pub enum Part {
    /// a rod that is `ra` thick at `a` and `rb` at `b`
    Rod { a: Vec3, b: Vec3, ra: f32, rb: f32 },
    /// an egg: its middle, which way its axes lie (columns) and how far it goes along each
    Egg { c: Vec3, axes: Mat3, r: Vec3 },
    /// upright, a skirt: its middle, how high it goes above and below it, and how wide at the top and the bottom
    Skirt { c: Vec3, half: f32, top: f32, bottom: f32 },
}

pub struct Blend {
    pub part: Part,
    /// what it is part of (for colouring)
    pub group: u32,
    /// how softly it joins what's before it
    pub soft: f32,
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

impl Part {
    pub fn dist(&self, p: Vec3) -> f32 {
        match self {
            Part::Rod { a, b, ra, rb } => {
                let ba = *b - *a;
                let t = ((p - *a).dot(ba) / ba.length_squared().max(1e-9)).clamp(0.0, 1.0);
                (p - (*a + ba * t)).length() - (ra + (rb - ra) * t)
            }
            Part::Egg { c, axes, r } => {
                let q = axes.transpose() * (p - *c);
                let k0 = (q / *r).length();
                let k1 = (q / (*r * *r)).length();
                if k1 < 1e-9 { -r.min_element() } else { k0 * (k0 - 1.0) / k1 }
            }
            Part::Skirt { c, half, top, bottom } => {
                let q = p - *c;
                let t = (q.z / half * 0.5 + 0.5).clamp(0.0, 1.0);
                let radius = bottom + (top - bottom) * t;
                let side = Vec3::new(q.x, q.y, 0.0).length() - radius;
                let cap = q.z.abs() - half;
                let (a, b) = (side.max(0.0), cap.max(0.0));
                side.max(cap).min(0.0) + (a * a + b * b).sqrt()
            }
        }
    }
}

/// The blend of all parts, standing on z = 0 (nothing goes below it).
pub fn field(parts: &[Blend], p: Vec3) -> f32 {
    let mut d = f32::MAX;
    for b in parts {
        let e = b.part.dist(p);
        d = if d == f32::MAX { e } else { smin(d, e, b.soft) };
    }
    d.max(-p.z)
}

/// The group of the part nearest a point.
pub fn nearest(parts: &[Blend], p: Vec3) -> u32 {
    parts.iter().map(|b| (b.part.dist(p), b.group)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |b| b.1)
}

pub fn gradient(parts: &[Blend], p: Vec3, e: f32) -> Vec3 {
    let f = |d: Vec3| field(parts, p + d);
    Vec3::new(f(Vec3::X * e) - f(-Vec3::X * e), f(Vec3::Y * e) - f(-Vec3::Y * e), f(Vec3::Z * e) - f(-Vec3::Z * e))
}

pub struct Mesh {
    pub points: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
}

/// The surface of the blend inside the box `lo..hi`, with corners `h` apart.
pub fn surface(parts: &[Blend], lo: Vec3, hi: Vec3, h: f32) -> Mesh {
    let n = ((hi - lo) / h).ceil().as_ivec3() + 2;
    let (nx, ny, nz) = (n.x as usize, n.y as usize, n.z as usize);
    let at = |i: usize, j: usize, k: usize| lo + Vec3::new(i as f32, j as f32, k as f32) * h;
    let idx = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let mut value = vec![0.0f32; nx * ny * nz];
    // (blocks the surface is clearly far from aren't looked at point by point)
    const B: usize = 4;
    let reach = h * B as f32 * 0.5 * 1.74;
    for bk in (0..nz).step_by(B) {
        for bj in (0..ny).step_by(B) {
            for bi in (0..nx).step_by(B) {
                let (ei, ej, ek) = ((bi + B).min(nx), (bj + B).min(ny), (bk + B).min(nz));
                let mid = at(bi, bj, bk) + Vec3::splat(B as f32 * 0.5 * h);
                let d = field(parts, mid);
                let far = d.abs() > reach * 2.2;
                for k in bk..ek {
                    for j in bj..ej {
                        for i in bi..ei {
                            value[idx(i, j, k)] = if far { d.signum() * h * 4.0 } else { field(parts, at(i, j, k)) };
                        }
                    }
                }
            }
        }
    }
    let mut cell = vec![u32::MAX; nx * ny * nz];
    let mut points = vec![];
    for k in 0..nz - 1 {
        for j in 0..ny - 1 {
            for i in 0..nx - 1 {
                let c: [f32; 8] = std::array::from_fn(|m| value[idx(i + (m & 1), j + (m >> 1 & 1), k + (m >> 2 & 1))]);
                let inside = c.iter().filter(|v| **v < 0.0).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                // the mean of where the cell's edges cross the surface
                let (mut sum, mut cnt) = (Vec3::ZERO, 0.0);
                for (a, b) in [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)] {
                    if (c[a] < 0.0) != (c[b] < 0.0) {
                        let t = c[a] / (c[a] - c[b]);
                        let pa = at(i + (a & 1), j + (a >> 1 & 1), k + (a >> 2 & 1));
                        let pb = at(i + (b & 1), j + (b >> 1 & 1), k + (b >> 2 & 1));
                        sum += pa.lerp(pb, t);
                        cnt += 1.0;
                    }
                }
                cell[idx(i, j, k)] = points.len() as u32;
                points.push(sum / cnt);
            }
        }
    }
    // each edge that crosses the surface is a quad of the four cells round it
    let mut quads: Vec<[u32; 4]> = vec![];
    for k in 1..nz - 1 {
        for j in 1..ny - 1 {
            for i in 1..nx - 1 {
                let here = value[idx(i, j, k)] < 0.0;
                let get = |i: usize, j: usize, k: usize| cell[idx(i, j, k)];
                if here != (value[idx(i + 1, j, k)] < 0.0) {
                    quads.push([get(i, j - 1, k - 1), get(i, j, k - 1), get(i, j, k), get(i, j - 1, k)]);
                }
                if here != (value[idx(i, j + 1, k)] < 0.0) {
                    quads.push([get(i - 1, j, k - 1), get(i - 1, j, k), get(i, j, k), get(i, j, k - 1)]);
                }
                if here != (value[idx(i, j, k + 1)] < 0.0) {
                    quads.push([get(i - 1, j - 1, k), get(i, j - 1, k), get(i, j, k), get(i - 1, j, k)]);
                }
            }
        }
    }
    // each corner onto the surface, and the way the field goes there
    let mut normals = Vec::with_capacity(points.len());
    for p in points.iter_mut() {
        for _ in 0..2 {
            let g = gradient(parts, *p, h * 0.3).normalize_or(Vec3::Z);
            *p -= g * field(parts, *p).clamp(-h, h);
        }
        p.z = p.z.max(0.0);
        normals.push(gradient(parts, *p, h * 0.3).normalize_or(Vec3::Z));
    }
    let mut tris = vec![];
    for q in quads {
        if q.contains(&u32::MAX) {
            continue;
        }
        for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
            let [a, b, c] = t.map(|i| points[i as usize]);
            let face = (b - a).cross(c - a);
            let out = normals[t[0] as usize] + normals[t[1] as usize] + normals[t[2] as usize];
            // (the quads are wound either way: turn each to face out)
            tris.push(if face.dot(out) >= 0.0 { t } else { [t[0], t[2], t[1]] });
        }
    }
    Mesh { points, normals, tris }
}
