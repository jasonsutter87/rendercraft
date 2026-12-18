//! How an .mp4's pictures are packed, and the encoders behind each choice.
//!
//! Two of them. **AV1** is patent-free and built into RenderCraft (the pure-Rust `rav1e`), so it saves on any computer
//! with nothing to fetch. **H.264** plays on everything, but it's patented and not ours to give: the encoder is Cisco's
//! OpenH264, which Cisco pays what's due on so long as its build comes from Cisco to each person's computer. So it's
//! fetched the first time an H.264 .mp4 is saved, they can turn it off, and it says whose it is
//! (assets/OpenH264-BINARY_LICENSE.txt). Don't put it in the app or pass it on from anywhere else.

use crate::{setup, update};
use anyhow::{anyhow, bail, ensure, Context, Result};
use image::RgbImage;
use openh264::encoder as oh;
use openh264::formats::YUVSlices;
use openh264::OpenH264API;
use rav1e::prelude as av1;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Has to be said beside the switch, in these words.
pub const CREDIT: &str = "OpenH264 Video Codec provided by Cisco Systems, Inc.";
const FROM: &str = "https://ciscobinary.openh264.org/";
const BIGGEST: u64 = 16 << 20;

/// The one for this computer, and its SHA-256 unpacked.
const MINE: Option<(&str, &str)> = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    Some(("libopenh264-2.7.0-mac-arm64.dylib", "2e1ae3cd10c08328ca03a1f304fd2a1a2a7e5658c6d5a8582101a963f7995ef0"))
} else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
    Some(("libopenh264-2.7.0-mac-x64.dylib", "31d38bcbe9348e9b44ca38dd08fa1e2af79ffce6521276449ef05e3cd39136f4"))
} else if cfg!(all(windows, target_arch = "x86_64")) {
    Some(("openh264-2.7.0-win64.dll", "0ef5e7f3b38753b15c13afa0418d4d7805fa228e6adfd3e425bbf758cff1c288"))
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    Some(("libopenh264-2.7.0-linux64.8.so", "1522f873a482923c5ec018a4415e1866898197528828c50f90fd300c94620df3"))
} else {
    None
};

fn is(bytes: &[u8], sum: &str) -> bool {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>() == sum
}

fn unpacked(packed: &[u8]) -> Result<Vec<u8>> {
    let mut all = vec![];
    bzip2::read::BzDecoder::new(packed).take(BIGGEST).read_to_end(&mut all)?;
    Ok(all)
}

/// The file in `dir`, put there by `fetch` if it isn't there as it should be.
fn file(dir: &Path, (name, sum): (&str, &str), fetch: impl FnOnce(&str) -> Result<Vec<u8>>) -> Result<PathBuf> {
    let at = dir.join(name);
    if std::fs::read(&at).is_ok_and(|b| is(&b, sum)) {
        return Ok(at);
    }
    let bytes = fetch(&format!("{FROM}{name}.bz2")).and_then(|b| unpacked(&b)).context("saving an H.264 .mp4 takes Cisco's video encoder, which is fetched once, and it couldn't be (save AV1 or a .gif instead)")?;
    ensure!(is(&bytes, sum), "what came isn't Cisco's video encoder as we know it, so it wasn't used (save AV1 or a .gif instead)");
    crate::safe::write(&at, &bytes)?;
    Ok(at)
}

fn off() -> Result<PathBuf> {
    Ok(setup::place().context("there's nowhere to keep things on this computer")?.join("openh264-off"))
}

/// Whether Cisco's H.264 encoder may be used: they decide.
pub fn allowed() -> bool {
    off().is_ok_and(|f| !f.exists())
}

/// Turned off, it's taken away too.
pub fn allow(yes: bool) -> Result<()> {
    let off = off()?;
    if yes {
        if off.exists() {
            std::fs::remove_file(&off)?;
        }
        return Ok(());
    }
    if let Some(dir) = off.parent() {
        std::fs::create_dir_all(dir)?;
        crate::safe::write(&off, CREDIT.as_bytes())?;
        if let Some((name, _)) = MINE {
            // (Windows keeps it while it's in use: it's off all the same)
            let _ = std::fs::remove_file(dir.join(name));
        }
    }
    Ok(())
}

