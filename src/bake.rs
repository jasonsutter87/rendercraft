//! Planar-surface lightmap atlas packing, gutter dilation, and RGBM encoding for the 60 FPS Baked 3D viewport.

use crate::model;
use glam::{DVec3, Vec2, Vec3};
use std::io::{Read, Write};
use std::path::PathBuf;

/// Padding (texels) around each chart so bilinear filtering never bleeds across seams.
const GUTTER: u32 = 2;

/// A reflection probe for one detected room (box-projected AABB + centroid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoomProbe {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub center: [f32; 3],
}

/// One LightMix indirect GI channel (`group == -1`: Sun+Sky, `0..4`: Lamp Group, `99`: Ungrouped Lamps).
#[derive(Clone, Debug, PartialEq)]
pub struct LightMixChannel {
    pub group: i32,
    pub rgbm: Vec<u8>,
}

/// Disk-cached lightmap + multi-room reflection probes for instant reopen.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedBake {
    pub size: u32,
    pub channels: Vec<LightMixChannel>,
    pub probes: Vec<RoomProbe>,
    pub probe_size: [u32; 2],
    pub probe_atlas: Vec<u8>,
    pub gain: [f32; 3],
}

/// A packed 2D lightmap chart for one planar surface.
#[derive(Clone, Debug)]
pub struct Chart {
    pub origin_3d: DVec3,
    pub u_axis: DVec3,
    pub v_axis: DVec3,
    pub normal: Vec3,
    /// Origin in atlas pixels, and size in pixels (excluding gutter).
    pub px: [u32; 4],
    /// Texels per metre for this chart.
    pub scale: f32,
}

/// Complete lightmap atlas layout for a model's surfaces.
pub struct Atlas {
    pub size: u32,
    pub charts: Vec<Chart>,
    /// Per-surface index into `charts` (if the surface had non-zero area).
    pub of_surface: Vec<Option<usize>>,
}

struct RectReq {
    surface: usize,
    w_m: f32,
    h_m: f32,
    min_uv: [f64; 2],
    u_axis: DVec3,
    v_axis: DVec3,
    normal: Vec3,
    origin_3d: DVec3,
}

/// Packs all planar surfaces into a square `size x size` lightmap atlas using shelf bin packing.
pub fn pack(from: &model::Scene, size: u32) -> Atlas {
    let mut reqs = Vec::with_capacity(from.surfaces.len());
    for (si, s) in from.surfaces.iter().enumerate() {
        if s.outer.len() < 3 {
            continue;
        }
        let n = s.normal.normalize_or(DVec3::Z);
        let (u, v) = sketchcraft::geom::basis(n);
        let (mut umin, mut umax, mut vmin, mut vmax) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for p in &s.outer {
            let (pu, pv) = (p.dot(u), p.dot(v));
            umin = umin.min(pu);
            umax = umax.max(pu);
            vmin = vmin.min(pv);
            vmax = vmax.max(pv);
        }
        let (w_m, h_m) = ((umax - umin).max(1e-3) as f32, (vmax - vmin).max(1e-3) as f32);
        let origin_3d = u * umin + v * vmin + n * s.outer[0].dot(n);
        reqs.push(RectReq { surface: si, w_m, h_m, min_uv: [umin, vmin], u_axis: u, v_axis: v, normal: n.as_vec3(), origin_3d });
    }

    // Sort tallest-first for tighter shelf packing.
    let mut order: Vec<usize> = (0..reqs.len()).collect();
    order.sort_by(|&a, &b| reqs[b].h_m.total_cmp(&reqs[a].h_m));

    let align = if size >= 2048 { 2u32 } else { 1u32 };
    let gutter = GUTTER * align;

    // Binary search the largest texels-per-metre scale that fits all charts in `size x size`.
    let try_pack = |scale: f32| -> Option<Vec<(usize, [u32; 4])>> {
        let mut out = Vec::with_capacity(reqs.len());
        let (mut x, mut y, mut shelf_h) = (gutter, gutter, 0u32);
        for &idx in &order {
            let r = &reqs[idx];
            let mut cw = (r.w_m * scale).ceil().clamp(2.0 * align as f32, (size - 2 * gutter) as f32) as u32;
            let mut ch = (r.h_m * scale).ceil().clamp(2.0 * align as f32, (size - 2 * gutter) as f32) as u32;
            if align > 1 {
                cw = cw.div_ceil(align) * align;
                ch = ch.div_ceil(align) * align;
            }
            if x + cw + gutter > size {
                x = gutter;
                y += shelf_h + gutter;
                shelf_h = 0;
            }
            if y + ch + gutter > size {
                return None;
            }
            out.push((idx, [x, y, cw, ch]));
            x += cw + gutter;
            shelf_h = shelf_h.max(ch);
        }
        Some(out)
    };

    let (mut lo, mut hi) = (0.5f32, 64.0f32);
    let mut best_scale = lo;
    let mut best_rects = try_pack(lo).unwrap_or_default();
    for _ in 0..16 {
        let mid = 0.5 * (lo + hi);
        if let Some(rects) = try_pack(mid) {
            best_scale = mid;
            best_rects = rects;
            lo = mid;
        } else {
            hi = mid;
        }
    }

    let mut charts = vec![
        Chart { origin_3d: DVec3::ZERO, u_axis: DVec3::X, v_axis: DVec3::Y, normal: Vec3::Z, px: [0, 0, 2, 2], scale: best_scale };
        reqs.len()
    ];
    let mut of_surface = vec![None; from.surfaces.len()];
    for (idx, px) in best_rects {
        let r = &reqs[idx];
        let _ = r.min_uv;
        charts[idx] = Chart { origin_3d: r.origin_3d, u_axis: r.u_axis, v_axis: r.v_axis, normal: r.normal, px, scale: best_scale };
        of_surface[r.surface] = Some(idx);
    }

    Atlas { size, charts, of_surface }
}

