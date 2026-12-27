//! How an .mp4's pictures are packed, and the encoders behind each choice.
//!
//! Two of them, and both bundle nothing patented and fetch nothing. **AV1** is patent-free and built into
//! RenderCraft (the pure-Rust `rav1e`). **H.264** plays on everything and is patented, so RenderCraft doesn't carry an
//! encoder for it: it uses the one the computer already has — VideoToolbox on macOS, Media Foundation on Windows, and
//! the system's own `ffmpeg` elsewhere (Linux) — where whoever ships the OS has settled what's owed.

use anyhow::{anyhow, bail, ensure, Context, Result};
use image::RgbImage;
use rav1e::prelude as av1;

// ---- Choosing an encoder ----

/// Which encoder packs an .mp4. H.264 plays everywhere; AV1 is patent-free and built in.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Codec {
    /// The computer's own H.264 encoder. Plays on every phone, computer and messaging app.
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

/// H.264 the way this computer does it, with nothing patented bundled or fetched: VideoToolbox on macOS,
/// Media Foundation on Windows, and the system's own ffmpeg everywhere else.
#[cfg(target_os = "macos")]
fn native_h264(size: [u32; 2], fps: f32, bps: u32) -> Result<Box<dyn Video>> {
    Ok(Box::new(vt::Vt::new(size, fps, bps)?))
}

