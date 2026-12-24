//! The learned denoiser for Photoreal: the U-Net of Intel's Open Image Denoise, with its published weights (Apache 2.0, see
//! NOTICE.md here), run by this file alone. No library to ship, so it is the same on every desktop, Android and in a browser
//! tab. It takes the noisy light, the albedo and the normals the path tracer already keeps, and gives the clean light.
//!
//! The layers at full size work in short strips of rows (each needs only a few rows around it), so a picture takes about
//! 250 bytes a pixel and not the 1 KB that whole layers would.

use glam::Vec3;

/// Output channels are worked out this many at a time, for `PX` pixels side by side: what fits the registers of NEON and AVX2.
const LANES: usize = 16;
const PX: usize = 6;
/// Pictures are padded to a multiple of this: the network halves them four times.
const ALIGN: usize = 16;
/// Rows of the full-size picture one piece of work covers (even).
const STRIP: usize = 16;
/// Pictures bigger than this are cleaned in bands, which overlap by more than the network sees.
const MAX_PIXELS: usize = 4 << 20;
const OVERLAP: usize = 176;
/// What the network is given per pixel: light, albedo, normal.
const INPUTS: usize = 9;

/// A 3x3 convolution: its weights in blocks of `LANES` outputs, each [row][column][input][output].
struct Conv {
    ic: usize,
    oc: usize,
    w: Vec<[f32; LANES]>,
    bias: Vec<[f32; LANES]>,
    relu: bool,
}

/// Some rows of a layer: `row(y)` is the picture's row `y`, with a pixel of zeros at both ends; rows not held are zeros.
struct Map {
    w: usize,
    c: usize,
    top: usize,
    data: Vec<f32>,
    zeros: Vec<f32>,
}

impl Map {
    fn new(w: usize, c: usize, top: usize, rows: usize) -> Map {
        let stride = (w + 2) * c;
        Map { w, c, top, data: vec![0.0; stride * rows], zeros: vec![0.0; stride] }
    }
    fn stride(&self) -> usize {
        (self.w + 2) * self.c
    }
    fn row(&self, y: isize) -> &[f32] {
        let s = self.stride();
        usize::try_from(y - self.top as isize).ok().and_then(|r| self.data.get(r * s..(r + 1) * s)).unwrap_or(&self.zeros)
    }
}

#[inline(always)]
fn madd<const FMA: bool>(a: f32, b: f32, c: f32) -> f32 {
    if FMA { a.mul_add(b, c) } else { a * b + c }
}

/// `N` neighbouring pixels of one block of outputs. `rows`: the three input rows, from the pixel left of the first.
#[inline(always)]
fn kernel<const FMA: bool, const N: usize>(rows: [&[f32]; 3], w: &[[f32; LANES]], bias: &[f32; LANES], ic: usize) -> [[f32; LANES]; N] {
    let mut acc = [*bias; N];
    let span = 3 * ic;
    for (row, w) in rows.iter().zip(w.chunks_exact(span)) {
        let row = &row[..span + (N - 1) * ic];
        for (j, w) in w.iter().enumerate() {
            for (p, a) in acc.iter_mut().enumerate() {
                let v = row[p * ic + j];
                for k in 0..LANES {
                    a[k] = madd::<FMA>(w[k], v, a[k]);
                }
            }
        }
    }
    acc
}

