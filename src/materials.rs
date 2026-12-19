//! What each kind of surface looks like: how it shines, and the fine detail a plain colour leaves out.

use crate::surfaces::Kind;
use crate::trace::Picture;
use glam::Vec3;

/// A picture that comes with the program. It brings detail, not colour: the model's own colour is kept.
pub struct Grain {
    pub name: &'static str,
    file: &'static [u8],
    /// metres across and up
    pub size: [f32; 2],
    /// how much of the picture's light and dark shows (1: as photographed)
    contrast: f32,
    /// its boards or fibres run up the picture, not across
    pub upright: bool,
}

pub struct Finish {
    pub rough: f32,
    pub metal: f32,
    pub sheen: f32,
    /// how deep the detail is, from its darkest to its lightest (metres)
    pub depth: f32,
    pub grain: Option<Grain>,
}

macro_rules! grain {
    ($name:literal, $w:expr, $h:expr, $contrast:expr) => {
        Some(Grain { name: $name, file: include_bytes!(concat!("../assets/", $name, ".jpg")), size: [$w, $h], contrast: $contrast, upright: false })
    };
}

/// `color` is linear; `floor`: the surface is part of a floor.
pub fn finish(kind: Kind, color: Vec3, floor: bool) -> Finish {
    let light = crate::look::luminance(color);
    let f = |rough, metal, sheen, depth, grain| Finish { rough, metal, sheen, depth, grain };
    match kind {
        Kind::Wood if floor => f(0.38, 0.0, 0.0, 0.0008, grain!("WoodFloor040", 1.9, 1.9, 1.0).map(|g| Grain { upright: true, ..g })),
        Kind::Wood if light < 0.08 => f(0.4, 0.0, 0.0, 0.0005, grain!("Wood051", 0.8, 0.8, 1.2)),
        Kind::Wood => f(0.42, 0.0, 0.0, 0.0005, grain!("Wood049", 0.8, 0.8, 0.8)),
        Kind::Cloth => f(0.9, 0.0, 0.6, 0.0022, grain!("Fabric030", 0.4, 0.4, 0.9)),
        Kind::Carpet => f(1.0, 0.0, 0.5, 0.012, grain!("Carpet016", 0.8, 0.8, 2.0)),
        Kind::Plaster => f(0.85, 0.0, 0.0, 0.0015, grain!("Plaster001", 2.0, 2.0, 0.35)),
        Kind::Concrete | Kind::Brick => f(0.8, 0.0, 0.0, 0.004, grain!("Concrete034", 2.2, 1.1, 1.5)),
        Kind::Stone if light < 0.12 => f(0.12, 0.0, 0.0, 0.0, grain!("Marble006", 1.0, 1.0, 0.4)),
        Kind::Stone => f(0.14, 0.0, 0.0, 0.0, grain!("Marble012", 1.0, 1.0, 0.6)),
        Kind::Earth => f(0.95, 0.0, 0.0, 0.01, grain!("Concrete034", 0.5, 0.25, 3.0)),
        Kind::Leather => f(0.42, 0.0, 0.1, 0.0, None),
        Kind::Chrome => f(0.14, 1.0, 0.0, 0.0, None),
        Kind::Brass => f(0.22, 1.0, 0.0, 0.0, None),
        Kind::Metal => f(0.32, 1.0, 0.0, 0.0, None),
        Kind::Iron => f(0.45, 0.0, 0.0, 0.0, None),
        Kind::Mirror => f(0.02, 1.0, 0.0, 0.0, None),
        Kind::Ceramic => f(0.1, 0.0, 0.0, 0.0, None),
        Kind::Water => f(0.03, 0.0, 0.0, 0.0, None),
        Kind::Leaf => f(0.4, 0.0, 0.0, 0.0, None),
        Kind::Skin => f(0.5, 0.0, 0.1, 0.0, None),
        Kind::Rubber => f(0.65, 0.0, 0.0, 0.0, None),
        Kind::Gloss => f(0.07, 0.0, 0.0, 0.0, None),
        Kind::Paint => f(0.38, 0.0, 0.0, 0.0, None),
        Kind::Glass | Kind::Glow => f(0.1, 0.0, 0.0, 0.0, None),
    }
}