impl Atlas {
    /// Normalized `(0..1)` lightmap UV for a 3D point on surface `surface_idx`.
    pub fn uv(&self, surface_idx: usize, p: DVec3) -> Vec2 {
        let Some(ci) = self.of_surface.get(surface_idx).copied().flatten() else { return Vec2::ZERO };
        let c = &self.charts[ci];
        let d = p - c.origin_3d;
        let lx = (d.dot(c.u_axis) as f32 * c.scale).clamp(0.5, c.px[2] as f32 - 0.5);
        let ly = (d.dot(c.v_axis) as f32 * c.scale).clamp(0.5, c.px[3] as f32 - 0.5);
        Vec2::new((c.px[0] as f32 + lx) / self.size as f32, (c.px[1] as f32 + ly) / self.size as f32)
    }

    /// Generates `(world_pos, world_normal, valid)` for every texel at `target_size x target_size`.
    /// Supports `target_size == self.size` or `target_size == self.size / 2` (when packed at 2048).
    pub fn texels_at(&self, target_size: u32) -> Vec<(Vec3, Vec3, bool)> {
        let ratio = (self.size / target_size.max(1)).max(1);
        let n = (target_size * target_size) as usize;
        let mut out = vec![(Vec3::ZERO, Vec3::Z, false); n];
        for c in &self.charts {
            let x0 = c.px[0] / ratio;
            let y0 = c.px[1] / ratio;
            let cw = (c.px[2] / ratio).max(1);
            let ch = (c.px[3] / ratio).max(1);
            let scale = c.scale / ratio as f32;
            for dy in 0..ch {
                for dx in 0..cw {
                    let tx = (x0 + dx) as usize;
                    let ty = (y0 + dy) as usize;
                    if tx < target_size as usize && ty < target_size as usize {
                        let u = (dx as f64 + 0.5) / f64::from(scale);
                        let v = (dy as f64 + 0.5) / f64::from(scale);
                        let pos = (c.origin_3d + c.u_axis * u + c.v_axis * v).as_vec3();
                        out[ty * target_size as usize + tx] = (pos, c.normal, true);
                    }
                }
            }
        }
        out
    }

    /// Generates `(world_pos, world_normal, valid)` for every texel in the `size x size` atlas.
    pub fn texels(&self) -> Vec<(Vec3, Vec3, bool)> {
        self.texels_at(self.size)
    }
}

