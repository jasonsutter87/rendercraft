//! Things placed in a scene: many copies of a few shapes. Each shape is on the graphics card once, with a tree of boxes of its
//! own; a copy only says where, which way round, how big and what tint. So a lawn of a million blades is a few hundred copies
//! of a tile, and moving a thing is a matter of a few numbers.

use super::{Bvh, Corners, Mat, Picture, Tri};
use glam::{Affine3A, Mat3, Vec3};
use std::sync::Arc;

/// Something that can be placed, ready for the tracer: in metres, standing on z = 0 at its own origin.
pub struct Shape {
    pub bvh: Bvh,
    /// by `Tri::id`
    pub corners: Vec<Corners>,
    /// (their pictures are places in `pictures`)
    pub mats: Vec<Mat>,
    pub pictures: Vec<Picture>,
}

impl Shape {
    pub fn new(tris: Vec<Tri>, corners: Vec<Corners>, mats: Vec<Mat>, pictures: Vec<Picture>) -> Shape {
        Shape { bvh: Bvh::build(tris), corners, mats, pictures }
    }

    /// The box round it. (Infinite and empty if there's nothing in it.)
    pub fn extent(&self) -> (Vec3, Vec3) {
        match self.bvh.nodes.first() {
            Some(n) if !self.bvh.tris.is_empty() => (n.b.lo, n.b.hi),
            _ => (Vec3::INFINITY, Vec3::NEG_INFINITY),
        }
    }
}

/// One copy of a shape.
#[derive(Clone)]
pub struct Copy {
    pub shape: Arc<Shape>,
    /// from the shape's own space to the world
    pub at: Affine3A,
    /// what its colours are multiplied by, 0 to 1
    pub tint: Vec3,
}

impl Copy {
    /// Can it be drawn? (Squashed flat, or somewhere that isn't a place, it can't.)
    pub fn sound(&self) -> bool {
        self.at.is_finite() && self.at.matrix3.determinant().abs() > 1e-12 && !self.shape.bvh.tris.is_empty()
    }

    /// The box round it in the world.
    pub fn extent(&self) -> (Vec3, Vec3) {
        let (lo, hi) = self.shape.extent();
        let corner = |i: u32| self.at.transform_point3(Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }));
        (0..8).map(corner).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| (a.min(p), b.max(p)))
    }

    /// How far along a ray it's met, which way it faces there, and which of its triangles that is.
    pub fn hit(&self, o: Vec3, d: Vec3) -> Option<(f32, Vec3, usize)> {
        let back = self.at.inverse();
        let (t, i) = self.shape.bvh.hit(back.transform_point3(o), back.transform_vector3(d))?;
        let tri = &self.shape.bvh.tris[i];
        let n = (Mat3::from(back.matrix3).transpose() * tri.e1.cross(tri.e2)).normalize_or(-d);
        Some((t, if n.dot(d) > 0.0 { -n } else { n }, i))
    }
}

/// The nearest of the copies a ray meets: how far, which way it faces there, which copy, and which of its triangles.
pub fn hit(all: &[Copy], o: Vec3, d: Vec3) -> Option<(f32, Vec3, usize, usize)> {
    let inv = d.map(|v| 1.0 / if v.abs() < 1e-9 { 1e-9 } else { v });
    let mut best: Option<(f32, Vec3, usize, usize)> = None;
    for (i, c) in all.iter().enumerate().filter(|(_, c)| c.sound()) {
        let (lo, hi) = c.extent();
        let (a, b) = ((lo - o) * inv, (hi - o) * inv);
        let (near, end) = (a.min(b).max_element(), a.max(b).min_element());
        if end < near.max(0.0) || best.is_some_and(|b| near > b.0) {
            continue;
        }
        if let Some((t, n, tri)) = c.hit(o, d).filter(|h| best.is_none_or(|b| h.0 < b.0)) {
            best = Some((t, n, i, tri));
        }
    }
    best
}

/// The most copies there can be: a big lawn, and all that stands on it.
pub const MOST_COPIES: usize = 60_000;
/// How many boxes the shader can put aside while it looks through the copies: its `stack` in `closest`.
const STACK: usize = 32;

fn row(v: Vec3, w: u32) -> [u32; 4] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), w]
}

/// Boxes round things, in boxes: (from, to, where, how many). With none, `where` is the first of the two boxes in it; with
/// one, it's a place in `order`, which says which of the things it is.
struct Tree {
    boxes: Vec<(Vec3, Vec3, u32, u32)>,
    order: Vec<usize>,
}