#[inline(always)]
fn conv_row<const FMA: bool>(rows: [&[f32]; 3], l: &Conv, w: usize, out: &mut [f32]) {
    for (b, (weights, bias)) in l.w.chunks_exact(9 * l.ic).zip(&l.bias).enumerate() {
        let first = b * LANES;
        let keep = LANES.min(l.oc - first);
        let mut put = |x: usize, v: &[f32; LANES]| {
            let at = (x + 1) * l.oc + first;
            for (o, v) in out[at..at + keep].iter_mut().zip(v) {
                *o = if l.relu { v.max(0.0) } else { *v };
            }
        };
        let mut x = 0;
        while x + PX <= w {
            let acc = kernel::<FMA, PX>(rows.map(|r| &r[x * l.ic..]), weights, bias, l.ic);
            acc.iter().enumerate().for_each(|(p, v)| put(x + p, v));
            x += PX;
        }
        while x < w {
            put(x, &kernel::<FMA, 1>(rows.map(|r| &r[x * l.ic..]), weights, bias, l.ic)[0]);
            x += 1;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
unsafe fn conv_row_avx2(rows: [&[f32]; 3], l: &Conv, w: usize, out: &mut [f32]) {
    conv_row::<true>(rows, l, w, out)
}

fn conv_row_best(rows: [&[f32]; 3], l: &Conv, w: usize, out: &mut [f32]) {
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma") {
        // SAFETY: the processor was just asked whether it has them
        return unsafe { conv_row_avx2(rows, l, w, out) };
    }
    conv_row::<{ cfg!(target_arch = "aarch64") }>(rows, l, w, out)
}

impl Conv {
    /// The rows of the output from `top`, as many as `out` holds.
    fn rows(&self, src: &Map, top: usize, out: &mut [f32]) {
        for (r, out) in out.chunks_exact_mut((src.w + 2) * self.oc).enumerate() {
            if sketchcraft::deadline::over() {
                return;
            }
            let y = (top + r) as isize;
            conv_row_best([src.row(y - 1), src.row(y), src.row(y + 1)], self, src.w, out);
        }
    }
    fn strip(&self, src: &Map, top: usize, end: usize) -> Map {
        let mut m = Map::new(src.w, self.oc, top, end - top);
        self.rows(src, top, &mut m.data);
        m
    }
    /// The whole layer (`h` rows), on all cores.
    fn all(&self, src: &Map, h: usize) -> Map {
        let mut m = Map::new(src.w, self.oc, 0, h);
        let stride = m.stride();
        each(m.data.chunks_mut(stride * 4).collect(), |i, out| self.rows(src, i * 4, out));
        m
    }
}

/// Do `work` for every part, on all cores: each takes the next one that is left.
pub fn each<T: Send>(parts: Vec<T>, work: impl Fn(usize, T) + Sync) {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(parts.len().max(1));
    let queue = std::sync::Mutex::new(parts.into_iter().enumerate());
    let lim = sketchcraft::deadline::current();
    let (queue, work) = (&queue, &work);
    sketchcraft::par::scope(|s| {
        for _ in 0..threads {
            s.spawn(move || {
                sketchcraft::deadline::adopt(lim);
                loop {
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some((i, part)) = next else { return };
                    work(i, part);
                }
            });
        }
    });
}

/// The rows `top..` of `src` at half size: the largest of each four. `out` is whole rows of the smaller layer.
fn pool_rows(src: &Map, top: usize, out: &mut [f32]) {
    let c = src.c;
    for (r, out) in out.chunks_exact_mut((src.w / 2 + 2) * c).enumerate() {
        let y = 2 * (top + r) as isize;
        let (a, b) = (src.row(y), src.row(y + 1));
        for x in 0..src.w / 2 {
            let i = (2 * x + 1) * c;
            for k in 0..c {
                out[(x + 1) * c + k] = a[i + k].max(a[i + c + k]).max(b[i + k]).max(b[i + c + k]);
            }
        }
    }
}
fn pool(src: &Map, h: usize) -> Map {
    let mut m = Map::new(src.w / 2, src.c, 0, h / 2);
    pool_rows(src, 0, &mut m.data);
    m
}

/// Rows `top..end` of `small` at twice its size, with `skip`'s channels after its own.
fn up_concat(small: &Map, skip: &Map, top: usize, end: usize) -> Map {
    let (a, b) = (small.c, skip.c);
    let mut m = Map::new(skip.w, a + b, top, end - top);
    let stride = m.stride();
    for (r, out) in m.data.chunks_exact_mut(stride).enumerate() {
        let y = top + r;
        let (s, k) = (small.row((y / 2) as isize), skip.row(y as isize));
        for x in 0..skip.w {
            let px = &mut out[(x + 1) * (a + b)..(x + 2) * (a + b)];
            px[..a].copy_from_slice(&s[(x / 2 + 1) * a..(x / 2 + 2) * a]);
            px[a..].copy_from_slice(&k[(x + 1) * b..(x + 2) * b]);
        }
    }
    m
}

/// The light of a `w` x `h` picture without its grain. `color`, `albedo` and `normal` are averages over each pixel's samples.
pub fn clean(color: &[Vec3], albedo: &[Vec3], normal: &[Vec3], w: usize, h: usize) -> Vec<Vec3> {
    static NET: std::sync::OnceLock<Option<Net>> = std::sync::OnceLock::new();
    let net = NET.get_or_init(|| Net::load(include_bytes!("rt_hdr_alb_nrm_small.tza")));
    let out = net.as_ref().map(|n| n.clean(color, albedo, normal, w, h, MAX_PIXELS));
    sketchcraft::deadline::poll_now();
    out.unwrap_or_else(|| color.to_vec())
}

struct Net {
    enc: [Conv; 7],
    dec: [Conv; 9],
}

impl Net {
    /// The network in a weights file (tensors of half floats, named by layer); None when it isn't one.
    fn load(file: &[u8]) -> Option<Net> {
        let tensors = read_tza(file)?;
        let conv = |name: &str, relu: bool| -> Option<Conv> {
            let (dims, w) = tensors.get(&format!("{name}.weight"))?;
            let (_, b) = tensors.get(&format!("{name}.bias"))?;
            let &[oc, ic, 3, 3] = &dims[..] else { return None };
            if b.len() != oc {
                return None;
            }
            let blocks = oc.div_ceil(LANES);
            let mut l = Conv { ic, oc, w: vec![[0.0; LANES]; blocks * 9 * ic], bias: vec![[0.0; LANES]; blocks], relu };
            for o in 0..oc {
                let (block, lane) = (o / LANES, o % LANES);
                l.bias[block][lane] = b[o];
                for i in 0..ic {
                    for k in 0..9 {
                        l.w[(block * 9 + k) * ic + i][lane] = w[(o * ic + i) * 9 + k];
                    }
                }
            }
            Some(l)
        };
        let e = |n: &str| conv(&format!("enc_conv{n}"), true);
        let d = |n: &str| conv(&format!("dec_conv{n}"), n != "0");
        let net = Net { enc: [e("0")?, e("1")?, e("2")?, e("3")?, e("4")?, e("5a")?, e("5b")?], dec: [d("4a")?, d("4b")?, d("3a")?, d("3b")?, d("2a")?, d("2b")?, d("1a")?, d("1b")?, d("0")?] };
        (net.enc[0].ic == INPUTS && net.dec[8].oc == 3).then_some(net)
    }

    /// `input` (INPUTS channels, sides a multiple of ALIGN) to three channels.
    fn run(&self, input: &Map, h: usize) -> Map {
        let w = input.w;
        let [e0, e1, e2, e3, e4, e5a, e5b] = &self.enc;
        let [d4a, d4b, d3a, d3b, d2a, d2b, d1a, d1b, d0] = &self.dec;
        // full size: strips of rows, each with the few rows around it that its layers look at
        let mut pool1 = Map::new(w / 2, e1.oc, 0, h / 2);
        let stride = pool1.stride();
        each(pool1.data.chunks_mut(stride * STRIP / 2).collect(), |i, out| {
            let (top, end) = (i * STRIP, ((i + 1) * STRIP).min(h));
            let x = e0.strip(input, top.saturating_sub(1), (end + 1).min(h));
            pool_rows(&e1.strip(&x, top, end), top / 2, out);
        });
        let pool2 = pool(&e2.all(&pool1, h / 2), h / 2);
        let pool3 = pool(&e3.all(&pool2, h / 4), h / 4);
        let x = pool(&e4.all(&pool3, h / 8), h / 8);
        let x = e5b.all(&e5a.all(&x, h / 16), h / 16);
        let x = d4b.all(&d4a.all(&up_concat(&x, &pool3, 0, h / 8), h / 8), h / 8);
        let x = d3b.all(&d3a.all(&up_concat(&x, &pool2, 0, h / 4), h / 4), h / 4);
        let x = d2b.all(&d2a.all(&up_concat(&x, &pool1, 0, h / 2), h / 2), h / 2);
        let mut out = Map::new(w, 3, 0, h);
        let stride = out.stride();
        each(out.data.chunks_mut(stride * STRIP).collect(), |i, out| {
            let (top, end) = (i * STRIP, ((i + 1) * STRIP).min(h));
            let around = |n: usize| (top.saturating_sub(n), (end + n).min(h));
            let (a, b) = around(3);
            let y = up_concat(&x, input, a, b);
            let (a, b) = around(2);
            let y = d1a.strip(&y, a, b);
            let (a, b) = around(1);
            let y = d1b.strip(&y, a, b);
            d0.rows(&y, top, out);
        });
        out
    }

    /// `clean`, at most `max_pixels` at a time.
    fn clean(&self, color: &[Vec3], albedo: &[Vec3], normal: &[Vec3], w: usize, h: usize, max_pixels: usize) -> Vec<Vec3> {
        let scale = exposure(color, w, h);
        let pw = w.next_multiple_of(ALIGN);
        // a tall picture goes in bands; what a band's cut edge spoils lies in the overlap and is not used
        let most = if w * h <= max_pixels { h.next_multiple_of(ALIGN) } else { (max_pixels / pw / ALIGN * ALIGN).max(4 * OVERLAP) };
        let mut out = vec![Vec3::ZERO; w * h];
        let mut done = 0;
        while done < h && !sketchcraft::deadline::over() {
            let top = done.saturating_sub(OVERLAP);
            let end = (top + most).min(h);
            let upto = if end == h { h } else { end - OVERLAP };
            let ph = (end - top).next_multiple_of(ALIGN);
            let mut input = Map::new(pw, INPUTS, 0, ph);
            let stride = input.stride();
            each(input.data.chunks_exact_mut(stride).take(end - top).collect(), |y, row| {
                for x in 0..w {
                    let i = (top + y) * w + x;
                    let px = &mut row[(x + 1) * INPUTS..(x + 2) * INPUTS];
                    let c = (color[i] * scale).to_array().map(|v| transfer(if v.is_finite() { v.clamp(0.0, HDR_MAX) } else { 0.0 }));
                    let n = normal[i].to_array().map(|v| v.clamp(-1.0, 1.0) * 0.5 + 0.5);
                    px[..3].copy_from_slice(&c);
                    px[3..6].copy_from_slice(&albedo[i].to_array().map(|v| v.clamp(0.0, 1.0)));
                    px[6..].copy_from_slice(&n);
                }
            });
            let clean = self.run(&input, ph);
            each(out[done * w..upto * w].chunks_exact_mut(w).collect(), |r, row_out| {
                let y = done + r;
                let row = clean.row((y - top) as isize);
                for x in 0..w {
                    let p = &row[(x + 1) * 3..(x + 2) * 3];
                    row_out[x] = Vec3::new(untransfer(p[0]), untransfer(p[1]), untransfer(p[2])) / scale;
                }
            });
            done = upto;
        }
        out
    }
}

/// Brings the picture's middle brightness to what the network was trained on: the log average over 16 px squares.
fn exposure(color: &[Vec3], w: usize, h: usize) -> f32 {
    const BIN: usize = 16;
    let (mut sum, mut n) = (0.0f64, 0u32);
    for y in (0..h).step_by(BIN) {
        for x in (0..w).step_by(BIN) {
            let (y1, x1) = ((y + BIN).min(h), (x + BIN).min(w));
            let mut l = 0.0f32;
            for row in y..y1 {
                l += color[row * w + x..row * w + x1].iter().map(|c| c.dot(Vec3::new(0.212_671, 0.715_16, 0.072_169))).filter(|l| l.is_finite()).sum::<f32>();
            }
            l /= ((y1 - y) * (x1 - x)) as f32;
            if l > 1e-8 {
                sum += (l as f64).log2();
                n += 1;
            }
        }
    }
    if n > 0 { (0.18 / (sum / n as f64).exp2()) as f32 } else { 1.0 }
}

const HDR_MAX: f32 = 65504.0;
/// The curve the network sees light through (perceptually uniform), and back.
fn pu(y: f32) -> f32 {
    if y <= 1.579_457_6e-6 {
        1.412_837_6e3 * y
    } else if y <= 3.220_876_3e-2 {
        1.645_931_7 * y.powf(4.313_849_8e-1) - 2.941_396_1e-3
    } else {
        1.926_532_5e-1 * (y + 6.260_261e-3).ln() + 9.986_201_5e-1
    }
}
fn top_of_curve() -> f32 {
    static MAX: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| pu(HDR_MAX))
}
fn transfer(y: f32) -> f32 {
    pu(y) / top_of_curve()
}
fn untransfer(x: f32) -> f32 {
    let x = x.max(0.0) * top_of_curve();
    if x <= 2.231_517e-3 {
        x / 1.412_837_6e3
    } else if x <= 3.709_747_5e-1 {
        ((x + 2.941_396_1e-3) / 1.645_931_7).powf(1.0 / 4.313_849_8e-1)
    } else {
        ((x - 9.986_201_5e-1) / 1.926_532_5e-1).exp() - 6.260_261e-3
    }
}

type Tensors = std::collections::HashMap<String, (Vec<usize>, Vec<f32>)>;

/// OIDN's weights file: a table of named tensors of half floats.
fn read_tza(file: &[u8]) -> Option<Tensors> {
    let take = |at: &mut usize, n: usize| -> Option<&[u8]> {
        let s = file.get(*at..at.checked_add(n)?)?;
        *at += n;
        Some(s)
    };
    let num = |b: &[u8]| b.iter().rev().fold(0u64, |v, &b| v << 8 | b as u64) as usize;
    let mut at = 0;
    if num(take(&mut at, 2)?) != 0x41D7 || take(&mut at, 2)?[0] != 2 {
        return None;
    }
    at = num(take(&mut at, 8)?);
    let count = num(take(&mut at, 4)?);
    let mut out = Tensors::new();
    for _ in 0..count {
        let len = num(take(&mut at, 2)?);
        let name = String::from_utf8(take(&mut at, len)?.to_vec()).ok()?;
        let nd = take(&mut at, 1)?[0] as usize;
        let dims: Vec<usize> = (0..nd).map(|_| take(&mut at, 4).map(&num)).collect::<Option<_>>()?;
        take(&mut at, nd)?;
        if take(&mut at, 1)? != b"h" {
            return None;
        }
        let from = num(take(&mut at, 8)?);
        let n = dims.iter().try_fold(1usize, |n, &d| n.checked_mul(d))?;
        let raw = file.get(from..from.checked_add(n.checked_mul(2)?)?)?;
        out.insert(name, (dims, raw.chunks_exact(2).map(|b| half(u16::from_le_bytes([b[0], b[1]]))).collect()));
    }
    Some(out)
}

fn half(h: u16) -> f32 {
    let sign = if h >> 15 == 1 { -1.0 } else { 1.0 };
    let (e, m) = ((h >> 10 & 31) as i32, (h & 1023) as f32);
    sign * if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net() -> Net {
        Net::load(include_bytes!("rt_hdr_alb_nrm_small.tza")).expect("the weights file")
    }
    /// Stripes of two paints, and the same with three pixels of four black and the fourth four times as bright.
    fn stripes(w: usize, h: usize) -> (Vec<Vec3>, Vec<Vec3>) {
        let truth: Vec<Vec3> = (0..w * h).map(|i| if i % w / 24 % 2 == 0 { Vec3::new(0.6, 0.3, 0.2) } else { Vec3::new(0.1, 0.2, 0.5) }).collect();
        let mut s = 88_172_645_463_325_252u64;
        let noisy = truth.iter().map(|c| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            if s >> 40 & 3 == 0 { *c * 4.0 } else { Vec3::ZERO }
        });
        (noisy.collect(), truth.clone())
    }
    fn off(a: &[Vec3], b: &[Vec3]) -> f32 {
        (a.iter().zip(b).map(|(a, b)| (*a - *b).length_squared()).sum::<f32>() / a.len() as f32).sqrt()
    }

    #[test]
    fn takes_the_grain_out_and_keeps_the_light() {
        // (a size that is not a multiple of 16, so the padding is there too)
        let (w, h) = (150, 101);
        let (noisy, truth) = stripes(w, h);
        let clean = net().clean(&noisy, &truth, &vec![Vec3::Z; w * h], w, h, MAX_PIXELS);
        assert!(off(&clean, &truth) < off(&noisy, &truth) / 10.0, "{} of {}", off(&clean, &truth), off(&noisy, &truth));
        let mean = |v: &[Vec3]| v.iter().sum::<Vec3>() / v.len() as f32;
        assert!((mean(&clean) - mean(&truth)).length() < 0.05);
    }

    #[test]
    fn a_big_picture_in_bands_is_the_picture_done_at_once() {
        let (w, h) = (48, 1500);
        let (noisy, truth) = stripes(w, h);
        let n = vec![Vec3::Z; w * h];
        let (whole, bands) = (net().clean(&noisy, &truth, &n, w, h, MAX_PIXELS), net().clean(&noisy, &truth, &n, w, h, 1));
        let worst = whole.iter().zip(&bands).map(|(a, b)| (*a - *b).abs().max_element()).fold(0.0, f32::max);
        assert!(worst < 1e-4, "{worst}");
    }

    #[test]
    fn black_pictures_and_broken_numbers_are_no_trouble() {
        let (w, h) = (20, 20);
        let mut c = vec![Vec3::ZERO; w * h];
        assert!(net().clean(&c, &c, &c, w, h, MAX_PIXELS).iter().all(|v| v.is_finite() && v.max_element() < 1e-2));
        c[7] = Vec3::splat(f32::NAN);
        c[9] = Vec3::splat(f32::INFINITY);
        assert!(clean(&c, &c, &c, w, h).iter().all(|v| v.is_finite()));
    }

    #[test]
    fn a_file_that_is_not_the_network_is_refused() {
        let good = include_bytes!("rt_hdr_alb_nrm_small.tza");
        assert!(Net::load(b"").is_none() && Net::load(&good[..good.len() / 2]).is_none() && Net::load(&[0; 64]).is_none());
    }
}
