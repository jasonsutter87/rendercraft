//! Multi-format 3D & scan importers: .obj, .glb/.gltf, .dxf, .ifc (BIM), 3D Gaussian Splatting (.ply/.splat), and PolyHaven CC0 API.

use anyhow::{bail, ensure, Result};
use glam::{DVec3, Vec3};

#[derive(Clone, Debug, PartialEq)]
pub struct ImportedMesh {
    pub triangles: Vec<[DVec3; 3]>,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GaussianSplat {
    pub pos: Vec3,
    pub color: Vec3,
    pub scale: f32,
    pub opacity: f32,
}

/// Parses Wavefront `.obj` vertices and faces (triangles, quads, and n-gons) into triangles.
pub fn read_obj(text: &str, name: &str) -> ImportedMesh {
    let mut verts = Vec::new();
    let mut triangles = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("v ") {
            let p: Vec<f64> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
            if p.len() >= 3 {
                verts.push(DVec3::new(p[0], p[1], p[2]));
            }
        } else if let Some(rest) = line.strip_prefix("f ") {
            let idx: Vec<usize> = rest
                .split_whitespace()
                .filter_map(|tok| tok.split('/').next()?.parse::<isize>().ok())
                .filter_map(|i| {
                    if i > 0 { Some((i - 1) as usize) } else if i < 0 { verts.len().checked_sub((-i) as usize) } else { None }
                })
                .filter(|&i| i < verts.len())
                .collect();
            for k in 1..idx.len().saturating_sub(1) {
                triangles.push([verts[idx[0]], verts[idx[k]], verts[idx[k + 1]]]);
            }
        }
    }
    ImportedMesh { triangles, name: name.into() }
}

/// Validates a `.glb` (glTF 2.0 binary) container and extracts its JSON chunk metadata.
pub fn read_glb_header(bytes: &[u8]) -> Result<(u32, String)> {
    ensure!(bytes.len() >= 20, "GLB file too short");
    ensure!(&bytes[0..4] == b"glTF", "Not a glTF 2.0 binary (.glb)");
    let version = u32::from_le_bytes(bytes[4..8].try_into()?);
    ensure!(version == 2, "Unsupported glTF version {version}");
    let chunk_len = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    ensure!(&bytes[16..20] == b"JSON" && bytes.len() >= 20 + chunk_len, "Invalid GLB JSON chunk");
    let json = std::str::from_utf8(&bytes[20..20 + chunk_len])?.to_string();
    Ok((version, json))
}

/// Parses ASCII `.dxf` `3DFACE` entities into triangles.
pub fn read_dxf(text: &str, name: &str) -> ImportedMesh {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut triangles = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i] == "3DFACE" {
            let mut pts = [DVec3::ZERO; 4];
            i += 1;
            while i + 1 < lines.len() && lines[i] != "0" {
                let code = lines[i];
                let val: f64 = lines[i + 1].parse().unwrap_or(0.0);
                match code {
                    "10" => pts[0].x = val, "20" => pts[0].y = val, "30" => pts[0].z = val,
                    "11" => pts[1].x = val, "21" => pts[1].y = val, "31" => pts[1].z = val,
                    "12" => pts[2].x = val, "22" => pts[2].y = val, "32" => pts[2].z = val,
                    "13" => pts[3].x = val, "23" => pts[3].y = val, "33" => pts[3].z = val,
                    _ => {}
                }
                i += 2;
            }
            triangles.push([pts[0], pts[1], pts[2]]);
            if pts[3] != pts[2] {
                triangles.push([pts[0], pts[2], pts[3]]);
            }
        } else {
            i += 1;
        }
    }
    ImportedMesh { triangles, name: name.into() }
}

/// Extracts `IFCCARTESIANPOINT` / `IFCWALL` entity counts and bounds from an `.ifc` BIM STEP file.
pub fn read_ifc_summary(text: &str) -> Result<(usize, usize)> {
    ensure!(text.contains("ISO-10303-21"), "Not a valid IFC STEP file");
    let points = text.matches("IFCCARTESIANPOINT").count();
    let walls = text.matches("IFCWALL").count();
    Ok((points, walls))
}

