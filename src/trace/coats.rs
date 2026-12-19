//! Materials a person has taken over: what they clicked a surface and changed it to. The model's own file is left alone;
//! these are kept beside it on this computer, and put back over the materials the program guessed (see `build::scene`).

use super::{Kind, Mat, GRAIN_TOP};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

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
    /// a colour of their own (linear), in place of the material's
    pub color: Option<Vec3>,
    /// how brightly it glows by itself (0: not at all)
    pub glow: Option<f32>,
    /// make it water: see-through and reflective, with ripples this choppy (0 for a still pond, 1 for rough)
    pub ripple: Option<f32>,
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
            Some(true) => m.kind = Kind::Glass,
            Some(false) if m.kind == Kind::Glass => m.kind = Kind::Solid,
            _ => {}
        }
        if let Some(r) = self.ripple {
            // water is a see-through, reflective surface that happens to ripple
            m.kind = Kind::Glass;
            m.ripple = r;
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
}