fn load() -> Result<OpenH264API> {
    let Some(mine) = MINE else { bail!("Cisco has no H.264 encoder for this kind of computer: save AV1 or a .gif") };
    if !allowed() {
        bail!("Cisco's H.264 encoder is turned off: turn it on under Video, or save AV1 or a .gif");
    }
    let at = file(&setup::place().context("there's nowhere to keep things on this computer")?, mine, |url| update::get(url, BIGGEST, 120))?;
    OpenH264API::from_blob_path(&at).context("Cisco's H.264 encoder didn't start")
}

// ---- Choosing an encoder ----

/// Which encoder packs an .mp4. H.264 plays everywhere; AV1 is patent-free and built in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Codec {
    /// Cisco's OpenH264, fetched once. Plays on every phone, computer and messaging app.
    #[default]
    H264,
    /// rav1e, built in. Patent-free the world over, and nothing to fetch.
    Av1,
}

/// One coded picture, as it goes into the file.
pub struct Sample {
    pub bytes: Vec<u8>,
    /// a key picture, that stands on its own
    pub whole: bool,
}

/// An encoder writing one .mp4's pictures.
pub trait Video {
    /// Give it one picture (as light and colour); it gives back what's ready (maybe nothing yet).
    fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>>;
    /// No more pictures: give back whatever is left.
    fn finish(&mut self) -> Result<Vec<Sample>>;
    /// The sample-entry box (avc1/av01) that says how to read the pictures. Ready once some are pushed.
    fn head(&self, size: [u32; 2]) -> Result<Vec<u8>>;
    /// Its four-letter brand, for the file's ftyp.
    fn brand(&self) -> &'static [u8; 4];
}

/// Start the encoder for `codec` at `size`, `fps` pictures a second.
pub fn video(codec: Codec, size: [u32; 2], fps: f32) -> Result<Box<dyn Video>> {
    let bps = (((size[0] * size[1]) as f32 * fps * 0.16) as u32).clamp(1_500_000, 45_000_000);
    match codec {
        // RENDERCRAFT_H264=ffmpeg forces the ffmpeg encoder (for trying it where it isn't the usual choice)
        Codec::H264 if std::env::var("RENDERCRAFT_H264").as_deref() == Ok("ffmpeg") => Ok(Box::new(Ffmpeg::new(size, fps, bps)?)),
        Codec::H264 => native_h264(size, fps, bps),
        Codec::Av1 => Ok(Box::new(Av1::new(size, fps, bps)?)),
    }
}

/// H.264 the way this computer does it, with nothing patented bundled or fetched.
#[cfg(target_os = "macos")]
fn native_h264(size: [u32; 2], fps: f32, bps: u32) -> Result<Box<dyn Video>> {
    Ok(Box::new(vt::Vt::new(size, fps, bps)?))
}

#[cfg(not(target_os = "macos"))]
fn native_h264(_size: [u32; 2], fps: f32, bps: u32) -> Result<Box<dyn Video>> {
    // (other systems still on Cisco's encoder for now; replaced in a later step)
    Ok(Box::new(H264::new(fps, bps)?))
}

/// A picture as light and two colours, each colour half as fine (I420, BT.709, 16–235).
pub struct Yuv {
    pub y: Vec<u8>,
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    pub size: [u32; 2],
}

impl Yuv {
    pub fn new(size: [u32; 2]) -> Yuv {
        let n = (size[0] * size[1]) as usize;
        Yuv { y: vec![0; n], u: vec![0; n / 4], v: vec![0; n / 4], size }
    }

    /// Fill from an RGB picture.
    pub fn fill(&mut self, p: &RgbImage) {
        let (w, h) = (self.size[0] as usize, self.size[1] as usize);
        let px = p.as_raw();
        let at = |x: usize, y: usize| -> [f32; 3] { std::array::from_fn(|c| f32::from(px[(y * w + x) * 3 + c])) };
        let light = |[r, g, b]: [f32; 3]| 0.2126 * r + 0.7152 * g + 0.0722 * b;
        for (y, row) in self.y.chunks_exact_mut(w).enumerate() {
            for (x, out) in row.iter_mut().enumerate() {
                *out = (16.5 + light(at(x, y)) * 219.0 / 255.0) as u8;
            }
        }
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                let four = [at(2 * x, 2 * y), at(2 * x + 1, 2 * y), at(2 * x, 2 * y + 1), at(2 * x + 1, 2 * y + 1)];
                let c: [f32; 3] = std::array::from_fn(|c| four.iter().map(|p| p[c]).sum::<f32>() * 0.25);
                let l = light(c);
                self.u[y * w / 2 + x] = (128.5 + (c[2] - l) / 1.8556 * 224.0 / 255.0) as u8;
                self.v[y * w / 2 + x] = (128.5 + (c[0] - l) / 1.5748 * 224.0 / 255.0) as u8;
            }
        }
    }
}

