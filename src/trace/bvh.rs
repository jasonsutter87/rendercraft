//! Triangles in a tree of boxes, so a ray meets only the few near it. (From SketchCraft's pt.rs; the card does the looking.)

use glam::Vec3;

#[derive(Clone, Copy)]
pub struct Tri {
    pub a: Vec3,
    pub e1: Vec3,
    pub e2: Vec3,
    pub mat: u32,
    /// its place in the list it was made in: the tree puts triangles in another order
    pub id: u32,
}

#[derive(Clone, Copy)]
pub struct Aabb {
    pub lo: Vec3,
    pub hi: Vec3,
}

impl Aabb {
    fn empty() -> Self {
        Aabb { lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN) }
    }
    fn grow(&mut self, p: Vec3) {
        self.lo = self.lo.min(p);
        self.hi = self.hi.max(p);
    }
    fn join(&mut self, b: &Aabb) {
        self.lo = self.lo.min(b.lo);
        self.hi = self.hi.max(b.hi);
    }
    fn area(&self) -> f32 {
        let d = (self.hi - self.lo).max(Vec3::ZERO);
        2.0 * (d.x * d.y + d.y * d.z + d.z * d.x)
    }
}

pub struct Node {
    pub b: Aabb,
    /// leaf: first triangle and count; inner: left child index (right = left + 1), count 0
    pub start: u32,
    pub count: u32,
}

pub struct Bvh {
    pub nodes: Vec<Node>,
    pub tris: Vec<Tri>,
}

/// How many triangles a box may hold without being split, and how many slices the cost of a split is tried at.
const LEAF: usize = 4;
const BINS: usize = 12;
/// More than this are split in halves even if it doesn't pay: a ray that meets the box looks at each of them.
const CROWD: usize = 64;

/// Where to cut the bins in two, by the surface area heuristic: the cheapest cut, if cutting costs less than `whole` (the
/// cost of not cutting).
fn cheapest_cut(bb: &[Aabb; BINS], bc: &[usize; BINS], whole: f32) -> Option<usize> {
    let (mut best, mut best_cost) = (0, f32::MAX);
    for split in 1..BINS {
        let (mut l, mut r) = (Aabb::empty(), Aabb::empty());
        let (mut lc, mut rc) = (0, 0);
        for k in 0..split {
            if bc[k] > 0 {
                l.join(&bb[k]);
                lc += bc[k];
            }
        }
        for k in split..BINS {
            if bc[k] > 0 {
                r.join(&bb[k]);
                rc += bc[k];
            }
        }
        if lc == 0 || rc == 0 {
            continue;
        }
        let cost = l.area() * lc as f32 + r.area() * rc as f32;
        if cost < best_cost {
            best_cost = cost;
            best = split;
        }
    }
    (best != 0 && best_cost < whole).then_some(best)
}

impl Bvh {
    pub fn build(mut tris: Vec<Tri>) -> Bvh {
        let n = tris.len();
        let bounds = |t: &Tri| {
            let mut b = Aabb::empty();
            b.grow(t.a);
            b.grow(t.a + t.e1);
            b.grow(t.a + t.e2);
            b
        };
        let mut boxes: Vec<Aabb> = tris.iter().map(bounds).collect();
        let mut cent: Vec<Vec3> = boxes.iter().map(|b| (b.lo + b.hi) * 0.5).collect();
        let mut nodes = vec![Node { b: Aabb::empty(), start: 0, count: n as u32 }];
        let mut stack = vec![0usize];
        while let Some(ni) = stack.pop() {
            let (s, c) = (nodes[ni].start as usize, nodes[ni].count as usize);
            let mut b = Aabb::empty();
            let mut cb = Aabb::empty();
            for i in s..s + c {
                b.join(&boxes[i]);
                cb.grow(cent[i]);
            }
            nodes[ni].b = b;
            if c <= LEAF {
                continue;
            }
            // binned SAH on the widest centroid axis
            let ext = cb.hi - cb.lo;
            let axis = if ext.x >= ext.y && ext.x >= ext.z { 0 } else if ext.y >= ext.z { 1 } else { 2 };
            if ext[axis] < 1e-7 && c <= CROWD {
                continue;
            }
            let mut bb = [Aabb::empty(); BINS];
            let mut bc = [0usize; BINS];
            let bin = |p: Vec3| (((p[axis] - cb.lo[axis]) / ext[axis] * BINS as f32) as usize).min(BINS - 1);
            for i in s..s + c {
                let k = bin(cent[i]);
                bb[k].join(&boxes[i]);
                bc[k] += 1;
            }
            // (splitting doesn't pay: leaf)
            let best = Some(()).filter(|_| ext[axis] >= 1e-7).and_then(|_| cheapest_cut(&bb, &bc, b.area() * c as f32));
            if best.is_none() && c <= CROWD {
                continue;
            }
            // partition in place
            let (mut i, mut j) = (s, s + c);
            while let Some(best) = best.filter(|_| i < j) {
                if bin(cent[i]) < best {
                    i += 1;
                } else {
                    j -= 1;
                    tris.swap(i, j);
                    boxes.swap(i, j);
                    cent.swap(i, j);
                }
            }
            if best.is_none() {
                i = s + c / 2;
            }
            let left = nodes.len();
            nodes.push(Node { b: Aabb::empty(), start: s as u32, count: (i - s) as u32 });
            nodes.push(Node { b: Aabb::empty(), start: i as u32, count: (s + c - i) as u32 });
            nodes[ni].start = left as u32;
            nodes[ni].count = 0;
            stack.push(left);
            stack.push(left + 1);
        }
        Bvh { nodes, tris }
    }

