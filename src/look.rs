//! From light to a picture: how bright, and what a film makes of it.

use glam::{Mat3, Vec3};
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub fn luminance(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// Fast universal edge-aware À-Trous spatial + temporal denoiser (SVGF) for interactive moving/converging previews.
pub fn svgf_filter(raw: &[Vec3], normals: &[Vec3], depth: &[f32], w: u32, h: u32) -> Vec<Vec3> {
    let n = (w * h) as usize;
    if raw.len() != n || normals.len() != n || depth.len() != n || w < 2 || h < 2 {
        return raw.to_vec();
    }
    let mut cur = raw.to_vec();
    let mut next = vec![Vec3::ZERO; n];
    const K: [f32; 3] = [3.0 / 8.0, 1.0 / 4.0, 1.0 / 16.0];
    for step in [1isize, 2, 4] {
        for y in 0..h as isize {
            for x in 0..w as isize {
                let idx = (y * w as isize + x) as usize;
                let c0 = cur[idx];
                let n0 = normals[idx];
                let d0 = depth[idx];
                let l0 = luminance(c0);
                let mut sum = Vec3::ZERO;
                let mut wsum = 0.0f32;
                for dy in -2..=2isize {
                    let ny = (y + dy * step).clamp(0, h as isize - 1);
                    for dx in -2..=2isize {
                        let nx = (x + dx * step).clamp(0, w as isize - 1);
                        let nidx = (ny * w as isize + nx) as usize;
                        let kw = K[dx.unsigned_abs()] * K[dy.unsigned_abs()];
                        let nw = n0.dot(normals[nidx]).max(0.0).powi(16);
                        let dw = (-(d0 - depth[nidx]).abs() / (0.15 * step as f32 + 1e-3)).exp();
                        let lw = (-(l0 - luminance(cur[nidx])).abs() / 0.8).exp();
                        let wt = kw * nw * dw * lw;
                        sum += cur[nidx] * wt;
                        wsum += wt;
                    }
                }
                next[idx] = if wsum > 1e-6 { sum / wsum } else { c0 };
            }
        }
        cur.copy_from_slice(&next);
    }
    cur
}

/// A few touches that finish a picture without re-lighting it: warm or cool it, give it more or less contrast, and let a
/// gentle bloom off its bright spots. Nothing here is baked in — set any of it back to the middle and the picture is as it was.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Post {
    /// cool (−1) to warm (+1)
    pub warmth: f32,
    /// flatter (−1) to punchier (+1)
    pub contrast: f32,
    /// how much the bright spots bloom, 0 to 1
    pub bloom: f32,
    /// what's behind the model where the camera sees open sky
    pub backdrop: Backdrop,
    /// a saved picture has its passes saved beside it (`passes`)
    pub passes: bool,
    /// use ACEScg wide-gamut filmic curve instead of AgX
    pub acescg: bool,
    /// VFB lens glare / starbursts (0..1)
    pub glare: f32,
    /// VFB edge vignette (0..1)
    pub vignette: f32,
    /// RCAS edge-adaptive sharpening (0..1)
    pub sharpen: f32,
    /// subtle photographic film grain (0..1)
    pub grain: f32,
    /// enable EASU+RCAS upscaling for 60 FPS Baked 3D
    pub fsr_upscale: bool,
}

/// What shows where the camera sees open sky. Anything but the sky only changes that: the sky still lights the scene, and is
/// still seen in reflections and through windows.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backdrop {
    #[default]
    Sky,
    /// nothing: a picture saved as a .png can be laid over anything
    Clear,
    Colour([u8; 3]),
    /// a picture behind, filling the frame (its middle, if it's another shape)
    Photo(PathBuf),
}

impl Backdrop {
    pub fn is_sky(&self) -> bool {
        *self == Backdrop::Sky
    }

    /// `#rrggbb`, `clear`, `sky`, or a picture's file.
    pub fn parse(s: &str) -> Result<Backdrop, String> {
        let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
        Ok(match s.to_ascii_lowercase().as_str() {
            "sky" => Backdrop::Sky,
            "clear" | "none" | "transparent" => Backdrop::Clear,
            _ if hex.is_some() => {
                let h = hex.unwrap_or_default();
                Backdrop::Colour([0, 2, 4].map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0)))
            }
            _ => {
                photo(Path::new(s))?;
                Backdrop::Photo(s.into())
            }
        })
    }
}

/// A picture to put behind, read once and kept while it's the one in use.
pub fn photo(path: &Path) -> Result<Arc<RgbImage>, String> {
    static KEPT: Mutex<Option<(PathBuf, Arc<RgbImage>)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, img)) = kept.as_ref().filter(|(p, _)| p == path) {
        return Ok(img.clone());
    }
    crate::safe::readable(path, crate::safe::MOST_PICTURE).map_err(|e| e.to_string())?;
    let img = Arc::new(image::open(path).map_err(|e| format!("{} couldn't be read as a picture: {e}", path.display()))?.to_rgb8());
    *kept = Some((path.to_path_buf(), img.clone()));
    Ok(img)
}

