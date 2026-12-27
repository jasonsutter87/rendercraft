//! Things of a person's own in the library (#94): a model of any kind RenderCraft opens, kept here to be placed like the rest.
//!
//! What's kept is the model as this program read it, all in one file (an `.obj` has its pictures beside it, and those may be
//! gone tomorrow), under a name made from what's in it. A prop says which it is, which way up and in what unit, all in its
//! `kind`: `own/<what's in it>/<turned>/<unit>`. So one that's placed never changes when the library does, however many there
//! are of it the shape is there once, and a scene that's sent to someone can bring it along.

use crate::setup::{self, Sane};
use crate::shapes::{self, Shape};
use crate::{model, safe};
use anyhow::{ensure, Context, Result};
use glam::{Mat3, Vec3};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::f32::consts::{FRAC_PI_2, PI};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The most triangles in one: more than most scenes have in all.
const MOST_TRIANGLES: usize = 500_000;
/// The biggest file of one, as it's kept.
pub const MOST_FILE: u64 = 512 << 20;
const MOST_LISTED: usize = 500;
const LONGEST_NAME: usize = 60;
/// How big its picture is.
pub const PICTURE: u32 = 160;

/// What a file's numbers may be in, and how much of a metre that is. (Kept by its place in this list.)
pub const UNITS: [(&str, &str, f32); 7] = [("as-is", "As it is", 1.0), ("cm", "Centimeters", 0.01), ("mm", "Millimeters", 0.001), ("in", "Inches", 0.0254), ("ft", "Feet", 0.3048), ("x100", "100 times bigger", 100.0), ("x1000", "1000 times bigger", 1000.0)];
/// Which way is up in the file, and how that's stood up. (Kept by its place in this list.)
pub const UPS: [&str; 6] = ["z", "y", "-y", "-x", "x", "-z"];

fn stood(up: u8) -> Mat3 {
    match up {
        1 => Mat3::from_rotation_x(FRAC_PI_2),
        2 => Mat3::from_rotation_x(-FRAC_PI_2),
        3 => Mat3::from_rotation_y(FRAC_PI_2),
        4 => Mat3::from_rotation_y(-FRAC_PI_2),
        5 => Mat3::from_rotation_x(PI),
        _ => Mat3::IDENTITY,
    }
}

/// Which one, as it's said in a prop.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Which {
    /// 32 letters and numbers, made from what's in it
    pub hash: String,
    pub up: u8,
    pub unit: u8,
}

