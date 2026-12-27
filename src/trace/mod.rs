//! The path tracer: follows light from the camera back to the sun and the sky, on the graphics card.

mod bvh;
mod coats;
mod library;
mod gpu;
mod lights;
pub mod placed;
mod profile;

pub use bvh::{Bvh, Tri};
pub use coats::{Coat, Coats, Decal, MOST_DECALS};
pub use library::{Group, Ready, READY};
pub use gpu::{cards, prefer, Card, Uploaded};
#[cfg(test)]
pub use lights::Within;
pub use profile::{read_ies, sane as profile_sane, Profile};
pub use lights::{lamp_toward, is_mouth, opaque, shade, Dial, Dials, Fixture, LightGroup, Own, white, BULB, MOST_OWN, WARM};

/// How much lighter than its average a grain's lightest spot may be: a picture's colours are kept this many times too dark,
/// so the model's own colour (multiplied back in) has room above 1. Lives here so a `Coat` can put a colour back the same way.
pub const GRAIN_TOP: f32 = 3.0;

use glam::{Vec2, Vec3};

/// How a surface answers light.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Kind {
    #[default]
    Solid,
    /// a thin pane
    Glass,
    /// shines by itself
    Light,
}

#[derive(Clone, Debug)]
pub struct Mat {
    pub kind: Kind,
    /// linear; a picture's colours are multiplied by it
    pub color: Vec3,
    pub rough: f32,
    pub metal: f32,
    /// for `Light`: how bright
    pub glow: f32,
    /// thin cloth, paper and leaves: the part of the scattered light that comes out on the other side
    pub through: f32,
    /// the pale rim of cloth seen edge on
    pub sheen: f32,
    /// glass that light bends in, and whose colour deepens with how thick it is; else it's a pane
    pub solid: bool,
    /// water (a glass surface): how choppy its ripples are, 0 for none
    pub ripple: f32,
    /// how strongly its ripples gather light into bright lines on what's under them: 1 as real water, 0 not at all
    pub caustics: f32,
    /// indices into `Scene::pictures`
    pub picture: Option<u32>,
    pub rough_map: Option<u32>,
    pub metal_map: Option<u32>,
    pub normal_map: Option<u32>,
    pub bumps: f32,
    /// for `Light`: the one of `Scene::fixtures` it is part of
    pub fixture: Option<u32>,
}

impl Default for Mat {
    fn default() -> Self {
        Mat { kind: Kind::Solid, color: Vec3::splat(0.8), rough: 0.6, metal: 0.0, glow: 0.0, through: 0.0, sheen: 0.0, solid: false, ripple: 0.0, caustics: 1.0, picture: None, rough_map: None, metal_map: None, normal_map: None, bumps: 1.0, fixture: None }
    }
}

/// The thing the ground is.
pub const GROUND: u32 = u32::MAX;

pub struct Picture {
    pub w: u32,
    pub h: u32,
    /// linear, 0..1
    pub px: Vec<Vec3>,
}

/// What a triangle's corners carry.
#[derive(Clone, Copy)]
pub struct Corners {
    pub normals: [Vec3; 3],
    pub uv: [Vec2; 3],
}

/// Something that shines, which the tracer asks for directly.
#[derive(Clone, Debug)]
pub enum Lamp {
    /// a bulb: how much it sends in each direction
    Ball { at: Vec3, radius: f32, light: Vec3 },
    /// the same, but only toward `to`, as far from it as an angle with this cosine
    Beam { at: Vec3, radius: f32, to: Vec3, cos: f32, light: Vec3 },
    /// a bare bulb, which is seen itself though it isn't in the scene
    Globe { at: Vec3, radius: f32, light: Vec3 },
    /// a glowing sheet, seen too, from a corner along two edges: it shines to the side their cross product points to
    Panel { a: Vec3, e1: Vec3, e2: Vec3, light: Vec3 },
    /// a glowing triangle (which is also in the scene): how bright its face is
    Face { a: Vec3, e1: Vec3, e2: Vec3, light: Vec3 },
    /// a bulb with a profile: as bright as `light` where the profile is 1, at each angle from where it points (`aim`)
    Shaped { at: Vec3, radius: f32, aim: Vec3, profile: Profile, light: Vec3 },
}

