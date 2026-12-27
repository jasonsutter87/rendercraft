//! A picture as if it were painted (#122): flat washes of colour, and dark lines round the model. It's made from the finished
//! picture and from what's known of what it shows (which way each bit faces, and how far off it is). So walls stay clear and
//! lines are where the edges are, and the paint runs freely only in what's fine and uneven: plants, grass, and the sky.

use crate::denoise::each;
use glam::Vec3;
use image::RgbImage;
use serde::{Deserialize, Serialize};

/// Sizes here are for a picture this tall; they grow with it.
const TALL: f32 = 1080.0;
/// Further than this is sky (which is put at 10 km).
const FAR: f32 = 9e3;
/// Past this, level ground is only seen as it goes off to the horizon.
const HORIZON: f32 = 300.0;
/// How freely the sky is painted.
const SKY: f32 = 0.5;
/// How many rows are worked on at a time.
const ROWS: usize = 48;

/// How it's painted. Each is 1 as usual, 0 for none of it, and up to 2 (`MOST`) for twice as much.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Paint {
    /// how dark the lines round things are
    pub lines: f32,
    /// how far the paint runs, and how plainly it lies in steps from dark to light
    pub wash: f32,
    /// how strong the colors are
    pub color: f32,
    /// the grain of the paper, and the paint that gathers at the edge of a wash
    pub texture: f32,
}

pub const MOST: f32 = 2.0;

impl Default for Paint {
    fn default() -> Self {
        Paint { lines: 1.0, wash: 1.0, color: 1.0, texture: 1.0 }
    }
}

impl Paint {
    pub fn sane(&self) -> bool {
        [self.lines, self.wash, self.color, self.texture].into_iter().all(|v| (0.0..=MOST).contains(&v))
    }
}

/// What a picture shows, as someone who paints it sees it.
pub struct Drawing {
    /// how much of a line there is at each pixel, 0..1
    ink: Vec<f32>,
    /// how freely the paint runs there, 0 (a wall) to 1 (leaves, the sky)
    loose: Vec<f32>,
}

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn scale(h: usize) -> f32 {
    h as f32 / TALL
}

/// The mean of a square so wide on each side, for every pixel, however wide it is.
fn boxed(of: &[f32], w: usize, h: usize, by: usize) -> Vec<f32> {
    let run = |of: &[f32], w: usize, h: usize| {
        // (along the rows, and turned over, so that the next time it's along the columns)
        let mut out = vec![0.0; w * h];
        for (y, row) in of.chunks_exact(w).enumerate() {
            let mut sum: f64 = row[..by.min(w)].iter().map(|v| f64::from(*v)).sum();
            for x in 0..w {
                if x + by < w {
                    sum += f64::from(row[x + by]);
                }
                if x > by {
                    sum -= f64::from(row[x - by - 1]);
                }
                out[x * h + y] = (sum / ((x + by).min(w - 1) - x.saturating_sub(by) + 1) as f64) as f32;
            }
        }
        out
    };
    run(&run(of, w, h), h, w)
}