/// Cisco's OpenH264, one picture in and one out.
struct H264 {
    enc: oh::Encoder,
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl H264 {
    fn new(fps: f32, bps: u32) -> Result<H264> {
        let how = oh::EncoderConfig::new()
            .bitrate(oh::BitRate::from_bps(bps))
            .max_frame_rate(oh::FrameRate::from_hz(fps))
            .rate_control_mode(oh::RateControlMode::Off)
            .skip_frames(false)
            .intra_frame_period(oh::IntraFramePeriod::from_num_frames(48))
            .sps_pps_strategy(oh::SpsPpsStrategy::ConstantId)
            .vui(oh::VuiConfig::bt709());
        let enc = oh::Encoder::with_api_config(load()?, how)?;
        Ok(H264 { enc, sps: vec![], pps: vec![] })
    }
}

impl Video for H264 {
    fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
        let (w, h) = (yuv.size[0] as usize, yuv.size[1] as usize);
        let out = self.enc.encode(&YUVSlices::new((&yuv.y, &yuv.u, &yuv.v), (w, h), (w, w / 2, w / 2)))?;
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
        Ok(vec![Sample { bytes, whole }])
    }

    fn finish(&mut self) -> Result<Vec<Sample>> {
        Ok(vec![])
    }

    fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
        h264_head(&self.sps, &self.pps, size)
    }

    fn brand(&self) -> &'static [u8; 4] {
        b"avc1"
    }
}

/// ffmpeg, told to encode H.264 with the system's own build: raw pictures to its stdin, an H.264 stream from its
/// stdout, which we read on another thread so neither pipe fills up. (On Linux, where there's no OS encoder of its own.)
struct Ffmpeg {
    child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    reading: Option<std::thread::JoinHandle<std::io::Result<Vec<u8>>>>,
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl Ffmpeg {
    fn new(size: [u32; 2], fps: f32, bps: u32) -> Result<Ffmpeg> {
        use std::process::{Command, Stdio};
        let mut child = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error"])
            .args(["-f", "rawvideo", "-pix_fmt", "yuv420p"])
            .args(["-s", &format!("{}x{}", size[0], size[1])])
            .args(["-r", &format!("{}", fps.round().max(1.0))])
            .args(["-i", "-", "-an"])
            .args(["-c:v", "libx264", "-preset", "medium", "-b:v", &format!("{bps}")])
            .args(["-pix_fmt", "yuv420p", "-profile:v", "high"])
            // no B-pictures: then decode order is display order, and the muxer needs no composition times
            .args(["-bf", "0"])
            .args(["-x264-params", "keyint=48:min-keyint=48"])
            .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            // access-unit delimiters so the stream splits cleanly into one sample a picture
            .args(["-bsf:v", "h264_metadata=aud=insert"])
            .args(["-f", "h264", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .context("couldn't run ffmpeg to save an H.264 .mp4 (is it installed?) — save AV1 instead, which needs nothing")?;
        let stdin = child.stdin.take().context("ffmpeg wouldn't take pictures")?;
        let mut stdout = child.stdout.take().context("ffmpeg gave nothing back")?;
        let reading = std::thread::spawn(move || {
            let mut all = Vec::new();
            std::io::Read::read_to_end(&mut stdout, &mut all).map(|_| all)
        });
        Ok(Ffmpeg { child, stdin: Some(stdin), reading: Some(reading), sps: vec![], pps: vec![] })
    }
}

impl Video for Ffmpeg {
    fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
        use std::io::Write;
        let to = self.stdin.as_mut().context("this film is finished")?;
        to.write_all(&yuv.y)?;
        to.write_all(&yuv.u)?;
        to.write_all(&yuv.v)?;
        Ok(vec![])
    }

    fn finish(&mut self) -> Result<Vec<Sample>> {
        drop(self.stdin.take()); // no more pictures: ffmpeg finishes and closes its output
        let stream = self.reading.take().context("ffmpeg's output was lost")?.join().map_err(|_| anyhow!("reading ffmpeg failed"))??;
        ensure!(self.child.wait()?.success(), "ffmpeg couldn't save the film");
        let (samples, sps, pps) = annexb(&stream);
        (self.sps, self.pps) = (sps, pps);
        Ok(samples)
    }

    fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
        h264_head(&self.sps, &self.pps, size)
    }

    fn brand(&self) -> &'static [u8; 4] {
        b"avc1"
    }
}