pub fn is_hash(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl Which {
    pub fn kind(&self) -> String {
        format!("own/{}/{}/{}", self.hash, self.up, self.unit)
    }

    /// From a prop's kind, if it's one of these. (Kinds come from files: only what `kind` could have said is taken.)
    pub fn of(kind: &str) -> Option<Which> {
        let mut parts = kind.strip_prefix("own/")?.split('/');
        let w = Which { hash: parts.next()?.into(), up: parts.next()?.parse().ok()?, unit: parts.next()?.parse().ok()? };
        (is_hash(&w.hash) && usize::from(w.up) < UPS.len() && usize::from(w.unit) < UNITS.len() && w.kind() == kind).then_some(w)
    }

    pub fn scale(&self) -> f32 {
        UNITS[usize::from(self.unit)].2
    }
}

/// One that's listed.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub kind: String,
    pub name: String,
    /// in the library; otherwise it only has a name, because it came with a scene, or was taken out
    pub shown: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct List(Vec<Entry>);

impl Sane for List {
    fn sane(&self) -> bool {
        self.0.len() <= MOST_LISTED * 2 && self.0.iter().all(|e| Which::of(&e.kind).is_some() && !e.name.trim().is_empty() && e.name.chars().count() <= LONGEST_NAME)
    }
}

fn folder() -> Result<PathBuf> {
    Ok(setup::own_place().context("there's nowhere on this computer to keep it")?.join("props"))
}

/// Where the file of one is, if it's here.
pub fn file(hash: &str) -> Option<PathBuf> {
    folder().ok().filter(|_| is_hash(hash)).map(|f| f.join(format!("{hash}.sketchcraft")))
}

static LISTED: Mutex<Option<Vec<Entry>>> = Mutex::new(None);

fn with<T>(work: impl FnOnce(&mut Vec<Entry>) -> T) -> T {
    let mut all = LISTED.lock().unwrap_or_else(|e| e.into_inner());
    work(all.get_or_insert_with(|| folder().ok().and_then(|f| setup::read::<List>(&f.join("list.json"))).unwrap_or_default().0))
}

fn keep(all: &[Entry]) -> Result<()> {
    setup::write(&folder()?.join("list.json"), &List(all.to_vec()))
}

/// All that are in the library, by name.
pub fn list() -> Vec<Entry> {
    let mut all: Vec<Entry> = with(|l| l.iter().filter(|e| e.shown).cloned().collect());
    all.sort_by_key(|e| e.name.to_lowercase());
    all
}

/// What one is called, if it's one of these.
pub fn name(kind: &str) -> Option<String> {
    Which::of(kind)?;
    Some(with(|l| l.iter().find(|e| e.kind == kind).map(|e| e.name.clone())).unwrap_or_else(|| "Your own model".into()))
}

fn tidy(name: &str) -> String {
    let n: String = name.trim().chars().filter(|c| !c.is_control()).take(LONGEST_NAME).collect();
    if n.trim().is_empty() { "Your own model".into() } else { n.trim().into() }
}

/// Puts one in the library, or gives it another name.
pub fn add(kind: &str, called: &str) -> Result<()> {
    ensure!(Which::of(kind).is_some(), "that isn't a model of your own");
    with(|l| {
        let name = tidy(called);
        if let Some(e) = l.iter_mut().find(|e| e.kind == kind) {
            (e.name, e.shown) = (name, true);
        } else {
            ensure!(l.iter().filter(|e| e.shown).count() < MOST_LISTED, "there are {MOST_LISTED} models of your own already: remove one first");
            l.push(Entry { kind: kind.into(), name, shown: true });
        }
        keep(l)
    })
}

/// Takes one out of the library. Its file stays, for the scenes that have it.
pub fn remove(kind: &str) -> Result<()> {
    with(|l| {
        l.iter_mut().filter(|e| e.kind == kind).for_each(|e| e.shown = false);
        keep(l)
    })
}

/// Remembers what one that came with a scene is called.
pub fn named(kind: &str, called: &str) {
    if Which::of(kind).is_none() {
        return;
    }
    with(|l| {
        if l.iter().any(|e| e.kind == kind) {
            return;
        }
        // (the oldest of those that only have a name make room)
        if l.iter().filter(|e| !e.shown).count() >= MOST_LISTED {
            if let Some(i) = l.iter().position(|e| !e.shown) {
                l.remove(i);
            }
        }
        l.push(Entry { kind: kind.into(), name: tidy(called), shown: false });
        let _ = keep(l);
    });
}

fn hash(of: &[u8]) -> String {
    Sha256::digest(of).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Reads a model and keeps it here. What it says is how it's known.
pub fn bring(from: &Path) -> Result<String> {
    let m = model::in_time(|| model::open(from))?;
    let n = m.expanded_triangles().unwrap_or(usize::MAX);
    ensure!(n > 0, "there are no surfaces in it");
    ensure!(n <= MOST_TRIANGLES, "it has {n} triangles, and something to place can have {MOST_TRIANGLES} at most: make it lighter in the program it was made in");
    let bytes = serde_json::to_vec(&m)?;
    ensure!(bytes.len() as u64 <= MOST_FILE, "it's too big to keep in the library");
    let hash = hash(&bytes);
    let to = file(&hash).context("there's nowhere on this computer to keep it")?;
    // (what's there by that name is the same)
    if !to.is_file() {
        safe::write(&to, &bytes)?;
    }
    Ok(hash)
}

/// Takes in one that a scene brought, if it's what it says it is.
pub fn install(from: &Path, called: &str) -> Result<()> {
    safe::readable(from, MOST_FILE)?;
    let bytes = std::fs::read(from)?;
    ensure!(hash(&bytes) == called, "a model this scene brings isn't the one it says it is");
    let to = file(called).context("there's nowhere on this computer to keep it")?;
    if !to.is_file() {
        safe::write(&to, &bytes)?;
    }
    Ok(())
}

/// Ones that couldn't be made: they aren't tried again for every picture.
static BROKEN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The shape of one, made now: that can take a few seconds.
pub fn make(kind: &str) -> Option<Shape> {
    let w = Which::of(kind)?;
    let at = file(&w.hash).filter(|p| p.is_file())?;
    if BROKEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().contains(kind) {
        return None;
    }
    let made = shape(&at, &w);
    if let Err(e) = &made {
        eprintln!("{} can't be drawn: {e:#}", name(kind).unwrap_or_default());
        let mut all = BROKEN.lock().unwrap_or_else(|e| e.into_inner());
        let all = all.get_or_insert_default();
        if all.len() < MOST_LISTED {
            all.insert(kind.into());
        }
    }
    made.ok()
}

fn shape(at: &Path, w: &Which) -> Result<Shape> {
    let m = model::in_time(|| model::open(at))?;
    ensure!(m.expanded_triangles().is_ok_and(|n| n <= MOST_TRIANGLES), "it's too heavy");
    model::in_time(|| shapes::of_model(&m, stood(w.up), w.scale()).context("there are no surfaces in it"))
}

/// How big one is, and a picture of it.
pub fn look(hash: &str, up: u8) -> Result<(Vec3, RgbImage)> {
    let w = Which { hash: hash.into(), up, unit: 0 };
    let s = shape(&file(hash).context("it isn't here any more")?, &w)?;
    let s = crate::props::ready(s);
    let (lo, hi) = s.extent();
    ensure!(lo.is_finite() && (hi - lo).max_element() > 0.0, "there are no surfaces in it");
    Ok((hi - lo, picture(&s)))
}

/// The unit a thing of this size was most likely drawn in: one that makes it as big as things are.
pub fn guess(size: Vec3) -> u8 {
    let usual = 0.1..=40.0;
    let big = |i: &u8| usual.contains(&(size.max_element() * UNITS[usize::from(*i)].2));
    [0, 1, 2, 5, 6].into_iter().find(big).unwrap_or(0)
}

/// Seen from the front, a little to the right and from above, lit from over the left shoulder. (On the processor: it's small,
/// and the graphics card is busy with the picture.)
fn picture(s: &crate::trace::placed::Shape) -> RgbImage {
    const PAPER: Vec3 = Vec3::new(0.86, 0.85, 0.83);
    let (lo, hi) = s.extent();
    let (middle, radius) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
    let toward = Vec3::new(0.55, -1.0, 0.5).normalize();
    let right = Vec3::Z.cross(toward).normalize();
    let up = toward.cross(right);
    let sun = (toward * 0.6 + Vec3::Z * 0.8 - right * 0.7).normalize();
    // (as near as it can be and still be all there, whatever its shape)
    let corners = (0..8).map(|i| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }) - middle);
    let half = corners.map(|c| c.dot(right).abs().max(c.dot(up).abs())).fold(1e-6, f32::max) * 1.08;
    let shade = |x: f32, y: f32| {
        let from = middle + right * (x * half) + up * (y * half) + toward * radius * 2.0;
        let Some((t, i)) = s.bvh.hit(from, -toward) else { return PAPER };
        let tri = &s.bvh.tris[i];
        let (c, m) = (&s.corners[tri.id as usize], &s.mats[tri.mat as usize]);
        // where on the triangle, for its picture and its roundness
        let p = from - toward * t - tri.a;
        let (d00, d01, d11, d20, d21) = (tri.e1.dot(tri.e1), tri.e1.dot(tri.e2), tri.e2.dot(tri.e2), p.dot(tri.e1), p.dot(tri.e2));
        let by = d00 * d11 - d01 * d01;
        let (v, w) = if by.abs() > 1e-20 { ((d11 * d20 - d01 * d21) / by, (d00 * d21 - d01 * d20) / by) } else { (0.0, 0.0) };
        let n = (c.normals[0] * (1.0 - v - w) + c.normals[1] * v + c.normals[2] * w).normalize_or(toward);
        let n = if n.dot(toward) < 0.0 { -n } else { n };
        let mut color = m.color;
        if let Some(pic) = m.picture.and_then(|i| s.pictures.get(i as usize)).filter(|p| !p.px.is_empty()) {
            let uv = c.uv[0] * (1.0 - v - w) + c.uv[1] * v + c.uv[2] * w;
            let at = |f: f32, n: u32| ((f.rem_euclid(1.0) * n as f32) as u32).min(n - 1);
            color *= pic.px[(at(uv.y, pic.h) * pic.w + at(uv.x, pic.w)) as usize];
        }
        color * (0.35 + 0.85 * n.dot(sun).max(0.0))
    };
    let screen = |c: f32| (if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.min(1.0).powf(1.0 / 2.4) - 0.055 }) * 255.0;
    RgbImage::from_fn(PICTURE, PICTURE, |x, y| {
        let at = |i: u32, off: f32| ((i as f32 + off) / PICTURE as f32) * 2.0 - 1.0;
        let all: Vec3 = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].iter().map(|(a, b)| shade(at(x, *a), -at(y, *b))).sum::<Vec3>() * 0.25;
        image::Rgb(all.to_array().map(|c| screen(c.max(0.0)) as u8))
    })
}