impl Drawing {
    /// `normal`: which way what each pixel shows faces; `far`: how far off it is.
    pub fn of(normal: &[Vec3], far: &[f32], w: usize, h: usize) -> Drawing {
        let mut edge = vec![0.0f32; w * h];
        let step = (0.5 * scale(h)).round().max(1.0) as usize;
        let near = |i: usize| 1.0 / far[i].max(1e-3);
        each(edge.chunks_mut(w).collect(), |y, row: &mut [f32]| {
            for (x, e) in row.iter_mut().enumerate() {
                let i = y * w + x;
                let (l, r, u, d) = (y * w + x.saturating_sub(step), y * w + (x + step).min(w - 1), y.saturating_sub(step) * w + x, (y + step).min(h - 1) * w + x);
                for (a, b) in [(l, r), (u, d)] {
                    // turned another way
                    if far[a] < FAR && far[b] < FAR && normal[a] != Vec3::ZERO && normal[b] != Vec3::ZERO {
                        let (n, m) = (normal[a].normalize_or_zero(), normal[b].normalize_or_zero());
                        *e = e.max(smooth(0.12, 0.4, 1.0 - n.dot(m)));
                    }
                    // or something else behind it (on anything flat, one over how far off it is goes evenly)
                    let (na, nb, nc) = (near(a), near(b), near(i));
                    // (level ground that ends at the sky is the horizon, which nobody draws round)
                    // (sky faces nowhere, also where a window mirrors some of the room over it)
                    let level = |i: usize| far[i] > FAR || normal[i].z >= 0.92 * normal[i].length();
                    if far[a].max(far[b]).max(far[i]) > HORIZON && level(a) && level(b) {
                        continue;
                    }
                    *e = e.max(smooth(0.03, 0.09, (na + nb - 2.0 * nc).abs() / na.max(nb).max(nc)));
                }
            }
        });
        // a line goes on, one way or another; grain and blades of grass don't
        let run = (15.0 * scale(h)).round().max(4.0) as i32;
        let mut line = vec![0.0f32; w * h];
        each(line.chunks_mut(w).collect(), |y, row: &mut [f32]| {
            for (x, o) in row.iter_mut().enumerate().filter(|(x, _)| edge[y * w + x] > 0.0) {
                let goes = |dx: f32, dy: f32| {
                    let at = |k: i32| {
                        let (px, py) = (x as f32 + dx * k as f32, y as f32 + dy * k as f32);
                        edge[(py.round().clamp(0.0, h as f32 - 1.0) as usize) * w + px.round().clamp(0.0, w as f32 - 1.0) as usize]
                    };
                    // (it may end here, or turn a corner: the better of its two ways)
                    let way = |s: i32| (1..=run).map(|k| at(k * s)).sum::<f32>() / run as f32;
                    way(1).max(way(-1))
                };
                let best = (0..12).map(|k| (k as f32 * std::f32::consts::PI / 12.0).sin_cos()).map(|(dy, dx)| goes(dx, dy)).fold(0.0, f32::max);
                *o = edge[y * w + x] * smooth(0.55, 0.85, best);
            }
        });
        // where it's all edges there's nothing to draw a line round: leaves
        let by = (9.0 * scale(h)).round().max(3.0) as usize;
        let crowd = boxed(&edge, w, h, by);
        let rough: Vec<f32> = edge.iter().zip(&line).map(|(e, l)| e - l).collect();
        // (looked at from further off: it's what the whole of it is made of)
        let rough = boxed(&boxed(&rough, w, h, by), w, h, 2 * by);
        let ink: Vec<f32> = line.iter().zip(&crowd).zip(&rough).map(|((l, c), r)| l * (1.0 - smooth(0.3, 0.48, *c)) * (1.0 - smooth(0.05, 0.12, *r))).collect();
        // (one stroke, and not the two sides of an edge)
        let ink = boxed(&ink, w, h, 1).iter().map(|v| smooth(0.2, 0.75, *v)).collect();
        let loose: Vec<f32> = crowd.iter().zip(&rough).zip(far).map(|((c, r), f)| if *f > FAR { SKY } else { smooth(0.25, 0.5, *c).max(smooth(0.03, 0.14, *r)) }).collect();
        Drawing { ink, loose: boxed(&loose, w, h, (6.0 * scale(h)).round().max(1.0) as usize) }
    }

    /// The same with the left side joined to the right, as all round a panorama: so much more on each side.
    fn round(&self, w: usize, more: usize) -> Drawing {
        Drawing { ink: widened(&self.ink, w, more), loose: widened(&self.loose, w, more) }
    }
}

fn widened<T: Copy>(of: &[T], w: usize, more: usize) -> Vec<T> {
    of.chunks_exact(w).flat_map(|r| r[w - more..].iter().chain(r).chain(&r[..more]).copied()).collect()
}

/// Uneven, as paper and water are: -1..1, about one bump to each whole step.
fn uneven(x: f32, y: f32, seed: u32) -> f32 {
    let at = |x: i32, y: i32| {
        let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
        n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
        n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
        ((n ^ (n >> 15)) & 0xFFFF) as f32 / 32767.5 - 1.0
    };
    let (ix, iy) = (x.floor(), y.floor());
    let ease = |f: f32| f * f * (3.0 - 2.0 * f);
    let (fx, fy, ix, iy) = (ease(x - ix), ease(y - iy), ix as i32, iy as i32);
    let across = |y: i32| at(ix, y) * (1.0 - fx) + at(ix + 1, y) * fx;
    across(iy) * (1.0 - fy) + across(iy + 1) * fy
}