/// The avc1 sample-entry box, built from a picture's SPS and PPS.
fn h264_head(sps: &[u8], pps: &[u8], size: [u32; 2]) -> Result<Vec<u8>> {
    ensure!(sps.len() > 3 && !pps.is_empty(), "there is nothing in this film");
    let avcc = boxed(b"avcC", &[&[1], &sps[1..4], &[0xff, 0xe1], &be16(&[sps.len() as u16]), sps, &[1], &be16(&[pps.len() as u16]), pps]);
    Ok(visual(b"avc1", size, &avcc))
}

/// Split an Annex-B H.264 stream into one AVCC sample per picture, pulling the SPS and PPS aside for the avc1 box.
/// Access-unit delimiters (NAL type 9) mark where one picture ends and the next begins.
fn annexb(stream: &[u8]) -> (Vec<Sample>, Vec<u8>, Vec<u8>) {
    let (mut samples, mut sps, mut pps) = (vec![], vec![], vec![]);
    let (mut cur, mut whole, mut started) = (Vec::<u8>::new(), false, false);
    for nal in nals(stream) {
        let kind = nal[0] & 0x1f;
        match kind {
            9 => {
                if started {
                    samples.push(Sample { bytes: std::mem::take(&mut cur), whole });
                }
                (whole, started) = (false, true);
            }
            7 => sps = nal.to_vec(),
            8 => pps = nal.to_vec(),
            _ => {
                started = true;
                whole |= kind == 5;
                cur.extend((nal.len() as u32).to_be_bytes());
                cur.extend_from_slice(nal);
            }
        }
    }
    if !cur.is_empty() {
        samples.push(Sample { bytes: cur, whole });
    }
    (samples, sps, pps)
}

/// The NAL units in an Annex-B stream, each without its start code (00 00 01, with any extra leading noughts).
fn nals(stream: &[u8]) -> Vec<&[u8]> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= stream.len() {
        if stream[i..i + 3] == [0, 0, 1] {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = vec![];
    for (k, &s) in starts.iter().enumerate() {
        let mut e = starts.get(k + 1).map_or(stream.len(), |n| n - 3);
        while e > s && stream[e - 1] == 0 {
            e -= 1; // the extra noughts of the next start code aren't part of this unit
        }
        if s < e {
            out.push(&stream[s..e]);
        }
    }
    out
}

/// rav1e, built in. It may hold pictures back for a while, then give out several at once.
struct Av1 {
    ctx: av1::Context<u8>,
    size: [u32; 2],
    /// the sequence header, taken from the first key picture, for the file's av1C
    seq: Vec<u8>,
}

impl Av1 {
    fn new(size: [u32; 2], fps: f32, bps: u32) -> Result<Av1> {
        let mut enc = av1::EncoderConfig::with_speed_preset(9);
        enc.width = size[0] as usize;
        enc.height = size[1] as usize;
        enc.bit_depth = 8;
        enc.chroma_sampling = av1::ChromaSampling::Cs420;
        enc.chroma_sample_position = av1::ChromaSamplePosition::Unknown;
        enc.pixel_range = av1::PixelRange::Limited;
        enc.color_description = Some(av1::ColorDescription {
            color_primaries: av1::ColorPrimaries::BT709,
            transfer_characteristics: av1::TransferCharacteristics::BT709,
            matrix_coefficients: av1::MatrixCoefficients::BT709,
        });
        enc.time_base = av1::Rational { num: 1, den: fps.round().max(1.0) as u64 };
        enc.bitrate = bps as i32;
        // a key picture about every two seconds, like the H.264 side
        enc.max_key_frame_interval = (fps.round().max(1.0) as u64 * 2).max(1);
        enc.min_key_frame_interval = enc.max_key_frame_interval;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let cfg = av1::Config::new().with_encoder_config(enc).with_threads(threads);
        let ctx = cfg.new_context::<u8>().map_err(|e| anyhow!("AV1 can't start: {e:?}"))?;
        Ok(Av1 { ctx, size, seq: vec![] })
    }

    /// Take whatever pictures are ready right now.
    fn drain(&mut self) -> Result<Vec<Sample>> {
        let mut out = vec![];
        loop {
            match self.ctx.receive_packet() {
                Ok(pkt) => {
                    let whole = pkt.frame_type == av1::FrameType::KEY;
                    if whole && self.seq.is_empty() {
                        if let Some(s) = seq_header(&pkt.data) {
                            self.seq = s;
                        }
                    }
                    out.push(Sample { bytes: pkt.data, whole });
                }
                // a picture was coded but isn't shown on its own; ask again
                Err(av1::EncoderStatus::Encoded) => continue,
                // nothing more to give for now
                Err(av1::EncoderStatus::NeedMoreData | av1::EncoderStatus::LimitReached) => break,
                Err(e) => bail!("AV1 couldn't pack a picture: {e:?}"),
            }
        }
        Ok(out)
    }
}

impl Video for Av1 {
    fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
        let (w, cw) = (self.size[0] as usize, (self.size[0] / 2) as usize);
        let mut f = self.ctx.new_frame();
        f.planes[0].copy_from_raw_u8(&yuv.y, w, 1);
        f.planes[1].copy_from_raw_u8(&yuv.u, cw, 1);
        f.planes[2].copy_from_raw_u8(&yuv.v, cw, 1);
        self.ctx.send_frame(f).map_err(|e| anyhow!("AV1 wouldn't take a picture: {e:?}"))?;
        self.drain()
    }

    fn finish(&mut self) -> Result<Vec<Sample>> {
        self.ctx.flush();
        self.drain()
    }

    fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
        ensure!(!self.seq.is_empty(), "there is nothing in this film");
        // the av1C box: rav1e's four config bytes, then the sequence header it left out
        let av1c = boxed(b"av1C", &[&self.ctx.container_sequence_header(), &self.seq]);
        Ok(visual(b"av01", size, &av1c))
    }

    fn brand(&self) -> &'static [u8; 4] {
        b"av01"
    }
}