impl Lamp {
    /// All the light it gives, to choose between them by.
    pub fn power(&self) -> f32 {
        match self {
            Lamp::Ball { light, .. } | Lamp::Globe { light, .. } => crate::look::luminance(*light) * 4.0 * std::f32::consts::PI,
            Lamp::Beam { light, cos, .. } => crate::look::luminance(*light) * 2.0 * std::f32::consts::PI * (1.0 - cos),
            Lamp::Panel { e1, e2, light, .. } | Lamp::Face { e1, e2, light, .. } => crate::look::luminance(*light) * e1.cross(*e2).length() * std::f32::consts::PI,
            Lamp::Shaped { light, profile, .. } => crate::look::luminance(*light) * 4.0 * std::f32::consts::PI * profile.spread(),
        }
    }
}

pub struct Scene {
    pub lamps: Vec<Lamp>,
    /// the one of `fixtures` each lamp is part of
    pub lamp_of: Vec<u32>,
    pub fixtures: Vec<Fixture>,
    /// and each triangle, by `Tri::id` (`u32::MAX`: of none)
    pub part_of: Vec<u32>,
    pub bvh: Bvh,
    /// by `Tri::id`
    pub corners: Vec<Corners>,
    /// which thing each triangle is part of (or `GROUND`), by `Tri::id`
    pub things: Vec<u32>,
    pub mats: Vec<Mat>,
    /// what a person can take over and change, for each of `mats`: a name they'd know it by (a material's, or a colour's),
    /// or None for a light, the ground, or anything not theirs to paint. A `Coat` in `Coats` is matched to it by this name.
    pub paint: Vec<Option<String>>,
    pub pictures: Vec<Picture>,
    /// the same as a drawing
    pub sketch: std::sync::Arc<crate::sketch::Mesh>,
}

impl Scene {
    /// The first triangle a ray meets that a section hasn't cut away, and how far along it.
    pub fn hit_kept(&self, o: Vec3, d: Vec3, cut: Option<Cut>) -> Option<(f32, usize)> {
        let mut from = 0.0;
        loop {
            let (t, i) = self.bvh.hit(o + d * from, d)?;
            if !cut.is_some_and(|c| c.removes(o + d * (from + t))) {
                return Some((from + t, i));
            }
            from += t + 1e-4;
        }
    }

    /// The corners of the box round the model, leaving out the ground. (Infinite and empty if there is nothing else.)
    pub fn extent(&self) -> (Vec3, Vec3) {
        let of = self.bvh.tris.iter().filter(|t| self.things[t.id as usize] != GROUND).flat_map(|t| [t.a, t.a + t.e1, t.a + t.e2]);
        of.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)))
    }

    /// What the surface a ray meets is made of: the name of its material, if it's one a person can change.
    pub fn material_at(&self, eye: Vec3, dir: Vec3) -> Option<&str> {
        let (_, hit) = self.bvh.hit(eye, dir)?;
        self.paint.get(self.bvh.tris[hit].mat as usize)?.as_deref()
    }

    /// Each material a person can change, once, in the order they're first seen: its name, and how it looks before any `Coat`.
    pub fn paints(&self) -> Vec<(&str, &Mat)> {
        let mut seen = std::collections::HashSet::new();
        self.paint.iter().zip(&self.mats).filter_map(|(id, m)| Some((id.as_deref()?, m))).filter(|(id, _)| seen.insert(*id)).collect()
    }
}

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    /// degrees, up and down
    pub fov: f32,
    /// the lens's radius (0: everything is sharp)
    pub lens: f32,
    /// how far away is sharp (None: the target)
    pub focus: Option<f32>,
    /// how the picture is drawn: as an eye sees, with walls kept upright, or flat (orthographic)
    #[serde(default)]
    pub shape: Shape,
    /// a section: everything on the far side of a plane is cut away, to see inside (the model itself is untouched)
    #[serde(default)]
    pub cut: Option<Cut>,
}