/// Each pixel is the colour of the calmest of the four squares it's a corner of (Kuwahara's way): what's nearly alike runs
/// together, and an edge stays where it is.
fn washed(px: &[Vec3], drawing: &Drawing, much: f32, w: usize, h: usize) -> Vec<Vec3> {
    if much <= 0.0 {
        return px.to_vec();
    }
    // (the size of the brush; at the most, three times the usual)
    let much = much.powf(1.6);
    let (least, most) = ((2.0 * much * scale(h)).round().max(1.0), (8.0 * much * scale(h)).round().max(2.0));
    let reach = most as usize;
    let mut out = vec![Vec3::ZERO; w * h];
    each(out.chunks_mut(w * ROWS).collect(), |part, rows: &mut [Vec3]| {
        let top = part * ROWS;
        let (from, to) = (top.saturating_sub(reach), (top + rows.len() / w + reach).min(h));
        // sums from the corner on: colour, and how bright squared
        let wide = w + 1;
        let mut sums = vec![[0.0f64; 4]; wide * (to - from + 1)];
        for y in from..to {
            let mut run = [0.0f64; 4];
            for x in 0..w {
                let c = px[y * w + x];
                let l = crate::look::luminance(c);
                for (r, v) in run.iter_mut().zip([c.x, c.y, c.z, l * l]) {
                    *r += f64::from(v);
                }
                let above = sums[(y - from) * wide + x + 1];
                sums[(y - from + 1) * wide + x + 1] = std::array::from_fn(|k| above[k] + run[k]);
            }
        }
        for (i, o) in rows.iter_mut().enumerate() {
            let (x, y) = (i % w, top + i / w);
            let r = (least + (most - least) * drawing.loose[y * w + x]).round() as usize;
            let (mut sum, mut all) = (Vec3::ZERO, 0.0);
            for (x0, x1) in [(x.saturating_sub(r), x + 1), (x, (x + r + 1).min(w))] {
                for (y0, y1) in [(y.saturating_sub(r), y + 1), (y, (y + r + 1).min(h))] {
                    let s = |x: usize, y: usize| sums[(y - from) * wide + x];
                    let (a, b, c, d) = (s(x0, y0), s(x1, y0), s(x0, y1), s(x1, y1));
                    let n = ((x1 - x0) * (y1 - y0)) as f64;
                    let [r, g, b, l2]: [f32; 4] = std::array::from_fn(|k| ((d[k] - b[k] - c[k] + a[k]) / n) as f32);
                    let mean = Vec3::new(r, g, b);
                    let spread = (l2 - crate::look::luminance(mean).powi(2)).max(0.0);
                    let k = 1.0 / (1e-5 + spread).powi(3);
                    sum += mean * k;
                    all += k;
                }
            }
            *o = sum / all;
        }
    });
    out
}

/// The picture, painted. `round`: its left side goes on at its right, as a panorama's does.
pub fn painted(picture: &RgbImage, drawing: &Drawing, how: &Paint, round: bool) -> RgbImage {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    if w < 8 || h < 8 {
        return picture.clone();
    }
    let px: Vec<Vec3> = picture.pixels().map(|p| Vec3::from(p.0.map(|v| f32::from(v) / 255.0))).collect();
    let more = if round { ((40.0 * scale(h)).ceil() as usize).min(w) } else { 0 };
    let out = if round {
        let all = paint(&widened(&px, w, more), &drawing.round(w, more), how, w + 2 * more, h, w);
        all.chunks_exact(w + 2 * more).flat_map(|r| r[more..more + w].to_vec()).collect()
    } else {
        paint(&px, drawing, how, w, h, w)
    };
    let bytes = out.into_iter().flat_map(|c| (c.clamp(Vec3::ZERO, Vec3::ONE) * 255.0 + 0.5).to_array().map(|v| v as u8)).collect();
    RgbImage::from_raw(picture.width(), picture.height(), bytes).unwrap_or_else(|| picture.clone())
}

