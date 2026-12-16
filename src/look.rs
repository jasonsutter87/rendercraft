//! From light to a picture: how bright, and what a film makes of it.

use glam::Vec3;
use image::{Rgb, RgbImage};

pub fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// ACES, as SketchCraft draws.
fn film(x: Vec3) -> Vec3 {
    let (a, b, c, d, e) = (2.51, 0.03, 2.43, 0.59, 0.14);
    ((x * (x * a + b)) / (x * (x * c + d) + e)).clamp(Vec3::ZERO, Vec3::ONE)
}

pub fn picture(light: &[Vec3], width: u32, height: u32, exposure: f32) -> RgbImage {
    let px = light.iter().flat_map(|l| film(*l * exposure).to_array()).map(|c| (to_srgb(c).clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    RgbImage::from_raw(width, height, px.collect()).unwrap_or_else(|| RgbImage::from_pixel(width, height, Rgb([0; 3])))
}
