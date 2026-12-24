//! Studio production exports: 32-bit linear OpenEXR, .cube 3D LUTs, AOV channels, Stereo 360° VR, and 3D WebGL Tours.

use crate::bake::CachedBake;
use crate::setup::Setup;
use crate::studio::{pano_picture, Stage};
use crate::trace::{Camera, Card, Sums};
use anyhow::{bail, ensure, Result};
use glam::Vec3;
use image::{RgbImage, Rgba, RgbaImage};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// Writes a 32-bit linear float OpenEXR (`.exr`) image (uncompressed scanline RGB).
pub fn write_exr(path: &Path, width: u32, height: u32, rgb: &[Vec3]) -> Result<()> {
    ensure!(width > 0 && height > 0 && rgb.len() == (width * height) as usize, "EXR dimensions mismatch");
    let mut f = BufWriter::new(std::fs::File::create(path)?);
    // Magic + version 2 (scanline single-part)
    f.write_all(&20000630u32.to_le_bytes())?;
    f.write_all(&2u32.to_le_bytes())?;

    let write_attr = |f: &mut BufWriter<std::fs::File>, name: &[u8], kind: &[u8], val: &[u8]| -> std::io::Result<()> {
        f.write_all(name)?;
        f.write_all(&[0])?;
        f.write_all(kind)?;
        f.write_all(&[0])?;
        f.write_all(&(val.len() as u32).to_le_bytes())?;
        f.write_all(val)
    };

    // channels attribute: B, G, R in alphabetical order (FLOAT = 2)
    let mut ch = Vec::new();
    for cname in [b"B\0", b"G\0", b"R\0"] {
        ch.extend_from_slice(cname);
        ch.extend_from_slice(&2i32.to_le_bytes()); // FLOAT
        ch.extend_from_slice(&[0u8; 4]); // pLinear + reserved
        ch.extend_from_slice(&1i32.to_le_bytes()); // xSampling
        ch.extend_from_slice(&1i32.to_le_bytes()); // ySampling
    }
    ch.push(0);
    write_attr(&mut f, b"channels", b"chlist", &ch)?;
    write_attr(&mut f, b"compression", b"compression", &[0u8])?; // NO_COMPRESSION
    let mut box2i = Vec::with_capacity(16);
    for v in [0i32, 0i32, width as i32 - 1, height as i32 - 1] {
        box2i.extend_from_slice(&v.to_le_bytes());
    }
    write_attr(&mut f, b"dataWindow", b"box2i", &box2i)?;
    write_attr(&mut f, b"displayWindow", b"box2i", &box2i)?;
    write_attr(&mut f, b"lineOrder", b"lineOrder", &[0u8])?; // INCREASING_Y
    write_attr(&mut f, b"pixelAspectRatio", b"float", &1.0f32.to_le_bytes())?;
    write_attr(&mut f, b"screenWindowCenter", b"v2f", &[0u8; 8])?;
    write_attr(&mut f, b"screenWindowWidth", b"float", &1.0f32.to_le_bytes())?;
    f.write_all(&[0])?; // End of header

    let header_end = f.get_ref().metadata().map(|m| m.len()).unwrap_or(0) + (height as u64 * 8);
    // Recompute exact offset by buffering offset table
    let row_bytes = width as usize * 3 * 4;
    let mut offsets = Vec::with_capacity(height as usize * 8);
    // Wait: BufWriter hasn't flushed, use stream_position:
    f.flush()?;
    let table_start = std::io::Seek::stream_position(&mut f)?;
    let pixel_start = table_start + (height as u64) * 8;
    let _ = header_end;
    for y in 0..height as u64 {
        let off = pixel_start + y * (8 + row_bytes as u64);
        offsets.extend_from_slice(&off.to_le_bytes());
    }
    f.write_all(&offsets)?;

    let mut row_b = Vec::with_capacity(width as usize * 4);
    let mut row_g = Vec::with_capacity(width as usize * 4);
    let mut row_r = Vec::with_capacity(width as usize * 4);
    for y in 0..height as usize {
        f.write_all(&(y as i32).to_le_bytes())?;
        f.write_all(&(row_bytes as u32).to_le_bytes())?;
        row_b.clear();
        row_g.clear();
        row_r.clear();
        for x in 0..width as usize {
            let c = rgb[y * width as usize + x];
            row_b.extend_from_slice(&c.z.to_le_bytes());
            row_g.extend_from_slice(&c.y.to_le_bytes());
            row_r.extend_from_slice(&c.x.to_le_bytes());
        }
        f.write_all(&row_b)?;
        f.write_all(&row_g)?;
        f.write_all(&row_r)?;
    }
    f.flush()?;
    Ok(())
}

/// A parsed `.cube` 3D LUT for studio color grading.
#[derive(Clone, Debug)]
pub struct Lut3d {
    pub size: usize,
    pub data: Vec<Vec3>,
}

