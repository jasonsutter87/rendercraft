//! Materials a person has taken over: what they clicked a surface and changed it to. The model's own file is left alone;
//! these are kept beside it on this computer, and put back over the materials the program guessed (see `build::scene`).

use super::{Kind, Mat, GRAIN_TOP};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// A coat a person has put on a material: only what they changed is here; the rest stays as the program worked it out.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Coat {
    /// a name of their own, in place of the material's (which may be only a colour, like "#bfd1d4")
    pub name: Option<String>,
    /// matte (1) to glossy (0)
    pub rough: Option<f32>,
    /// dull (0) to mirror-bright metal (1)
    pub metal: Option<f32>,
    /// see-through, like a window or water; how clear it is comes from `color` (white is clearest)
    pub glass: Option<bool>,
    /// glass that light bends in (a vase), or a thin pane (a window); if it isn't said, each piece's shape tells
    pub solid: Option<bool>,
    /// a colour of their own (linear), in place of the material's
    pub color: Option<Vec3>,
    /// how brightly it glows by itself (0: not at all)
    pub glow: Option<f32>,
    /// make it water: see-through and reflective, with ripples this choppy (0 for a still pond, 1 for rough)
    pub ripple: Option<f32>,
    /// how strongly the ripples gather light into bright lines on what's under them (1 as real water does, 0 not at all)
    pub caustics: Option<f32>,
}

impl Coat {
    /// Does it say nothing at all? Then it's as if there were no coat.
    pub fn bare(&self) -> bool {
        *self == Coat::default()
    }

    /// Could a person have meant all of it? A file can be damaged or changed by hand.
    pub fn sane(&self) -> bool {
        let usual = crate::setup::usual;
        self.name.as_ref().is_none_or(|n| n.chars().count() <= 200)
            && [self.rough, self.metal, self.glow].into_iter().flatten().all(|v| v.is_finite() && (0.0..=1e4).contains(&v))
            && self.ripple.is_none_or(|r| r.is_finite() && (0.0..=1.0).contains(&r))
            && self.caustics.is_none_or(|c| c.is_finite() && (0.0..=2.0).contains(&c))
            && self.color.is_none_or(|c| c.to_array().into_iter().all(|v| usual(v) && v >= 0.0))
    }

    /// Puts the coat over a material the program guessed.
    pub fn apply(&self, m: &mut Mat) {
        if let Some(c) = self.color {
            // a grain's picture is kept too dark, and the model's colour is multiplied back in: a new colour goes the same way
            m.color = c * if m.picture.is_some() { GRAIN_TOP } else { 1.0 };
        }
        if let Some(r) = self.rough {
            m.rough = r;
        }
        if let Some(x) = self.metal {
            m.metal = x;
        }
        match self.glass {
            Some(true) => {
                // (what was rough as a wall isn't frosted as glass, unless that's said)
                if m.kind != Kind::Glass && self.rough.is_none() {
                    m.rough = 0.0;
                }
                m.kind = Kind::Glass;
            }
            Some(false) if m.kind == Kind::Glass => m.kind = Kind::Solid,
            _ => {}
        }
        if let Some(s) = self.solid {
            m.solid = s;
        }
        if let Some(r) = self.ripple {
            // water is a see-through, reflective surface that happens to ripple
            m.kind = Kind::Glass;
            m.ripple = r;
        }
        if let Some(c) = self.caustics {
            m.caustics = c;
        }
        if let Some(g) = self.glow.filter(|g| *g > 0.0) {
            (m.kind, m.glow) = (Kind::Light, g);
        }
    }
}

/// Every material a person has changed, by the name it's known by in `Scene::paint`. What isn't here is as the model has it.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Coats {
    pub set: HashMap<String, Coat>,
    /// pictures laid on surfaces
    #[serde(default)]
    pub decals: Vec<Decal>,
    /// things placed beside the model: people, plants, furniture, grass
    #[serde(default)]
    pub props: crate::props::Props,
}

/// As many decals as a picture can have.
pub const MOST_DECALS: usize = 16;
/// A decal's picture is made no bigger than this across.
const DECAL_PIXELS: u32 = 1024;

/// A picture laid on a surface, like a sign, a logo or a poster. It takes the light there like the surface does, and the
/// model is left as it was.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Decal {
    pub picture: PathBuf,
    /// its middle, on the surface
    pub at: Vec3,
    /// which way the surface faces there
    pub facing: Vec3,
    /// how wide (metres); as tall as its picture makes it
    pub width: f32,
    /// turned so far (degrees), anticlockwise as one faces it
    pub turn: f32,
}

impl Decal {
    pub fn new(picture: PathBuf, at: Vec3, facing: Vec3) -> Decal {
        Decal { picture, at, facing: facing.normalize_or(Vec3::Z), width: 1.0, turn: 0.0 }
    }

    /// Across it and up it, as one faces it: each as long as it is, as it's turned.
    pub fn sides(&self, aspect: f32) -> [Vec3; 2] {
        let n = self.facing.normalize_or(Vec3::Z);
        // (upright on a wall; on a floor or a ceiling, its top is to the north)
        let right = Vec3::Z.cross(n).try_normalize().unwrap_or(Vec3::X);
        let up = n.cross(right);
        let (s, c) = self.turn.to_radians().sin_cos();
        let w = self.width.max(0.01);
        [(right * c + up * s) * w, (up * c - right * s) * (w / aspect.max(1e-3))]
    }