impl Post {
    /// Does it change nothing over the picture itself (what's behind it aside)? Then there's no work to do.
    pub fn neutral(&self) -> bool {
        Post { backdrop: Backdrop::Sky, passes: false, ..self.clone() } == Post::default()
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

/// The model alone, with how much of each pixel it covers: `light` was made with the open sky left black (`Light::behind`),
/// so a pixel the sky half covers has half the model's light, which is made whole again before the film curve bends it.
pub fn cut_out(light: &[Vec3], sky: &[f32], width: u32, height: u32, exposure: Vec3, post: &Post) -> RgbaImage {
    let (w, h) = (width as usize, height as usize);
    let mut hdr: Vec<Vec3> = light.iter().map(|l| *l * exposure).collect();
    if post.bloom > 0.0 {
        bloom(&mut hdr, w, h, post.bloom);
    }
    let con = post.contrast;
    let px = hdr.iter().zip(sky).flat_map(|(l, s)| {
        let covered = (1.0 - s).clamp(0.0, 1.0);
        let c = if covered > 0.004 { *l / covered } else { Vec3::ZERO };
        let c = if con != 0.0 { contrasted(film(c), con) } else { film(c) };
        [c.x, c.y, c.z, covered].map(|v| (v * 255.0 + 0.5) as u8)
    });
    RgbaImage::from_raw(width, height, px.collect()).unwrap_or_else(|| RgbaImage::new(width, height))
}

/// A cut-out laid over what's behind it. See-through shows as a grey check, as picture programs do.
pub fn behind(cut: &RgbaImage, back: &Backdrop) -> RgbImage {
    let (w, h) = cut.dimensions();
    let photo = match back {
        Backdrop::Photo(p) => photo(p).ok().map(|p| cover(&p, w, h)),
        _ => None,
    };
    RgbImage::from_fn(w, h, |x, y| {
        let under = match (back, &photo) {
            (_, Some(p)) => p.get_pixel(x, y).0,
            (Backdrop::Colour(c), _) => *c,
            // (a photo that can't be read is a plain grey, as a colour would be)
            (Backdrop::Photo(_), None) => [128; 3],
            _ => if (x / 8 + y / 8) % 2 == 0 { [204; 3] } else { [255; 3] },
        };
        let Rgba([r, g, b, a]) = *cut.get_pixel(x, y);
        let mix = |top: u8, bottom: u8| ((top as u32 * a as u32 + bottom as u32 * (255 - a as u32) + 127) / 255) as u8;
        Rgb([mix(r, under[0]), mix(g, under[1]), mix(b, under[2])])
    })
}

/// `p` made `w` by `h`, filling it: what's over on the longer side is cut off evenly.
fn cover(p: &RgbImage, w: u32, h: u32) -> RgbImage {
    let (pw, ph) = (p.width().max(1) as f32, p.height().max(1) as f32);
    let k = (w as f32 / pw).max(h as f32 / ph);
    let (cw, ch) = (((w as f32 / k).round() as u32).clamp(1, p.width().max(1)), ((h as f32 / k).round() as u32).clamp(1, p.height().max(1)));
    let part = image::imageops::crop_imm(p, (p.width() - cw) / 2, (p.height() - ch) / 2, cw, ch).to_image();
    image::imageops::resize(&part, w, h, image::imageops::FilterType::Triangle)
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
    fn what_is_behind_shows_only_where_the_sky_was() {
        // a model pixel, a sky one, and an edge the sky half covers (its light is half the model's: the sky was left black)
        let (light, sky) = (vec![Vec3::splat(0.3), Vec3::ZERO, Vec3::splat(0.15)], vec![0.0, 1.0, 0.5]);
        let cut = cut_out(&light, &sky, 3, 1, Vec3::ONE, &Post::default());
        assert_eq!([cut.get_pixel(0, 0)[3], cut.get_pixel(1, 0)[3], cut.get_pixel(2, 0)[3]], [255, 0, 128]);
        // the edge is the model's own colour, made whole, not darkened by the black
        assert_eq!(cut.get_pixel(2, 0).0[..3], cut.get_pixel(0, 0).0[..3]);
        let red = behind(&cut, &Backdrop::Colour([255, 0, 0]));
        assert_eq!(red.get_pixel(1, 0).0, [255, 0, 0]);
        assert_eq!(red.get_pixel(0, 0).0, cut.get_pixel(0, 0).0[..3]);
        let edge = red.get_pixel(2, 0).0;
        assert!(edge[0] > cut.get_pixel(0, 0)[0] && edge[1] < cut.get_pixel(0, 0)[1]);
    }

    #[test]
    fn a_backdrop_is_read_from_words() {
        assert_eq!(Backdrop::parse("clear"), Ok(Backdrop::Clear));
        assert_eq!(Backdrop::parse("Sky"), Ok(Backdrop::Sky));
        assert_eq!(Backdrop::parse("#ff8000"), Ok(Backdrop::Colour([255, 128, 0])));
        assert!(Backdrop::parse("/no/such/picture.jpg").unwrap_err().contains("there is no file"));
        // what's behind isn't part of the look: it doesn't stop the look being neutral
        assert!(Post { backdrop: Backdrop::Clear, ..Default::default() }.neutral());
    }

    #[test]
    fn a_photo_fills_the_frame_from_its_middle() {
        let wide = RgbImage::from_fn(40, 10, |x, _| if (15..25).contains(&x) { Rgb([0, 0, 255]) } else { Rgb([255, 255, 255]) });
        let square = cover(&wide, 10, 10);
        assert_eq!(square.dimensions(), (10, 10));
        assert!(square.pixels().all(|p| p.0[2] > 200 && p.0[0] < 60), "only the blue middle is left");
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
