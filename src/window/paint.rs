//! Paints the window's pages into pictures, to look at (tests only): no window is opened, and nothing but this is needed.

use super::*;
use egui::epaint::{ImageData, Primitive};
use egui::{Color32, TextureId};
use std::collections::HashMap;

/// Shows something for some frames, and gives the last one as it would be on a screen, `scale` pixels to a point.
pub fn painted(ctx: &egui::Context, size: egui::Vec2, scale: f32, mut what: impl FnMut(&mut egui::Ui)) -> image::RgbImage {
    let mut textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)> = HashMap::new();
    ctx.set_pixels_per_point(scale);
    let mut last = None;
    for t in 0..6 {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), time: Some(f64::from(t)), ..Default::default() };
        let mut out = ctx.run_ui(input, &mut what);
        for (id, d) in out.textures_delta.set.iter() {
            for d in d {
                let ImageData::Color(new) = &d.image;
                match d.pos {
                    None => _ = textures.insert(*id, (new.size(), new.pixels().to_vec())),
                    Some([x, y]) => {
                        let (size, to) = textures.get_mut(id).unwrap();
                        let wide = new.size()[0];
                        for (i, c) in new.pixels().iter().enumerate() {
                            to[(y + i / wide) * size[0] + x + i % wide] = *c;
                        }
                    }
                }
            }
        }
        out.textures_delta.clear();
        last = Some(ctx.tessellate(out.shapes, out.pixels_per_point));
    }
    let (w, h) = ((size.x * scale) as u32, (size.y * scale) as u32);
    let mut to = vec![[0.0f32; 3]; (w * h) as usize];
    for p in last.unwrap() {
        let Primitive::Mesh(m) = &p.primitive else { continue };
        let Some(([tw, th], texture)) = textures.get(&m.texture_id) else { continue };
        let clip = p.clip_rect;
        for t in m.indices.chunks(3) {
            let v = [0, 1, 2].map(|k| m.vertices[t[k] as usize]);
            let q = v.map(|v| v.pos.to_vec2() * scale);
            let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
            let whole = cross(q[1] - q[0], q[2] - q[0]);
            if whole == 0.0 {
                continue;
            }
            let (lo, hi) = (q[0].min(q[1]).min(q[2]).max(clip.min.to_vec2() * scale), q[0].max(q[1]).max(q[2]).min(clip.max.to_vec2() * scale));
            for y in lo.y.max(0.0) as u32..(hi.y.ceil().max(0.0) as u32).min(h) {
                for x in lo.x.max(0.0) as u32..(hi.x.ceil().max(0.0) as u32).min(w) {
                    let at = egui::vec2(x as f32 + 0.5, y as f32 + 0.5);
                    let (b, c) = (cross(at - q[0], q[2] - q[0]) / whole, cross(q[1] - q[0], at - q[0]) / whole);
                    let part = [1.0 - b - c, b, c];
                    if part.iter().any(|p| *p < 0.0) {
                        continue;
                    }
                    let uv = (0..3).fold(egui::Vec2::ZERO, |s, k| s + v[k].uv.to_vec2() * part[k]);
                    let texel = texture[((uv.y * *th as f32) as usize).min(th - 1) * tw + ((uv.x * *tw as f32) as usize).min(tw - 1)];
                    let mix = |f: fn(Color32) -> u8| (0..3).map(|k| f32::from(f(v[k].color)) * part[k]).sum::<f32>() / 255.0 * f32::from(f(texel)) / 255.0;
                    let a = mix(|c| c.a());
                    let on = &mut to[(y * w + x) as usize];
                    for (o, c) in on.iter_mut().zip([mix(|c| c.r()), mix(|c| c.g()), mix(|c| c.b())]) {
                        *o = c + *o * (1.0 - a);
                    }
                }
            }
        }
    }
    image::RgbImage::from_fn(w, h, |x, y| image::Rgb(to[(y * w + x) as usize].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)))
}
