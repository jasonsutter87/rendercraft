//! A photographed sky (an HDRI) that a person picked to light a model with (#84): one of a few ready-made ones, which are
//! fetched the first time they're picked, or a `.hdr` file of their own. The model's file is left alone.
//!
//! The ready-made ones are by Poly Haven (polyhaven.com), CC0. Only these files are ever asked for, each has to be the very
//! file it was when it was chosen (SHA-256), and nothing is sent but the question.

use crate::{safe, setup, update};
use anyhow::{ensure, Context, Result};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sketchcraft::hdri::Hdr;
use std::io::Cursor;
use std::path::{Path, PathBuf};

/// The most a file of one's own may be: an "8K" sky is some 80 MB.
const MOST_FILE: u64 = 128 << 20;
/// The widest picture read, and the widest that's kept of it (a wider one is made smaller: it has to fit on the card).
const WIDEST: usize = 8192;
const KEPT: usize = 4096;
/// Brighter than any sun in a photograph: past it, sums of them aren't numbers any more.
const BRIGHTEST: f32 = 1e7;
/// How strongly a sky can light the scene, and how bright it can be behind it.
pub const STRENGTHS: std::ops::RangeInclusive<f32> = 0.0..=4.0;

pub struct Ready {
    pub id: &'static str,
    pub name: &'static str,
    /// what it's called at Poly Haven
    file: &'static str,
    sha: &'static str,
    /// as `Light::dark`: how far it's night in it, so that it isn't exposed as if it were day
    pub dark: f32,
    /// what its light, and it as it's seen, are multiplied by: the pictures aren't all as bright as what they're of
    level: [f32; 2],
}

pub const READY: [Ready; 6] = [
    Ready { id: "clear", name: "Clear midday", file: "kloofendal_43d_clear_puresky", sha: "462a3cc63bfcd9fe0299137a0f33f4ade84e237f4cb6115fe46f5ab400693fe6", dark: 0.0, level: [1.0, 2.0] },
    Ready { id: "clouds", name: "Partly cloudy", file: "kloofendal_48d_partly_cloudy_puresky", sha: "5244534e9cf5b606f2ff513aa00ddb161b0a4826ffd88a0d3bd03ac29247d198", dark: 0.0, level: [1.0, 1.5] },
    Ready { id: "overcast", name: "Overcast", file: "kloofendal_overcast_puresky", sha: "312b1b04b7f10057a4f1418abc59d1166c8933cc93fc72051502edaf8d6b2fcd", dark: 0.0, level: [1.0, 1.0] },
    Ready { id: "golden", name: "Golden hour", file: "qwantani_sunset_puresky", sha: "d66e08231e9c09ca40c6d035214ae8efb638782745c82addbb2a063fa32cabef", dark: 0.0, level: [1.0, 1.0] },
    Ready { id: "dusk", name: "Dusk", file: "qwantani_dusk_2_puresky", sha: "440d1b5d29c79bea0985a13777642df6829e80399602a9d5f39bc20203ae6d1b", dark: 0.5, level: [0.006, 0.006] },
    Ready { id: "night", name: "Night", file: "qwantani_night_puresky", sha: "d458fe7f20969d89eedbb7ae12d346abf68c86d844235696e7d70baad3e04cf0", dark: 1.0, level: [0.0012, 0.0012] },
];

/// Where a sky comes from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    /// one of `READY`, by its id
    Ready(String),
    File(PathBuf),
}

/// The sky that was picked, and how it's used.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Sky {
    pub from: From,
    /// degrees it's turned, anticlockwise from above
    #[serde(default)]
    pub turn: f32,
    /// how strongly it lights the scene, and shows in reflections: 1 as it is
    #[serde(default = "one")]
    pub light: f32,
    /// how bright it is where it's looked straight at
    #[serde(default = "one")]
    pub behind: f32,
}

fn one() -> f32 {
    1.0
}

fn hex(of: &[u8]) -> String {
    Sha256::digest(of).iter().map(|b| format!("{b:02x}")).collect()
}

impl Ready {
    /// Where it's kept on this computer once it's been fetched.
    fn at(&self) -> Option<PathBuf> {
        Some(setup::place()?.join("skies").join(format!("{}.hdr", self.file)))
    }