/// A plane that cuts the model: what's on the side `toward` points to is taken away, and the cut faces of solid things are
/// filled in, so a wall reads as a wall and not a hollow.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Cut {
    /// of length 1
    pub toward: Vec3,
    /// how far along `toward` the plane is from the origin
    pub at: f32,
}

impl Cut {
    /// Is a point taken away?
    pub fn removes(&self, p: Vec3) -> bool {
        self.toward.dot(p) > self.at
    }
}

/// How a camera draws what's in front of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// as an eye or a photo sees it
    #[default]
    Usual,
    /// upright lines stay upright however the camera tips (two-point perspective, a shifted lens)
    Upright,
    /// no perspective: things are as big far off as near (orthographic), for plans and elevations
    Flat,
}

/// Where a camera's rays go: for a point (x, y) of the picture, each -1..1 with y up, a ray starts at
/// `eye` (+ `right`·x + `up`·y when it's flat) and goes along `fwd` (+ `right`·x + `up`·y when it isn't).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub eye: Vec3,
    /// toward the middle of the picture; not always of length 1 (an upright camera's tips up or down)
    pub fwd: Vec3,
    /// as far as the picture's right edge, and its top
    pub right: Vec3,
    pub up: Vec3,
    pub flat: bool,
}

impl Camera {
    /// `aspect`: width over height.
    pub fn frame(&self, aspect: f32) -> Frame {
        let look = self.target - self.eye;
        let fwd = look.try_normalize().unwrap_or(Vec3::Y);
        let side = |f: Vec3| f.cross(if f.cross(Vec3::Z).length() < 1e-3 { Vec3::Y } else { Vec3::Z }).normalize();
        let tan = (self.fov.to_radians() * 0.5).tan();
        let level = Vec3::new(fwd.x, fwd.y, 0.0);
        match self.shape {
            // (looking straight up or down there's no upright to keep)
            Shape::Upright if level.length() > 0.05 => {
                let level = level.normalize();
                let right = side(level);
                Frame { eye: self.eye, fwd: level + Vec3::Z * (fwd.z / fwd.truncate().length()), right: right * tan * aspect, up: Vec3::Z * tan, flat: false }
            }
            Shape::Flat => {
                // as much in the picture at what it looks at as the usual camera has there
                let half = tan * look.length().max(0.01);
                let right = side(fwd);
                Frame { eye: self.eye, fwd, right: right * half * aspect, up: right.cross(fwd) * half, flat: true }
            }
            _ => {
                let right = side(fwd);
                Frame { eye: self.eye, fwd, right: right * tan * aspect, up: right.cross(fwd) * tan, flat: false }
            }
        }
    }
}

impl Frame {
    /// Where the ray through (x, y) starts, and which way it goes (of length 1).
    pub fn ray(&self, x: f32, y: f32) -> (Vec3, Vec3) {
        let across = self.right * x + self.up * y;
        if self.flat { (self.eye + across, self.fwd.normalize()) } else { (self.eye, (self.fwd + across).normalize()) }
    }

    /// How far in front a point is, as the lens is focused: by `fwd`'s steps (along where the camera looks, for most).
    pub fn depth(&self, p: Vec3) -> f32 {
        let fwd = if self.flat { self.fwd.normalize() } else { self.fwd };
        (glam::Mat3::from_cols(self.right, self.up, fwd).inverse() * (p - self.eye)).z
    }

    /// Where a point is in the picture (x, y, -1..1 at the edges) and how far in front it is; None behind.
    pub fn place(&self, p: Vec3) -> Option<(f32, f32, f32)> {
        let flat_fwd = if self.flat { self.fwd.normalize() } else { self.fwd };
        let v = glam::Mat3::from_cols(self.right, self.up, flat_fwd).inverse() * (p - self.eye);
        if self.flat {
            return (v.z > 0.0).then_some((v.x, v.y, v.z));
        }
        (v.z > 1e-4).then(|| (v.x / v.z, v.y / v.z, v.z * self.fwd.length()))
    }
}