fn picture_at(kind: &str) -> Option<PathBuf> {
    let w = Which::of(kind)?;
    Some(folder().ok()?.join(format!("{}-{}.png", w.hash, w.up)))
}

pub fn keep_picture(kind: &str, p: &RgbImage) -> Result<()> {
    safe::picture_at(p, &picture_at(kind).context("that isn't a model of your own")?, true, None)
}

/// The picture of one, for the library.
pub fn read_picture(kind: &str) -> Option<RgbImage> {
    let at = picture_at(kind)?;
    safe::readable(&at, 1 << 20).ok()?;
    let p = image::open(at).ok()?.to_rgb8();
    (p.dimensions() == (PICTURE, PICTURE)).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{Prop, Props};
    use std::sync::Arc;

    /// A box in an .obj: 4 long, 2 wide and 1 high, in its own numbers, with y up as those often have.
    pub fn a_box() -> PathBuf {
        let at = std::env::temp_dir().join(format!("rendercraft-own-{}.obj", safe::fresh()));
        let mut text = String::new();
        for (x, y, z) in [(0, 0, 0), (4, 0, 0), (4, 0, 2), (0, 0, 2), (0, 1, 0), (4, 1, 0), (4, 1, 2), (0, 1, 2)] {
            text += &format!("v {}00 {}00 {}00\n", x, y, z);
        }
        text += "f 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 4 8 5 1\n";
        std::fs::write(&at, text).unwrap();
        at
    }

    #[test]
    fn a_model_of_ones_own_is_kept_stood_up_and_sized() {
        let at = a_box();
        let hash = bring(&at).unwrap();
        assert_eq!(bring(&at).unwrap(), hash, "the same again is the same one");
        std::fs::remove_file(&at).unwrap();
        // (which way it lies after it's read is the reader's business: one of the ways of standing it has it 1 high)
        let looks: Vec<(Vec3, RgbImage)> = (0..UPS.len() as u8).map(|u| look(&hash, u).unwrap()).collect();
        let flat = looks.iter().position(|l| l.0.z <= l.0.x && l.0.z <= l.0.y).unwrap();
        let size = looks[flat].0;
        let unit = guess(size);
        assert!((0.1..=40.0).contains(&(size.max_element() * UNITS[usize::from(unit)].2)), "{size} {unit}");
        assert!((size.max_element() / size.z - 4.0).abs() < 0.01);
        let kind = Which { hash: hash.clone(), up: flat as u8, unit }.kind();
        // it stands on the ground, and there's one of it however many are placed
        let p = Props { set: vec![Prop::new(&kind, Vec3::ZERO), Prop::new(&kind, Vec3::X * 20.0)], ..Default::default() };
        let c = crate::props::shape(&kind).unwrap();
        assert!(c.extent().0.z.abs() < 1e-4 && Arc::ptr_eq(&c, &crate::props::shape(&kind).unwrap()));
        assert!(p.sane() && p.hit(Vec3::new(0.0, 0.0, 90.0), -Vec3::Z).is_some());
        // it's seen in its picture
        let (paper, middle) = (*looks[flat].1.get_pixel(0, 0), *looks[flat].1.get_pixel(PICTURE / 2, PICTURE / 2));
        assert_ne!(paper, middle);
        keep_picture(&kind, &looks[flat].1).unwrap();
        assert_eq!(read_picture(&kind).unwrap(), looks[flat].1);
        // the library
        add(&kind, "  My box ").unwrap();
        assert!(list().iter().any(|e| e.kind == kind) && name(&kind).unwrap() == "My box");
        named(&kind, "Another name");
        remove(&kind).unwrap();
        assert!(!list().iter().any(|e| e.kind == kind) && name(&kind).unwrap() == "My box" && crate::props::shape(&kind).is_some());
        assert!(install(&file(&hash).unwrap(), &hash).is_ok() && install(&file(&hash).unwrap(), &"0".repeat(32)).is_err());
    }

    #[test]
    fn only_a_kind_that_could_have_been_said_is_one() {
        let h = "0123456789abcdef0123456789abcdef";
        assert!(Which::of(&format!("own/{h}/1/2")).is_some_and(|w| w.scale() == 0.001));
        for k in ["sofa", "own/", "own/../../../etc/passwd/0/0", "own/../0/0", &format!("own/{h}/6/0"), &format!("own/{h}/0/7"), &format!("own/{h}/0"), &format!("own/{h}/0/0/0"), &format!("own/{h}/+1/0"), &format!("own/{h}/01/0"), &format!("own/{}/0/0", h.to_uppercase())] {
            assert!(Which::of(k).is_none() && name(k).is_none() && make(k).is_none(), "{k}");
        }
        assert!(make(&format!("own/{h}/0/0")).is_none(), "one that isn't here");
    }

    #[test]
    fn what_is_drawn_in_another_unit_is_guessed() {
        assert_eq!([4.2, 420.0, 4200.0, 0.0042].map(|m| UNITS[usize::from(guess(Vec3::new(1.0, m, m * 0.3).min(Vec3::splat(m))))].0), ["as-is", "cm", "mm", "x100"]);
    }
}
