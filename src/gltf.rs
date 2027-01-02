//! What a glTF file says of its materials that the engine's reader leaves out: the pictures of how rough and metal they are,
//! their bumps, glass and glow. Without them, whatever has such a picture would be solid metal: beside a picture, the
//! file's own number for "metal" is 1, and it's the picture that says where.
//!
//! The engine has read the file before this, and refused it if it's broken. Here, what can't be read is left out.

use serde_json::Value;
use sketchcraft::model::{Material, Model, PbrMaps, MAX_NORMAL_STRENGTH};
use std::sync::Arc;

/// The most these pictures may come to, as text.
const MOST: usize = 128 << 20;

struct File<'a> {
    doc: Value,
    bin: &'a [u8],
}

fn word(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn number(v: &Value) -> Option<usize> {
    usize::try_from(v.as_u64()?).ok()
}

impl<'a> File<'a> {
    fn read(bytes: &'a [u8]) -> Option<File<'a>> {
        if !bytes.starts_with(b"glTF") {
            return Some(File { doc: serde_json::from_slice(bytes).ok()?, bin: &[] });
        }
        // (a header of 12 bytes, then pieces: how long, what kind, and what's in it)
        let (mut doc, mut bin, mut at) = (None, &[][..], 12);
        while let Some(long) = word(bytes, at) {
            let what = bytes.get(at + 8..(at + 8).checked_add(long)?)?;
            match &bytes[at + 4..at + 8] {
                b"JSON" if doc.is_none() => doc = serde_json::from_slice(what).ok(),
                b"BIN\0" if bin.is_empty() => bin = what,
                _ => {}
            }
            at += 8 + long;
        }
        Some(File { doc: doc?, bin })
    }

    /// The picture a material points to, as a data: URL. Only one that's in this file, and laid the way its colours are.
    fn picture(&self, info: &Value, left: &mut usize) -> Option<String> {
        if info["texCoord"].as_u64().unwrap_or(0) != 0 {
            return None;
        }
        let image = &self.doc["images"][number(&self.doc["textures"][number(&info["index"])?]["source"])?];
        let data = if let Some(uri) = image["uri"].as_str() {
            (uri.len() <= *left && (uri.starts_with("data:image/png;base64,") || uri.starts_with("data:image/jpeg;base64,"))).then(|| uri.to_string())?
        } else {
            let mime = image["mimeType"].as_str().filter(|m| matches!(*m, "image/png" | "image/jpeg"))?;
            let view = &self.doc["bufferViews"][number(&image["bufferView"])?];
            // (the first buffer is the one that comes inside a .glb)
            if number(&view["buffer"])? != 0 || !self.doc["buffers"][0]["uri"].is_null() {
                return None;
            }
            let from = number(&view["byteOffset"]).unwrap_or(0);
            let raw = self.bin.get(from..from.checked_add(number(&view["byteLength"])?)?)?;
            if raw.len() / 3 * 4 > *left {
                return None;
            }
            format!("data:{mime};base64,{}", crate::commands::base64(raw))
        };
        sketchcraft::safety::check_picture(&data).ok()?;
        *left = left.checked_sub(data.len())?;
        Some(data)
    }

    fn finish(&self, which: usize, m: &mut Material, left: &mut usize) {
        let said = &self.doc["materials"][which];
        // (the pictures lie on the material's own: without that one they aren't used)
        let own = m.texture.is_some();
        let mut maps = PbrMaps::default();
        let finish = &said["pbrMetallicRoughness"]["metallicRoughnessTexture"];
        if !finish.is_null() {
            match self.picture(finish, left).filter(|_| own) {
                Some(p) => (maps.roughness, maps.metalness) = (Some(p.clone()), Some(p)),
                // the numbers mean nothing without it: better to go by the material's name
                None => (m.roughness, m.metalness) = (None, None),
            }
        }
        if own && !said["normalTexture"].is_null() {
            maps.normal = self.picture(&said["normalTexture"], left);
            maps.normal_strength = said["normalTexture"]["scale"].as_f64().unwrap_or(1.0).clamp(0.0, MAX_NORMAL_STRENGTH.into()) as f32;
        }
        if maps.roughness.is_some() || maps.normal.is_some() {
            m.maps = Some(maps);
        }
        let more = &said["extensions"];
        if more["KHR_materials_transmission"]["transmissionFactor"].as_f64().is_some_and(|t| t >= 0.5) {
            m.glass = Some(true);
        }
        // (with a picture of where it glows, most of it doesn't)
        if said["emissiveTexture"].is_null() {
            let glow: Vec<f32> = said["emissiveFactor"].as_array().into_iter().flatten().filter_map(|v| v.as_f64()).map(|v| v.clamp(0.0, 1.0) as f32).collect();
            let most = glow.iter().copied().fold(0.0, f32::max);
            if let (&[r, g, b], true) = (&glow[..], most > 0.0) {
                let strength = more["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64().unwrap_or(1.0);
                m.emission = Some((most * strength as f32).clamp(0.0, 100.0));
                m.color = [r, g, b].map(|v| srgb(v / most));
            }
        }
    }
}

pub(crate) fn srgb(x: f32) -> f32 {
    if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
}

/// Puts back what the engine left out. It names materials `gltf:<number>:<which in the file>:<name>`.
pub fn finish(model: &mut Model, bytes: &[u8]) {
    let Some(file) = File::read(bytes) else { return };
    let mut left = MOST;
    let mut done = std::collections::HashMap::new();
    for (key, m) in model.materials.iter_mut() {
        match key.split(':').nth(2).map(str::parse) {
            Some(Ok(which)) => file.finish(which, m, &mut left),
            // a surface with no material: by the letter of glTF it's metal, which nobody means
            _ => (m.roughness, m.metalness) = (None, None),
        }
        done.insert(key.clone(), m.clone());
    }
    for d in model.definitions.values_mut() {
        for (key, m) in Arc::make_mut(&mut d.model).materials.iter_mut() {
            if let Some(as_done) = done.get(key) {
                *m = as_done.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{open, read};
    use glam::DVec3;
    use serde_json::json;

    fn glb(doc: &Value, bin: &[u8]) -> Vec<u8> {
        let mut text = doc.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let mut bin = bin.to_vec();
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut out = b"glTF".to_vec();
        for n in [2, 12 + 8 + text.len() + 8 + bin.len(), text.len()] {
            out.extend((n as u32).to_le_bytes());
        }
        out.extend(b"JSON");
        out.extend(text);
        out.extend((bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(bin);
        out
    }

    /// Triangles side by side, one of each material and one of none.
    fn sample() -> (Value, Vec<u8>) {
        let mut bin: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut png = std::io::Cursor::new(vec![]);
        image::RgbImage::from_pixel(2, 2, image::Rgb([0, 128, 0])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        bin.extend(&png);
        let finish = json!({ "metallicRoughnessTexture": { "index": 0 } });
        let mut pictured = finish.clone();
        pictured["baseColorTexture"] = json!({ "index": 0 });
        let materials = json!([
            { "name": "Pictured", "pbrMetallicRoughness": pictured, "normalTexture": { "index": 0, "scale": 0.5 } },
            { "name": "Unlaid", "pbrMetallicRoughness": finish },
            { "name": "Pane", "extensions": { "KHR_materials_transmission": { "transmissionFactor": 1.0 } } },
            { "name": "Bulb", "emissiveFactor": [0.5, 0.0, 0.0], "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": 4.0 } } },
            { "name": "Steel", "pbrMetallicRoughness": { "metallicFactor": 1.0, "roughnessFactor": 0.4 } }
        ]);
        let mut parts: Vec<Value> = (0..5).map(|i| json!({ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "material": i })).collect();
        parts.push(json!({ "attributes": { "POSITION": 0 } }));
        let nodes: Vec<Value> = parts.iter().enumerate().map(|(i, _)| json!({ "mesh": i, "translation": [2 * i, 0, 0] })).collect();
        let doc = json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": (0..parts.len()).collect::<Vec<_>>() }],
            "nodes": nodes,
            "meshes": parts.iter().map(|p| json!({ "primitives": [p] })).collect::<Vec<_>>(),
            "materials": materials,
            "textures": [{ "source": 0 }],
            "images": [{ "mimeType": "image/png", "bufferView": 2 }],
            "buffers": [{ "byteLength": bin.len() }],
            "bufferViews": [{ "buffer": 0, "byteLength": 36 }, { "buffer": 0, "byteOffset": 36, "byteLength": 24 }, { "buffer": 0, "byteOffset": 60, "byteLength": png.len() }],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }, { "bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC2" }]
        });
        (doc, bin)
    }

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new() -> Folder {
            Folder(std::env::temp_dir().join(format!("rendercraft-gltf-{}", crate::safe::fresh())))
        }
        fn open(&self, name: &str, bytes: &[u8]) -> anyhow::Result<Model> {
            crate::safe::write(&self.0.join(name), bytes).unwrap();
            open(&self.0.join(name))
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_glb_keeps_its_finishes() {
        let (doc, bin) = sample();
        let s = read(&Folder::new().open("a.glb", &glb(&doc, &bin)).unwrap(), DVec3::ZERO);
        assert_eq!(s.surfaces.len(), 6);
        let find = |what: &str| s.materials.iter().find(|(k, _)| k.ends_with(what)).unwrap().1;
        let p = find(":Pictured");
        let maps = p.maps.as_ref().unwrap();
        assert!(p.texture.is_some() && maps.roughness.is_some() && maps.roughness == maps.metalness && maps.normal.is_some());
        assert_eq!(maps.normal_strength, 0.5);
        assert_eq!((find(":Unlaid").metalness, find(":Unlaid").maps.is_none()), (None, true));
        assert_eq!(find(":Pane").glass, Some(true));
        let bulb = find(":Bulb");
        assert!(bulb.emission == Some(2.0) && (bulb.color[0] - 1.0).abs() < 1e-5 && bulb.color[1..] == [0.0, 0.0], "{:?}", bulb.color);
        assert_eq!((find(":Steel").metalness, find(":Steel").roughness), (Some(1.0), Some(0.4)));
        assert_eq!(find(":default:Material").metalness, None);
        // what's metal in places isn't taken for metal
        assert_eq!([":Pictured", ":Pane", ":Bulb", ":Steel"].map(|w| kind(&s, w)), ["Paint", "Glass", "Glow", "Metal"]);
        // glTF's up is y: here it's z
        let top = s.surfaces.iter().flat_map(|f| &f.outer).fold(DVec3::ZERO, |a, p| a.max(*p));
        assert!((top - DVec3::new(11.0, 0.0, 1.0)).length() < 1e-6, "{top}");
    }

    fn kind(s: &crate::model::Scene, what: &str) -> String {
        let f = s.surfaces.iter().find(|f| f.material.as_ref().unwrap().ends_with(what)).unwrap();
        let name = f.material.as_deref().unwrap();
        format!("{:?}", crate::surfaces::kind_of(name, s.materials.get(name), f.color, &f.names))
    }

    #[test]
    fn a_broken_one_is_refused_or_does_without() {
        let (doc, bin) = sample();
        let at = Folder::new();
        let whole = glb(&doc, &bin);
        for cut in (0..whole.len()).step_by(97) {
            assert!(at.open("cut.glb", &whole[..cut]).is_err());
            // (on its own too, without the engine having looked first)
            finish(&mut Model::default(), &whole[..cut]);
        }
        // a finish that points nowhere: the model opens, by its materials' names
        for (what, to) in [("index", json!(99)), ("index", json!(-1)), ("texCoord", json!(1))] {
            let mut d = doc.clone();
            d["materials"][1]["pbrMetallicRoughness"]["metallicRoughnessTexture"][what] = to;
            assert!(at.open("odd.glb", &glb(&d, &bin)).is_ok());
        }
        // pictures and shapes in other files aren't fetched
        let mut d = doc;
        d["buffers"][0]["uri"] = "../secret.bin".into();
        assert!(format!("{:#}", at.open("a.gltf", d.to_string().as_bytes()).err().unwrap()).contains("GLB"));
    }

    #[test]
    fn the_room_opens_as_a_glb_and_a_dxf() {
        let room = open("scene/room.sketchcraft".as_ref()).unwrap();
        let size = |m: &Model| {
            let s = read(m, DVec3::ZERO);
            let all = || s.surfaces.iter().flat_map(|f| f.outer.iter().copied());
            all().fold(DVec3::MIN, DVec3::max) - all().fold(DVec3::MAX, DVec3::min)
        };
        let at = Folder::new();
        std::fs::create_dir_all(&at.0).unwrap();
        for name in ["room.glb", "ROOM.DXF"] {
            let to = at.0.join(name);
            let to = to.to_str().unwrap();
            if name.ends_with("glb") { sketchcraft::export::write_glb(&room, to) } else { sketchcraft::export2::write_dxf(&room, to) }.unwrap();
            let m = open(to.as_ref()).unwrap();
            assert!((size(&m) - size(&room)).abs().max_element() < 0.01, "{name}: {} and {}", size(&m), size(&room));
            if name.ends_with("glb") {
                assert!(read(&m, DVec3::ZERO).materials.values().any(|m| m.glass == Some(true)));
            }
        }
    }

    #[test]
    fn only_lines_or_another_kind_says_so() {
        let at = Folder::new();
        let lines = "0\nSECTION\n2\nENTITIES\n0\nLINE\n8\n0\n10\n0\n20\n0\n30\n0\n11\n1000\n21\n0\n31\n0\n0\nENDSEC\n0\nEOF\n";
        assert!(format!("{:#}", at.open("plan.dxf", lines.as_bytes()).err().unwrap()).contains("only lines"));
        assert!(format!("{:#}", at.open("a.ls8", b"x").err().unwrap()).contains(".glb"));
    }
}
