//! Render passes: what a picture is made of, saved beside it for another program to finish it in. An OpenEXR of the light
//! before the film curve (high range, linear), with how far, which way and what each pixel is; and plain pictures of the
//! depth, the normals and the materials and things, for programs that don't read EXR.

use crate::props::Props;
use crate::trace::placed::{Copy, Placed, Shape};
use crate::trace::{Camera, Scene, Sums, GROUND};
use anyhow::Result;
use glam::Vec3;
use image::{ImageBuffer, Luma, Rgb, RgbImage};
use std::path::{Path, PathBuf};

/// What the passes of a picture called `to` are called: beside it, named after it.
pub fn names(to: &Path) -> Vec<PathBuf> {
    let stem = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    ["passes.exr", "depth.png", "normal.png", "material id.png", "object id.png"].iter().map(|end| to.with_file_name(format!("{stem} {end}"))).collect()
}

/// `exposure`: what the light was multiplied by for the picture (white balance and brightness, before the film curve).
/// `clear`: the sky was left out (a backdrop), so what's in front of it has its alpha; else the sky is part of the picture.
#[allow(clippy::too_many_arguments)]
pub fn save(sums: &Sums, scene: &Scene, props: &Props, camera: &Camera, exposure: Vec3, clear: bool, to: &Path, replace: bool) -> Result<()> {
    let (w, h) = (sums.width as usize, sums.height as usize);
    let n = (sums.samples.max(1)) as f32;
    let light: Vec<Vec3> = sums.clean().into_iter().map(|l| l * exposure).collect();
    let albedo = sums.colours();
    let normal: Vec<Vec3> = sums.normal.iter().map(|v| v.normalize_or_zero()).collect();
    let sky = sums.open_sky();
    let far: Vec<f32> = sums.far.iter().zip(&sky).map(|(f, s)| if *s > 0.5 { f32::INFINITY } else { f / n }).collect();
    let alpha: Vec<f32> = sky.iter().map(|s| if clear { 1.0 - s } else { 1.0 }).collect();
    let (material, object) = ids(scene, props, camera, w, h);

    let names = names(to);
    // (said before any is written, so there's not half a set)
    if let Some(there) = names.iter().find(|p| !replace && p.exists()) {
        anyhow::bail!("{} is there already", there.display());
    }
    let mut channels: Vec<(&str, Vec<f32>)> = vec![
        ("R", light.iter().map(|c| c.x).collect()),
        ("G", light.iter().map(|c| c.y).collect()),
        ("B", light.iter().map(|c| c.z).collect()),
        ("A", alpha),
        ("Z", far.clone()),
        ("N.X", normal.iter().map(|v| v.x).collect()),
        ("N.Y", normal.iter().map(|v| v.y).collect()),
        ("N.Z", normal.iter().map(|v| v.z).collect()),
        ("albedo.R", albedo.iter().map(|c| c.x).collect()),
        ("albedo.G", albedo.iter().map(|c| c.y).collect()),
        ("albedo.B", albedo.iter().map(|c| c.z).collect()),
        ("material", material.iter().map(|m| m.map_or(-1.0, |m| m as f32)).collect()),
        ("object", object.iter().map(|m| m.map_or(-1.0, |m| m as f32)).collect()),
    ];
    crate::safe::bytes(&names[0], &exr(w, h, &mut channels), replace)?;
    crate::safe::any_picture(&depth_picture(&far, w, h).into(), &names[1], replace)?;
    let normals = RgbImage::from_fn(w as u32, h as u32, |x, y| {
        let v = normal[y as usize * w + x as usize];
        Rgb(if v == Vec3::ZERO { [0; 3] } else { (v * 0.5 + 0.5).to_array().map(|c| (c * 255.0 + 0.5) as u8) })
    });
    crate::safe::picture_at(&normals, &names[2], replace, None)?;
    crate::safe::picture_at(&id_picture(&material, w, h), &names[3], replace, None)?;
    crate::safe::picture_at(&id_picture(&object, w, h), &names[4], replace, None)?;
    Ok(())
}

