//! Films that hold still. Each picture has grain of its own, and what's left of it after cleaning sits elsewhere in every one:
//! it shimmers. So each borrows the light of the pictures around it, from where the same spot was seen in them.

use crate::setup::Setup;
use crate::trace::{Camera, Frame, Sums};
use glam::{Vec2, Vec3};
use std::collections::VecDeque;

/// No more memory than this for them.
const ROOM: usize = 1 << 30;
/// How much the same spot may differ from one picture to the next, and still be the same but for its grain.
const ALIKE: f32 = 0.6;
/// Further than this is sky.
const FAR: f32 = 1e4;

/// One picture, and where what it shows is.
pub struct Seen {
    camera: Camera,
    /// how it's lit
    lit: Setup,
    frame: Frame,
    w: usize,
    h: usize,
    light: Vec<Vec3>,
    albedo: Vec<Vec3>,
    normal: Vec<Vec3>,
    far: Vec<f32>,
    /// how much of each the sun shines on, 0..1
    sunlit: Vec<f32>,
}

impl Seen {
    pub fn of(sums: &Sums, camera: &Camera, lit: &Setup) -> Seen {
        let k = 1.0 / sums.samples.max(1) as f32;
        Seen {
            camera: camera.clone(),
            lit: lit.clone(),
            frame: camera.frame(sums.width as f32 / sums.height as f32),
            w: sums.width as usize,
            h: sums.height as usize,
            light: sums.light.iter().map(|l| *l * k).collect(),
            albedo: sums.albedo.iter().map(|c| *c * k).collect(),
            normal: sums.normal.iter().map(|n| n.normalize_or_zero()).collect(),
            far: sums.far.iter().map(|f| f * k).collect(),
            sunlit: sums.sunlit.iter().map(|f| f * k).collect(),
        }
    }

    /// Its edges, for a picture that's to be painted.
    pub fn drawing(&self) -> crate::watercolor::Drawing {
        let far: Vec<f32> = self.far.iter().map(|f| if *f > FAR * 0.5 { f32::MAX } else { *f }).collect();
        crate::watercolor::Drawing::of(&self.normal, &far, self.w, self.h)
    }

    /// Where in the world a pixel's middle is.
    fn spot(&self, x: usize, y: usize) -> Vec3 {
        let p = Vec2::new((x as f32 + 0.5) / self.w as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / self.h as f32 * 2.0);
        let (from, way) = self.frame.ray(p.x, p.y);
        from + way * self.far[y * self.w + x]
    }

    /// What it has at a spot that faces `n`, if it saw that: `far` is how far off it was seen from elsewhere.
    fn at(&self, p: Vec3, n: Vec3, far: f32) -> Option<(Vec3, f32)> {
        let (x, y, _) = self.frame.place(p).filter(|(_, _, z)| *z > 1e-3)?;
        let (x, y) = ((x * 0.5 + 0.5) * self.w as f32 - 0.5, (0.5 - y * 0.5) * self.h as f32 - 0.5);
        if !(x > -0.5 && y > -0.5 && x < self.w as f32 - 0.5 && y < self.h as f32 - 0.5) {
            return None;
        }
        // as sharp as it was (Catmull-Rom), where all it needs is there; or else a plain mix of what is
        let sharp = |f: f32| [((-0.5 * f + 1.0) * f - 0.5) * f, (1.5 * f - 2.5) * f * f + 1.0, ((-1.5 * f + 2.0) * f + 0.5) * f, (0.5 * f - 0.5) * f * f];
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (sx, sy) = (sharp(fx), sharp(fy));
        let (mut sum, mut all, mut plain, mut part, mut whole) = (Vec3::ZERO, 0.0, Vec3::ZERO, 0.0, true);
        let mut sun = 0.0;
        let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::ZERO);
        for j in 0..4 {
            for i in 0..4 {
                let (px, py) = (x.floor() as isize + i as isize - 1, y.floor() as isize + j as isize - 1);
                if px < 0 || py < 0 || px >= self.w as isize || py >= self.h as isize {
                    whole = false;
                    continue;
                }
                let (px, py) = (px as usize, py as usize);
                let at = py * self.w + px;
                let same = if far > FAR * 0.5 {
                    self.far[at] > FAR * 0.5
                } else {
                    // on the same flat bit, turned the same way
                    self.normal[at].dot(n) > 0.85 && (self.spot(px, py) - p).dot(n).abs() < 0.004 + 0.006 * far
                };
                if !same {
                    whole = false;
                    continue;
                }
                let c = self.light[at];
                sum += c * sx[i] * sy[j];
                all += sx[i] * sy[j];
                if (1..3).contains(&i) && (1..3).contains(&j) {
                    let k = (if i == 1 { 1.0 - fx } else { fx }) * (if j == 1 { 1.0 - fy } else { fy });
                    plain += c * k;
                    sun += self.sunlit[at] * k;
                    part += k;
                    (lo, hi) = (lo.min(c), hi.max(c));
                }
            }
        }
        if whole {
            Some(((sum / all).clamp(lo, hi), sun / part))
        } else {
            (part > 0.6).then(|| (plain / part, sun / part))
        }
    }
}

