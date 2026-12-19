//! From light to a picture: how bright, and what a film makes of it.

use glam::{Mat3, Vec3};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

pub fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// A few touches that finish a picture without re-lighting it: warm or cool it, give it more or less contrast, and let a
/// gentle bloom off its bright spots. Nothing here is baked in — set any of it back to the middle and the picture is as it was.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Post {
    /// cool (−1) to warm (+1)
    pub warmth: f32,
    /// flatter (−1) to punchier (+1)
    pub contrast: f32,
    /// how much the bright spots bloom, 0 to 1
    pub bloom: f32,
}

impl Post {
    /// Does it change nothing? Then there's no work to do.
    pub fn neutral(&self) -> bool {
        *self == Post::default()
    }

    /// Could a person have meant it? A kept file can be damaged or changed by hand.
    pub fn sane(&self) -> bool {
        [self.warmth, self.contrast, self.bloom].into_iter().all(|v| v.is_finite() && v.abs() <= 4.0)
    }

    /// A warm or cool tint that leaves the picture as bright as it was.
    pub fn tint(&self) -> Vec3 {
        let w = self.warmth.clamp(-1.0, 1.0);
        let t = Vec3::new(1.0 + 0.22 * w, 1.0 + 0.02 * w, 1.0 - 0.22 * w);
        t / luminance(t).max(1e-4)
    }
}

/// More or less contrast about the middle grey, on a colour that's already 0..1 for the screen.
fn contrasted(c: Vec3, by: f32) -> Vec3 {
    ((c - Vec3::splat(0.5)) * (1.0 + by.clamp(-1.0, 1.0)) + Vec3::splat(0.5)).clamp(Vec3::ZERO, Vec3::ONE)
}

/// Adds a soft glow off the brightest parts: their light, blurred wide and laid back over the picture.
fn bloom(hdr: &mut [Vec3], w: usize, h: usize, amount: f32) {
    if w < 4 || h < 4 {
        return;
    }
    // what's brighter than the screen can show, which is what blooms
    let mut bright = vec![Vec3::ZERO; w * h];
    for (b, c) in bright.iter_mut().zip(hdr.iter()) {
        *b = *c * ((luminance(*c) - 1.0) / luminance(*c).max(1e-3)).clamp(0.0, 1.0);
    }
    // small, so a wide blur is cheap: average 4x4 blocks, blur that, then spread it back
    let (sw, sh, step) = (w.div_ceil(4), h.div_ceil(4), 4);
    let mut small = vec![Vec3::ZERO; sw * sh];
    for y in 0..h {
        for x in 0..w {
            small[(y / step) * sw + x / step] += bright[y * w + x] / (step * step) as f32;
        }
    }
    let small = blurred(&blurred(&small, sw, sh), sw, sh);
    // spread it back smoothly (bilinear), so the glow has no blocky edges
    let g = |x: i32, y: i32| small[y.clamp(0, sh as i32 - 1) as usize * sw + x.clamp(0, sw as i32 - 1) as usize];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = ((x as f32 + 0.5) / step as f32 - 0.5, (y as f32 + 0.5) / step as f32 - 0.5);
            let (x0, y0, tx, ty) = (fx.floor() as i32, fy.floor() as i32, fx - fx.floor(), fy - fy.floor());
            let top = g(x0, y0) * (1.0 - tx) + g(x0 + 1, y0) * tx;
            let bottom = g(x0, y0 + 1) * (1.0 - tx) + g(x0 + 1, y0 + 1) * tx;
            hdr[y * w + x] += (top * (1.0 - ty) + bottom * ty) * amount * 1.8;
        }
    }
}

/// A separable five-tap blur, run across then down.
fn blurred(of: &[Vec3], w: usize, h: usize) -> Vec<Vec3> {
    const K: [f32; 5] = [0.0625, 0.25, 0.375, 0.25, 0.0625];
    let at = |v: &[Vec3], x: i32, y: i32| v[y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize];
    // plain loops, not nested iterator reductions: the same maths, but kind to the optimiser (an MSVC codegen crash)
    let mut across = vec![Vec3::ZERO; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut sum = Vec3::ZERO;
            for k in 0..5i32 {
                sum += at(of, x + k - 2, y) * K[k as usize];
            }
            across[y as usize * w + x as usize] = sum;
        }
    }
    let mut out = vec![Vec3::ZERO; w * h];
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let mut sum = Vec3::ZERO;
            for k in 0..5i32 {
                sum += at(&across, x, y + k - 2) * K[k as usize];
            }
            out[y as usize * w + x as usize] = sum;
        }
    }
    out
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

pub fn picture(light: &[Vec3], width: u32, height: u32, exposure: Vec3, post: &Post) -> RgbImage {
    let (w, h) = (width as usize, height as usize);
    let mut hdr: Vec<Vec3> = light.iter().map(|l| *l * exposure).collect();
    if post.bloom > 0.0 {
        bloom(&mut hdr, w, h, post.bloom);
    }
    // (AgX's curve is already bent for a screen; contrast is a touch after it)
    let con = post.contrast;
    let px = hdr.iter().flat_map(|l| if con != 0.0 { contrasted(film(*l), con) } else { film(*l) }.to_array()).map(|c| (c * 255.0 + 0.5) as u8);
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
    fn warmth_keeps_a_picture_as_bright_but_shifts_its_colour() {
        let (warm, cool, none) = (Post { warmth: 1.0, ..Default::default() }, Post { warmth: -1.0, ..Default::default() }, Post::default());
        assert!((luminance(warm.tint()) - 1.0).abs() < 1e-3 && (luminance(cool.tint()) - 1.0).abs() < 1e-3);
        assert_eq!(none.tint(), Vec3::ONE);
        assert!(warm.tint().x > warm.tint().z && cool.tint().z > cool.tint().x);
    }

    #[test]
    fn contrast_pushes_light_and_dark_apart() {
        let more = |c| contrasted(c, 1.0);
        assert!(more(Vec3::splat(0.2)).x < 0.2 && more(Vec3::splat(0.8)).x > 0.8);
        assert_eq!(contrasted(Vec3::splat(0.5), 1.0), Vec3::splat(0.5));
        assert_eq!(contrasted(Vec3::splat(0.3), 0.0), Vec3::splat(0.3));
    }

    #[test]
    fn bloom_spreads_a_bright_spot_onto_its_neighbours() {
        let (w, h) = (16, 16);
        let mut hdr = vec![Vec3::splat(0.1); w * h];
        hdr[8 * w + 8] = Vec3::splat(40.0);
        let before = hdr[8 * w + 2];
        bloom(&mut hdr, w, h, 1.0);
        // a dim pixel some way off is lifted, but not as much as one near the spot
        assert!(hdr[8 * w + 2].x > before.x, "a neighbour should catch some glow");
        assert!(hdr[8 * w + 5].x > hdr[8 * w + 2].x);
        // nothing blooms with no bright spot
        let mut flat = vec![Vec3::splat(0.2); w * h];
        bloom(&mut flat, w, h, 1.0);
        assert!(flat.iter().all(|c| (c.x - 0.2).abs() < 1e-4));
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