/// Which material and which thing is seen in the middle of each pixel (None: the sky). Worked out here, from the same
/// triangles the card has, along the camera's own rays. What's placed is numbered on from the model's own: each thing (and each
/// lawn) is one, and the materials of each kind of thing are its own.
fn ids(scene: &Scene, props: &Props, camera: &Camera, w: usize, h: usize) -> (Vec<Option<u32>>, Vec<Option<u32>>) {
    let frame = camera.frame(w as f32 / h as f32);
    let (of, copies): (Vec<u32>, Vec<Copy>) = props.each(scene).into_iter().unzip();
    let placed = Placed::new(&copies);
    let things = scene.things.iter().filter(|t| **t != GROUND).max().map_or(0, |t| t + 1);
    let mut kinds: Vec<(*const Shape, u32)> = vec![];
    let mut mats = scene.mats.len() as u32;
    let first: Vec<u32> = copies.iter().map(|c| {
        let p = std::sync::Arc::as_ptr(&c.shape);
        if let Some(k) = kinds.iter().find(|k| k.0 == p) {
            return k.1;
        }
        kinds.push((p, mats));
        mats += c.shape.mats.len() as u32;
        mats - c.shape.mats.len() as u32
    }).collect();
    let mut rows: Vec<(Vec<Option<u32>>, Vec<Option<u32>>)> = vec![Default::default(); h];
    crate::denoise::each(rows.iter_mut().collect(), |y, row| {
        for x in 0..w {
            let (o, d) = frame.ray((x as f32 + 0.5) / w as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / h as f32 * 2.0);
            let hit = scene.hit_kept(o, d, camera.cut);
            if let Some((_, c, i)) = placed.hit(o, d, hit.map_or(f32::MAX, |h| h.0), camera.cut) {
                row.0.push(Some(first[c] + copies[c].shape.bvh.tris[i].mat));
                row.1.push(Some(things + of[c]));
                continue;
            }
            let hit = hit.map(|(_, i)| &scene.bvh.tris[i]);
            row.0.push(hit.map(|t| t.mat));
            row.1.push(hit.map(|t| scene.things[t.id as usize]));
        }
    });
    let (m, o): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
    (m.concat(), o.concat())
}

/// Near is light and far is dark, from the nearest thing to the furthest (the sky is black), in 16 bits so it doesn't band.
fn depth_picture(far: &[f32], w: usize, h: usize) -> ImageBuffer<Luma<u16>, Vec<u16>> {
    // in steps of how many times further (so a room and the view out of its window both have room), from the nearest to
    // nearly the furthest: a little far away seen through glass mustn't squash all the rest
    let mut seen: Vec<f32> = far.iter().copied().filter(|f| f.is_finite()).map(|f| f.max(0.01).ln()).collect();
    seen.sort_unstable_by(f32::total_cmp);
    let (near, deep) = if seen.is_empty() { (0.0, 1.0) } else { (seen[seen.len() / 100], seen[(seen.len() - 1) * 95 / 100]) };
    let span = (deep - near).max(1e-3);
    ImageBuffer::from_fn(w as u32, h as u32, |x, y| {
        let f = far[y as usize * w + x as usize];
        Luma([if f.is_finite() { ((1.0 - ((f.max(0.01).ln() - near) / span).clamp(0.0, 1.0)) * 65535.0) as u16 } else { 0 }])
    })
}

/// Each one its own flat colour, the same every time; black where there's none.
fn id_picture(ids: &[Option<u32>], w: usize, h: usize) -> RgbImage {
    RgbImage::from_fn(w as u32, h as u32, |x, y| Rgb(ids[y as usize * w + x as usize].map_or([0; 3], colour_of)))
}