    /// Its file, if it's here and whole.
    fn here(&self) -> Option<Vec<u8>> {
        let at = self.at()?;
        safe::readable(&at, MOST_FILE).ok()?;
        std::fs::read(at).ok().filter(|b| hex(b) == self.sha)
    }

    fn get(&self) -> Result<()> {
        if self.here().is_some() {
            return Ok(());
        }
        let to = self.at().context("there's nowhere on this computer to keep a sky")?;
        let url = format!("https://dl.polyhaven.org/file/ph-assets/HDRIs/hdr/2k/{}_2k.hdr", self.file);
        let body = update::get(&url, 16 << 20, 180).with_context(|| format!("the sky \"{}\" couldn't be fetched from polyhaven.com", self.name))?;
        ensure!(hex(&body) == self.sha, "what came from polyhaven.com isn't the sky \"{}\", so it wasn't used", self.name);
        safe::write(&to, &body)
    }
}

impl From {
    pub fn ready(&self) -> Option<&'static Ready> {
        match self {
            From::Ready(id) => READY.iter().find(|r| r.id == id),
            From::File(_) => None,
        }
    }

    /// What it's called: a ready-made one's name, or the file's.
    pub fn name(&self) -> String {
        match self {
            From::Ready(id) => self.ready().map_or(id.clone(), |r| r.name.into()),
            From::File(p) => p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        }
    }

    /// Makes sure it's here to be read: a ready-made one is fetched if it wasn't yet. This can take a while.
    pub fn get(&self) -> Result<()> {
        match self {
            From::Ready(id) => self.ready().with_context(|| format!("there is no sky called \"{id}\"; there is: {}", READY.map(|r| r.id).join(", ")))?.get(),
            From::File(p) => {
                safe::readable(p, MOST_FILE)?;
                size(&std::fs::read(p)?).map(|_| ())
            }
        }
    }

    /// Is it here to be read? What's wrong, if not.
    pub fn is_here(&self) -> Result<()> {
        match self {
            From::Ready(id) => self.ready().and_then(Ready::here).map(|_| ()).with_context(|| format!("The sky \"{}\" isn't on this computer any more. Pick it again to fetch it.", self.ready().map_or(id.as_str(), |r| r.name))),
            From::File(p) => safe::readable(p, MOST_FILE).with_context(|| format!("The sky {} can't be read any more", self.name())),
        }
    }

    /// Its picture. (It isn't fetched here: a model that's only opened asks nobody for anything.)
    pub fn read(&self) -> Result<Hdr> {
        let bytes = match self {
            From::Ready(id) => self.ready().and_then(Ready::here).with_context(|| format!("the sky \"{id}\" isn't on this computer yet: pick it again to fetch it"))?,
            From::File(p) => {
                safe::readable(p, MOST_FILE)?;
                std::fs::read(p).with_context(|| format!("the sky {} couldn't be read", p.display()))?
            }
        };
        parse(&bytes).with_context(|| format!("the sky \"{}\" couldn't be used", self.name()))
    }
}

impl Sky {
    pub fn new(from: From) -> Sky {
        Sky { from, turn: 0.0, light: 1.0, behind: 1.0 }
    }

    /// How strongly it lights, and how bright it's seen, with all that makes it so.
    pub fn levels(&self) -> [f32; 2] {
        let [light, behind] = self.from.ready().map_or([1.0; 2], |r| r.level);
        [self.light * light, self.behind * behind]
    }

    /// Puts it in a light, in place of the sun and the sky that were there.
    pub fn over(&self, l: &mut crate::trace::Light) {
        l.picked = Some(self.clone());
        // (a ready-made one says itself whether it's day or night)
        if let Some(r) = self.from.ready() {
            l.dark = r.dark;
        }
    }

    /// Could a person have meant it?
    pub fn sane(&self) -> bool {
        let from = match &self.from {
            From::Ready(id) => id.len() <= 100,
            From::File(p) => safe::here(p).is_ok(),
        };
        from && setup::usual(self.turn) && [self.light, self.behind].iter().all(|v| STRENGTHS.contains(v))
    }
}

