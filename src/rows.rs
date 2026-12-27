//! Plants along a path (#86): the places that were clicked, one after the other, and what stands along them. How far apart,
//! how big and which way round differ from plant to plant by chance, so that it looks grown and not set out with a ruler;
//! a hedge is the exception, and goes from end to end.

use crate::props::{chance, rough, shape, SIZES};
use crate::setup::usual;
use crate::shapes::{Group, LIBRARY};
use crate::trace::placed::Copy;
use crate::trace::Scene;
use glam::{Affine3A, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

pub const MOST_ROWS: usize = 32;
/// The most places on a path, and the most plants along one.
pub const MOST_PLACES: usize = 100;
const MOST_PLANTS: usize = 1_000;
pub const SPACINGS: RangeInclusive<f32> = 0.2..=20.0;
/// How far to the side of the path a plant can be (metres).
pub const ASIDE: RangeInclusive<f32> = 0.0..=10.0;
/// How far above and below the path the ground is looked for.
const REACH: f32 = 6.0;
const HEDGE: &str = "hedge";

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Row {
    pub path: Vec<Vec3>,
    /// which plants (`shapes::LIBRARY`), each as likely as the others
    pub kinds: Vec<String>,
    /// metres from one to the next, more or less
    pub spacing: f32,
    /// how much that differs, 0 (evenly) to 1
    #[serde(default)]
    pub uneven: f32,
    /// how far to the side they may be, metres
    #[serde(default)]
    pub aside: f32,
    /// how much they're turned, 0 (all the same way) to 1 (any)
    #[serde(default = "one")]
    pub turned: f32,
    #[serde(default = "one")]
    pub size: f32,
    /// how much their sizes differ, 0 to 1
    #[serde(default)]
    pub sizes: f32,
    /// another number, another arrangement
    #[serde(default)]
    pub seed: u32,
    /// not drawn, for now
    #[serde(default)]
    pub hidden: bool,
}

fn one() -> f32 {
    1.0
}

/// Can it be planted along a path?
pub fn grows(kind: &str) -> bool {
    LIBRARY.iter().any(|e| e.id == kind && e.group == Group::Plants)
}

/// How high the ground is at a place near this height: the model's, or the open ground.
fn ground(s: &Scene, lands: &[Copy], p: Vec3) -> f32 {
    // (from above first, but not through a roof that's over it: the nearest of what's there)
    let mut from = p + Vec3::Z * REACH;
    let mut best = crate::land::height(lands, p.truncate()).filter(|z| (z - p.z).abs() < REACH);
    for _ in 0..16 {
        let Some((t, _)) = s.bvh.hit(from, -Vec3::Z) else { break };
        let z = from.z - t;
        if z < p.z - REACH {
            break;
        }
        if best.is_none_or(|b| (z - p.z).abs() < (b - p.z).abs()) {
            best = Some(z);
        }
        from.z = z - 1e-3;
    }
    best.unwrap_or(p.z)
}

impl Row {
    pub fn new(kinds: &[&str]) -> Row {
        Row { path: vec![], kinds: kinds.iter().map(|k| k.to_string()).collect(), spacing: 4.0, uneven: 0.5, aside: 0.8, turned: 1.0, size: 1.0, sizes: 0.3, seed: 0, hidden: false }
    }

    pub fn sane(&self) -> bool {
        let part = [self.uneven, self.turned, self.sizes].iter().all(|v| (0.0..=1.0).contains(v));
        part && self.path.len() <= MOST_PLACES
            && self.path.iter().all(|p| p.to_array().into_iter().all(usual))
            && self.kinds.len() <= LIBRARY.len() * 2
            && self.kinds.iter().all(|k| k.len() <= 100)
            && SPACINGS.contains(&self.spacing)
            && ASIDE.contains(&self.aside)
            && SIZES.contains(&self.size)
    }

    fn long(&self) -> f32 {
        self.path.windows(2).map(|w| w[0].distance(w[1])).sum()
    }

    /// The place this far along, and which way the path goes there.
    fn along(&self, mut far: f32) -> Option<(Vec3, Vec3)> {
        let mut last = None;
        for w in self.path.windows(2) {
            let (len, way) = (w[0].distance(w[1]), (w[1] - w[0]).with_z(0.0).normalize_or(Vec3::X));
            if len > 1e-4 {
                if far <= len {
                    return Some((w[0].lerp(w[1], far.max(0.0) / len), way));
                }
                last = Some((w[1], way));
            }
            far -= len;
        }
        last
    }

    /// All that stands along it.
    pub fn copies(&self, s: &Scene, lands: &[Copy]) -> Vec<Copy> {
        self.plants(s, lands).into_iter().filter_map(|(kind, at, tint)| Some(Copy { shape: shape(kind)?, at, tint })).collect()
    }

    /// The same for the sketch: something simple for each.
    pub fn stand_ins(&self, s: &Scene, lands: &[Copy]) -> Vec<Vec<([Vec3; 3], [f32; 3])>> {
        self.plants(s, lands).into_iter().map(|(kind, at, _)| rough(kind).into_iter().map(|(t, c)| (t.map(|v| at.transform_point3(v)), c)).collect()).collect()
    }

    /// Which plants, and where.
    fn plants(&self, s: &Scene, lands: &[Copy]) -> Vec<(&str, Affine3A, Vec3)> {
        let kinds: Vec<&str> = self.kinds.iter().map(String::as_str).filter(|k| grows(k)).collect();
        if self.hidden || self.path.len() < 2 || kinds.is_empty() {
            return vec![];
        }
        let roll = |i: i32, which: u32| chance(i, 7, which.wrapping_add(self.seed.wrapping_mul(1009)));
        let differ = |i: i32, which: u32| roll(i, which) * 2.0 - 1.0;
        let hedge = kinds == [HEDGE];
        let put = |at: Vec3, turn: f32, size: Vec3, i: i32| {
            let tint = Vec3::ONE - Vec3::new(0.14, 0.08, 0.16) * roll(i, 6);
            (Affine3A::from_scale_rotation_translation(size, Quat::from_rotation_z(turn), at.with_z(ground(s, lands, at))), tint)
        };
        if hedge {
            // (whole pieces along each straight part, made to fit it)
            let straight = self.path.windows(2).filter(|w| w[0].distance(w[1]) > 0.05);
            let all = straight.flat_map(|w| {
                let way = w[1] - w[0];
                let n = (way.truncate().length() / self.size).round().max(1.0);
                (0..n as u32).map(move |i| (w[0] + way * ((i as f32 + 0.5) / n), way.y.atan2(way.x), way.truncate().length() / n))
            });
            return all.take(MOST_PLANTS).enumerate().map(|(i, (at, turn, wide))| {
                let (mut at, tint) = put(at, turn, Vec3::new(wide, self.size, self.size), i as i32);
                // (it leans with the ground from one end to the other, its sides upright, so that it goes up a slope without steps)
                let half = Vec3::from(at.matrix3.x_axis) * 0.5;
                let (foot, end) = (Vec3::from(at.translation), |by: Vec3| ground(s, lands, Vec3::from(at.translation) + by));
                let (low, high) = (end(-half), end(half));
                if (high - low).abs() < wide * 1.2 && ((high + low) * 0.5 - foot.z).abs() < 0.3 {
                    at.matrix3.x_axis.z = high - low;
                    at.translation.z = (high + low) * 0.5;
                }
                (HEDGE, at, tint)
            }).collect();
        }
        let (long, mut far, mut out) = (self.long(), 0.0, vec![]);
        // (a very long one is planted further apart, rather than stopping halfway)
        let gap = self.spacing.max(long / MOST_PLANTS as f32 * 2.0);
        for i in 0..MOST_PLANTS as i32 {
            let Some((at, way)) = self.along(far).filter(|_| far <= long + 1e-3) else { break };
            let at = at + way.cross(Vec3::Z) * (differ(i, 2) * self.aside);
            let kind = kinds[(roll(i, 3) * kinds.len() as f32) as usize % kinds.len()];
            let turn = if kind == HEDGE { way.y.atan2(way.x) } else { roll(i, 4) * self.turned * std::f32::consts::TAU };
            let size = self.size * (1.0 + 0.6 * self.sizes * differ(i, 5));
            let (at, tint) = put(at, turn, Vec3::splat(size), i);
            out.push((kind, at, tint));
            far += gap * (1.0 + 0.75 * self.uneven * differ(i, 1));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Bvh, Mat, Tri};

    /// A slope up to the east, 1 in 2, with a roof 5 m over a part of it.
    fn slope() -> Scene {
        let quad = |x: [f32; 2], z: [f32; 2]| {
            let [a, b, c, d] = [Vec3::new(x[0], -50.0, z[0]), Vec3::new(x[1], -50.0, z[1]), Vec3::new(x[1], 50.0, z[1]), Vec3::new(x[0], 50.0, z[0])];
            [[a, b, c], [a, c, d]]
        };
        let all = [quad([0.0, 100.0], [0.0, 50.0]), quad([10.0, 20.0], [12.0, 12.0])].concat();
        let tris: Vec<Tri> = all.iter().enumerate().map(|(i, [a, b, c])| Tri { a: *a, e1: *b - *a, e2: *c - *a, mat: 0, id: i as u32 }).collect();
        let n = tris.len();
        Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![0; n], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX; n], corners: vec![], mats: vec![Mat::default()], paint: vec![], pictures: vec![] }
    }

    #[test]
    fn plants_stand_on_the_ground_along_the_path() {
        let s = slope();
        let r = Row { path: vec![Vec3::new(2.0, 0.0, 1.0), Vec3::new(42.0, 0.0, 21.0), Vec3::new(42.0, 20.0, 21.0)], ..Row::new(&["tree-pine", "tree-pine-young"]) };
        let feet = |r: &Row| r.copies(&s, &[]).iter().map(|c| Vec3::from(c.at.translation)).collect::<Vec<_>>();
        let all = feet(&r);
        assert!((10..30).contains(&all.len()), "{}", all.len());
        assert!(all.iter().all(|p| (p.z - p.x * 0.5).abs() < 0.01), "one isn't on the slope: {all:?}");
        assert!(all.iter().all(|p| p.y.abs() <= 0.81 || (p.x - 42.0).abs() <= 0.81));
        // the same again; other with another seed; evenly spaced when nothing differs
        assert!(feet(&r) == all && feet(&Row { seed: 4, ..r.clone() }) != all);
        let even = feet(&Row { uneven: 0.0, aside: 0.0, spacing: 2.0, ..r.clone() });
        assert!((even[1].distance(even[0]) - 2.0).abs() < 0.01 && even.last().unwrap().distance(Vec3::new(42.0, 20.0, 21.0)) < 2.01);
        // however long and however close, there's an end to it, and it's at the end of the path
        let far = Row { path: vec![Vec3::ZERO, Vec3::Y * 9000.0], spacing: 0.2, ..r };
        assert!(far.sane() && far.copies(&s, &[]).len() <= MOST_PLANTS && feet(&far).last().unwrap().y > 8900.0);
    }

    #[test]
    fn a_hedge_goes_from_end_to_end() {
        let r = Row { path: vec![Vec3::ZERO, Vec3::Y * 7.3], ..Row::new(&[HEDGE]) };
        let all = r.copies(&slope(), &[]);
        assert_eq!(all.len(), 7);
        let (lo, hi) = all.iter().map(Copy::extent).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), (a, b)| (lo.min(a), hi.max(b)));
        assert!(lo.y.abs() < 0.12 && (hi.y - 7.3).abs() < 0.12, "{lo} {hi}");
        // up a slope, each piece begins where the one before it ends
        let up = Row { path: vec![Vec3::X, Vec3::new(9.0, 0.0, 4.5)], ..r }.copies(&slope(), &[]);
        let end = |c: &Copy, x: f32| c.at.transform_point3(Vec3::X * x);
        assert!(up.len() == 8 && up.windows(2).all(|w| end(&w[0], 0.5).distance(end(&w[1], -0.5)) < 0.01));
    }

    #[test]
    fn what_cannot_be_planted_is_not() {
        let path = vec![Vec3::ZERO, Vec3::X];
        assert!(Row { path: path.clone(), ..Row::new(&["sofa"]) }.copies(&slope(), &[]).is_empty());
        assert!(Row::new(&["shrub"]).copies(&slope(), &[]).is_empty() && Row { path: vec![Vec3::ZERO; 3], ..Row::new(&["shrub"]) }.copies(&slope(), &[]).is_empty());
        let r = Row { path, ..Row::new(&["shrub"]) };
        assert!(r.sane() && !Row { spacing: 0.0, ..r.clone() }.sane() && !Row { spacing: f32::NAN, ..r.clone() }.sane() && !Row { path: vec![Vec3::NAN], ..r }.sane());
    }
}