#[cfg(windows)]
fn native_h264(size: [u32; 2], fps: f32, bps: u32) -> Result<Box<dyn Video>> {
    Ok(Box::new(mf::Mf::new(size, fps, bps)?))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn native_h264(size: [u32; 2], fps: f32, bps: u32) -> Result<Box<dyn Video>> {
    Ok(Box::new(Ffmpeg::new(size, fps, bps)?))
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
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_media::{kCMSampleAttachmentKey_NotSync, kCMTimeInvalid, kCMVideoCodecType_H264, CMFormatDescription, CMSampleBuffer, CMTime, CMVideoFormatDescriptionGetH264ParameterSetAtIndex};
    use objc2_core_video::{CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};
    use objc2_video_toolbox::{
        kVTCompressionPropertyKey_AllowFrameReordering, kVTCompressionPropertyKey_AverageBitRate, kVTCompressionPropertyKey_MaxKeyFrameInterval, kVTCompressionPropertyKey_ProfileLevel, kVTCompressionPropertyKey_RealTime, kVTProfileLevel_H264_High_AutoLevel, VTCompressionSession, VTEncodeInfoFlags, VTSessionSetProperty,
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
        /// The encoder writes in it from a thread of its own.
        got: Arc<Mutex<Got>>,
        size: [u32; 2],
        fps: i32,
        frame: i64,
    }

    impl Vt {
        pub(super) fn new(size: [u32; 2], fps: f32, bps: u32) -> Result<Vt> {
            let fps = fps.round().max(1.0) as i32;
            let got = Arc::new(Mutex::new(Got::default()));
            let refcon = Arc::as_ptr(&got).cast_mut().cast::<c_void>();
            let mut raw: *mut VTCompressionSession = null_mut();
            let st = unsafe { VTCompressionSession::create(None, size[0] as i32, size[1] as i32, kCMVideoCodecType_H264, None, None, None, Some(on_output), refcon, NonNull::from(&mut raw)) };
            ensure!(st == 0, "VideoToolbox couldn't start the H.264 encoder ({st})");
            let session = unsafe { CFRetained::from_raw(NonNull::new(raw).context("VideoToolbox gave no encoder")?) };
            set_bool(&session, unsafe { kVTCompressionPropertyKey_RealTime }, false)?;
            set_bool(&session, unsafe { kVTCompressionPropertyKey_AllowFrameReordering }, false)?;
            set_num(&session, unsafe { kVTCompressionPropertyKey_AverageBitRate }, bps as i32)?;
            set_num(&session, unsafe { kVTCompressionPropertyKey_MaxKeyFrameInterval }, 48)?;
            let profile: &CFType = unsafe { kVTProfileLevel_H264_High_AutoLevel };
            set(&session, unsafe { kVTCompressionPropertyKey_ProfileLevel }, Some(profile))?;
            unsafe { session.prepare_to_encode_frames() };
            Ok(Vt { session, got, size, fps, frame: 0 })
        }
    }

    /// A film given up halfway still has pictures in the encoder: it's done with them, and with `got`, before `got` goes.
    impl Drop for Vt {
        fn drop(&mut self) {
            unsafe {
                self.session.complete_frames(kCMTimeInvalid);
                self.session.invalidate();
            }
        }
    }

    fn held(got: &Mutex<Got>) -> MutexGuard<'_, Got> {
        got.lock().unwrap_or_else(PoisonError::into_inner)
    }

    impl Video for Vt {
        fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
            let trouble = held(&self.got).trouble.take();
            if let Some(e) = trouble {
                return Err(anyhow!(e));
            }
            let pb = pixels(self.size, yuv)?;
            let pts = unsafe { CMTime::new(self.frame, self.fps) };
            let dur = unsafe { CMTime::new(1, self.fps) };
            self.frame += 1;
            let mut flags = VTEncodeInfoFlags(0);
            let st = unsafe { self.session.encode_frame(&pb, pts, dur, None, null_mut(), &mut flags) };
            ensure!(st == 0, "VideoToolbox couldn't take a picture ({st})");
            Ok(vec![]) // they come out on the callback; drained at finish
        }

        fn finish(&mut self) -> Result<Vec<Sample>> {
            let st = unsafe { self.session.complete_frames(kCMTimeInvalid) };
            ensure!(st == 0, "VideoToolbox couldn't finish the film ({st})");
            let trouble = held(&self.got).trouble.take();
            if let Some(e) = trouble {
                return Err(anyhow!(e));
            }
            Ok(std::mem::take(&mut held(&self.got).samples))
        }

        fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
            let got = held(&self.got);
            h264_head(&got.sps, &got.pps, size)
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
            let base = CVPixelBufferGetBaseAddressOfPlane(&pb, i).cast::<u8>();
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&pb, i);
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
        let mut got = held(unsafe { &*refcon.cast::<Mutex<Got>>() });
        if status != 0 {
            got.trouble.get_or_insert_with(|| format!("VideoToolbox error {status}"));
            return;
        }
        let Some(sample) = (unsafe { sample.as_ref() }) else { return };
        let Some(block) = (unsafe { sample.data_buffer() }) else {
            got.trouble.get_or_insert_with(|| "a picture had no data".into());
            return;
        };
        let len = block.data_length();
        let mut bytes = vec![0u8; len];
        if let Some(dst) = NonNull::new(bytes.as_mut_ptr().cast::<c_void>()) {
            let st = unsafe { block.copy_data_bytes(0, len, dst) };
            if st != 0 {
                got.trouble.get_or_insert_with(|| "couldn't read a picture".into());
                return;
            }
        }
        let whole = keyframe(sample);
        if whole && got.sps.is_empty() {
            if let Some(fmt) = unsafe { sample.format_description() } {
                params(&fmt, &mut got);
            }
        }
        got.samples.push(Sample { bytes, whole });
    }

    /// Whether a picture is a key picture: its attachments don't mark it as depending on others.
    fn keyframe(sample: &CMSampleBuffer) -> bool {
        let Some(atts) = (unsafe { sample.sample_attachments_array(false) }) else { return true };
        if atts.count() == 0 {
            return true;
        }
        let dict = unsafe { atts.value_at_index(0) }.cast::<CFDictionary>();
        let Some(dict) = (unsafe { dict.as_ref() }) else { return true };
        let key = unsafe { kCMSampleAttachmentKey_NotSync };
        let not_sync = unsafe { dict.value((key as *const CFString).cast()) };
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

/// Windows: Media Foundation's H.264 encoder (hardware where there is one). It takes NV12 pictures and
/// gives back an Annex-B stream a picture at a time, which we turn into .mp4 samples the same way as ffmpeg.
#[cfg(windows)]
mod mf {
    use super::{annexb, h264_head, Sample, Video, Yuv};
    use anyhow::{anyhow, bail, ensure, Result};
    use core::mem::ManuallyDrop;
    use core::ptr::null_mut;
    use std::sync::Once;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    const MF_VERSION: u32 = 0x0002_0070; // MF_SDK_VERSION << 16 | MF_API_VERSION
    const NEED_MORE: i32 = 0xC00D_6D72u32 as i32; // MF_E_TRANSFORM_NEED_MORE_INPUT

    static START: Once = Once::new();

    /// width in the high half, height in the low: how Media Foundation packs a size or ratio into a u64.
    fn pack(hi: u32, lo: u32) -> u64 {
        ((hi as u64) << 32) | (lo as u64)
    }

    pub(super) struct Mf {
        xform: IMFTransform,
        size: [u32; 2],
        out_size: u32,
        ticks: i64, // 100-ns units per picture
        frame: i64,
        sps: Vec<u8>,
        pps: Vec<u8>,
    }

    impl Mf {
        pub(super) fn new(size: [u32; 2], fps: f32, bps: u32) -> Result<Mf> {
            let fps = fps.round().max(1.0) as u32;
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // already-initialised is fine
                START.call_once(|| {
                    let _ = MFStartup(MF_VERSION, 0);
                });
                let xform: IMFTransform = CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER).map_err(|e| anyhow!("Windows has no H.264 encoder: {e}"))?;

                // The encoder wants its output type set before its input type.
                let out = MFCreateMediaType()?;
                out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, bps)?;
                out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                out.SetUINT64(&MF_MT_FRAME_SIZE, pack(size[0], size[1]))?;
                out.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
                out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                xform.SetOutputType(0, &out, 0)?;

                let inp = MFCreateMediaType()?;
                inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                inp.SetUINT64(&MF_MT_FRAME_SIZE, pack(size[0], size[1]))?;
                inp.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
                inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                xform.SetInputType(0, &inp, 0)?;

                let info = xform.GetOutputStreamInfo(0)?;
                // We hand the encoder its output buffers (it doesn't make its own); room for a whole picture is plenty.
                let out_size = info.cbSize.max(size[0] * size[1] * 2);
                xform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                xform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;

                Ok(Mf { xform, size, out_size, ticks: 10_000_000 / fps as i64, frame: 0, sps: vec![], pps: vec![] })
            }
        }

        /// Pull every picture the encoder is ready to give, until it asks for more input.
        unsafe fn drain(&mut self, out: &mut Vec<Sample>) -> Result<()> {
            loop {
                let sample = unsafe { MFCreateSample()? };
                let buffer = unsafe { MFCreateMemoryBuffer(self.out_size)? };
                unsafe { sample.AddBuffer(&buffer)? };
                let mut slot = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(sample)),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0u32;
                let got = unsafe { self.xform.ProcessOutput(0, &mut slot, &mut status) };
                let produced = unsafe { ManuallyDrop::take(&mut slot[0].pSample) };
                let _ = unsafe { ManuallyDrop::take(&mut slot[0].pEvents) };
                match got {
                    Ok(()) => {
                        if let Some(produced) = produced {
                            let buf = unsafe { produced.ConvertToContiguousBuffer()? };
                            let bytes = unsafe { read(&buf)? };
                            let (mut samples, sps, pps) = annexb(&bytes);
                            if self.sps.is_empty() && !sps.is_empty() {
                                self.sps = sps;
                            }
                            if self.pps.is_empty() && !pps.is_empty() {
                                self.pps = pps;
                            }
                            out.append(&mut samples);
                        }
                    }
                    Err(e) if e.code().0 == NEED_MORE => break,
                    Err(e) => bail!("Windows H.264 encoder failed: {e}"),
                }
            }
            Ok(())
        }
    }

    impl Video for Mf {
        fn push(&mut self, yuv: &Yuv) -> Result<Vec<Sample>> {
            let nv12 = nv12(self.size, yuv);
            unsafe {
                let buffer = MFCreateMemoryBuffer(nv12.len() as u32)?;
                let mut dst: *mut u8 = null_mut();
                buffer.Lock(&mut dst, None, None)?;
                core::ptr::copy_nonoverlapping(nv12.as_ptr(), dst, nv12.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(nv12.len() as u32)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(self.frame * self.ticks)?;
                sample.SetSampleDuration(self.ticks)?;
                self.frame += 1;
                self.xform.ProcessInput(0, &sample, 0)?;
                let mut out = vec![];
                self.drain(&mut out)?;
                Ok(out)
            }
        }

        fn finish(&mut self) -> Result<Vec<Sample>> {
            unsafe {
                self.xform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
                let mut out = vec![];
                self.drain(&mut out)?;
                Ok(out)
            }
        }

        fn head(&self, size: [u32; 2]) -> Result<Vec<u8>> {
            ensure!(!self.sps.is_empty() && !self.pps.is_empty(), "Windows H.264 encoder gave no headers");
            h264_head(&self.sps, &self.pps, size)
        }

        fn brand(&self) -> &'static [u8; 4] {
            b"avc1"
        }
    }

    /// Copy out what a media buffer holds.
    unsafe fn read(buf: &IMFMediaBuffer) -> Result<Vec<u8>> {
        let mut ptr: *mut u8 = null_mut();
        let mut len = 0u32;
        buf.Lock(&mut ptr, None, Some(&mut len))?;
        let bytes = core::slice::from_raw_parts(ptr, len as usize).to_vec();
        buf.Unlock()?;
        Ok(bytes)
    }

    /// Our I420 picture as NV12 (the Y plane, then U and V woven together), which is what this encoder takes.
    fn nv12(size: [u32; 2], yuv: &Yuv) -> Vec<u8> {
        let (w, h) = (size[0] as usize, size[1] as usize);
        let (cw, ch) = (w / 2, h / 2);
        let mut out = Vec::with_capacity(w * h + 2 * cw * ch);
        out.extend_from_slice(&yuv.y);
        for i in 0..cw * ch {
            out.push(yuv.u[i]);
            out.push(yuv.v[i]);
        }
        out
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
pub fn boxed(kind: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let long = 8 + parts.iter().map(|p| p.len()).sum::<usize>() as u32;
    [&long.to_be_bytes()[..], kind, &parts.concat()].concat()
}

/// Big-endian, the way the boxes want their numbers.
pub fn be32(of: &[u32]) -> Vec<u8> {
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

    /// The encoder works on a thread of its own, and mustn't write where the film was once it's gone.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_film_can_be_given_up_halfway() {
        let size = [640, 360];
        let mut yuv = Yuv::new(size);
        for n in 0..40u32 {
            let mut film = native_h264(size, 24.0, 2_000_000).unwrap();
            for i in 0..1 + n % 8 {
                yuv.fill(&RgbImage::from_fn(size[0], size[1], |x, y| image::Rgb([(x * (i + 1)) as u8, (y + n) as u8, (x ^ y) as u8])));
                film.push(&yuv).unwrap();
            }
        }
        let mut film = native_h264(size, 24.0, 2_000_000).unwrap();
        for _ in 0..8 {
            film.push(&yuv).unwrap();
        }
        assert_eq!(film.finish().unwrap().len(), 8);
        assert!(!film.head(size).unwrap().is_empty());
    }
}
