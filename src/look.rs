//! From light to a picture: how bright, and what a film makes of it.

use glam::{Mat3, Vec3};
use image::{Rgb, RgbImage};

pub fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// The exposure that suits a picture: its middle tones come out as a photographer would have them. The brightest and the
/// darkest parts have no say, so a window or a lamp in the picture doesn't leave the room dark. A dim scene stays a little
/// dim, a glaring one a little bright. `sky`: how much of each pixel is open sky, which isn't what the picture is of.
pub fn exposure(light: &[Vec3], sky: &[f32]) -> f32 {
    let meter = |skip: bool| -> Vec<f32> { light.iter().zip(sky).filter(|(_, s)| !skip || **s < 0.5).map(|(l, _)| luminance(*l).max(1e-6).log2()).filter(|s| s.is_finite()).collect() };
    let mut stops = meter(true);
    if stops.len() * 50 < light.len() {
        stops = meter(false);
    }
    if stops.is_empty() {
        return 1.0;
    }
    stops.sort_unstable_by(f32::total_cmp);
    let middle = &stops[stops.len() / 10..(stops.len() * 85 / 100).max(stops.len() / 10 + 1)];
    let mean = middle.iter().sum::<f32>() / middle.len() as f32;
    let (aim, keep) = (-1.8, 0.08);
    (aim - mean + keep * (mean - aim)).clamp(-12.0, 14.0).exp2()
}

/// The most a camera opens up: by day as far as it must, but a night that comes out bright isn't one.
pub fn most(dark: f32) -> f32 {
    // (already by dusk)
    (14.0 + (LAMPLIT - 14.0) * (dark * 8.0).min(1.0)).exp2()
}
/// A little under what a room with two lamps on would like.
const LAMPLIT: f32 = 6.6;

/// What to multiply by so the light looks white, most of the way, as an eye or a camera gets used to it. `light` and `albedo`
/// are of the same pixels: one over the other is the light itself, whatever colour it falls on.
pub fn balance(light: &[Vec3], albedo: &[Vec3], sky: &[f32]) -> Vec3 {
    let mut sum = Vec3::ZERO;
    for ((l, a), s) in light.iter().zip(albedo).zip(sky) {
        if *s < 0.5 && a.min_element() > 0.04 {
            let on = *l / *a;
            // (each pixel counts the same, however bright)
            sum += on / luminance(on).max(1e-6);
        }
    }
    if sum.min_element() <= 0.0 {
        return Vec3::ONE;
    }
    let by = (luminance(sum) / sum).powf(0.65).clamp(Vec3::splat(0.5), Vec3::splat(2.0));
    by / luminance(by)
}

/// AgX, the film look of recent Blender versions, which keeps bright colours from going neon: Troy Sobotka's, in Benjamin
/// Wrensch's short form (https://iolite-engine.com/blog_posts/minimal_agx_implementation, MIT).
fn film(light: Vec3) -> Vec3 {
    const IN: Mat3 = Mat3::from_cols_array(&[0.842_479_06, 0.042_328_24, 0.042_375_654, 0.078_433_6, 0.878_468_63, 0.078_433_6, 0.079_223_745, 0.079_166_13, 0.879_142_97]);
    const OUT: Mat3 = Mat3::from_cols_array(&[1.196_879, -0.052_896_85, -0.052_971_635, -0.098_020_88, 1.151_903_1, -0.098_043_45, -0.099_029_74, -0.098_961_18, 1.151_073_7]);
    let (lo, hi) = (-12.473_93, 4.026_069);
    let x = (IN * light.max(Vec3::ZERO)).max(Vec3::splat(1e-10)).map(f32::log2);
    let x = ((x - lo) / (hi - lo)).clamp(Vec3::ZERO, Vec3::ONE);
    let (x2, x4) = (x * x, x * x * x * x);
    let x = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
    // a little more contrast and colour than plain AgX, which is meant to be graded
    let x = x.max(Vec3::ZERO).powf(1.18);
    let grey = Vec3::splat(luminance(x));
    (OUT * (grey + (x - grey) * 1.02)).clamp(Vec3::ZERO, Vec3::ONE)
}

pub fn picture(light: &[Vec3], width: u32, height: u32, exposure: Vec3) -> RgbImage {
    // (AgX's curve is already bent for a screen)
    let px = light.iter().flat_map(|l| film(*l * exposure).to_array()).map(|c| (c * 255.0 + 0.5) as u8);
    RgbImage::from_raw(width, height, px.collect()).unwrap_or_else(|| RgbImage::from_pixel(width, height, Rgb([0; 3])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn film_runs_from_black_to_white_and_keeps_grey_grey() {
        let of = |v: f32| film(Vec3::splat(v));
        assert!(of(0.0).max_element() < 0.01 && of(60.0).min_element() > 0.97);
        let mut last = -1.0;
        for i in 0..40 {
            let c = of(0.001 * 1.35f32.powi(i));
            assert!(c.x >= last && c.max_element() - c.min_element() < 0.02, "{c}");
            last = c.x;
        }
    }

    #[test]
    fn a_dark_room_with_a_bright_window_is_lit_for_the_room() {
        let mut px = vec![Vec3::splat(0.02); 900];
        let seen = vec![0.0; 1000];
        let without = exposure(&px, &seen);
        px.extend(vec![Vec3::splat(5.0); 100]);
        assert!((exposure(&px, &seen) / without).log2().abs() < 0.1);
        assert!((4.0..20.0).contains(&without), "{without}");
    }
}