/// macOS: VideoToolbox, the system's own H.264 encoder (hardware where there is one). It gives back AVCC samples
/// already, with SPS and PPS in the format description, which is just what the .mp4 wants.
#[cfg(target_os = "macos")]
mod vt {
    use super::{h264_head, Sample, Video, Yuv};
    use anyhow::{anyhow, ensure, Context, Result};
    use core::ffi::{c_int, c_void};
    use core::ptr::{null, null_mut, NonNull};
    use objc2_core_foundation::{CFArray, CFArrayGetCount, CFArrayGetValueAtIndex, CFBoolean, CFDictionary, CFDictionaryGetValue, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_media::{
        kCMSampleAttachmentKey_NotSync, kCMTimeInvalid, kCMVideoCodecType_H264, CMBlockBufferCopyDataBytes, CMBlockBufferGetDataLength, CMFormatDescription, CMSampleBuffer, CMSampleBufferGetDataBuffer, CMSampleBufferGetFormatDescription, CMSampleBufferGetSampleAttachmentsArray, CMTimeMake, CMVideoFormatDescriptionGetH264ParameterSetAtIndex,
    };
    use objc2_core_video::{CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};
    use objc2_video_toolbox::{
        kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_ProfileLevel, kVTCompressionPropertyKey_RealTime, kVTProfileLevel_H264_High_AutoLevel, VTCompressionSession, VTCompressionSessionCompleteFrames, VTCompressionSessionCreate, VTCompressionSessionEncodeFrame, VTCompressionSessionPrepareToEncodeFrames, VTEncodeInfoFlags, VTSessionSetProperty,
    };

    /// 8-bit planar I420 (4:2:0): 'y420'.
    const I420: u32 = 0x7934_3230;

    /// What the encoder's callback gathers, as the pictures come out.
    #[derive(Default)]
    struct Got {
        samples: Vec<Sample>,
        sps: Vec<u8>,
        pps: Vec<u8>,
        trouble: Option<String>,
    }

    pub(super) struct Vt {
        session: CFRetained<VTCompressionSession>,
        got: Box<Got>,
        size: [u32; 2],
        fps: i32,
        frame: i64,
    }

    impl Vt {
        pub(super) fn new(size: [u32; 2], fps: f32, bps: u32) -> Result<Vt> {
            let fps = fps.round().max(1.0) as i32;
            let mut got = Box::new(Got::default());
            let refcon = (&mut *got as *mut Got).cast::<c_void>();
            let mut raw: *mut VTCompressionSession = null_mut();
            let st = unsafe { VTCompressionSessionCreate(None, size[0] as i32, size[1] as i32, kCMVideoCodecType_H264, None, None, None, Some(on_output), refcon, NonNull::from(&mut raw)) };
            ensure!(st == 0, "VideoToolbox couldn't start the H.264 encoder ({st})");
            let session = unsafe { CFRetained::from_raw(NonNull::new(raw).context("VideoToolbox gave no encoder")?) };
            set_bool(&session, unsafe { kVTCompressionPropertyKey_RealTime }, false)?;
            set_bool(&session, unsafe { kVTCompressionPropertyKey_AllowFrameReordering }, false)?;
            set_num(&session, unsafe { kVTCompressionPropertyKey_AverageBitRate }, bps as i32)?;
            set_num(&session, unsafe { kVTCompressionPropertyKey_MaxKeyFrameInterval }, 48)?;
            let profile: &CFType = unsafe { kVTProfileLevel_H264_High_AutoLevel };
            set(&session, unsafe { kVTCompressionPropertyKey_ProfileLevel }, Some(profile))?;
            unsafe { VTCompressionSessionPrepareToEncodeFrames(&session) };
            Ok(Vt { session, got, size, fps, frame: 0 })
        }
    }

    impl Video for Vt {
        fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
            if let Some(e) = self.got.trouble.take() {
                return Err(anyhow!(e));
            }
            let pb = pixels(self.size, yuv)?;
            let pts = unsafe { CMTimeMake(self.frame, self.fps) };
            let dur = unsafe { CMTimeMake(1, self.fps) };
            self.frame += 1;
            let mut flags = VTEncodeInfoFlags(0);
            let st = unsafe { VTCompressionSessionEncodeFrame(&self.session, &pb, pts, dur, None, null_mut(), &mut flags) };
            ensure!(st == 0, "VideoToolbox couldn't take a picture ({st})");
            Ok(vec![]) // they come out on the callback; drained at finish
        }

        fn finish(&mut self) -> Result<Vec<Sample>> {
            let st = unsafe { VTCompressionSessionCompleteFrames(&self.session, kCMTimeInvalid) };
            ensure!(st == 0, "VideoToolbox couldn't finish the film ({st})");
            if let Some(e) = self.got.trouble.take() {
                return Err(anyhow!(e));
            }
            Ok(std::mem::take(&mut self.got.samples))
        }

        fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
            h264_head(&self.got.sps, &self.got.pps, size)
        }

