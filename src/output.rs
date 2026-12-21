//! What a saved picture is: how big and what shape, how it prints, and how clean it is made.
//!
//! Shared by the window, the command line and the commands, so each says the same things the same way.

use anyhow::{bail, ensure, Result};

/// The most pixels along one side, and in all (a picture is held in memory, and summed, many times over).
pub const MOST_SIDE: u32 = 8192;
pub const MOST_PIXELS: u64 = 36_000_000;
pub const LEAST_SIDE: u32 = 16;

/// Shapes and sizes to pick from; the first four are the old ones, and what a window starts with is the second.
pub const SHAPES: [(&str, [u32; 2]); 10] = [
    ("1280 × 720", [1280, 720]),
    ("1920 × 1080", [1920, 1080]),
    ("2560 × 1440", [2560, 1440]),
    ("3840 × 2160", [3840, 2160]),
    ("Wide 21:9 · 2560 × 1080", [2560, 1080]),
    ("Photo 3:2 · 1800 × 1200", [1800, 1200]),
    ("Screen 4:3 · 1600 × 1200", [1600, 1200]),
    ("Square · 1080 × 1080", [1080, 1080]),
    ("Portrait 4:5 · 1080 × 1350", [1080, 1350]),
    ("Tall 9:16 · 1080 × 1920", [1080, 1920]),
];

/// Where the shapes end, and "Custom" and "Print size" are: as places in a list that has the shapes first.
pub const CUSTOM: usize = SHAPES.len();
pub const PRINT: usize = SHAPES.len() + 1;

/// Paper to print on: its name, and its width and height in millimetres, upright.
pub const PAPERS: [(&str, [f32; 2]); 9] = [
    ("A5", [148.0, 210.0]),
    ("A4", [210.0, 297.0]),
    ("A3", [297.0, 420.0]),
    ("A2", [420.0, 594.0]),
    ("Letter", [215.9, 279.4]),
    ("Legal", [215.9, 355.6]),
    ("Tabloid", [279.4, 431.8]),
    ("Photo 4 × 6 in", [101.6, 152.4]),
    ("Photo 8 × 10 in", [203.2, 254.0]),
];

pub const LEAST_DPI: u32 = 36;
pub const MOST_DPI: u32 = 1200;

/// A size to print: the paper (a place in `PAPERS`), which way up, and dots an inch.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Print {
    pub paper: usize,
    pub landscape: bool,
    pub dpi: u32,
}

impl Default for Print {
    fn default() -> Print {
        Print { paper: 1, landscape: true, dpi: 300 }
    }
}

/// How big a picture is to be made, and the dots an inch it says (if it's for print) when it's been brought within the limits.
pub struct Sized {
    pub size: [u32; 2],
    pub dpi: Option<u32>,
    /// it would have been more than can be made, and is smaller
    pub limited: bool,
}

/// Within what can be made, keeping its shape.
pub fn fit([w, h]: [u32; 2]) -> ([u32; 2], bool) {
    let (w, h) = (w.max(1), h.max(1));
    let by = (f64::from(MOST_SIDE) / f64::from(w.max(h))).min((MOST_PIXELS as f64 / (f64::from(w) * f64::from(h))).sqrt()).min(1.0);
    let least = |s: f64| (s.round() as u32).clamp(LEAST_SIDE, MOST_SIDE);
    ([least(f64::from(w) * by), least(f64::from(h) * by)], by < 1.0)
}

impl Print {
    /// The pixels the paper takes at this many dots an inch. If that's too many, fewer, and the dots an inch it comes to then.
    pub fn sized(&self) -> Sized {
        let [mut w, mut h] = PAPERS[self.paper.min(PAPERS.len() - 1)].1;
        if self.landscape {
            (w, h) = (h, w);
        }
        let dpi = self.dpi.clamp(LEAST_DPI, MOST_DPI);
        let wanted = [w, h].map(|mm| (f64::from(mm) / 25.4 * f64::from(dpi)).round() as u32);
        let (size, limited) = fit(wanted);
        // (so it still prints at the size of the paper)
        let dpi = if limited { (f64::from(size[0]) / f64::from(w) * 25.4).round() as u32 } else { dpi };
        Sized { size, dpi: Some(dpi), limited }
    }
}