/// Dilates valid texels into empty gutter texels so bilinear filtering never samples black borders.
pub fn dilate(rgb: &mut [Vec3], valid: &[bool], size: u32, passes: u32) {
    let w = size as usize;
    let mut cur_valid = valid.to_vec();
    let mut next_rgb = rgb.to_vec();
    let mut next_valid = cur_valid.clone();
    for _ in 0..passes {
        for y in 0..w {
            for x in 0..w {
                let i = y * w + x;
                if cur_valid[i] {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut count = 0u32;
                for (dx, dy) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx >= 0 && ny >= 0 && nx < w as isize && ny < w as isize {
                        let ni = ny as usize * w + nx as usize;
                        if cur_valid[ni] {
                            sum += rgb[ni];
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    next_rgb[i] = sum / count as f32;
                    next_valid[i] = true;
                }
            }
        }
        rgb.copy_from_slice(&next_rgb);
        cur_valid.copy_from_slice(&next_valid);
    }
}

/// Encodes HDR linear irradiance (`0..16.0`) into portable RGBA8 RGBM bytes.
pub fn encode_rgbm(rgb: &[Vec3]) -> Vec<u8> {
    const RANGE: f32 = 16.0;
    let mut out = Vec::with_capacity(rgb.len() * 4);
    for &c in rgb {
        let c = c.max(Vec3::ZERO) / RANGE;
        let m = c.x.max(c.y).max(c.z).max(1e-6).min(1.0);
        let m = (m * 255.0).ceil() / 255.0;
        let s = c / m;
        out.push((s.x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        out.push((s.y.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        out.push((s.z.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
        out.push((m.clamp(0.0, 1.0) * 255.0 + 0.5) as u8);
    }
    out
}

/// Cross-platform OS cache directory for RenderCraft baked lightmaps.
pub fn cache_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Caches"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")));

    base.unwrap_or_else(|| std::env::temp_dir().join("rendercraft-cache"))
        .join("rendercraft")
        .join("lightmaps")
}

/// Computes a deterministic 64-bit FNV-1a cache key from arbitrary byte slices.
pub fn cache_key(parts: &[&[u8]]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for part in parts {
        for &b in *part {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

const CACHE_MAGIC: &[u8; 8] = b"RCBK0002";

/// Saves a `CachedBake` to the OS cache directory (best-effort, ignoring write errors).
pub fn save_cache(key: u64, data: &CachedBake) {
    let dir = cache_dir();
    let _ = save_cache_at(&dir.join(format!("{key:016x}.lightmap")), data);
}

/// Loads a `CachedBake` from the OS cache directory if present and valid.
pub fn load_cache(key: u64) -> Option<CachedBake> {
    load_cache_at(&cache_dir().join(format!("{key:016x}.lightmap")))
}

fn save_cache_at(path: &std::path::Path, data: &CachedBake) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    f.write_all(CACHE_MAGIC)?;
    f.write_all(&data.size.to_le_bytes())?;
    f.write_all(&(data.channels.len() as u32).to_le_bytes())?;
    for ch in &data.channels {
        f.write_all(&ch.group.to_le_bytes())?;
        f.write_all(&(ch.rgbm.len() as u32).to_le_bytes())?;
        f.write_all(&ch.rgbm)?;
    }
    f.write_all(&(data.probes.len() as u32).to_le_bytes())?;
    for p in &data.probes {
        for v in p.lo.into_iter().chain(p.hi).chain(p.center) {
            f.write_all(&v.to_le_bytes())?;
        }
    }
    f.write_all(&data.probe_size[0].to_le_bytes())?;
    f.write_all(&data.probe_size[1].to_le_bytes())?;
    f.write_all(&(data.probe_atlas.len() as u32).to_le_bytes())?;
    f.write_all(&data.probe_atlas)?;
    for v in data.gain {
        f.write_all(&v.to_le_bytes())?;
    }
    f.flush()?;
    drop(f);
    std::fs::rename(tmp, path)
}

fn read_u32(r: &mut impl Read) -> Option<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

fn read_f32(r: &mut impl Read) -> Option<f32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b).ok()?;
    Some(f32::from_le_bytes(b))
}

fn load_cache_at(path: &std::path::Path) -> Option<CachedBake> {
    let mut f = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut magic = [0u8; 8];
    f.read_exact(&mut magic).ok()?;
    if &magic != CACHE_MAGIC {
        return None;
    }
    let size = read_u32(&mut f)?;
    let n_ch = read_u32(&mut f)?.min(16) as usize;
    let mut channels = Vec::with_capacity(n_ch);
    for _ in 0..n_ch {
        let group = read_u32(&mut f)? as i32;
        let len = read_u32(&mut f)? as usize;
        if len != (size * size * 4) as usize {
            return None;
        }
        let mut rgbm = vec![0u8; len];
        f.read_exact(&mut rgbm).ok()?;
        channels.push(LightMixChannel { group, rgbm });
    }
    let n_probes = read_u32(&mut f)?.min(16) as usize;
    let mut probes = Vec::with_capacity(n_probes);
    for _ in 0..n_probes {
        let lo = [read_f32(&mut f)?, read_f32(&mut f)?, read_f32(&mut f)?];
        let hi = [read_f32(&mut f)?, read_f32(&mut f)?, read_f32(&mut f)?];
        let center = [read_f32(&mut f)?, read_f32(&mut f)?, read_f32(&mut f)?];
        probes.push(RoomProbe { lo, hi, center });
    }
    let probe_size = [read_u32(&mut f)?, read_u32(&mut f)?];
    let p_len = read_u32(&mut f)? as usize;
    let mut probe_atlas = vec![0u8; p_len];
    f.read_exact(&mut probe_atlas).ok()?;
    let gain = [read_f32(&mut f)?, read_f32(&mut f)?, read_f32(&mut f)?];
    Some(CachedBake { size, channels, probes, probe_size, probe_atlas, gain })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn room_packs_cleanly_into_1024_atlas_and_dilates() {
        let m = model::open(Path::new("scene/room.sketchcraft")).unwrap();
        let scene = model::read(&m, DVec3::ZERO);
        let atlas = pack(&scene, 1024);
        assert_eq!(atlas.of_surface.len(), scene.surfaces.len());
        assert!(atlas.of_surface.iter().all(|o| o.is_some()));
        for c in &atlas.charts {
            assert!(c.px[0] + c.px[2] <= 1024 && c.px[1] + c.px[3] <= 1024);
        }
        let texels = atlas.texels();
        assert_eq!(texels.len(), 1024 * 1024);
        assert!(texels.iter().any(|t| t.2));

        let mut rgb = vec![Vec3::ZERO; 16];
        let valid = vec![true, false, false, false, false, false, false, false, false, false, false, false, false, false, false, false];
        rgb[0] = Vec3::new(0.8, 0.4, 0.2);
        dilate(&mut rgb, &valid, 4, 2);
        assert!(rgb[1].x > 0.7 && rgb[4].x > 0.7);
        let enc = encode_rgbm(&[Vec3::new(4.0, 2.0, 1.0)]);
        assert_eq!(enc.len(), 4);
        assert!(enc[3] > 50);

        let atlas_2048 = pack(&scene, 2048);
        assert_eq!(atlas_2048.texels_at(1024).len(), 1024 * 1024);

        let dir = std::env::temp_dir().join("rendercraft_bake_cache_test");
        let _ = std::fs::remove_dir_all(&dir);
        let cache_file = dir.join("test.lightmap");
        let sample = CachedBake {
            size: 2,
            channels: vec![LightMixChannel { group: -1, rgbm: vec![128; 16] }],
            probes: vec![RoomProbe { lo: [-1.0; 3], hi: [1.0; 3], center: [0.0; 3] }],
            probe_size: [2, 2],
            probe_atlas: vec![200; 12],
            gain: [1.0, 1.0, 1.0],
        };
        save_cache_at(&cache_file, &sample).unwrap();
        assert_eq!(load_cache_at(&cache_file), Some(sample));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