/// The picture in the middle (`of`) with the light of all of them, and its colours. Grain isn't moved about, only what's clean
/// (`clean`): moved grain runs together, and looks like cloth.
fn borrow(all: &VecDeque<Seen>, of: usize, clean: bool) -> (Vec<Vec3>, Vec<Vec3>) {
    let me = &all[of];
    let others: Vec<(&Seen, bool)> = all.iter().map(|o| (o, o.camera == me.camera)).filter(|o| clean || o.1 && o.0.lit == me.lit).collect();
    let moving = me.lit.coats.props.now.is_some();
    let mut out = vec![(Vec3::ZERO, Vec3::ZERO); me.w * me.h];
    crate::denoise::each(out.chunks_mut(me.w).collect(), |y, row: &mut [(Vec3, Vec3)]| {
        let mut found = vec![];
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * me.w + x;
            let (n, far, p) = (me.normal[i], me.far[i], me.spot(x, y));
            let mine = me.light[i];
            let (mut albedo, mut albedos) = (Vec3::ZERO, 0.0);
            found.clear();
            for (other, same) in &others {
                // (from a camera that stands still, every pixel is what it was)
                // (unless something came by: then it's what it was only where it shows the same bit of the same thing)
                let here = *same && (!moving || std::ptr::eq(*other, me) || other.normal[i].dot(n) > 0.85 && (other.far[i] - far).abs() < 0.01 * far + 0.002 && (other.albedo[i] - me.albedo[i]).abs().max_element() < 0.1);
                if here {
                    albedo += other.albedo[i];
                    albedos += 1.0;
                }
                if *same && !here {
                    continue;
                }
                found.extend(if *same { Some((other.light[i], other.sunlit[i])) } else { other.at(p, n, far) });
            }
            let (mut light, mut lights) = (Vec3::ZERO, 0.0);
            for (l, sun) in &found {
                // where a shadow passes it's another light, and stays where it is now; so is what's altogether different
                let off = (l - mine).abs().max_element() / ((l + mine).max_element() * 0.5).max(1e-4);
                let k = if clean { (-((sun - me.sunlit[i]) / 0.15).powi(2) - (off / ALIKE).powi(2)).exp() } else { 1.0 };
                light += *l * k;
                lights += k;
            }
            *o = (light / lights, albedo / albedos);
        }
    });
    out.into_iter().unzip()
}

/// Takes a film's pictures as they're drawn, and gives them back steady, a few later.
pub struct Steady {
    around: usize,
    /// as they were drawn, and once cleaned
    rough: VecDeque<Seen>,
    clean: VecDeque<Seen>,
    /// how many of each came before the first that's still here, and how many were given on
    gone: [usize; 2],
    given: [usize; 2],
}

impl Steady {
    /// `around`: how many pictures on each side it borrows from, if there's room for them.
    pub fn new(size: [u32; 2], around: usize) -> Steady {
        let room = ROOM / (size[0] as usize * size[1] as usize * 2 * 52) / 2;
        Steady { around: around.min(room.max(1)), rough: VecDeque::new(), clean: VecDeque::new(), gone: [0; 2], given: [0; 2] }
    }