    /// Its picture, small enough to send: in sRGB, with what's see-through in it.
    pub fn read(&self) -> Option<image::RgbaImage> {
        crate::safe::readable(&self.picture, crate::safe::MOST_PICTURE).ok()?;
        let p = image::open(&self.picture).ok()?.to_rgba8();
        let (w, h) = p.dimensions();
        if w.max(h) <= DECAL_PIXELS {
            return Some(p);
        }
        let k = DECAL_PIXELS as f32 / w.max(h) as f32;
        Some(image::imageops::resize(&p, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), image::imageops::FilterType::Triangle))
    }
}

impl Coats {
    /// The coat on a material, if there's one that changes anything.
    pub fn get(&self, id: &str) -> Option<&Coat> {
        self.set.get(id).filter(|c| !c.bare())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decal_lies_upright_on_a_wall_and_turns() {
        let d = Decal { width: 2.0, ..Decal::new("x.png".into(), Vec3::ZERO, Vec3::Y) };
        let [u, v] = d.sides(2.0);
        assert!(u.abs_diff_eq(-Vec3::X * 2.0, 1e-5) && v.abs_diff_eq(Vec3::Z, 1e-5), "{u} {v}");
        let [u, _] = Decal { turn: 90.0, ..d.clone() }.sides(2.0);
        assert!(u.abs_diff_eq(Vec3::Z * 2.0, 1e-5), "{u}");
        // on a floor, the top of it is to the north
        let [u, v] = Decal::new("x.png".into(), Vec3::ZERO, Vec3::Z).sides(1.0);
        assert!(u.abs_diff_eq(Vec3::X, 1e-5) && v.abs_diff_eq(Vec3::Y, 1e-5));
        assert!(d.read().is_none(), "no such picture");
    }

    #[test]
    fn a_coat_changes_only_what_it_names() {
        let base = Mat { color: Vec3::splat(0.4), rough: 0.6, metal: 0.0, ..Default::default() };
        // an empty coat is as if there were none
        let mut m = base.clone();
        Coat::default().apply(&mut m);
        assert_eq!((m.color, m.rough, m.metal, m.kind), (base.color, base.rough, base.metal, base.kind));

        let mut m = base.clone();
        Coat { rough: Some(0.05), metal: Some(1.0), color: Some(Vec3::new(0.2, 0.1, 0.05)), ..Default::default() }.apply(&mut m);
        assert_eq!((m.rough, m.metal, m.color), (0.05, 1.0, Vec3::new(0.2, 0.1, 0.05)));

        // glass on, then off again
        let mut m = base.clone();
        Coat { glass: Some(true), ..Default::default() }.apply(&mut m);
        assert_eq!(m.kind, Kind::Glass);
        Coat { glass: Some(false), ..Default::default() }.apply(&mut m);
        assert_eq!(m.kind, Kind::Solid);

        // a colour over a grain picture keeps its room above 1
        let mut m = Mat { picture: Some(0), ..base.clone() };
        Coat { color: Some(Vec3::splat(0.5)), ..Default::default() }.apply(&mut m);
        assert_eq!(m.color, Vec3::splat(0.5 * GRAIN_TOP));

        // glow turns it into a light
        let mut m = base.clone();
        Coat { glow: Some(4.0), ..Default::default() }.apply(&mut m);
        assert_eq!((m.kind, m.glow), (Kind::Light, 4.0));

        // water makes it see-through and rippled
        let mut m = base.clone();
        Coat { ripple: Some(0.4), ..Default::default() }.apply(&mut m);
        assert_eq!((m.kind, m.ripple), (Kind::Glass, 0.4));
    }

    #[test]
    fn what_nobody_could_have_meant_is_not_sane() {
        assert!(Coat::default().sane());
        assert!(Coat { rough: Some(0.5), color: Some(Vec3::splat(0.3)), ..Default::default() }.sane());
        assert!(!Coat { rough: Some(f32::NAN), ..Default::default() }.sane());
        assert!(!Coat { color: Some(Vec3::new(-1.0, 0.0, 0.0)), ..Default::default() }.sane());
        assert!(!Coat { name: Some("x".repeat(500)), ..Default::default() }.sane());
    }

    #[test]
    fn glass_is_solid_or_a_pane_as_it_is_told() {
        let mut m = Mat { rough: 0.9, solid: true, ..Default::default() };
        Coat { glass: Some(true), ..Default::default() }.apply(&mut m);
        // (a rough wall made see-through is clear, not frosted)
        assert_eq!((m.kind, m.solid, m.rough), (Kind::Glass, true, 0.0));
        Coat { solid: Some(false), rough: Some(0.5), ..Default::default() }.apply(&mut m);
        assert_eq!((m.solid, m.rough), (false, 0.5));
        // coats kept before there was solid glass say nothing of it
        assert_eq!(serde_json::from_str::<Coat>(r#"{"glass":true}"#).unwrap().solid, None);
    }
}