        fn brand(&self) -> &'static [u8; 4] {
            b"avc1"
        }
    }

    fn set(session: &VTCompressionSession, key: &CFString, value: Option<&CFType>) -> Result<()> {
        let st = unsafe { VTSessionSetProperty(session, key, value) };
        ensure!(st == 0, "VideoToolbox refused a setting ({st})");
        Ok(())
    }

    fn set_bool(session: &VTCompressionSession, key: &CFString, yes: bool) -> Result<()> {
        let v: &CFType = CFBoolean::new(yes);
        set(session, key, Some(v))
    }

    fn set_num(session: &VTCompressionSession, key: &CFString, n: i32) -> Result<()> {
        let n = CFNumber::new_i32(n);
        let v: &CFType = &n;
        set(session, key, Some(v))
    }

    /// A VideoToolbox pixel buffer holding our I420 picture.
    fn pixels(size: [u32; 2], yuv: &Yuv) -> Result<CFRetained<CVPixelBuffer>> {
        let (w, h) = (size[0] as usize, size[1] as usize);
        let mut raw: *mut CVPixelBuffer = null_mut();
        let r = unsafe { CVPixelBufferCreate(None, w, h, I420, None, NonNull::from(&mut raw)) };
        ensure!(r == 0, "couldn't make a picture buffer ({r})");
        let pb = unsafe { CFRetained::from_raw(NonNull::new(raw).context("no picture buffer")?) };
        unsafe { CVPixelBufferLockBaseAddress(&pb, CVPixelBufferLockFlags(0)) };
        let planes = [(&yuv.y, w, h), (&yuv.u, w / 2, h / 2), (&yuv.v, w / 2, h / 2)];
        for (i, (data, pw, ph)) in planes.into_iter().enumerate() {
            let base = unsafe { CVPixelBufferGetBaseAddressOfPlane(&pb, i) }.cast::<u8>();
            let stride = unsafe { CVPixelBufferGetBytesPerRowOfPlane(&pb, i) };
            if base.is_null() {
                unsafe { CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags(0)) };
                return Err(anyhow!("a picture buffer had no room"));
            }
            for row in 0..ph {
                unsafe { core::ptr::copy_nonoverlapping(data[row * pw..].as_ptr(), base.add(row * stride), pw) };
            }
        }
        unsafe { CVPixelBufferUnlockBaseAddress(&pb, CVPixelBufferLockFlags(0)) };
        Ok(pb)
    }

    /// Called by VideoToolbox for each coded picture.
    unsafe extern "C-unwind" fn on_output(refcon: *mut c_void, _src: *mut c_void, status: i32, _flags: VTEncodeInfoFlags, sample: *mut CMSampleBuffer) {
        let got = unsafe { &mut *(refcon as *mut Got) };
        if status != 0 {
            got.trouble.get_or_insert_with(|| format!("VideoToolbox error {status}"));
            return;
        }
        let Some(sample) = (unsafe { sample.as_ref() }) else { return };
        let Some(block) = (unsafe { CMSampleBufferGetDataBuffer(sample) }) else {
            got.trouble.get_or_insert_with(|| "a picture had no data".into());
            return;
        };
        let block = unsafe { block.as_ref() };
        let len = unsafe { CMBlockBufferGetDataLength(block) };
        let mut bytes = vec![0u8; len];
        if let Some(dst) = NonNull::new(bytes.as_mut_ptr().cast::<c_void>()) {
            let st = unsafe { CMBlockBufferCopyDataBytes(block, 0, len, dst) };
            if st != 0 {
                got.trouble.get_or_insert_with(|| "couldn't read a picture".into());
                return;
            }
        }
        let whole = keyframe(sample);
        if whole && got.sps.is_empty() {
            if let Some(fmt) = unsafe { CMSampleBufferGetFormatDescription(sample) } {
                params(&fmt, got);
            }
        }
        got.samples.push(Sample { bytes, whole });
    }

    /// Whether a picture is a key picture: its attachments don't mark it as depending on others.
    fn keyframe(sample: &CMSampleBuffer) -> bool {
        let Some(atts) = (unsafe { CMSampleBufferGetSampleAttachmentsArray(sample, false) }) else { return true };
        if CFArrayGetCount(&atts) == 0 {
            return true;
        }
        let dict = unsafe { CFArrayGetValueAtIndex(&atts, 0) }.cast::<CFDictionary>();
        let Some(dict) = (unsafe { dict.as_ref() }) else { return true };
        let key = unsafe { kCMSampleAttachmentKey_NotSync };
        let not_sync = unsafe { CFDictionaryGetValue(dict, (key as *const CFString).cast()) };
        not_sync.is_null()
    }

    /// The SPS (index 0) and PPS (index 1) out of an H.264 format description.
    fn params(fmt: &CMFormatDescription, got: &mut Got) {
        for i in 0..2usize {
            let (mut ptr, mut size, mut count, mut hdr): (*const u8, usize, usize, c_int) = (null(), 0, 0, 0);
            let st = unsafe { CMVideoFormatDescriptionGetH264ParameterSetAtIndex(fmt, i, &mut ptr, &mut size, &mut count, &mut hdr) };
            if st != 0 || ptr.is_null() {
                break;
            }
            let ps = unsafe { std::slice::from_raw_parts(ptr, size) }.to_vec();
            if i == 0 {
                got.sps = ps;
            } else {
                got.pps = ps;
            }
        }
    }
}