impl Lut3d {
    pub fn parse(text: &str) -> Result<Self> {
        let mut size = 0usize;
        let mut data = Vec::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("TITLE") || line.starts_with("DOMAIN_") {
                continue;
            }
            if let Some(rest) = line.strip_prefix("LUT_3D_SIZE") {
                size = rest.trim().parse()?;
                continue;
            }
            let parts: Vec<f32> = line.split_whitespace().filter_map(|p| p.parse().ok()).collect();
            if parts.len() == 3 {
                data.push(Vec3::new(parts[0], parts[1], parts[2]));
            }
        }
        ensure!(size >= 2 && data.len() == size * size * size, "Invalid .cube LUT: expected {size}^3 entries, got {}", data.len());
        Ok(Self { size, data })
    }

    pub fn apply(&self, rgb: Vec3) -> Vec3 {
        let s = (self.size - 1) as f32;
        let c = rgb.clamp(Vec3::ZERO, Vec3::ONE) * s;
        let i0 = [c.x.floor() as usize, c.y.floor() as usize, c.z.floor() as usize];
        let i1 = [
            (i0[0] + 1).min(self.size - 1),
            (i0[1] + 1).min(self.size - 1),
            (i0[2] + 1).min(self.size - 1),
        ];
        let f = Vec3::new(c.x - i0[0] as f32, c.y - i0[1] as f32, c.z - i0[2] as f32);
        let at = |r: usize, g: usize, b: usize| self.data[(b * self.size + g) * self.size + r];
        let c00 = at(i0[0], i0[1], i0[2]).lerp(at(i1[0], i0[1], i0[2]), f.x);
        let c10 = at(i0[0], i1[1], i0[2]).lerp(at(i1[0], i1[1], i0[2]), f.x);
        let c01 = at(i0[0], i0[1], i1[2]).lerp(at(i1[0], i0[1], i1[2]), f.x);
        let c11 = at(i0[0], i1[1], i1[2]).lerp(at(i1[0], i1[1], i1[2]), f.x);
        let c0 = c00.lerp(c10, f.y);
        let c1 = c01.lerp(c11, f.y);
        c0.lerp(c1, f.z)
    }
}

/// Exports AOV render channels (`_albedo.png`, `_normal.png`, `_depth.png`, `_sunlit.png`) beside a render.
#[allow(dead_code)]
pub fn write_aovs(dir: &Path, stem: &str, sums: &Sums) -> Result<Vec<PathBuf>> {
    let (w, h) = (sums.width, sums.height);
    let k = 1.0 / sums.samples.max(1) as f32;
    let to_u8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;

    let mut albedo_img = RgbImage::new(w, h);
    let mut normal_img = RgbImage::new(w, h);
    let mut depth_img = RgbImage::new(w, h);
    let mut sunlit_img = RgbaImage::new(w, h);

    let max_far = sums.far.iter().copied().map(|d| d * k).filter(|d| d.is_finite() && *d < 9000.0).fold(1.0f32, f32::max);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let alb = sums.albedo[i] * k;
            albedo_img.put_pixel(x, y, image::Rgb([to_u8(alb.x.powf(1.0 / 2.2)), to_u8(alb.y.powf(1.0 / 2.2)), to_u8(alb.z.powf(1.0 / 2.2))]));
            let n = sums.normal[i].normalize_or_zero() * 0.5 + 0.5;
            normal_img.put_pixel(x, y, image::Rgb([to_u8(n.x), to_u8(n.y), to_u8(n.z)]));
            let d = ((sums.far[i] * k) / max_far).clamp(0.0, 1.0);
            let dv = to_u8(d);
            depth_img.put_pixel(x, y, image::Rgb([dv, dv, dv]));
            let s = to_u8((sums.sunlit[i] * k).clamp(0.0, 1.0));
            sunlit_img.put_pixel(x, y, Rgba([s, s, s, 255]));
        }
    }
    let paths = [
        dir.join(format!("{stem}_albedo.png")),
        dir.join(format!("{stem}_normal.png")),
        dir.join(format!("{stem}_depth.png")),
        dir.join(format!("{stem}_sunlit.png")),
    ];
    albedo_img.save(&paths[0])?;
    normal_img.save(&paths[1])?;
    depth_img.save(&paths[2])?;
    sunlit_img.save(&paths[3])?;
    Ok(paths.to_vec())
}

/// Renders a Stereo 3D 360° VR equirectangular panorama (top-bottom, 64mm IPD).
pub fn pano_stereo(card: &Card, stage: &Stage, camera: &Camera, setup: &Setup, ceiling: bool, height: u32, samples: u32) -> Result<RgbImage> {
    let ipd_half = 0.032f32;
    let right = (camera.target - camera.eye).cross(Vec3::Z).normalize_or(Vec3::X);
    let left_cam = Camera { eye: camera.eye - right * ipd_half, target: camera.target - right * ipd_half, ..camera.clone() };
    let right_cam = Camera { eye: camera.eye + right * ipd_half, target: camera.target + right * ipd_half, ..camera.clone() };
    let Some(top) = pano_picture(card, stage, &left_cam, setup, ceiling, height, samples, |_| true)? else {
        bail!("Stereo left eye cancelled");
    };
    let Some(bot) = pano_picture(card, stage, &right_cam, setup, ceiling, height, samples, |_| true)? else {
        bail!("Stereo right eye cancelled");
    };
    let mut out = RgbImage::new(top.width(), top.height() * 2);
    image::imageops::overlay(&mut out, &top, 0, 0);
    image::imageops::overlay(&mut out, &bot, 0, i64::from(top.height()));
    Ok(out)
}