/// Said in words, for a place that can't show a list: "1920x1080", "square", "portrait", "landscape", or "4:3".
/// A name of a paper (like "A4") is for `Print`, not here.
pub fn shape(text: &str) -> Result<[u32; 2]> {
    let t = text.trim().to_lowercase();
    let t = t.replace(' ', "");
    let named = match t.as_str() {
        "square" => Some([1080, 1080]),
        "portrait" => Some([1080, 1350]),
        "landscape" | "wide" => Some([1920, 1080]),
        "4:3" => Some([1600, 1200]),
        "3:2" => Some([1800, 1200]),
        "16:9" => Some([1920, 1080]),
        "21:9" => Some([2560, 1080]),
        "4:5" => Some([1080, 1350]),
        "9:16" => Some([1080, 1920]),
        _ => None,
    };
    if let Some(n) = named {
        return Ok(n);
    }
    let parts: Vec<u32> = t.split(['x', '×', ',']).map(|p| p.parse().ok()).collect::<Option<_>>().unwrap_or_default();
    match parts[..] {
        [w, h] => Ok([w, h]),
        _ => bail!("\"{text}\" isn't a size: say it like 1920x1080, or square, portrait, landscape, 4:3, 3:2, 16:9, 21:9, 4:5 or 9:16"),
    }
}

/// A paper by its name ("A4", "letter", "photo 4 × 6 in"), as a place in `PAPERS`.
pub fn paper(text: &str) -> Result<usize> {
    let plain = |s: &str| s.to_lowercase().replace([' ', '×', 'x'], "");
    let t = plain(text);
    PAPERS.iter().position(|p| plain(p.0) == t).ok_or_else(|| anyhow::anyhow!("there is no paper called \"{text}\"; there is: {}", PAPERS.map(|p| p.0).join(", ")))
}

/// What was asked for, however it was said: a size, or a paper to print on; and how big that makes it.
pub fn asked(size: Option<[u32; 2]>, print: Option<&str>, landscape: Option<bool>, dpi: Option<u32>, usual: [u32; 2]) -> Result<Sized> {
    if let Some(name) = print {
        ensure!(size.is_none(), "give a size or a paper to print on, not both");
        let p = Print { paper: paper(name)?, landscape: landscape.unwrap_or(false), dpi: dpi.unwrap_or(300) };
        ensure!((LEAST_DPI..=MOST_DPI).contains(&p.dpi), "dots an inch is from {LEAST_DPI} to {MOST_DPI}");
        return Ok(p.sized());
    }
    ensure!(dpi.is_none() && landscape.is_none(), "dpi and landscape are for a picture to print: say which paper with print (A4, Letter ...)");
    let (size, limited) = fit(size.unwrap_or(usual));
    Ok(Sized { size, dpi: None, limited })
}

/// How clean, to pick from: a name, the samples, and what it's for.
pub const QUALITIES: [(&str, u32, &str); 5] = [
    ("Draft", 8, "Quick, with a little grain"),
    ("Good", 32, "Right for most pictures"),
    ("Better", 64, "Less grain, a little slower"),
    ("Best", 128, "The cleanest, and the slowest"),
    ("Finest", 512, "For a big print. It can take a long time"),
];
/// For a film: every picture in it is cleaned up too, and there are many.
pub const FILM_QUALITIES: [(&str, u32, &str); 5] = [
    ("Draft", 8, "To see how it moves"),
    ("Good", 32, "Right for most films"),
    ("Better", 64, "Less grain, much slower"),
    ("Best", 128, "The cleanest. It can take hours"),
    ("Finest", 512, "It can take a day"),
];
/// A level of your own, after the ones above.
pub const OWN: usize = QUALITIES.len();
pub const MOST_SAMPLES: u32 = 4096;

/// The samples a quality name stands for: "draft", "good", "better", "best", "finest".
pub fn quality(name: &str) -> Result<u32> {
    let t = name.trim().to_lowercase();
    QUALITIES.iter().find(|q| q.0.to_lowercase() == t).map(|q| q.1).ok_or_else(|| anyhow::anyhow!("there is no quality called \"{name}\"; there is: {}", QUALITIES.map(|q| q.0.to_lowercase()).join(", ")))
}

/// The pixels per metre a number of dots an inch is, as PNG says it.
fn per_metre(dpi: u32) -> u32 {
    (f64::from(dpi) / 0.0254).round() as u32
}

