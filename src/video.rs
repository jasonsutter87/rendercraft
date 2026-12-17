//! Files that move: .mp4 (H.264, which everything plays) and .gif.
//!
//! Before you take this into a project of your own: RenderCraft's code is MIT licensed, but H.264 is a patented format,
//! and neither that licence nor OpenH264's gives you any rights to those patents. We don't encourage using the .mp4 part
//! in something you make money from without looking into that first. If you do use it, the risk, and any fees, are yours.
//! See "H.264 and patents" in the README. The .gif part has nothing to do with it.

use anyhow::{bail, ensure, Context, Result};
use image::RgbImage;
use openh264::encoder::{BitRate, Encoder, EncoderConfig, FrameRate, IntraFramePeriod, RateControlMode, SpsPpsStrategy, VuiConfig};
use openh264::formats::YUVSlices;
use openh264::OpenH264API;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Pictures a second, in an .mp4. (as films have them)
const MP4_RATE: f32 = 24.0;
/// A .gif counts in hundredths of a second between them.
const GIF_WAIT: u16 = 8;
/// Any bigger and it's too much to send anyone.
pub const GIF_SIZE: [u32; 2] = [640, 360];
/// Parts of a second, in the .mp4's own time.
const TICKS: u32 = 12_288;

pub fn is_gif(to: &Path) -> bool {
    to.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

pub fn rate(gif: bool) -> f32 {
    if gif { 100.0 / f32::from(GIF_WAIT) } else { MP4_RATE }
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
}

impl Film {
    pub fn new(to: &Path, size: [u32; 2]) -> Result<Film> {
        let mut name = to.file_name().context("that isn't the name of a file")?.to_owned();
        name.push(".part");
        let part = to.with_file_name(name);
        let file = BufWriter::new(File::create(&part).with_context(|| format!("couldn't write {}", part.display()))?);
        // (from here on, what goes wrong takes the file with it)
        let mut film = Film { kind: None, size, part, to: to.to_path_buf() };
        film.kind = Some(if is_gif(to) {
            let mut g = gif::Encoder::new(file, u16::try_from(size[0])?, u16::try_from(size[1])?, &[])?;
            g.set_repeat(gif::Repeat::Infinite)?;
            Kind::Gif(g)
        } else {
            ensure!(size.iter().all(|s| s % 2 == 0), "a film has to be an even number of dots wide and high");
            Kind::Mp4(Box::new(Mp4::new(file, size)?))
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
        std::fs::rename(&self.part, &self.to).with_context(|| format!("couldn't write {}", self.to.display()))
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

struct Mp4 {
    file: BufWriter<File>,
    encoder: Encoder,
    size: [u32; 2],
    yuv: [Vec<u8>; 3],
    sps: Vec<u8>,
    pps: Vec<u8>,
    sizes: Vec<u32>,
    /// the pictures that are whole, counted from 1
    whole: Vec<u32>,
    /// where the pictures begin
    from: u64,
}

impl Mp4 {
    fn new(mut file: BufWriter<File>, size: [u32; 2]) -> Result<Mp4> {
        let bits = (size[0] * size[1]) as f32 * MP4_RATE * 0.16;
        let how = EncoderConfig::new()
            .bitrate(BitRate::from_bps((bits as u32).clamp(1_500_000, 45_000_000)))
            .max_frame_rate(FrameRate::from_hz(MP4_RATE))
            .rate_control_mode(RateControlMode::Off)
            .skip_frames(false)
            .intra_frame_period(IntraFramePeriod::from_num_frames(48))
            .sps_pps_strategy(SpsPpsStrategy::ConstantId)
            .vui(VuiConfig::bt709());
        let encoder = Encoder::with_api_config(OpenH264API::from_source(), how)?;
        let head = boxed(b"ftyp", &[b"isom", &[0, 0, 2, 0], b"isomiso2avc1mp41"]);
        file.write_all(&head)?;
        let from = head.len() as u64 + 16;
        // (how long it is comes when it's known)
        file.write_all(&[&1u32.to_be_bytes()[..], b"mdat", &[0; 8]].concat())?;
        let n = (size[0] * size[1]) as usize;
        Ok(Mp4 { file, encoder, size, yuv: [vec![0; n], vec![0; n / 4], vec![0; n / 4]], sps: vec![], pps: vec![], sizes: vec![], whole: vec![], from })
    }

    fn add(&mut self, p: &RgbImage) -> Result<()> {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        split(p, &mut self.yuv);
        let [y, u, v] = &self.yuv;
        let out = self.encoder.encode(&YUVSlices::new((y, u, v), (w, h), (w, w / 2, w / 2)))?;
        let (mut bytes, mut whole) = (vec![], false);
        for l in (0..out.num_layers()).filter_map(|i| out.layer(i)) {
            for unit in (0..l.nal_count()).filter_map(|i| l.nal_unit(i)) {
                // (it starts with two or three noughts and a one)
                let unit = &unit[unit.iter().position(|b| *b == 1).context("the film couldn't be packed")? + 1..];
                match unit.first().map(|b| b & 31) {
                    Some(7) => self.sps = unit.to_vec(),
                    Some(8) => self.pps = unit.to_vec(),
                    Some(kind) => {
                        whole |= kind == 5;
                        bytes.extend((unit.len() as u32).to_be_bytes());
                        bytes.extend(unit);
                    }
                    None => {}
                }
            }
        }
        ensure!(!bytes.is_empty(), "a picture was left out of the film");
        self.file.write_all(&bytes)?;
        self.sizes.push(bytes.len() as u32);
        if whole {
            self.whole.push(self.sizes.len() as u32);
        }
        Ok(())
    }

    fn finish(mut self) -> Result<()> {
        ensure!(self.sps.len() > 3 && !self.pps.is_empty(), "there is nothing in this film");
        let index = self.index();
        self.file.write_all(&index)?;
        let long: u64 = 16 + self.sizes.iter().map(|s| u64::from(*s)).sum::<u64>();
        self.file.seek(SeekFrom::Start(self.from - 8))?;
        self.file.write_all(&long.to_be_bytes())?;
        self.file.flush()?;
        Ok(())
    }

    /// What is where (ISO 14496-12 and -15).
    fn index(&self) -> Vec<u8> {
        let n = self.sizes.len() as u32;
        let each = TICKS / MP4_RATE as u32;
        let long = (n * each).to_be_bytes();
        let [w, h] = self.size;
        let many = |of: &[u32]| of.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let shorts = |of: &[u16]| of.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<u8>>();
        let matrix = many(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000]);
        let avcc = boxed(b"avcC", &[&[1], &self.sps[1..4], &[0xff, 0xe1], &shorts(&[self.sps.len() as u16]), &self.sps, &[1], &shorts(&[self.pps.len() as u16]), &self.pps]);
        let colr = boxed(b"colr", &[b"nclx", &shorts(&[1, 1, 1]), &[0]]);
        let avc1 = boxed(b"avc1", &[&[0; 6], &shorts(&[1]), &[0; 16], &shorts(&[w as u16, h as u16]), &many(&[0x48_0000, 0x48_0000, 0]), &shorts(&[1]), &[0; 32], &shorts(&[24, 0xffff]), &avcc, &colr]);
        let stbl = boxed(b"stbl", &[
            &boxed(b"stsd", &[&many(&[0, 1]), &avc1]),
            &boxed(b"stts", &[&many(&[0, 1, n, each])]),
            &boxed(b"stss", &[&many(&[0, self.whole.len() as u32]), &many(&self.whole)]),
            &boxed(b"stsc", &[&many(&[0, 1, 1, n, 1])]),
            &boxed(b"stsz", &[&many(&[0, 0, n]), &many(&self.sizes)]),
            &boxed(b"co64", &[&many(&[0, 1]), &self.from.to_be_bytes()]),
        ]);
        let dinf = boxed(b"dinf", &[&boxed(b"dref", &[&many(&[0, 1]), &boxed(b"url ", &[&many(&[1])])])]);
        let minf = boxed(b"minf", &[&boxed(b"vmhd", &[&many(&[1, 0, 0])]), &dinf, &stbl]);
        let mdia = boxed(b"mdia", &[
            &boxed(b"mdhd", &[&many(&[0, 0, 0, TICKS]), &long, &many(&[0x55c4_0000])]),
            &boxed(b"hdlr", &[&many(&[0, 0]), b"vide", &[0; 12], b"Film\0"]),
            &minf,
        ]);
        let tkhd = boxed(b"tkhd", &[&many(&[3, 0, 0, 1, 0]), &long, &[0; 16], &matrix, &many(&[w << 16, h << 16])]);
        let mvhd = boxed(b"mvhd", &[&many(&[0, 0, 0, TICKS]), &long, &many(&[0x10000, 0x0100_0000, 0, 0]), &matrix, &[0; 24], &many(&[2])]);
        boxed(b"moov", &[&mvhd, &boxed(b"trak", &[&tkhd, &mdia])])
    }
}

fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let long = 8 + parts.iter().map(|p| p.len()).sum::<usize>() as u32;
    [&long.to_be_bytes()[..], kind, &parts.concat()].concat()
}

/// Into light and two colours, which are half as fine (BT.709, 16 to 235).
fn split(p: &RgbImage, to: &mut [Vec<u8>; 3]) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let px = p.as_raw();
    let at = |x: usize, y: usize| -> [f32; 3] { std::array::from_fn(|c| f32::from(px[(y * w + x) * 3 + c])) };
    let light = |[r, g, b]: [f32; 3]| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let [ys, us, vs] = to;
    for (y, row) in ys.chunks_exact_mut(w).enumerate() {
        for (x, out) in row.iter_mut().enumerate() {
            *out = (16.5 + light(at(x, y)) * 219.0 / 255.0) as u8;
        }
    }
    for y in 0..h / 2 {
        for x in 0..w / 2 {
            let four = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
            let c: [f32; 3] = std::array::from_fn(|c| four.iter().map(|p| p[c]).sum::<f32>() * 0.25);
            let l = light(c);
            us[y * w / 2 + x] = (128.5 + (c[2] - l) / 1.8556 * 224.0 / 255.0) as u8;
            vs[y * w / 2 + x] = (128.5 + (c[0] - l) / 1.5748 * 224.0 / 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(i: u32) -> RgbImage {
        RgbImage::from_fn(320, 180, |x, y| if (x + 320 - i * 8) % 320 < 60 && y > 60 && y < 120 { image::Rgb([220, 40, 30]) } else { image::Rgb([(x / 2) as u8, 90, y as u8]) })
    }

    /// With RENDERCRAFT_LOOK set to a folder, the films are kept there, to play.
    #[test]
    fn films_are_whole_or_not_there() {
        let keep = std::env::var_os("RENDERCRAFT_LOOK").map(PathBuf::from);
        let dir = keep.clone().unwrap_or_else(|| std::env::temp_dir().join(format!("rendercraft-films-{}", std::process::id())));
        std::fs::create_dir_all(&dir).unwrap();
        let (mp4, gif) = (dir.join("a.mp4"), dir.join("a.gif"));
        for to in [&mp4, &gif] {
            let mut f = Film::new(to, [320, 180]).unwrap();
            for i in 0..30 {
                f.add(&picture(i)).unwrap();
            }
            assert!(!to.exists() && f.add(&RgbImage::new(2, 2)).is_err());
            f.finish().unwrap();
        }
        let b = std::fs::read(&mp4).unwrap();
        // one box after another, to the very end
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
        // and it can be read back, as it was
        let first = 24 + 8 + 16;
        assert!(b.len() > first && b.len() < 400_000);
        let mut read = gif::DecodeOptions::new();
        read.set_color_output(gif::ColorOutput::RGBA);
        let mut read = read.read_info(File::open(&gif).unwrap()).unwrap();
        let (mut n, mut red) = (0, 0);
        while let Some(f) = read.read_next_frame().unwrap() {
            (n, red) = (n + 1, f.buffer[(90 * 320 + 30 + n * 8) * 4]);
            assert_eq!(f.delay, GIF_WAIT);
        }
        assert!(n == 30 && red > 190, "{n} {red}");
        // one that's given up leaves nothing
        let gone = dir.join("gone.mp4");
        let mut f = Film::new(&gone, [320, 180]).unwrap();
        f.add(&picture(0)).unwrap();
        drop(f);
        assert!(!gone.exists() && !dir.join("gone.mp4.part").exists());
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