/// `turn`: the paper is the same again after so many pixels across.
fn paint(px: &[Vec3], drawing: &Drawing, how: &Paint, w: usize, h: usize, turn: usize) -> Vec<Vec3> {
    let s = scale(h);
    let more = (w - turn) / 2;
    let mut wash = washed(px, drawing, how.wash, w, h);
    // a few steps from dark to light, as from one wash laid over another. Their edges wander, but not on a wall
    const STEPS: f32 = 8.0;
    each(wash.chunks_mut(w).collect(), |y, row: &mut [Vec3]| {
        for (x, c) in row.iter_mut().enumerate() {
            let loose = drawing.loose[y * w + x];
            let (px, py) = (((x + turn - more) % turn) as f32 / s, y as f32 / s);
            let l = crate::look::luminance(*c).max(1e-3);
            let wander = (uneven(px / 170.0, py / 70.0, 1) * 0.7 + uneven(px / 30.0, py / 22.0, 2) * 0.2) * loose;
            let v = l * STEPS + wander;
            let stepped = (v.floor() + smooth(0.3, 0.7, v - v.floor())) / STEPS;
            let to = l + (stepped - l) * ((0.25 + 0.55 * loose) * how.wash).min(1.0);
            // (thin paint: the paper lights it from behind)
            let thin = *c * (to.max(0.0) / l);
            let grey = Vec3::splat(crate::look::luminance(thin));
            *c = (Vec3::ONE - (Vec3::ONE - (grey + (thin - grey) * 1.18 * how.color)) * 0.9).clamp(Vec3::ZERO, Vec3::ONE);
        }
    });
    // paint gathers at the edge of a wash; it settles in the hollows of the paper; and then the lines
    let step = (1.5 * s).round().max(1.0) as usize;
    let mut out = vec![Vec3::ZERO; w * h];
    each(out.chunks_mut(w).collect(), |y, row: &mut [Vec3]| {
        for (x, o) in row.iter_mut().enumerate() {
            let i = y * w + x;
            let l = |x: usize, y: usize| crate::look::luminance(wash[y * w + x]);
            let steep = (l(x.saturating_sub(step), y) - l((x + step).min(w - 1), y)).abs() + (l(x, y.saturating_sub(step)) - l(x, (y + step).min(h - 1))).abs();
            let (px, py) = (((x + turn - more) % turn) as f32 / s, y as f32 / s);
            let paper = uneven(px / 2.2, py / 2.2, 3) * 0.6 + uneven(px / 5.0, py / 5.0, 4) * 0.4;
            let c = wash[i] * (1.0 - 0.22 * how.texture * smooth(0.02, 0.25, steep)) * (1.0 + 0.035 * how.texture * paper);
            *o = c.lerp(Vec3::new(0.1, 0.11, 0.13), (0.85 * how.lines).min(1.0) * drawing.ink[i].powf(1.0 / how.lines.max(1.0)));
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    const W: usize = 160;
    const H: usize = 90;

    /// A wall on the left, one that's turned another way in the middle, and leaves on the right, with grain on all of it.
    fn scene() -> (RgbImage, Vec<Vec3>, Vec<f32>) {
        let grain = |x: usize, y: usize| uneven(x as f32 + 0.5, y as f32 + 0.5, 9);
        let picture = RgbImage::from_fn(W as u32, H as u32, |x, y| {
            let g = grain(x as usize, y as usize);
            Rgb(match x {
                0..50 => [200.0 + g * 6.0; 3],
                50..100 => [120.0 + g * 6.0; 3],
                _ => [60.0 + g * 40.0, 110.0 + g * 60.0, 50.0],
            }.map(|v| v as u8))
        });
        let normal = (0..W * H).map(|i| match i % W {
            0..50 => Vec3::X,
            50..100 => Vec3::Y,
            x => Vec3::new(grain(x, i / W), grain(x + 500, i / W), 0.3).normalize(),
        }).collect();
        (picture, normal, vec![5.0; W * H])
    }

    #[test]
    fn walls_are_flat_with_a_line_between_them_and_leaves_have_none() {
        let (picture, normal, far) = scene();
        let d = Drawing::of(&normal, &far, W, H);
        let at = |v: &[f32], x: usize| v[45 * W + x];
        assert!(at(&d.ink, 50) > 0.9 && at(&d.ink, 25) == 0.0 && at(&d.ink, 75) == 0.0);
        let leaves = (20..70).flat_map(|y| (115..150).map(move |x| y * W + x)).map(|i| d.ink[i]).sum::<f32>() / 1750.0;
        assert!(leaves < 0.15, "{leaves}");
        assert!(at(&d.loose, 25) < 0.01 && at(&d.loose, 130) > 0.7);
        let p = painted(&picture, &d, &Paint::default(), false);
        assert_eq!(p.dimensions(), picture.dimensions());
        assert!(p.get_pixel(50, 45).0[0] < 80, "the line is dark");
        let spread = |p: &RgbImage| {
            let v: Vec<f32> = (10..80).flat_map(|y| (10..40).map(move |x| (x, y))).map(|(x, y)| f32::from(p.get_pixel(x, y).0[1])).collect();
            let m = v.iter().sum::<f32>() / v.len() as f32;
            (v.iter().map(|v| (v - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt()
        };
        assert!(spread(&p) < 5.0, "a wall is no blotchier for it: {}", spread(&p));
    }

    #[test]
    fn lines_wash_color_and_texture_each_do_their_own() {
        let (picture, normal, far) = scene();
        let d = Drawing::of(&normal, &far, W, H);
        let of = |how: Paint| painted(&picture, &d, &how, false);
        let usual = Paint::default();
        let line = |p: &RgbImage| p.get_pixel(50, 45).0[0];
        let [none, some, more] = [0.0, 1.0, 2.0].map(|lines| line(&of(Paint { lines, ..usual })));
        assert!(none > some + 40 && some > more, "{none} {some} {more}");
        // (how much the green of the leaves stands out, and how uneven they are)
        let leaves = |p: &RgbImage| (20..70).flat_map(|y| (115..150).map(move |x| (x, y))).map(|(x, y)| p.get_pixel(x, y).0.map(f32::from)).collect::<Vec<_>>();
        let green = |p: &RgbImage| leaves(p).iter().map(|c| c[1] - c[0].max(c[2])).sum::<f32>() / 1750.0;
        let [none, some, more] = [0.0, 1.0, 2.0].map(|color| green(&of(Paint { color, ..usual })));
        assert!(none.abs() < 2.0 && some > 10.0 && more > some + 5.0, "{none} {some} {more}");
        let uneven = |p: &RgbImage| leaves(p).windows(2).map(|c| (c[0][1] - c[1][1]).abs()).sum::<f32>();
        let [none, some, more] = [0.0, 1.0, 2.0].map(|wash| uneven(&of(Paint { wash, texture: 0.0, ..usual })));
        // (in a picture this small a bigger brush is only a pixel or two)
        assert!(none > 2.0 * some && none > 2.0 * more && some != more, "{none} {some} {more}");
        assert!(uneven(&of(Paint { texture: 2.0, ..usual })) > uneven(&of(Paint { texture: 0.0, ..usual })));
        assert!(usual.sane() && !Paint { wash: f32::NAN, ..usual }.sane() && !Paint { lines: 3.0, ..usual }.sane());
    }

    #[test]
    fn the_same_twice_and_anything_so_small_is_left_alone() {
        let (picture, normal, far) = scene();
        let d = Drawing::of(&normal, &far, W, H);
        assert_eq!(painted(&picture, &d, &Paint::default(), false), painted(&picture, &d, &Paint::default(), false));
        let dot = RgbImage::from_pixel(2, 2, Rgb([9; 3]));
        assert_eq!(painted(&dot, &Drawing::of(&[Vec3::X; 4], &[1.0; 4], 2, 2), &Paint::default(), false), dot);
    }

    #[test]
    fn a_panorama_has_no_seam() {
        // bright in the middle, and the same at both of its ends
        let picture = RgbImage::from_fn(W as u32, H as u32, |x, _| Rgb([(60.0 + 120.0 * (std::f32::consts::PI * x as f32 / W as f32).sin()) as u8; 3]));
        let d = Drawing::of(&vec![Vec3::Z; W * H], &vec![1e5; W * H], W, H);
        let p = painted(&picture, &d, &Paint::default(), true);
        let off = (0..H as u32).map(|y| p.get_pixel(0, y).0[0].abs_diff(p.get_pixel(W as u32 - 1, y).0[0])).max().unwrap();
        assert!(off < 20, "{off}");
    }
}