    /// The nearest thing a ray meets: how far, and which triangle. For the few rays asked here; the card draws.
    pub fn hit(&self, o: Vec3, d: Vec3) -> Option<(f32, usize)> {
        let inv = d.map(|v| 1.0 / if v.abs() < 1e-9 { 1e-9 } else { v });
        let reach = |n: &Node, far: f32| {
            let (a, b) = ((n.b.lo - o) * inv, (n.b.hi - o) * inv);
            let (near, end) = (a.min(b).max_element(), a.max(b).min_element());
            end >= near.max(0.0) && near < far
        };
        let mut best: Option<(f32, usize)> = None;
        let mut todo = vec![0usize];
        while let Some(n) = todo.pop().and_then(|i| self.nodes.get(i)) {
            let far = best.map_or(f32::MAX, |b| b.0);
            if !reach(n, far) {
                continue;
            }
            if n.count == 0 && !self.tris.is_empty() {
                todo.extend([n.start as usize, n.start as usize + 1]);
            }
            for i in n.start as usize..(n.start + n.count) as usize {
                let t = &self.tris[i];
                let p = d.cross(t.e2);
                let k = 1.0 / t.e1.dot(p);
                let s = o - t.a;
                let q = s.cross(t.e1);
                let (u, v, at) = (s.dot(p) * k, d.dot(q) * k, t.e2.dot(q) * k);
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && at > 1e-4 && at < best.map_or(f32::MAX, |b| b.0) {
                    best = Some((at, i));
                }
            }
        }
        best
    }

    /// Levels of boxes in boxes.
    pub fn depth(&self) -> usize {
        let (mut deepest, mut todo) = (0, vec![(0usize, 1usize)]);
        while let Some((i, d)) = todo.pop() {
            let Some(n) = self.nodes.get(i) else { continue };
            deepest = deepest.max(d);
            if n.count == 0 && n.start as usize > i {
                todo.extend([(n.start as usize, d + 1), (n.start as usize + 1, d + 1)]);
            }
        }
        deepest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crowd_in_one_place_is_split_and_all_of_it_is_still_there() {
        let one = |x: f32, id| Tri { a: Vec3::new(x, 0.0, 0.0), e1: Vec3::Y, e2: Vec3::Z, mat: 0, id };
        // (all the same; and big ones that lie over each other)
        for spread in [0.0, 1e-4] {
            let b = Bvh::build((0..5000).map(|i| one(i as f32 * spread, i)).collect());
            assert!(b.nodes.iter().all(|n| n.count as usize <= CROWD) && b.depth() < 32, "{}", b.depth());
            assert_eq!(b.nodes.iter().map(|n| n.count).sum::<u32>(), 5000);
            assert_eq!(b.tris.iter().map(|t| t.id).collect::<std::collections::HashSet<_>>().len(), 5000);
            assert!((b.hit(Vec3::new(-1.0, 0.2, 0.2), Vec3::X).unwrap().0 - 1.0).abs() < 1e-5);
        }
    }
}
