//! Films that hold still. Each picture has grain of its own, and what's left of it after cleaning sits elsewhere in every one:
//! it shimmers. So each borrows the light of the pictures around it, from where the same spot was seen in them.

use crate::trace::{Camera, Sums};
use glam::{Vec2, Vec3};
use std::collections::VecDeque;

/// No more memory than this for them.
const ROOM: usize = 1 << 30;
/// Further than this is sky.
const FAR: f32 = 1e4;

/// One picture, and where what it shows is.
pub struct Seen {
    camera: Camera,
    right: Vec3,
    up: Vec3,
    fwd: Vec3,
    w: usize,
    h: usize,
    /// what falls on each spot, whatever its colour
    pub light: Vec<Vec3>,
    pub albedo: Vec<Vec3>,
    normal: Vec<Vec3>,
    far: Vec<f32>,
}

/// So that dark things still give a number.
fn colour(c: Vec3) -> Vec3 {
    c.max(Vec3::splat(0.02))
}

impl Seen {
    pub fn of(sums: &Sums, camera: &Camera) -> Seen {
        let k = 1.0 / sums.samples.max(1) as f32;
        let fwd = (camera.target - camera.eye).normalize_or(Vec3::Y);
        let side = fwd.cross(if fwd.cross(Vec3::Z).length() < 1e-3 { Vec3::Y } else { Vec3::Z }).normalize();
        let tall = (camera.fov.to_radians() * 0.5).tan();
        let albedo: Vec<Vec3> = sums.albedo.iter().map(|c| *c * k).collect();
        Seen {
            camera: camera.clone(),
            right: side * tall * sums.width as f32 / sums.height as f32,
            up: side.cross(fwd) * tall,
            fwd,
            w: sums.width as usize,
            h: sums.height as usize,
            light: sums.light.iter().zip(&albedo).map(|(l, a)| *l * k / colour(*a)).collect(),
            albedo,
            normal: sums.normal.iter().map(|n| n.normalize_or_zero()).collect(),
            far: sums.far.iter().map(|f| f * k).collect(),
        }
    }

    /// Where in the world a pixel's middle is.
    fn spot(&self, x: usize, y: usize) -> Vec3 {
        let p = Vec2::new((x as f32 + 0.5) / self.w as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / self.h as f32 * 2.0);
        self.camera.eye + (self.fwd + self.right * p.x + self.up * p.y).normalize() * self.far[y * self.w + x]
    }

    /// The light it has at a spot that faces `n`, if it saw that: `far` is how far off it was seen from elsewhere.
    fn at(&self, p: Vec3, n: Vec3, far: f32) -> Option<Vec3> {
        let v = p - self.camera.eye;
        let z = v.dot(self.fwd);
        if z <= 1e-3 {
            return None;
        }
        let x = (v.dot(self.right) / self.right.length_squared() / z * 0.5 + 0.5) * self.w as f32 - 0.5;
        let y = (0.5 - v.dot(self.up) / self.up.length_squared() / z * 0.5) * self.h as f32 - 0.5;
        if !(x > -0.5 && y > -0.5 && x < self.w as f32 - 0.5 && y < self.h as f32 - 0.5) {
            return None;
        }
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (mut sum, mut all) = (Vec3::ZERO, 0.0);
        for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (x, y) = (x.floor() as isize + dx, y.floor() as isize + dy);
            if k < 1e-3 || x < 0 || y < 0 || x >= self.w as isize || y >= self.h as isize {
                continue;
            }
            let (x, y) = (x as usize, y as usize);
            let i = y * self.w + x;
            let same = if far > FAR * 0.5 {
                self.far[i] > FAR * 0.5
            } else {
                // on the same flat bit, turned the same way
                self.normal[i].dot(n) > 0.85 && (self.spot(x, y) - p).dot(n).abs() < 0.004 + 0.006 * far
            };
            if same {
                sum += self.light[i] * k;
                all += k;
            }
        }
        (all > 0.2).then(|| sum / all)
    }
}

/// The picture in the middle (`of`), with the light of all of them, and its colours.
pub fn borrow(all: &VecDeque<Seen>, of: usize) -> (Vec<Vec3>, Vec<Vec3>) {
    let me = &all[of];
    let same: Vec<bool> = all.iter().map(|o| o.camera == me.camera).collect();
    let mut out = vec![(Vec3::ZERO, Vec3::ZERO); me.w * me.h];
    crate::denoise::each(out.chunks_mut(me.w).collect(), |y, row: &mut [(Vec3, Vec3)]| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * me.w + x;
            let (n, far) = (me.normal[i], me.far[i]);
            let p = me.spot(x, y);
            let (mut light, mut lights, mut albedo, mut albedos) = (Vec3::ZERO, 0.0, Vec3::ZERO, 0.0);
            for (other, same) in all.iter().zip(&same) {
                // (from a camera that stands still, every pixel is what it was)
                if *same {
                    albedo += other.albedo[i];
                    albedos += 1.0;
                }
                if let Some(l) = if *same { Some(other.light[i]) } else { other.at(p, n, far) } {
                    light += l;
                    lights += 1.0;
                }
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
            let (light, albedo) = borrow(&self.rough, of);
            let me = &self.rough[of];
            let lit: Vec<Vec3> = light.iter().zip(&albedo).map(|(l, a)| *l * colour(*a)).collect();
            let clean = crate::denoise::clean(&lit, &albedo, &me.normal, me.w, me.h);
            let light = clean.iter().zip(&albedo).map(|(l, a)| *l / colour(*a)).collect();
            self.clean.push_back(Seen { light, albedo, camera: me.camera.clone(), normal: me.normal.clone(), far: me.far.clone(), ..*me });
            self.given[0] += 1;
            if of >= self.around {
                self.rough.pop_front();
                self.gone[0] += 1;
            }
        }
        let mut ready = vec![];
        while self.given[1] < self.gone[1] + self.clean.len() && (last || self.given[1] + self.around < self.gone[1] + self.clean.len()) {
            let of = self.given[1] - self.gone[1];
            let (light, albedo) = borrow(&self.clean, of);
            ready.push(light.iter().zip(&albedo).map(|(l, a)| *l * colour(*a)).collect());
            self.given[1] += 1;
            if of >= self.around {
                self.clean.pop_front();
                self.gone[1] += 1;
            }
        }
        ready
    }
}
