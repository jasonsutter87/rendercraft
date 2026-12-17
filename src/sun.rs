//! Where to put the sun when nobody says: indoors, where it comes in through a window and falls in view; outdoors, to the
//! camera's side, so that the model has a bright side and a dark one.

use crate::trace::{Camera, Kind, Light, Scene};
use glam::{Mat3, Vec3};

pub struct Place {
    /// toward the sun
    pub sun: Vec3,
    pub indoors: bool,
}

/// Toward a sun so many degrees from north (clockwise) and above the horizon.
pub fn toward(direction: f32, height: f32) -> Vec3 {
    let (d, h) = (direction.to_radians(), height.to_radians());
    Vec3::new(d.sin() * h.cos(), d.cos() * h.cos(), h.sin())
}

/// And back: degrees from north, and above the horizon.
pub fn where_is(to: Vec3) -> [f32; 2] {
    [to.x.atan2(to.y).to_degrees().rem_euclid(360.0), to.z.clamp(-1.0, 1.0).asin().to_degrees()]
}

/// How low the sun goes: there it's night.
pub const NIGHT: f32 = -14.0;
/// How high it is at dusk (degrees; below the horizon).
pub const DUSK: f32 = -5.0;

/// What there is to see by, with the sun there: whiter the higher it is, the sky's own light for a while once it has set,
/// and then the moon, which stands where the sun went down.
pub fn light(direction: f32, height: f32) -> Light {
    let part = |from: f32, to: f32| {
        let t = ((height - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let (up, dark) = (part(-1.0, 20.0), part(-1.0, NIGHT));
    let day = Light::default();
    let moon = dark > 0.5;
    let sun_strength = if moon { Vec3::new(0.62, 0.78, 1.0) * 0.008 * (dark * 2.0 - 1.0) } else { day.sun_strength * up.max(0.12 * part(-1.0, 2.0)) * Vec3::new(1.0, 0.55, 0.25).lerp(Vec3::ONE, up) };
    // (by day as it was; a fiftieth at dusk; next to nothing at night)
    let stops = if height >= 0.0 { -1.2 * (1.0 - part(0.0, 20.0)) } else { (-1.2 + height * 1.15).max(-9.6) };
    Light { sun: toward(direction, if moon { 38.0 } else { height }), sun_strength, sky: day.sky * stops.exp2(), dark, ..day }
}

/// Does light from direction `to` reach `p`? Glass lets it.
fn open(s: &Scene, mut p: Vec3, to: Vec3) -> bool {
    for _ in 0..8 {
        match s.bvh.hit(p, to) {
            None => return true,
            Some((_, i)) if s.mats[s.bvh.tris[i].mat as usize].kind != Kind::Glass => return false,
            Some((t, _)) => p += to * (t + 1e-3),
        }
    }
    true
}

/// Directions spread evenly over the whole sphere.
fn sphere(n: usize) -> impl Iterator<Item = Vec3> {
    (0..n).map(move |i| {
        let z = 1.0 - (2.0 * i as f32 + 1.0) / n as f32;
        let turn = i as f32 * 2.399_963;
        let r = (1.0 - z * z).sqrt();
        Vec3::new(r * turn.cos(), r * turn.sin(), z)
    })
}

/// Rays through a picture, `w` across and `h` down.
pub fn rays(c: &Camera, aspect: f32, w: usize, h: usize) -> impl Iterator<Item = Vec3> {
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    let right = fwd.cross(if fwd.cross(Vec3::Z).length() < 1e-3 { Vec3::Y } else { Vec3::Z }).normalize();
    let view = Mat3::from_cols(right, right.cross(fwd), fwd);
    let tan = (c.fov.to_radians() * 0.5).tan();
    (0..w * h).map(move |i| {
        let (x, y) = (((i % w) as f32 + 0.5) / w as f32 * 2.0 - 1.0, ((i / w) as f32 + 0.5) / h as f32 * 2.0 - 1.0);
        (view * Vec3::new(x * tan * aspect, y * tan, 1.0)).normalize()
    })
}

/// The points in view, just off the surface, with the side it shows.
fn in_view(s: &Scene, c: &Camera, aspect: f32) -> Vec<(Vec3, Vec3)> {
    let seen = rays(c, aspect, 40, 24).filter_map(|d| {
        let mut o = c.eye;
        for _ in 0..8 {
            let (t, i) = s.bvh.hit(o, d)?;
            let tri = &s.bvh.tris[i];
            if s.things[tri.id as usize] == crate::trace::GROUND {
                return None;
            }
            o += d * t;
            if s.mats[tri.mat as usize].kind != Kind::Glass {
                let n = tri.e1.cross(tri.e2).normalize_or_zero();
                let n = if n.dot(d) > 0.0 { -n } else { n };
                return Some((o + n * 1e-3, n));
            }
            o += d * 1e-3;
        }
        None
    });
    seen.collect()
}

pub fn place(s: &Scene, c: &Camera, aspect: f32) -> Place {
    let walled = sphere(200).filter(|d| !open(s, c.eye, *d)).count();
    let up = [Vec3::Z, Vec3::new(0.3, 0.1, 1.0), Vec3::new(-0.2, 0.3, 1.0), Vec3::new(0.0, -0.4, 1.0)];
    let roofed = up.iter().filter(|d| !open(s, c.eye, d.normalize())).count() >= 3;
    let indoors = roofed && walled > 150;
    let looking = {
        let d = c.target - c.eye;
        d.x.atan2(d.y).to_degrees()
    };
    let points = in_view(s, c, aspect);
    let mut best = (f32::MIN, toward(looking + 135.0, 38.0));
    for turn in (0..360).step_by(if indoors { 6 } else { 15 }) {
        for height in if indoors { [22.0, 29.0, 37.0] } else { [32.0, 38.0, 46.0] } {
            // from where the camera looks: 0 is straight into the lens, 180 from behind it
            let off = (turn as f32 - 180.0).abs();
            let off = 180.0 - off;
            if !indoors && !(95.0..=155.0).contains(&off) {
                continue;
            }
            let sun = toward(looking + turn as f32, height);
            let lit = points.iter().filter(|(p, n)| n.dot(sun) > 0.05 && open(s, *p, sun)).count() as f32 / points.len().max(1) as f32;
            // a good patch of sun in a room, but not a floor of it; most of a house, but not all
            let want = if indoors { 0.07 } else { 0.62 };
            let score = -(lit - want).abs() / want - if indoors { (height - 29.0_f32).abs() * 0.004 + (off - 80.0).abs() * 0.0012 } else { (height - 38.0_f32).abs() * 0.004 };
            if score > best.0 {
                best = (score, sun);
            }
        }
    }
    Place { sun: best.1, indoors }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    #[test]
    fn the_sun_comes_into_the_room() {
        let m = crate::model::open(std::path::Path::new("scene/room.sketchcraft")).unwrap();
        let v = &m.views[0];
        let s = crate::build::scene(&crate::model::read(&m, DVec3::from(v.eye)));
        let mut c = Camera { eye: DVec3::from(v.eye).as_vec3(), target: DVec3::from(v.target).as_vec3(), fov: v.fov as f32, lens: 0.0, focus: None };
        let p = place(&s, &c, 1.78);
        // both windows are in the wall that faces west
        assert!(p.indoors && p.sun.x < -0.4, "{}", p.sun);
        c.eye = Vec3::new(14.0, -12.0, 3.0);
        assert!(!place(&s, &c, 1.78).indoors);
    }

    #[test]
    fn directions_are_by_the_compass() {
        assert!((toward(90.0, 0.0) - Vec3::X).length() < 1e-6 && (toward(0.0, 90.0) - Vec3::Z).length() < 1e-6);
    }
}