/// How big the lens is at the most blur there is, as a part of how far away what's sharp is. (So the same blur looks the same
/// in a doll's house and in a street.)
const MOST_BLUR: f32 = 0.04;

impl Camera {
    /// How far away is sharp: what was clicked, or else what it looks at.
    pub fn sharp_at(&self) -> f32 {
        self.focus.unwrap_or_else(|| self.eye.distance(self.target)).max(0.01)
    }

    /// How blurred what's out of focus is, 0 (nothing) to 1 (the most). It grows gently at first, so a little is easy to set.
    pub fn blur(&self) -> f32 {
        (self.lens / (MOST_BLUR * self.sharp_at())).max(0.0).sqrt().min(1.0)
    }

    pub fn set_blur(&mut self, blur: f32) {
        let blur = blur.clamp(0.0, 1.0);
        self.lens = blur * blur * MOST_BLUR * self.sharp_at();
    }

    /// Sharp at this distance from now on, with the same blur as before.
    pub fn focus_on(&mut self, distance: f32) {
        let blur = self.blur();
        self.focus = Some(distance.max(0.01));
        self.set_blur(blur);
    }
}

#[derive(Clone, Debug)]
pub struct Light {
    /// toward the sun
    pub sun: Vec3,
    pub sun_strength: Vec3,
    /// degrees across; the real one is half a degree
    pub sun_size: f32,
    pub sky: f32,
    /// how far one sees through the air (metres; 0: for ever)
    pub air: f32,
    pub lamps: bool,
    /// smoke or dust in the air near by, which shows the light passing through: how much a metre of it catches
    pub haze: f32,
    /// 0 by day, 1 at night
    pub dark: f32,
    /// how much cloud is in the sky, 0 (clear) to 1 (covered); the clouds drift with the shot's time
    pub clouds: f32,
    /// overcast: 0 clear, 1 a flat grey dome; it softens and dims the sun and fills the scene with sky light
    pub grey: f32,
    /// lit by the model's own picture of the sky, if it brought one (an HDRI): it then stands in for the sky, the sun
    /// and the weather here. Off, the sky is drawn here as if there were none.
    pub map: bool,
    /// a sky a person picked: it stands in for the model's own, and for the one drawn here
    pub picked: Option<crate::skies::Sky>,
    /// open sky the camera looks straight at comes out black, and is said to be sky (`Sums::open_sky`), for something
    /// else to go behind the model; it still lights the scene and shows in reflections and through windows
    pub behind: bool,
}

impl Default for Light {
    fn default() -> Self {
        Light { sun: Vec3::new(0.4, -0.6, 0.7).normalize(), sun_strength: Vec3::new(1.0, 0.92, 0.82) * 6.0, sun_size: 1.0, sky: 1.0, air: 600.0, lamps: true, haze: 0.0, dark: 0.0, clouds: 0.0, grey: 0.0, map: true, picked: None, behind: false }
    }
}

#[derive(Clone, Debug)]
pub struct Shot {
    pub width: u32,
    pub height: u32,
    pub bounces: u32,
    /// the most light one path may bring: higher is truer, lower has fewer bright specks
    pub cap: f32,
    /// which grain: another number, another
    pub seed: u32,
    /// seconds, for things that move while a film plays: water ripples drift with it
    pub time: f32,
    /// a 360 panorama (equirectangular) instead of an ordinary view; the width should be twice the height
    pub pano: bool,
    /// the light that comes to where a path is stopped by `bounces`, in place of following it further (none: it's lost)
    pub rest: Vec3,
}

/// Every sample so far, added up for each pixel.
pub struct Sums {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub light: Vec<Vec3>,
    pub albedo: Vec<Vec3>,
    pub normal: Vec<Vec3>,
    /// samples that saw the sky
    pub sky: Vec<f32>,
    /// how far off what they saw was
    pub far: Vec<f32>,
    /// those the sun shone on
    pub sunlit: Vec<f32>,
}