fn crc(bytes: &[u8]) -> u32 {
    let mut c = u32::MAX;
    for b in bytes {
        c ^= u32::from(*b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// A PNG file that says how big a pixel is (a pHYs chunk, straight after the header), so it prints at its size. None if it isn't a PNG.
pub fn png_with_dpi(png: &[u8], dpi: u32) -> Option<Vec<u8>> {
    // the signature, then the header chunk: 8 + (4 length, 4 name, 13 data, 4 check)
    const AT: usize = 33;
    if png.len() < AT || png[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] || &png[12..16] != b"IHDR" {
        return None;
    }
    let mut chunk = Vec::with_capacity(21);
    chunk.extend_from_slice(&9u32.to_be_bytes());
    chunk.extend_from_slice(b"pHYs");
    chunk.extend_from_slice(&per_metre(dpi).to_be_bytes());
    chunk.extend_from_slice(&per_metre(dpi).to_be_bytes());
    // (the unit is the metre)
    chunk.push(1);
    chunk.extend_from_slice(&crc(&chunk[4..]).to_be_bytes());
    let mut out = Vec::with_capacity(png.len() + chunk.len());
    out.extend_from_slice(&png[..AT]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&png[AT..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_print_size_is_the_paper_at_so_many_dots() {
        let a4 = Print { paper: 1, landscape: false, dpi: 300 }.sized();
        assert!(a4.size == [2480, 3508] && a4.dpi == Some(300) && !a4.limited);
        let flat = Print { paper: 1, landscape: true, dpi: 300 }.sized();
        assert_eq!(flat.size, [3508, 2480]);
        let letter = Print { paper: 4, landscape: false, dpi: 150 }.sized();
        assert_eq!(letter.size, [1275, 1650]);
    }

    #[test]
    fn too_big_is_made_smaller_in_its_own_shape_and_still_prints_at_its_size() {
        // A2 at 600 dots an inch is far past what can be made
        let big = Print { paper: 3, landscape: false, dpi: 600 }.sized();
        let [w, h] = big.size;
        assert!(big.limited && w <= MOST_SIDE && h <= MOST_SIDE && u64::from(w) * u64::from(h) <= MOST_PIXELS);
        assert!((f64::from(w) / f64::from(h) - 420.0 / 594.0).abs() < 0.01);
        // 420 mm across, to the pixel's worth
        let dpi = big.dpi.unwrap();
        assert!(dpi < 600 && (f64::from(w) / f64::from(dpi) * 25.4 - 420.0).abs() < 2.0);
        assert_eq!(fit([1920, 1080]), ([1920, 1080], false));
        assert!(fit([100_000, 100_000]).1);
        // never a side with nothing in it
        assert!(fit([0, 0]).0 == [LEAST_SIDE, LEAST_SIDE]);
        assert!(fit([8192, 8192]).1);
    }

    #[test]
    fn a_size_is_said_in_words_or_numbers() {
        assert_eq!(shape("1920x1080").unwrap(), [1920, 1080]);
        assert_eq!(shape("800 × 600").unwrap(), [800, 600]);
        assert_eq!(shape("Square").unwrap(), [1080, 1080]);
        assert_eq!(shape("9:16").unwrap(), [1080, 1920]);
        assert!(shape("big").unwrap_err().to_string().contains("isn't a size"));
        assert_eq!(paper("a4").unwrap(), 1);
        assert_eq!(paper("Photo 4 x 6 in").unwrap(), 7);
        assert!(paper("A9").unwrap_err().to_string().contains("there is: A5"));
        assert_eq!(quality("BEST").unwrap(), 128);
        assert!(quality("fast").is_err());
    }

    #[test]
    fn asking_for_a_size_or_a_paper() {
        let usual = [1280, 720];
        assert_eq!(asked(None, None, None, None, usual).unwrap().size, usual);
        let a = asked(None, Some("A3"), Some(true), Some(150), usual).unwrap();
        assert!(a.size == [2480, 1754] && a.dpi == Some(150));
        assert!(asked(Some([10, 10]), Some("A4"), None, None, usual).is_err());
        assert!(asked(None, None, None, Some(300), usual).is_err());
        assert!(asked(None, Some("A4"), None, Some(5), usual).is_err());
    }

    #[test]
    fn a_png_says_how_big_a_pixel_is() {
        let mut png = vec![];
        image::RgbImage::new(3, 2).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let with = png_with_dpi(&png, 300).unwrap();
        assert_eq!(with.len(), png.len() + 21);
        // 300 dots an inch is 11811 to the metre
        assert_eq!(&with[33..37], &9u32.to_be_bytes());
        assert_eq!(&with[37..41], b"pHYs");
        assert_eq!(&with[41..45], &11811u32.to_be_bytes());
        assert_eq!(&with[54..], &png[33..]);
        let image = image::load_from_memory(&with).unwrap();
        assert_eq!((image.width(), image.height()), (3, 2));
        assert!(png_with_dpi(b"not a picture at all, not at all, not at all", 300).is_none());
        // the check of a known chunk: IEND
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
    }
}