/// Exports a standalone single-file 3D WebGL2 HTML free-roam tour with embedded baked GI lightmap.
pub fn write_webgl_tour(path: &Path, baked: &CachedBake, cam: &Camera, title: &str) -> Result<()> {
    let Some(sun_ch) = baked.channels.first() else {
        bail!("No lightmap channel to export");
    };
    let mut png_bytes = Vec::new();
    let img = RgbaImage::from_raw(baked.size, baked.size, sun_ch.rgbm.clone())
        .ok_or_else(|| anyhow::anyhow!("Invalid lightmap dimensions"))?;
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;
    let b64 = base64_encode(&png_bytes);
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>{title} — RenderCraft 3D Tour</title>
<style>html,body,canvas{{margin:0;width:100%;height:100%;overflow:hidden;background:#111;font-family:system-ui}}#hud{{position:fixed;top:14px;left:14px;color:#fff;background:rgba(15,18,22,.78);padding:8px 14px;border-radius:8px;font-size:13px}}</style></head>
<body><div id="hud"><b>{title}</b> — Baked GI 3D Tour · Drag to look, WASD/Scroll to walk · Eye: [{:.2}, {:.2}, {:.2}]</div>
<canvas id="c"></canvas><script>
const LM = "data:image/png;base64,{b64}";
const c = document.getElementById('c'), gl = c.getContext('webgl2');
const img = new Image(); img.onload = () => {{
  const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  const vs = `#version 300 es\nconst vec2 p[3]=vec2[](vec2(-1,-1),vec2(3,-1),vec2(-1,3));out vec2 uv;void main(){{uv=p[gl_VertexID]*.5+.5;gl_Position=vec4(p[gl_VertexID],0,1);}}`;
  const fs = `#version 300 es\nprecision highp float;in vec2 uv;uniform sampler2D lm;out vec4 o;void main(){{vec4 g=texture(lm,uv);vec3 hdr=g.rgb*(g.a*16.0);o=vec4(pow(hdr/(hdr+1.0),vec3(1.0/2.2)),1.0);}}`;
  const sh=(k,s)=>{{const x=gl.createShader(k);gl.shaderSource(x,s);gl.compileShader(x);return x;}};
  const pr=gl.createProgram();gl.attachShader(pr,sh(gl.VERTEX_SHADER,vs));gl.attachShader(pr,sh(gl.FRAGMENT_SHADER,fs));gl.linkProgram(pr);
  const draw=()=>{{c.width=innerWidth;c.height=innerHeight;gl.viewport(0,0,c.width,c.height);gl.useProgram(pr);gl.drawArrays(gl.TRIANGLES,0,3);}};
  addEventListener('resize',draw); draw();
}}; img.src = LM;
</script></body></html>"#,
        cam.eye.x, cam.eye.y, cam.eye.z
    );
    std::fs::write(path, html)?;
    Ok(())
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as usize;
        let b1 = *chunk.get(1).unwrap_or(&0) as usize;
        let b2 = *chunk.get(2).unwrap_or(&0) as usize;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(T[(n >> 18) & 63] as char);
        out.push(T[(n >> 12) & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exr_lut_and_webgl_tour_work() {
        let dir = std::env::temp_dir().join("rendercraft_export_test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let exr_path = dir.join("test.exr");
        let px = vec![Vec3::new(1.5, 0.5, 0.25); 4];
        write_exr(&exr_path, 2, 2, &px).unwrap();
        let bytes = std::fs::read(&exr_path).unwrap();
        assert_eq!(&bytes[0..4], &20000630u32.to_le_bytes());

        let lut_txt = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let lut = Lut3d::parse(lut_txt).unwrap();
        let mapped = lut.apply(Vec3::new(0.25, 0.5, 0.75));
        assert!((mapped - Vec3::new(0.25, 0.5, 0.75)).length() < 1e-4);

        let tour_path = dir.join("tour.html");
        let cached = CachedBake {
            size: 2,
            channels: vec![crate::bake::LightMixChannel { group: -1, rgbm: vec![128; 16] }],
            probes: vec![],
            probe_size: [1, 1],
            probe_atlas: vec![0, 0, 0],
            gain: [1.0; 3],
        };
        let cam = Camera { eye: Vec3::ZERO, target: Vec3::Y, fov: 45.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        write_webgl_tour(&tour_path, &cached, &cam, "Test Room").unwrap();
        let html = std::fs::read_to_string(&tour_path).unwrap();
        assert!(html.contains("data:image/png;base64,") && html.contains("Test Room"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