impl Sums {
    /// How much of each pixel is open sky, 0..1.
    pub fn open_sky(&self) -> Vec<f32> {
        self.sky.iter().map(|s| s / self.samples.max(1) as f32).collect()
    }

    /// The colour of what each pixel shows, as if evenly lit.
    pub fn colours(&self) -> Vec<Vec3> {
        self.albedo.iter().map(|c| *c / self.samples.max(1) as f32).collect()
    }

    /// The edges of what it shows, for a picture that's to be painted.
    pub fn drawing(&self) -> crate::watercolor::Drawing {
        let k = 1.0 / self.samples.max(1) as f32;
        let far: Vec<f32> = self.far.iter().zip(&self.sky).map(|(f, s)| if s * k > 0.5 { f32::MAX } else { f * k }).collect();
        crate::watercolor::Drawing::of(&self.normal, &far, self.width as usize, self.height as usize)
    }

    /// The light of each pixel, without its grain.
    pub fn clean(&self) -> Vec<Vec3> {
        let k = 1.0 / self.samples.max(1) as f32;
        let mean = |v: &[Vec3]| -> Vec<Vec3> { v.iter().map(|c| *c * k).collect() };
        let normal: Vec<Vec3> = self.normal.iter().map(|n| n.normalize_or_zero()).collect();
        crate::denoise::clean(&mean(&self.light), &mean(&self.albedo), &normal, self.width as usize, self.height as usize)
    }
}

#[cfg(test)]
mod lens_tests {
    use super::*;

    fn tipped(shape: Shape) -> Camera {
        // looking up at a tower from the street
        Camera { eye: Vec3::new(0.0, -20.0, 1.6), target: Vec3::new(3.0, 0.0, 12.0), fov: 50.0, lens: 0.0, focus: None, shape, cut: None }
    }

    #[test]
    fn a_ray_lands_where_the_picture_says() {
        for shape in [Shape::Usual, Shape::Upright, Shape::Flat] {
            let f = tipped(shape).frame(1.5);
            for (x, y) in [(0.0, 0.0), (0.7, -0.4), (-0.9, 0.95)] {
                let (from, way) = f.ray(x, y);
                let (px, py, _) = f.place(from + way * 17.0).unwrap();
                assert!((px - x).abs() < 1e-4 && (py - y).abs() < 1e-4, "{shape:?}: {x},{y} came back {px},{py}");
            }
            assert!(f.place(f.eye - f.fwd * 3.0).is_none(), "{shape:?}: behind is not seen");
        }
    }

    #[test]
    fn upright_keeps_upright_lines_upright() {
        let across = |shape| {
            let f = tipped(shape).frame(1.5);
            let (a, b) = (f.place(Vec3::new(8.0, 5.0, 0.0)).unwrap(), f.place(Vec3::new(8.0, 5.0, 30.0)).unwrap());
            (a.0 - b.0).abs()
        };
        assert!(across(Shape::Usual) > 0.05, "a tipped camera leans a tower");
        assert!(across(Shape::Upright) < 1e-4);
        // and what it looks at is still in the middle
        let (x, y, _) = tipped(Shape::Upright).frame(1.5).place(Vec3::new(3.0, 0.0, 12.0)).unwrap();
        assert!(x.abs() < 1e-4 && y.abs() < 1e-4);
    }

    #[test]
    fn flat_has_no_perspective() {
        let f = tipped(Shape::Flat).frame(1.0);
        let size = |far: f32| {
            let at = f.eye + f.fwd * far;
            f.place(at + f.right.normalize()).unwrap().0 - f.place(at).unwrap().0
        };
        assert!((size(5.0) - size(500.0)).abs() < 1e-4);
        let (_, way_a) = f.ray(-1.0, -1.0);
        let (_, way_b) = f.ray(1.0, 1.0);
        assert!(way_a.distance(way_b) < 1e-6);
    }
}