/// How big the picture in a file is, if it's one that can be used. Asked before any room is made for it.
fn size(bytes: &[u8]) -> Result<[usize; 2]> {
    let (w, h, _) = sketchcraft::hdri::dimensions(bytes).map_err(|_| anyhow::anyhow!("a sky has to be a Radiance .hdr picture"))?;
    ensure!(w > 0 && h > 0 && w <= WIDEST && h <= WIDEST / 2, "it is {w} x {h} pixels; {WIDEST} x {} is the most", WIDEST / 2);
    ensure!((w as f32 / (2 * h) as f32 - 1.0).abs() <= 0.1, "it is {w} x {h} pixels; a sky goes all the way round, so it has to be twice as wide as it's tall");
    Ok([w, h])
}

fn parse(bytes: &[u8]) -> Result<Hdr> {
    let [w, h] = size(bytes)?;
    let picture = image::codecs::hdr::HdrDecoder::new(Cursor::new(bytes)).and_then(image::DynamicImage::from_decoder).context("the file is damaged")?.into_rgb32f();
    ensure!(picture.dimensions() == (w as u32, h as u32), "the file is damaged");
    let px = picture.pixels().map(|p| Vec3::from(p.0).min(Vec3::splat(BRIGHTEST))).collect();
    Ok(smaller(Hdr { w, h, px }))
}

/// No wider than what's kept: each four pixels made one, as often as it takes.
fn smaller(mut of: Hdr) -> Hdr {
    while of.w > KEPT {
        let (w, h) = (of.w / 2, (of.h / 2).max(1));
        let at = |x: usize, y: usize| of.px[y.min(of.h - 1) * of.w + x];
        let px = (0..w * h).map(|i| (2 * (i % w), 2 * (i / w))).map(|(x, y)| (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) * 0.25).collect();
        of = Hdr { w, h, px };
    }
    of
}

/// Which sky a person means: a ready-made one by its id or name, or else a file.
pub fn said(text: &str) -> From {
    let text = text.trim();
    READY.iter().find(|r| r.id.eq_ignore_ascii_case(text) || r.name.eq_ignore_ascii_case(text)).map_or_else(|| From::File(Path::new(text).into()), |r| From::Ready(r.id.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(w: usize, h: usize, pixels: usize) -> Vec<u8> {
        let mut f = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {h} +X {w}\n").into_bytes();
        f.extend([128, 0, 0, 129].repeat(pixels));
        f
    }

    #[test]
    fn a_sky_is_read_and_what_is_not_one_is_refused() {
        let s = parse(&file(4, 2, 8)).unwrap();
        assert_eq!((s.w, s.h, s.px.len()), (4, 2, 8));
        assert!((s.px[0] - Vec3::X).length() < 0.01, "{}", s.px[0]);
        // cut off, not all the way round, enormous, empty, and something else
        for bad in [file(4, 2, 5), file(4, 4, 16), file(100_000, 50_000, 0), file(0, 0, 0), b"\x89PNG".to_vec(), vec![]] {
            assert!(parse(&bad).is_err());
        }
    }

    #[test]
    fn a_wide_one_is_made_smaller_and_stays_as_bright() {
        let (w, h) = (KEPT * 2, KEPT);
        let s = smaller(Hdr { w, h, px: (0..w * h).map(|i| Vec3::splat((i % 2) as f32)).collect() });
        assert_eq!((s.w, s.h, s.px.len()), (KEPT, KEPT / 2, KEPT * KEPT / 2));
        assert!(s.px.iter().all(|p| *p == Vec3::splat(0.5)));
    }

    #[test]
    fn a_sky_is_said_by_name_or_as_a_file() {
        assert_eq!(said("Golden hour"), From::Ready("golden".into()));
        assert_eq!(said(" NIGHT "), From::Ready("night".into()));
        assert_eq!(said("a/sky.hdr"), From::File("a/sky.hdr".into()));
        assert!(From::Ready("nothing".into()).get().is_err() && From::File("no/such.hdr".into()).get().is_err());
        assert!(Sky::new(said("dusk")).sane());
        assert!(!Sky { turn: f32::NAN, ..Sky::new(said("dusk")) }.sane() && !Sky { light: 1e9, ..Sky::new(said("dusk")) }.sane());
        assert!(!Sky::new(From::File(r"\\far\away.hdr".into())).sane());
    }

    #[test]
    #[ignore = "asks polyhaven.com"]
    fn the_ready_made_ones_can_be_fetched() {
        for r in &READY {
            let from = From::Ready(r.id.into());
            from.get().unwrap();
            assert_eq!(from.read().unwrap().w, 2048, "{}", r.name);
        }
    }
}