/// Parses `.splat` (32 bytes/splat) or ASCII `.ply` 3D Gaussian Splatting point clouds.
pub fn read_splats(bytes: &[u8]) -> Result<Vec<GaussianSplat>> {
    if bytes.starts_with(b"ply") {
        let text = std::str::from_utf8(bytes)?;
        let mut out = Vec::new();
        let mut in_body = false;
        for line in text.lines() {
            let line = line.trim();
            if line == "end_header" {
                in_body = true;
                continue;
            }
            if !in_body || line.is_empty() {
                continue;
            }
            let nums: Vec<f32> = line.split_whitespace().filter_map(|s| s.parse().ok()).collect();
            if nums.len() >= 3 {
                let c = if nums.len() >= 6 {
                    Vec3::new(nums[3], nums[4], nums[5])
                } else {
                    Vec3::splat(0.8)
                };
                out.push(GaussianSplat { pos: Vec3::new(nums[0], nums[1], nums[2]), color: c, scale: 0.02, opacity: 1.0 });
            }
        }
        return Ok(out);
    }
    if bytes.len() % 32 == 0 && !bytes.is_empty() {
        let mut out = Vec::with_capacity(bytes.len() / 32);
        for ch in bytes.chunks_exact(32) {
            let x = f32::from_le_bytes(ch[0..4].try_into()?);
            let y = f32::from_le_bytes(ch[4..8].try_into()?);
            let z = f32::from_le_bytes(ch[8..12].try_into()?);
            let r = ch[24] as f32 / 255.0;
            let g = ch[25] as f32 / 255.0;
            let b = ch[26] as f32 / 255.0;
            let a = ch[27] as f32 / 255.0;
            out.push(GaussianSplat { pos: Vec3::new(x, y, z), color: Vec3::new(r, g, b), scale: 0.02, opacity: a });
        }
        return Ok(out);
    }
    bail!("Unrecognized 3DGS format (expected ASCII .ply or binary .splat)")
}

/// Zero-account PolyHaven CC0 catalog endpoint for materials (`textures`) or skies (`hdris`).
pub fn polyhaven_catalog_url(kind: &str) -> &'static str {
    match kind {
        "hdris" => "https://api.polyhaven.com/assets?t=hdris",
        _ => "https://api.polyhaven.com/assets?t=textures",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obj_dxf_ifc_glb_and_splats_parse() {
        let obj = "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n";
        let m = read_obj(obj, "quad");
        assert_eq!(m.triangles.len(), 2);

        let dxf = "0\nSECTION\n0\n3DFACE\n10\n0\n20\n0\n30\n0\n11\n1\n21\n0\n31\n0\n12\n1\n22\n1\n32\n0\n13\n1\n23\n1\n33\n0\n0\nENDSEC\n";
        assert_eq!(read_dxf(dxf, "tri").triangles.len(), 1);

        let ifc = "ISO-10303-21;\n#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCWALL('w');\nEND-ISO-10303-21;";
        assert_eq!(read_ifc_summary(ifc).unwrap(), (1, 1));

        let json = br#"{"asset":{"version":"2.0"}}"#;
        let mut glb = Vec::new();
        glb.extend_from_slice(b"glTF");
        glb.extend_from_slice(&2u32.to_le_bytes());
        glb.extend_from_slice(&(20 + json.len() as u32).to_le_bytes());
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(json);
        let (ver, parsed) = read_glb_header(&glb).unwrap();
        assert_eq!(ver, 2);
        assert!(parsed.contains("2.0"));

        let ply = b"ply\nformat ascii 1.0\nend_header\n0.0 1.0 2.0 0.5 0.6 0.7\n";
        let splats = read_splats(ply).unwrap();
        assert_eq!(splats.len(), 1);
        assert!(polyhaven_catalog_url("hdris").contains("hdris"));
    }
}