    /// The next one drawn (None: that was all), and those that are ready.
    pub fn take(&mut self, next: Option<Seen>) -> Vec<Vec<Vec3>> {
        let last = next.is_none();
        self.rough.extend(next);
        while self.given[0] < self.gone[0] + self.rough.len() && (last || self.given[0] + self.around < self.gone[0] + self.rough.len()) {
            let of = self.given[0] - self.gone[0];
            let (light, albedo) = borrow(&self.rough, of, false);
            let me = &self.rough[of];
            let light = crate::denoise::clean(&light, &albedo, &me.normal, me.w, me.h);
            self.clean.push_back(Seen { light, albedo, camera: me.camera.clone(), lit: me.lit.clone(), normal: me.normal.clone(), far: me.far.clone(), sunlit: me.sunlit.clone(), ..*me });
            self.given[0] += 1;
            if of >= self.around {
                self.rough.pop_front();
                self.gone[0] += 1;
            }
        }
        let mut ready = vec![];
        while self.given[1] < self.gone[1] + self.clean.len() && (last || self.given[1] + self.around < self.gone[1] + self.clean.len()) {
            let of = self.given[1] - self.gone[1];
            ready.push(borrow(&self.clean, of, true).0);
            self.given[1] += 1;
            if of >= self.around {
                self.clean.pop_front();
                self.gone[1] += 1;
            }
        }
        ready
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A wall with a stripe, seen by a camera that goes along it, with grain of its own each time.
    fn wall(step: usize, moving: bool) -> (Sums, Camera) {
        let (w, h) = (64usize, 36usize);
        let x = if moving { step as f32 * 0.02 } else { 0.0 };
        let camera = Camera { eye: Vec3::new(x, -2.0, 0.0), target: Vec3::new(x, 0.0, 0.0), fov: 50.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let mut s = Sums { width: w as u32, height: h as u32, samples: 1, light: vec![], albedo: vec![Vec3::ONE; w * h], normal: vec![-Vec3::Y; w * h], sky: vec![0.0; w * h], far: vec![1.0; w * h], sunlit: vec![0.0; w * h] };
        s.light = vec![Vec3::ZERO; w * h];
        let rays = Seen::of(&s, &camera, &Setup::default());
        let mut seed = step as u32 * 7919 + 1;
        for i in 0..w * h {
            let d = rays.spot(i % w, i / w) - camera.eye;
            s.far[i] = 2.0 / d.y;
            let at = camera.eye + d * s.far[i];
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let grain = (seed >> 16) as f32 / 65535.0 - 0.5;
            s.light[i] = Vec3::splat(if at.x.abs() < 0.3 { 0.9 } else { 0.4 } + 0.3 * grain);
        }
        (s, camera)
    }

    #[test]
    fn what_stays_put_holds_still() {
        for moving in [false, true] {
            let all: VecDeque<Seen> = (0..13).map(|i| wall(i, moving)).map(|(s, c)| Seen::of(&s, &c, &Setup::default())).collect();
            let off = |light: &[Vec3]| {
                let each = (0..64 * 36).map(|i| (all[6].spot(i % 64, i / 64).x.abs() - 0.3, light[i].x)).filter(|(edge, _)| edge.abs() > 0.1);
                let (sum, n) = each.fold((0.0, 0), |(s, n), (edge, l)| (s + (l - if edge < 0.0 { 0.9 } else { 0.4 }).abs(), n + 1));
                sum / n as f32
            };
            let (before, after) = (off(&all[6].light), off(&borrow(&all, 6, true).0));
            assert!(after < before * 0.4, "moving {moving}: {before:.4} {after:.4}");
        }
    }

    #[test]
    fn shadows_that_move_leave_no_ghosts() {
        let all: VecDeque<Seen> = (0..13).map(|k| {
            let (mut s, c) = wall(0, false);
            (0..64 * 36).for_each(|i| s.sunlit[i] = f32::from(i % 64 < 8 + 4 * k));
            (0..64 * 36).for_each(|i| s.light[i] = Vec3::splat(0.3 + 0.2 * s.sunlit[i]));
            Seen::of(&s, &c, &Setup { brighter: k as f32, ..Default::default() })
        }).collect();
        let out = borrow(&all, 6, true).0;
        assert!((0..64 * 36).all(|i| (out[i].x - all[6].light[i].x).abs() < 0.01));
        // nor is grain mixed under another light
        assert_eq!(borrow(&all, 6, false).0, all[6].light);
    }

    #[test]
    fn every_picture_comes_out_in_order() {
        for n in [1, 3, 20] {
            let mut s = Steady::new([64, 36], 6);
            let mut out = 0;
            for i in 0..n {
                let (sums, camera) = wall(i, true);
                out += s.take(Some(Seen::of(&sums, &camera, &Setup::default()))).len();
                assert!(s.rough.len() <= 13 && s.clean.len() <= 13);
            }
            out += s.take(None).len();
            assert_eq!(out, n);
        }
    }
}