/// The first sequence-header OBU in a temporal unit (AV1 spec 5.3.1, OBU_SEQUENCE_HEADER = 1).
fn seq_header(tu: &[u8]) -> Option<Vec<u8>> {
    let mut i = 0;
    while i < tu.len() {
        let start = i;
        let b = tu[i];
        i += 1;
        let kind = (b >> 3) & 0xf;
        if (b >> 2) & 1 == 1 {
            i += 1; // an extension byte
        }
        let size = if (b >> 1) & 1 == 1 {
            let (s, used) = leb128(tu.get(i..)?)?;
            i += used;
            s as usize
        } else {
            tu.len() - i
        };
        let end = i.checked_add(size).filter(|e| *e <= tu.len())?;
        if kind == 1 {
            return Some(tu[start..end].to_vec());
        }
        i = end;
    }
    None
}

/// An unsigned LEB128 number, and how many bytes it took (AV1 spec 4.10.5).
fn leb128(b: &[u8]) -> Option<(u64, usize)> {
    let mut v = 0u64;
    for n in 0..8 {
        let byte = *b.get(n)?;
        v |= u64::from(byte & 0x7f) << (n * 7);
        if byte & 0x80 == 0 {
            return Some((v, n + 1));
        }
    }
    None
}

/// An ISO box: a length, four letters, and what's inside.
pub(crate) fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let long = 8 + parts.iter().map(|p| p.len()).sum::<usize>() as u32;
    [&long.to_be_bytes()[..], kind, &parts.concat()].concat()
}