/// What a model stands on.
pub fn ground(grass: bool) -> Finish {
    if grass {
        Finish { rough: 1.0, metal: 0.0, sheen: 0.0, depth: 0.03, grain: grain!("Grass004", 1.8, 1.8, 0.9) }
    } else {
        Finish { rough: 0.6, metal: 0.0, sheen: 0.0, depth: 0.0, grain: grain!("Concrete034", 5.0, 2.5, 0.8) }
    }
}
pub fn ground_color(grass: bool) -> Vec3 {
    if grass { Vec3::new(0.085, 0.125, 0.03) } else { Vec3::new(0.42, 0.41, 0.39) }
}

impl Finish {
    /// Thin, finely woven: curtains and lampshades.
    pub fn sheer(mut self) -> Finish {
        if self.grain.is_some() {
            self.grain = grain!("Fabric061", 0.2, 0.2, 0.25);
            self.depth = 0.0006;
        }
        self
    }
}

/// How much lighter than its average a grain's lightest spot may be.
pub use crate::trace::GRAIN_TOP;

impl Grain {
    /// The picture with its own colour taken out: what's left multiplies the model's. `GRAIN_TOP` times too dark, to fit in 0..1.
    pub fn load(&self) -> Option<Picture> {
        let img = image::load_from_memory(self.file).ok()?.to_rgb8();
        let px: Vec<Vec3> = img.pixels().map(|p| crate::build::linear(p.0.map(|v| v as f32 / 255.0))).collect();
        let mean = px.iter().sum::<Vec3>() / px.len() as f32;
        let ratio: Vec<Vec3> = px.iter().map(|c| (*c / mean).powf(self.contrast)).collect();
        // (bending the contrast moves the average a little)
        let mean = ratio.iter().sum::<Vec3>() / ratio.len() as f32;
        Some(Picture { w: img.width(), h: img.height(), px: ratio.iter().map(|c| (*c / mean / GRAIN_TOP).min(Vec3::ONE)).collect() })
    }
}

/// The bumps a surface must have to look like its picture, taking lighter for higher. `size`: metres across and up; `depth`:
/// from the darkest to the lightest.
pub fn bumps(of: &Picture, size: [f32; 2], depth: f32) -> Picture {
    let (w, h) = (of.w as usize, of.h as usize);
    let shade: Vec<f32> = of.px.iter().map(|c| crate::look::luminance(*c).max(0.0).sqrt()).collect();
    let mut sorted = shade.clone();
    sorted.sort_unstable_by(f32::total_cmp);
    let range = (sorted[sorted.len() * 98 / 100] - sorted[sorted.len() * 2 / 100]).max(0.02);
    let up = |x: usize, y: usize| shade[(y % h) * w + x % w] / range * depth;
    let (dx, dy) = (size[0] / w as f32, size[1] / h as f32);
    let px = (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        let across = (up(x + 1, y) - up(x + w - 1, y)) / (2.0 * dx);
        let upward = (up(x, y + h - 1) - up(x, y + 1)) / (2.0 * dy);
        // (no slope steeper than 45 degrees: photographs have noise)
        Vec3::new(-across.clamp(-1.0, 1.0), -upward.clamp(-1.0, 1.0), 1.0).normalize() * 0.5 + 0.5
    });
    Picture { w: of.w, h: of.h, px: px.collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grain_brings_detail_and_leaves_the_colour_alone() {
        for kind in [Kind::Wood, Kind::Cloth, Kind::Carpet, Kind::Plaster, Kind::Concrete, Kind::Stone, Kind::Earth] {
            for (color, floor) in [(Vec3::splat(0.4), false), (Vec3::splat(0.02), false), (Vec3::splat(0.4), true)] {
                let p = finish(kind, color, floor).grain.unwrap().load().unwrap();
                let mean = p.px.iter().sum::<Vec3>() * GRAIN_TOP / p.px.len() as f32;
                assert!((mean - 1.0).abs().max_element() < 0.06, "{kind:?}: {mean}");
            }
        }
    }

    #[test]
    fn a_ramp_leans_the_right_way() {
        // lighter to the right, so higher to the right: it leans left
        let p = Picture { w: 8, h: 8, px: (0..64).map(|i| Vec3::splat(((i % 8) as f32 / 8.0).powi(2))).collect() };
        let n = bumps(&p, [1.0, 1.0], 0.2).px[8 * 3 + 3] * 2.0 - 1.0;
        assert!(n.x < -0.1 && n.y.abs() < 1e-5 && n.z > 0.5, "{n}");
    }
}