fn colour_of(id: u32) -> [u8; 3] {
    // spread round the colour wheel by the golden angle, bright enough not to be taken for the black of none
    let hue = (id as f32 * 0.618_034).fract() * 6.0;
    let (i, f) = (hue.floor() as u32, hue.fract());
    let (hi, lo, mid_up, mid_down) = (1.0, 0.25, 0.25 + 0.75 * f, 1.0 - 0.75 * f);
    let [r, g, b] = match i % 6 {
        0 => [hi, mid_up, lo],
        1 => [mid_down, hi, lo],
        2 => [lo, hi, mid_up],
        3 => [lo, mid_down, hi],
        4 => [mid_up, lo, hi],
        _ => [hi, lo, mid_down],
    };
    let shade = [1.0, 0.8, 0.62][(id / 7 % 3) as usize];
    [r, g, b].map(|c: f32| (c * shade * 255.0) as u8)
}

/// An OpenEXR file: one part, scanlines, not compressed, every channel 32-bit float. Plain enough to write by hand, and
/// read by every program that reads EXR.
fn exr(w: usize, h: usize, channels: &mut [(&str, Vec<f32>)]) -> Vec<u8> {
    // (a reader expects the channels in the order of their names)
    channels.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut out = vec![0x76, 0x2f, 0x31, 0x01, 2, 0, 0, 0];
    let mut attribute = |name: &str, kind: &str, value: &[u8]| {
        out.extend(name.bytes().chain([0]).chain(kind.bytes()).chain([0]));
        out.extend((value.len() as i32).to_le_bytes());
        out.extend(value);
    };
    let mut list = vec![];
    for (name, _) in channels.iter() {
        list.extend(name.bytes().chain([0]));
        // FLOAT, not linear-perceptual, sampled every pixel
        list.extend(2i32.to_le_bytes().into_iter().chain([0; 4]).chain(1i32.to_le_bytes()).chain(1i32.to_le_bytes()));
    }
    list.push(0);
    let window: Vec<u8> = [0i32, 0, w as i32 - 1, h as i32 - 1].iter().flat_map(|v| v.to_le_bytes()).collect();
    attribute("channels", "chlist", &list);
    attribute("compression", "compression", &[0]);
    attribute("dataWindow", "box2i", &window);
    attribute("displayWindow", "box2i", &window);
    attribute("lineOrder", "lineOrder", &[0]);
    attribute("pixelAspectRatio", "float", &1f32.to_le_bytes());
    attribute("screenWindowCenter", "v2f", &[0u8; 8]);
    attribute("screenWindowWidth", "float", &1f32.to_le_bytes());
    out.push(0);
    let line = channels.len() * w * 4;
    let first = out.len() + h * 8;
    for y in 0..h {
        out.extend(((first + y * (line + 8)) as u64).to_le_bytes());
    }
    for y in 0..h {
        out.extend((y as i32).to_le_bytes());
        out.extend((line as i32).to_le_bytes());
        for (_, values) in channels.iter() {
            out.extend(values[y * w..(y + 1) * w].iter().flat_map(|v| v.to_le_bytes()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exr_is_laid_out_as_the_format_says() {
        let (w, h) = (3, 2);
        let mut ch = vec![("Z", vec![5.0; 6]), ("A", vec![1.0; 6]), ("R", (0..6).map(|i| i as f32).collect())];
        let b = exr(w, h, &mut ch);
        assert_eq!(&b[..4], &[0x76, 0x2f, 0x31, 0x01]);
        // the channels in name order, each a float
        let at = b.windows(9).position(|s| s == b"channels\0").unwrap();
        let list = &b[at + 9 + 7 + 4..];
        assert!(list.starts_with(b"A\0\x02\0\0\0") && list[18..].starts_with(b"R\0") && list[36..].starts_with(b"Z\0"));
        // the offset table points at each line, which says which line it is and holds every channel of it
        let table_at = b.len() - h * (8 + 3 * w * 4) - h * 8;
        let second = u64::from_le_bytes(b[table_at + 8..table_at + 16].try_into().unwrap()) as usize;
        assert_eq!(i32::from_le_bytes(b[second..second + 4].try_into().unwrap()), 1);
        assert_eq!(i32::from_le_bytes(b[second + 4..second + 8].try_into().unwrap()) as usize, 3 * w * 4);
        // line 1's R values (the second channel) are 3, 4, 5
        let r = second + 8 + w * 4;
        assert_eq!(f32::from_le_bytes(b[r..r + 4].try_into().unwrap()), 3.0);
        assert_eq!(b.len(), table_at + h * 8 + h * (8 + 3 * w * 4));
    }

    #[test]
    fn what_is_placed_has_ids_of_its_own() {
        let s = crate::build::scene(&crate::model::read(&crate::model::open(Path::new("scene/room.sketchcraft")).unwrap(), glam::DVec3::ZERO));
        let (lo, hi) = s.extent();
        // from above, beside the room: the ground, and two of a kind on it
        let at = Vec3::new(lo.x - 6.0, lo.y - 6.0, lo.z);
        let camera = Camera { eye: at + Vec3::new(0.0, -0.1, hi.z + 8.0), target: at, fov: 40.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let two = Props { set: [-1.5, 1.5].map(|x| crate::props::Prop::new("sofa", at + Vec3::X * x)).into(), ..Default::default() };
        let (m, o) = ids(&s, &two, &camera, 64, 64);
        let (bare_m, bare_o) = ids(&s, &Props::default(), &camera, 64, 64);
        let only = |a: &[Option<u32>], b: &[Option<u32>]| a.iter().filter(|x| !b.contains(x)).flatten().copied().collect::<std::collections::BTreeSet<u32>>();
        assert_eq!(only(&o, &bare_o).len(), 2, "each is a thing of its own");
        assert!(only(&m, &bare_m).iter().all(|m| *m >= s.mats.len() as u32) && !only(&m, &bare_m).is_empty());
        // both are made of the same things
        let of = |thing: u32| o.iter().zip(&m).filter(|x| *x.0 == Some(thing)).map(|x| x.1.unwrap()).collect::<std::collections::BTreeSet<u32>>();
        let things: Vec<u32> = only(&o, &bare_o).into_iter().collect();
        assert!(!of(things[0]).is_disjoint(&of(things[1])));
        // what isn't covered is as it was
        assert!(o.iter().zip(&bare_o).all(|(a, b)| a == b || things.contains(&a.unwrap())));
    }

    #[test]
    fn ids_have_colours_of_their_own_and_none_is_black() {
        let all: std::collections::HashSet<[u8; 3]> = (0..40).map(colour_of).collect();
        assert_eq!(all.len(), 40);
        assert!((0..40).map(colour_of).all(|c| c.iter().any(|v| *v > 50)));
        assert_eq!(id_picture(&[None, Some(3)], 2, 1).get_pixel(0, 0).0, [0; 3]);
    }

    #[test]
    fn depth_is_light_near_and_dark_far() {
        let mut far: Vec<f32> = (1..=60).map(|i| i as f32 * 0.1).collect();
        far.push(f32::INFINITY);
        let p = depth_picture(&far, far.len(), 1);
        let v: Vec<u16> = (0..far.len() as u32).map(|x| p.get_pixel(x, 0).0[0]).collect();
        assert!(v[0] > v[10] && v[10] > v[30] && v[30] > v[50] && v[60] == 0, "{v:?}");
    }

    #[test]
    fn the_passes_are_named_after_the_picture() {
        let n = names(Path::new("/a/Kitchen.png"));
        assert_eq!(n[0], Path::new("/a/Kitchen passes.exr"));
        assert_eq!(n[1], Path::new("/a/Kitchen depth.png"));
    }
}