impl Tree {
    /// Round things with these boxes (one at least).
    fn round(of: &[(Vec3, Vec3)]) -> Tree {
        let mut order: Vec<usize> = (0..of.len()).collect();
        let (mut boxes, mut todo) = (vec![(Vec3::ZERO, Vec3::ZERO, 0u32, 0u32)], vec![(0usize, 0usize, of.len())]);
        // (halved by how many there are, the long way across: they're much of a size, and it can never be deeper than the stack)
        while let Some((b, from, to)) = todo.pop() {
            let (lo, hi) = order[from..to].iter().map(|i| of[*i]).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), (lo, hi)| (a.min(lo), b.max(hi)));
            if to - from == 1 {
                boxes[b] = (lo, hi, from as u32, 1);
                continue;
            }
            let middle = |i: usize| (of[i].0 + of[i].1) * 0.5;
            let (a, z) = order[from..to].iter().map(|i| middle(*i)).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), m| (a.min(m), b.max(m)));
            let axis = (z - a).max_position();
            let half = (from + to) / 2;
            order[from..to].select_nth_unstable_by(half - from, |i, j| middle(*i)[axis].total_cmp(&middle(*j)[axis]).then(i.cmp(j)));
            let left = boxes.len();
            boxes.extend([(Vec3::ZERO, Vec3::ZERO, 0, 0); 2]);
            boxes[b] = (lo, hi, left as u32, 0);
            todo.extend([(left, from, half), (left + 1, half, to)]);
        }
        debug_assert!(usize::BITS as usize - of.len().leading_zeros() as usize <= STACK);
        Tree { boxes, order }
    }
}

/// Copies to be looked for many times, as for every pixel of a picture.
pub struct Placed<'a> {
    all: &'a [Copy],
    /// which of them are drawn, and boxes round those
    shown: Vec<usize>,
    tree: Option<Tree>,
}

