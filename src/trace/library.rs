//! A shelf of ready-made materials. Each is only a `Coat`, so it goes on, shows, saves and comes off like one a person made
//! by hand, and the sliders tweak it from there. All are colour and surface only: nothing is fetched or drawn from a file.

use super::Coat;
use glam::Vec3;

/// A kind of surface, to group the shelf by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Brick,
    Wood,
    Concrete,
    Stone,
    Metal,
    Fabric,
    Tile,
    Paint,
    Glass,
    Water,
}

impl Group {
    pub const ALL: [Group; 10] = [Group::Brick, Group::Wood, Group::Concrete, Group::Stone, Group::Metal, Group::Fabric, Group::Tile, Group::Paint, Group::Glass, Group::Water];

    pub fn name(self) -> &'static str {
        match self {
            Group::Brick => "Brick",
            Group::Wood => "Wood",
            Group::Concrete => "Concrete",
            Group::Stone => "Stone",
            Group::Metal => "Metal",
            Group::Fabric => "Fabric",
            Group::Tile => "Tile",
            Group::Paint => "Paint",
            Group::Glass => "Glass",
            Group::Water => "Water",
        }
    }
}

/// One ready-made material: what to call it, its group, a colour as it looks on screen (sRGB), and how it's finished.
pub struct Ready {
    pub name: &'static str,
    pub group: Group,
    srgb: [u8; 3],
    /// matte (1) to glossy (0)
    rough: f32,
    metal: f32,
    glass: bool,
    ripple: Option<f32>,
}

const fn solid(name: &'static str, group: Group, srgb: [u8; 3], rough: f32, metal: f32) -> Ready {
    Ready { name, group, srgb, rough, metal, glass: false, ripple: None }
}

const fn clear(name: &'static str, srgb: [u8; 3], rough: f32) -> Ready {
    Ready { name, group: Group::Glass, srgb, rough, metal: 0.0, glass: true, ripple: None }
}

/// The whole shelf. Names are what a person types too, so keep them short and unique.
pub const READY: &[Ready] = &[
    solid("Red brick", Group::Brick, [156, 74, 56], 0.9, 0.0),
    solid("Weathered brick", Group::Brick, [128, 92, 80], 0.95, 0.0),
    solid("Light oak", Group::Wood, [201, 160, 106], 0.55, 0.0),
    solid("Walnut", Group::Wood, [92, 60, 40], 0.5, 0.0),
    solid("Painted pine", Group::Wood, [222, 196, 150], 0.6, 0.0),
    solid("Smooth concrete", Group::Concrete, [158, 158, 154], 0.8, 0.0),
    solid("Board-formed concrete", Group::Concrete, [132, 130, 124], 0.95, 0.0),
    solid("White marble", Group::Stone, [236, 234, 228], 0.12, 0.0),
    solid("Slate", Group::Stone, [68, 74, 80], 0.7, 0.0),
    solid("Sandstone", Group::Stone, [200, 170, 126], 0.92, 0.0),
    solid("Brushed steel", Group::Metal, [196, 198, 202], 0.4, 1.0),
    solid("Brass", Group::Metal, [205, 163, 80], 0.25, 1.0),
    solid("Copper", Group::Metal, [196, 118, 86], 0.28, 1.0),
    solid("Black steel", Group::Metal, [40, 42, 46], 0.35, 1.0),
    solid("Linen", Group::Fabric, [214, 204, 184], 1.0, 0.0),
    solid("Wool", Group::Fabric, [120, 116, 110], 1.0, 0.0),
    solid("White gloss tile", Group::Tile, [240, 240, 238], 0.05, 0.0),
    solid("Terracotta", Group::Tile, [190, 98, 64], 0.8, 0.0),
    solid("Matte white", Group::Paint, [238, 236, 230], 1.0, 0.0),
    solid("Eggshell", Group::Paint, [232, 224, 206], 0.55, 0.0),
    solid("Sage green", Group::Paint, [150, 168, 140], 0.85, 0.0),
    clear("Clear glass", [255, 255, 255], 0.0),
    clear("Frosted glass", [240, 244, 246], 0.45),
    clear("Tinted glass", [150, 190, 190], 0.0),
    Ready { name: "Still water", group: Group::Water, srgb: [40, 110, 120], rough: 0.0, metal: 0.0, glass: true, ripple: Some(0.0) },
    Ready { name: "Lapping water", group: Group::Water, srgb: [40, 110, 120], rough: 0.0, metal: 0.0, glass: true, ripple: Some(0.5) },
];

/// sRGB (0..=255) as the linear colour the picture is made with.
fn linear(c: [u8; 3]) -> Vec3 {
    let f = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    Vec3::new(f(c[0]), f(c[1]), f(c[2]))
}

impl Ready {
    /// The coat that makes a material this one. It leaves the material's name alone, and says every surface setting so
    /// whatever was there before (glass, water, a glow) doesn't leak through.
    pub fn coat(&self) -> Coat {
        Coat { name: None, rough: Some(self.rough), metal: Some(self.metal), glass: Some(self.glass), solid: None, color: Some(linear(self.srgb)), glow: None, ripple: self.ripple, caustics: None }
    }

    /// The colour to show on its chip (sRGB).
    pub fn chip(&self) -> [u8; 3] {
        self.srgb
    }
}

/// A ready-made material by the name a person gives it, ignoring case.
#[cfg(test)]
pub fn find(name: &str) -> Option<&'static Ready> {
    let n = name.trim();
    READY.iter().find(|r| r.name.eq_ignore_ascii_case(n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Kind, Mat};

    #[test]
    fn every_ready_made_material_is_sane_and_unique() {
        for r in READY {
            assert!(r.coat().sane(), "{}", r.name);
            assert_eq!(READY.iter().filter(|o| o.name.eq_ignore_ascii_case(r.name)).count(), 1, "{}", r.name);
        }
        assert!(Group::ALL.iter().all(|g| READY.iter().any(|r| r.group == *g)), "an empty group");
        assert!(find(" brass ").is_some() && find("nothing").is_none());
    }

    #[test]
    fn a_ready_made_coat_replaces_what_was_there() {
        let base = Mat { color: Vec3::splat(0.4), rough: 0.6, kind: Kind::Glass, ..Default::default() };
        let mut m = base.clone();
        find("Brass").unwrap().coat().apply(&mut m);
        assert_eq!((m.kind, m.metal, m.rough), (Kind::Solid, 1.0, 0.25));
        let mut m = Mat::default();
        find("Clear glass").unwrap().coat().apply(&mut m);
        assert_eq!(m.kind, Kind::Glass);
        find("Lapping water").unwrap().coat().apply(&mut m);
        assert_eq!((m.kind, m.ripple), (Kind::Glass, 0.5));
    }
}
