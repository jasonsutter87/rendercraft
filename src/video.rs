//! Files that move: .mp4 and .gif. An .mp4 holds AV1 (built in and patent-free) or H.264 (which everything plays); which
//! one is [`codec::Codec`]. The packing of the file itself is here; the encoders are in [`codec`].
//!
//! Before you take the .mp4 part into a project of your own: RenderCraft's code is MIT licensed, but H.264 is a patented
//! format, and that licence gives you no rights to those patents. See "H.264 and patents" in the README. AV1 is free of
//! all that, and so is the .gif part.

use crate::codec::{self, be32, boxed};
use crate::safe;
use anyhow::{bail, ensure, Result};
use image::RgbImage;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// A .gif counts in hundredths of a second between them.
const GIF_WAIT: u16 = 8;
/// Any bigger and it's too much to send anyone.
pub const GIF_SIZE: [u32; 2] = [640, 360];
/// Parts of a second, in the .mp4's own time: whole for 24, 30 and 60 pictures a second.
const TICKS: u32 = 60_000;

pub fn is_gif(to: &Path) -> bool {
    to.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

/// Pictures a second: a .gif's is fixed by what it can count in, an .mp4's is `mp4`.
pub fn rate(gif: bool, mp4: f32) -> f32 {
    if gif { 100.0 / f32::from(GIF_WAIT) } else { mp4.round().max(1.0) }
}

enum Kind {
    Mp4(Box<Mp4>),
    Gif(gif::Encoder<BufWriter<File>>),
}

/// A film being written. It only gets its name when it's whole; one that's dropped leaves nothing.
pub struct Film {
    kind: Option<Kind>,
    size: [u32; 2],
    part: PathBuf,
    to: PathBuf,
    /// over what's there by then
    replace: bool,
}

impl Film {
    /// `rate`: pictures a second in an .mp4 (a .gif has its own).
    pub fn new(to: &Path, size: [u32; 2], replace: bool, which: codec::Codec, rate: f32) -> Result<Film> {
        safe::sweep(to);
        let (file, part) = safe::scratch(to)?;
        let file = BufWriter::new(file);
        // (from here on, what goes wrong takes the file with it)
        let mut film = Film { kind: None, size, part, to: to.to_path_buf(), replace };
        film.kind = Some(if is_gif(to) {
            let mut g = gif::Encoder::new(file, u16::try_from(size[0])?, u16::try_from(size[1])?, &[])?;
            g.set_repeat(gif::Repeat::Infinite)?;
            Kind::Gif(g)
        } else {
            ensure!(size.iter().all(|s| s % 2 == 0), "a film has to be an even number of dots wide and high");
            Kind::Mp4(Box::new(Mp4::new(file, size, which, rate)?))
        });
        Ok(film)
    }

    pub fn add(&mut self, p: &RgbImage) -> Result<()> {
        ensure!(p.dimensions() == (self.size[0], self.size[1]), "a picture of another size");
        match &mut self.kind {
            Some(Kind::Mp4(m)) => m.add(p),
            Some(Kind::Gif(g)) => {
                let [w, h] = self.size.map(|s| s as u16);
                let mut frame = gif::Frame::from_rgb_speed(w, h, &dithered(p), 10);
                frame.delay = GIF_WAIT;
                Ok(g.write_frame(&frame)?)
            }
            None => bail!("this film is finished"),
        }
    }

    pub fn finish(mut self) -> Result<()> {
        match self.kind.take() {
            Some(Kind::Mp4(m)) => m.finish()?,
            Some(Kind::Gif(g)) => g.into_inner()?.flush()?,
            None => {}
        }
        safe::put(&self.part, &self.to, self.replace)
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        // (closed first: Windows doesn't remove what's open)
        self.kind = None;
        let _ = std::fs::remove_file(&self.part);
    }
}

/// With 256 colours a wall turns into steps; a fine pattern, the same in every picture, hides them.
fn dithered(p: &RgbImage) -> Vec<u8> {
    let w = p.width() as usize;
    let step = |x: usize, y: usize| (0..3).fold(0, |n, b| n * 4 + [[0, 2], [3, 1]][y >> b & 1][x >> b & 1]) as f32 / 63.0 - 0.5;
    p.as_raw().iter().enumerate().map(|(i, c)| (f32::from(*c) + step(i / 3 % w, i / 3 / w) * 8.0).round().clamp(0.0, 255.0) as u8).collect()
}

/// An .mp4 being written: its pictures from an encoder, the rest of the file put together here.
struct Mp4 {
    file: BufWriter<File>,
    enc: Box<dyn codec::Video>,
    size: [u32; 2],
    yuv: codec::Yuv,
    sizes: Vec<u32>,
    /// the pictures that are whole, counted from 1
    whole: Vec<u32>,
    /// where the pictures begin
    from: u64,
    /// pictures a second
    rate: u32,
}

impl Mp4 {
    fn new(mut file: BufWriter<File>, size: [u32; 2], which: codec::Codec, rate: f32) -> Result<Mp4> {
        let rate = self::rate(false, rate) as u32;
        let enc = codec::video(which, size, rate as f32)?;
        let head = boxed(b"ftyp", &[b"isom", &[0, 0, 2, 0], b"isom", b"iso2", enc.brand(), b"mp41"]);
        file.write_all(&head)?;
        let from = head.len() as u64 + 16;
        // (how long it is comes when it's known)
        file.write_all(&[&1u32.to_be_bytes()[..], b"mdat", &[0; 8]].concat())?;
        Ok(Mp4 { file, enc, size, yuv: codec::Yuv::new(size), sizes: vec![], whole: vec![], from, rate })
    }

    fn add(&mut self, p: &RgbImage) -> Result<()> {
        self.yuv.fill(p);
        for s in self.enc.push(&self.yuv)? {
            self.store(s)?;
        }
        Ok(())
    }

    fn store(&mut self, s: codec::Sample) -> Result<()> {
        self.file.write_all(&s.bytes)?;
        self.sizes.push(s.bytes.len() as u32);
        if s.whole {
            self.whole.push(self.sizes.len() as u32);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        for s in self.enc.finish()? {
            self.store(s)?;
        }
        ensure!(!self.sizes.is_empty(), "there is nothing in this film");
        let head = self.enc.head(self.size)?;
        let index = self.index(&head);
        self.file.write_all(&index)?;
        let long: u64 = 16 + self.sizes.iter().map(|s| u64::from(*s)).sum::<u64>();
        self.file.seek(SeekFrom::Start(self.from - 8))?;
        self.file.write_all(&long.to_be_bytes())?;
        self.file.flush()?;
        Ok(())
    }

    /// What is where (ISO 14496-12 and -15). `head` is the encoder's sample-entry box (avc1/av01).
    fn index(&self, head: &[u8]) -> Vec<u8> {
        let n = self.sizes.len() as u32;
        let each = TICKS / self.rate;
        let long = (n * each).to_be_bytes();
        let [w, h] = self.size;
        let matrix = be32(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000]);
        let stbl = boxed(b"stbl", &[
            &boxed(b"stsd", &[&be32(&[0, 1]), head]),
            &boxed(b"stts", &[&be32(&[0, 1, n, each])]),
            &boxed(b"stss", &[&be32(&[0, self.whole.len() as u32]), &be32(&self.whole)]),
            &boxed(b"stsc", &[&be32(&[0, 1, 1, n, 1])]),
            &boxed(b"stsz", &[&be32(&[0, 0, n]), &be32(&self.sizes)]),
            &boxed(b"co64", &[&be32(&[0, 1]), &self.from.to_be_bytes()]),
        ]);
        let dinf = boxed(b"dinf", &[&boxed(b"dref", &[&be32(&[0, 1]), &boxed(b"url ", &[&be32(&[1])])])]);
        let minf = boxed(b"minf", &[&boxed(b"vmhd", &[&be32(&[1, 0, 0])]), &dinf, &stbl]);
        let mdia = boxed(b"mdia", &[
            &boxed(b"mdhd", &[&be32(&[0, 0, 0, TICKS]), &long, &be32(&[0x55c4_0000])]),
            &boxed(b"hdlr", &[&be32(&[0, 0]), b"vide", &[0; 12], b"Film\0"]),
            &minf,
        ]);
        let tkhd = boxed(b"tkhd", &[&be32(&[3, 0, 0, 1, 0]), &long, &[0; 16], &matrix, &be32(&[w << 16, h << 16])]);
        let mvhd = boxed(b"mvhd", &[&be32(&[0, 0, 0, TICKS]), &long, &be32(&[0x10000, 0x0100_0000, 0, 0]), &matrix, &[0; 24], &be32(&[2])]);
        boxed(b"moov", &[&mvhd, &boxed(b"trak", &[&tkhd, &mdia])])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(i: u32) -> RgbImage {
        RgbImage::from_fn(320, 180, |x, y| if (x + 320 - i * 8) % 320 < 60 && y > 60 && y < 120 { image::Rgb([220, 40, 30]) } else { image::Rgb([(x / 2) as u8, 90, y as u8]) })
    }

    /// One box after another, to the very end: ftyp, then mdat, then moov.
    fn well_laid_out(b: &[u8]) {
        let (mut at, mut found) = (0, vec![]);
        while at < b.len() {
            let mut long = u64::from(u32::from_be_bytes(b[at..at + 4].try_into().unwrap()));
            if long == 1 {
                long = u64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap());
            }
            found.push(String::from_utf8_lossy(&b[at + 4..at + 8]).into_owned());
            at += long as usize;
        }
        assert!(at == b.len() && found == ["ftyp", "mdat", "moov"], "{found:?}");
    }

    /// AV1 needs nothing fetched, so this one runs anywhere. With RENDERCRAFT_LOOK set to a folder, the
    /// films are kept there, to play.
    #[test]
    fn av1_films_are_whole_or_not_there() {
        let keep = std::env::var_os("RENDERCRAFT_LOOK").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("rendercraft-av1-{}", std::process::id())));
        std::fs::create_dir_all(&dir).unwrap();
        let mp4 = dir.join("a.mp4");
        let mut f = Film::new(&mp4, [320, 180], true, codec::Codec::Av1, 24.0).unwrap();
        for i in 0..30 {
            f.add(&picture(i)).unwrap();
        }
        assert!(!mp4.exists() && f.add(&RgbImage::new(2, 2)).is_err());
        f.finish().unwrap();
        let b = std::fs::read(&mp4).unwrap();
        well_laid_out(&b);
        let first = 24 + 8 + 16;
        assert!(b.len() > first && b.len() < 2_000_000, "{}", b.len());
        // 30 pictures last a second at 30 a second, and half of that at 60
        let long = |b: &[u8]| {
            let at = b.windows(4).position(|w| w == b"mvhd").unwrap() + 4;
            u32::from_be_bytes(b[at + 16..at + 20].try_into().unwrap())
        };
        assert_eq!(long(&b), TICKS * 30 / 24);
        for (rate, parts) in [(30.0, TICKS), (60.0, TICKS / 2)] {
            let mut f = Film::new(&mp4, [320, 180], true, codec::Codec::Av1, rate).unwrap();
            (0..30).for_each(|i| f.add(&picture(i)).unwrap());
            f.finish().unwrap();
            assert_eq!(long(&std::fs::read(&mp4).unwrap()), parts);
        }
        // one that's given up leaves nothing
        let gone = dir.join("gone.mp4");
        let mut f = Film::new(&gone, [320, 180], true, codec::Codec::Av1, 24.0).unwrap();
        f.add(&picture(0)).unwrap();
        drop(f);
        assert!(!gone.exists() && !dir.join("gone.mp4.part").exists());
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// The .gif side, and the H.264 side (the system's own encoder — ffmpeg on Linux, so that CI job installs it).
    #[test]
    fn h264_and_gif_are_whole_or_not_there() {
        let keep = std::env::var_os("RENDERCRAFT_LOOK").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("rendercraft-films-{}", std::process::id())));
        std::fs::create_dir_all(&dir).unwrap();
        let (mp4, gif) = (dir.join("a.mp4"), dir.join("a.gif"));
        for (to, which) in [(&mp4, codec::Codec::H264), (&gif, codec::Codec::H264)] {
            let mut f = Film::new(to, [320, 180], true, which, 24.0).unwrap();
            for i in 0..30 {
                f.add(&picture(i)).unwrap();
            }
            assert!(!to.exists() && f.add(&RgbImage::new(2, 2)).is_err());
            f.finish().unwrap();
        }
        well_laid_out(&std::fs::read(&mp4).unwrap());
        // and the gif can be read back, as it was
        let mut read = gif::DecodeOptions::new();
        read.set_color_output(gif::ColorOutput::RGBA);
        let mut read = read.read_info(File::open(&gif).unwrap()).unwrap();
        let (mut n, mut red) = (0, 0);
        while let Some(f) = read.read_next_frame().unwrap() {
            (n, red) = (n + 1, f.buffer[(90 * 320 + 30 + n * 8) * 4]);
            assert_eq!(f.delay, GIF_WAIT);
        }
        assert!(n == 30 && red > 190, "{n} {red}");
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