/// Big-endian, the way the boxes want their numbers.
pub(crate) fn be32(of: &[u32]) -> Vec<u8> {
    of.iter().flat_map(|v| v.to_be_bytes()).collect()
}

pub(crate) fn be16(of: &[u16]) -> Vec<u8> {
    of.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A VisualSampleEntry: the wrapper shared by avc1 and av01, around a codec's own little box.
fn visual(fourcc: &[u8; 4], size: [u32; 2], config: &[u8]) -> Vec<u8> {
    let [w, h] = size;
    let colr = boxed(b"colr", &[b"nclx", &be16(&[1, 1, 1]), &[0]]);
    boxed(fourcc, &[&[0; 6], &be16(&[1]), &[0; 16], &be16(&[w as u16, h as u16]), &be32(&[0x48_0000, 0x48_0000, 0]), &be16(&[1]), &[0; 32], &be16(&[24, 0xffff]), config, &colr])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn only_the_right_file_is_kept_and_it_is_fetched_once() {
        let dir = std::env::temp_dir().join(format!("rendercraft-codec-{}", std::process::id()));
        let packed = |what: &[u8]| {
            let mut z = bzip2::write::BzEncoder::new(vec![], bzip2::Compression::best());
            z.write_all(what).unwrap();
            z.finish().unwrap()
        };
        let sum: String = Sha256::digest(b"encoder").iter().map(|b| format!("{b:02x}")).collect();
        let want = ("lib", sum.as_str());
        assert!(file(&dir, want, |_| bail!("no network")).unwrap_err().to_string().contains(".gif"));
        assert!(file(&dir, want, |_| Ok(packed(b"another"))).is_err() && !dir.join("lib").exists());
        assert!(file(&dir, want, |_| Ok(b"not packed".to_vec())).is_err());
        let at = file(&dir, want, |url| {
            assert_eq!(url, "https://ciscobinary.openh264.org/lib.bz2");
            Ok(packed(b"encoder"))
        });
        assert_eq!(std::fs::read(at.unwrap()).unwrap(), b"encoder");
        file(&dir, want, |_| panic!("it was there")).unwrap();
        // one that was changed is fetched again
        std::fs::write(dir.join("lib"), b"changed").unwrap();
        file(&dir, want, |_| Ok(packed(b"encoder"))).unwrap();
        assert!(std::fs::read(dir.join("lib")).unwrap() == b"encoder" && std::fs::read_dir(&dir).unwrap().count() == 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn annexb_splits_into_pictures() {
        let sc = [0, 0, 0, 1];
        let s = [
            &sc[..], &[0x09, 0xf0], // access-unit delimiter
            &[0, 0, 1], &[0x67, 1, 2, 3], // SPS
            &[0, 0, 1], &[0x68, 4, 5], // PPS
            &[0, 0, 1], &[0x65, 9, 9, 9], // IDR slice
            &sc[..], &[0x09, 0xf0], // the next picture
            &[0, 0, 1], &[0x41, 8, 8], // a plain slice
        ]
        .concat();
        let (samples, sps, pps) = annexb(&s);
        assert_eq!(samples.len(), 2);
        assert!(samples[0].whole && !samples[1].whole);
        assert_eq!(sps, [0x67, 1, 2, 3]);
        assert_eq!(pps, [0x68, 4, 5]);
        // the IDR picture is one length-prefixed NAL: four bytes of length, then it
        assert_eq!(samples[0].bytes, [0, 0, 0, 4, 0x65, 9, 9, 9]);
    }

    #[test]
    fn reads_the_sequence_header_out_of_a_temporal_unit() {
        // a temporal delimiter (type 2, no payload), then a sequence header (type 1, three bytes)
        let td = [0b0001_0010, 0x00];
        let seq = [0b0000_1010, 0x03, 0xaa, 0xbb, 0xcc];
        let tu = [&td[..], &seq[..]].concat();
        assert_eq!(seq_header(&tu).unwrap(), seq);
        assert_eq!(seq_header(&td), None);
    }
}