impl<'a> Placed<'a> {
    pub fn new(all: &'a [Copy]) -> Placed<'a> {
        let shown: Vec<usize> = (0..all.len()).filter(|i| all[*i].sound()).take(MOST_COPIES).collect();
        let tree = (!shown.is_empty()).then(|| Tree::round(&shown.iter().map(|i| all[*i].extent()).collect::<Vec<_>>()));
        Placed { all, shown, tree }
    }

    /// The nearest a ray meets before `far` that a section hasn't cut away: how far, which copy, and which of its triangles.
    pub fn hit(&self, o: Vec3, d: Vec3, mut far: f32, cut: Option<super::Cut>) -> Option<(f32, usize, usize)> {
        let tree = self.tree.as_ref()?;
        let inv = d.map(|v| 1.0 / if v.abs() < 1e-9 { 1e-9 } else { v });
        let (mut best, mut todo) = (None, vec![0usize]);
        while let Some((lo, hi, start, count)) = todo.pop().map(|b| tree.boxes[b]) {
            let (a, b) = ((lo - o) * inv, (hi - o) * inv);
            let (near, end) = (a.min(b).max_element(), a.max(b).min_element());
            if end < near.max(0.0) || near > far {
                continue;
            }
            if count == 0 {
                todo.extend([start as usize, start as usize + 1]);
                continue;
            }
            let which = self.shown[tree.order[start as usize]];
            let mut from = 0.0;
            while let Some((t, _, tri)) = self.all[which].hit(o + d * from, d) {
                from += t;
                if from >= far {
                    break;
                }
                if !cut.is_some_and(|c| c.removes(o + d * from)) {
                    (far, best) = (from, Some((from, which, tri)));
                    break;
                }
                from += 1e-4;
            }
        }
        best
    }
}

/// The copies as the shader reads them: a tree of boxes round them, 2 rows each, and 4 rows for each copy. `root`: where the
/// tree of each one's shape starts among the boxes on the card; None if it isn't there, and then it's left out. And how many
/// rows the tree takes.
pub fn rows(all: &[Copy], root: impl Fn(&Arc<Shape>) -> Option<u32>) -> (Vec<[u32; 4]>, u32) {
    let shown: Vec<(&Copy, u32, (Vec3, Vec3))> = all.iter().filter(|c| c.sound()).take(MOST_COPIES).filter_map(|c| Some((c, root(&c.shape)?, c.extent()))).collect();
    if shown.is_empty() {
        return (vec![], 0);
    }
    let Tree { boxes, order } = Tree::round(&shown.iter().map(|s| s.2).collect::<Vec<_>>());
    let tree = boxes.iter().flat_map(|(lo, hi, start, count)| [row(*lo, *start), row(*hi, *count)]);
    let copies = order.iter().flat_map(|i| {
        let (c, root, _) = &shown[*i];
        let back = c.at.inverse();
        let m = Mat3::from(back.matrix3).transpose();
        let t = Vec3::from(back.translation);
        let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let tint = u32::from_le_bytes([part(c.tint.x), part(c.tint.y), part(c.tint.z), 255]);
        [row(m.x_axis, t.x.to_bits()), row(m.y_axis, t.y.to_bits()), row(m.z_axis, t.z.to_bits()), [*root, tint, 0, 0]]
    });
    (tree.chain(copies).collect(), boxes.len() as u32 * 2)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use glam::{Quat, Vec2};

    /// A box of a size, standing on the floor.
    pub fn block(size: Vec3, mat: Mat) -> Arc<Shape> {
        let (mut tris, mut corners) = (vec![], vec![]);
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let n = Vec3::AXES[axis] * side;
                let u = Vec3::AXES[(axis + 1) % 3];
                let v = n.cross(u);
                let p = |a: f32, b: f32| ((n + u * a + v * b) * 0.5 + Vec3::Z * 0.5) * size;
                for [a, b, c] in [[p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)], [p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)]] {
                    tris.push(Tri { a, e1: b - a, e2: c - a, mat: 0, id: corners.len() as u32 });
                    corners.push(Corners { normals: [n; 3], uv: [Vec2::ZERO; 3] });
                }
            }
        }
        Arc::new(Shape::new(tris, corners, vec![mat], vec![]))
    }

    pub fn copy(shape: &Arc<Shape>, at: Vec3, turn: f32, scale: f32) -> Copy {
        Copy { shape: shape.clone(), at: Affine3A::from_scale_rotation_translation(Vec3::splat(scale), Quat::from_rotation_z(turn), at), tint: Vec3::ONE }
    }

    #[test]
    fn a_ray_meets_the_nearest_copy_where_it_stands() {
        let b = block(Vec3::new(1.0, 2.0, 1.0), Mat::default());
        // (a quarter round, so it's 2 wide; and twice as big)
        let all = [copy(&b, Vec3::new(0.0, 10.0, 0.0), std::f32::consts::FRAC_PI_2, 2.0), copy(&b, Vec3::new(0.0, 5.0, 0.0), 0.0, 1.0)];
        let (t, n, which, _) = hit(&all, Vec3::new(0.0, 0.0, 0.5), Vec3::Y).unwrap();
        assert!((t - 4.0).abs() < 1e-4 && which == 1 && n.distance(-Vec3::Y) < 1e-5, "{t} {n} {which}");
        // past the near one, at the wide one's end
        let (t, n, which, _) = hit(&all, Vec3::new(1.5, 0.0, 0.5), Vec3::Y).unwrap();
        assert!((t - 9.0).abs() < 1e-4 && which == 0 && n.distance(-Vec3::Y) < 1e-5, "{t} {n} {which}");
        assert!(hit(&all, Vec3::new(2.5, 0.0, 0.5), Vec3::Y).is_none());
        // looked for by the boxes round them, it's the same; and what a section takes away isn't met
        let boxed = Placed::new(&all);
        assert!(boxed.hit(Vec3::new(0.0, 0.0, 0.5), Vec3::Y, f32::MAX, None).is_some_and(|h| (h.0 - 4.0).abs() < 1e-4 && h.1 == 1));
        assert!(boxed.hit(Vec3::new(0.0, 0.0, 0.5), Vec3::Y, 3.0, None).is_none());
        let cut = crate::trace::Cut { toward: -Vec3::Y, at: -7.0 };
        assert!(boxed.hit(Vec3::new(0.0, 0.0, 0.5), Vec3::Y, f32::MAX, Some(cut)).is_some_and(|h| h.0 > 7.0 && h.1 == 0));
        let mut flat = all[0].clone();
        flat.at.matrix3 *= 0.0;
        assert!(!flat.sound() && hit(&[flat], Vec3::new(0.0, 0.0, 0.5), Vec3::Y).is_none());
    }

    #[test]
    fn every_copy_is_in_the_tree_once_and_inside_its_boxes() {
        let b = block(Vec3::ONE, Mat::default());
        for n in [1usize, 2, 3, 7, 1000] {
            let all: Vec<Copy> = (0..n).map(|i| copy(&b, Vec3::new((i % 40) as f32 * 1.3, (i / 40) as f32 * 1.7, 0.0), i as f32, 1.0)).collect();
            let (rows, tree) = rows(&all, |_| Some(5));
            assert_eq!(rows.len(), tree as usize + n * 4);
            let f = |r: [u32; 4]| Vec3::new(f32::from_bits(r[0]), f32::from_bits(r[1]), f32::from_bits(r[2]));
            let (mut seen, mut todo, mut deepest) = (vec![0; n], vec![(0usize, Vec3::NEG_INFINITY, Vec3::INFINITY, 1)], 0);
            while let Some((b, lo, hi, deep)) = todo.pop() {
                let (l, h) = (rows[b * 2], rows[b * 2 + 1]);
                assert!(f(l).cmpge(lo - 1e-3).all() && f(h).cmple(hi + 1e-3).all());
                deepest = deepest.max(deep);
                if h[3] == 0 {
                    todo.extend([(l[3] as usize, f(l), f(h), deep + 1), (l[3] as usize + 1, f(l), f(h), deep + 1)]);
                } else {
                    (l[3]..l[3] + h[3]).for_each(|i| seen[i as usize] += 1);
                }
            }
            assert!(seen.iter().all(|s| *s == 1) && deepest <= STACK, "{deepest}");
            assert!((0..n).all(|i| rows[tree as usize + i * 4 + 3][0] == 5));
        }
        // one whose shape isn't on the card is left out, and nothing at all is nothing
        assert_eq!(rows(&[copy(&b, Vec3::ZERO, 0.0, 1.0)], |_| None), (vec![], 0));
    }
}
