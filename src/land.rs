//! Hills and mountains round a model (#87): which shape, where, how wide and how high. A shape is made when it's first
//! wanted, and made anew when it's changed. What's put on one stands on it.

use crate::props::{ready, rough_of};
use crate::safe;
use crate::setup::usual;
use crate::shapes::{self, Heights};
use crate::trace::placed::{self, Copy, Shape};
use crate::trace::{Scene, GROUND};
use anyhow::{ensure, Context, Result};
use glam::{Affine3A, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub const MOST_LANDS: usize = 16;
/// Metres.
pub const WIDTHS: RangeInclusive<f32> = 5.0..=5000.0;
pub const HEIGHTS: RangeInclusive<f32> = 0.2..=2000.0;
/// The biggest file read as a height map, and the most pixels it can have each way.
const MOST_FILE: u64 = 64 << 20;
const WIDEST: u32 = 8192;
/// How many heights are kept of one, each way.
const KEPT: u32 = 512;
/// How far it goes into the ground, so that its edge doesn't flicker with it.
const SUNK: f32 = 0.02;

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Form {
    Hill,
    Ridge,
    Mountain,
    Volcano,
    Crater,
    /// a greyscale picture: black is low, white is high
    Map(PathBuf),
}

impl Form {
    pub const MADE: [Form; 5] = [Form::Hill, Form::Ridge, Form::Mountain, Form::Volcano, Form::Crater];

    pub fn name(&self) -> String {
        match self {
            Form::Hill => "Hill".into(),
            Form::Ridge => "Ridge".into(),
            Form::Mountain => "Mountain".into(),
            Form::Volcano => "Volcano".into(),
            Form::Crater => "Crater".into(),
            Form::Map(p) => p.file_name().map_or_else(|| "Height map".into(), |n| n.to_string_lossy().into_owned()),
        }
    }

    /// As it's said in the commands.
    pub fn id(&self) -> &'static str {
        match self {
            Form::Hill => "hill",
            Form::Ridge => "ridge",
            Form::Mountain => "mountain",
            Form::Volcano => "volcano",
            Form::Crater => "crater",
            Form::Map(_) => "map",
        }
    }

    /// How wide and how high one usually is.
    fn usual(&self) -> (f32, f32) {
        match self {
            Form::Hill => (70.0, 9.0),
            Form::Ridge => (500.0, 70.0),
            Form::Mountain => (1600.0, 480.0),
            Form::Volcano => (1800.0, 420.0),
            Form::Crater => (240.0, 24.0),
            Form::Map(_) => (400.0, 60.0),
        }
    }

    /// Can it be made? For a height map: can its file be read.
    pub fn check(&self) -> Result<()> {
        match self {
            Form::Map(p) => map(p).map(|_| ()),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Land {
    pub form: Form,
    /// the middle of it, on the ground
    pub at: Vec3,
    /// degrees, from above and to the left
    #[serde(default)]
    pub turn: f32,
    pub wide: f32,
    pub tall: f32,
    /// how gently its edge meets the ground, 0 to 1
    #[serde(default = "half")]
    pub soft: f32,
    /// bare earth where it isn't rock, and not grass
    #[serde(default)]
    pub earth: bool,
    /// another number, another one of its kind
    #[serde(default)]
    pub seed: u32,
    /// not drawn, for now
    #[serde(default)]
    pub hidden: bool,
}

fn half() -> f32 {
    0.5
}

impl Land {
    pub fn new(form: Form, at: Vec3) -> Land {
        let (wide, tall) = form.usual();
        Land { form, at, turn: 0.0, wide, tall, soft: half(), earth: false, seed: 0, hidden: false }
    }

    pub fn sane(&self) -> bool {
        // (a file on another computer isn't even looked for: on Windows that says who you are)
        let near = !matches!(&self.form, Form::Map(p) if safe::here(p).is_err());
        near && self.at.to_array().into_iter().all(usual) && usual(self.turn) && WIDTHS.contains(&self.wide) && HEIGHTS.contains(&self.tall) && (0.0..=1.0).contains(&self.soft)
    }

    /// Would the same shape do for both?
    fn alike(&self, o: &Land) -> bool {
        Land { at: o.at, turn: o.turn, hidden: o.hidden, ..self.clone() } == *o
    }

    fn make(&self) -> Option<Made> {
        let own;
        let form = match &self.form {
            Form::Hill => shapes::Form::Hill,
            Form::Ridge => shapes::Form::Ridge,
            Form::Mountain => shapes::Form::Mountain,
            Form::Volcano => shapes::Form::Volcano,
            Form::Crater => shapes::Form::Crater,
            Form::Map(p) => {
                own = map(p).ok()?;
                shapes::Form::Map(&own)
            }
        };
        let s = shapes::land(&form, self.wide, self.tall, self.soft, self.seed, self.earth);
        let rough = rough_of(&s);
        // (a map that's black all over is nothing)
        (!s.tris.is_empty()).then(|| Made { whole: Arc::new(ready(s)), rough: Arc::new(rough) })
    }

    fn stands(&self) -> Affine3A {
        Affine3A::from_rotation_translation(Quat::from_rotation_z(self.turn.to_radians()), self.at - Vec3::Z * SUNK)
    }
}

#[derive(Clone)]
struct Made {
    whole: Arc<Shape>,
    rough: Arc<Vec<([Vec3; 3], [f32; 3])>>,
}

/// Those made last, the latest first. (Each is some megabytes, and a slider makes one after the other: only a few are kept
/// besides those in use.)
static MADE: Mutex<Vec<(Land, Made)>> = Mutex::new(vec![]);

fn made(all: &[Land]) -> Vec<Option<Made>> {
    let mut kept = MADE.lock().unwrap_or_else(|e| e.into_inner());
    let out = all.iter().map(|l| {
        let found = kept.iter().position(|k| k.0.alike(l)).map(|i| kept.remove(i));
        let (l, m) = match found {
            Some(k) => k,
            None => (l.clone(), l.make()?),
        };
        kept.insert(0, (l, m.clone()));
        Some(m)
    }).collect();
    kept.truncate(all.len() + 2);
    out
}

/// All of them, as they stand; which of them each is.
pub fn each(all: &[Land]) -> Vec<(usize, Copy)> {
    if all.is_empty() {
        return vec![];
    }
    all.iter().zip(made(all)).enumerate().filter(|(_, (l, _))| !l.hidden).filter_map(|(i, (l, m))| Some((i, Copy { shape: m?.whole, at: l.stands(), tint: Vec3::ONE }))).collect()
}

pub fn copies(all: &[Land]) -> Vec<Copy> {
    each(all).into_iter().map(|c| c.1).collect()
}

/// What's drawn for them in the sketch.
pub fn stand_ins(all: &[Land]) -> Vec<([Vec3; 3], [f32; 3])> {
    if all.is_empty() {
        return vec![];
    }
    let one = |(l, m): (&Land, Option<Made>)| {
        let at = l.stands();
        m.map_or(vec![], |m| m.rough.iter().map(|(t, c)| (t.map(|p| at.transform_point3(p)), *c)).collect())
    };
    all.iter().zip(made(all)).filter(|(l, _)| !l.hidden).flat_map(one).collect()
}

/// How high the highest of them is at a place, if any is there.
pub fn height(lands: &[Copy], p: Vec2) -> Option<f32> {
    let top = lands.iter().map(|c| c.extent()).filter(|(lo, hi)| p.cmpge(lo.truncate()).all() && p.cmple(hi.truncate()).all()).map(|e| e.1.z).reduce(f32::max)? + 1.0;
    placed::hit(lands, p.extend(top), -Vec3::Z).map(|h| top - h.0)
}

/// Where something stands after the lands were changed that stood at `p` before: on them still, if it was on one or on the
/// open ground; anywhere else, as it was.
pub fn follow(s: &Scene, was: &[Copy], now: &[Copy], p: Vec3) -> Vec3 {
    const NEAR: f32 = 0.1;
    let open = || {
        let from = p + Vec3::Z * NEAR;
        s.bvh.hit(from, -Vec3::Z).map(|(t, i)| (from.z - t, s.things[s.bvh.tris[i].id as usize] == GROUND))
    };
    let new = height(now, p.truncate());
    if height(was, p.truncate()).is_some_and(|z| (z - p.z).abs() < NEAR) {
        // (if it's gone, it comes down to what's under it)
        let z = new.or(open().map(|o| o.0));
        return z.map_or(p, |z| p.with_z(z));
    }
    let on_ground = open().is_some_and(|(z, ground)| ground && (z - p.z).abs() < NEAR);
    p.with_z(new.filter(|z| on_ground && *z > p.z).unwrap_or(p.z))
}

/// The heights in a picture. The last few are kept, with when their files were changed.
type Maps = Vec<(PathBuf, Option<SystemTime>, Arc<Heights>)>;

fn map(at: &Path) -> Result<Arc<Heights>> {
    static KEEP: Mutex<Maps> = Mutex::new(vec![]);
    let what = || format!("the height map {} can't be used", at.display());
    safe::readable(at, MOST_FILE).with_context(what)?;
    let changed = std::fs::metadata(at).and_then(|m| m.modified()).ok();
    let mut keep = KEEP.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(k) = keep.iter().find(|k| k.0 == at && k.1 == changed) {
        return Ok(k.2.clone());
    }
    let new = Arc::new(heights(&std::fs::read(at).with_context(what)?).with_context(what)?);
    keep.retain(|k| k.0 != at);
    keep.insert(0, (at.into(), changed, new.clone()));
    keep.truncate(4);
    Ok(new)
}

fn heights(bytes: &[u8]) -> Result<Heights> {
    let mut read = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    ensure!(matches!(read.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)), "it has to be a PNG or a JPEG");
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(WIDEST), Some(WIDEST), Some(512 << 20));
    read.limits(limits);
    let picture = read.decode().with_context(|| format!("it's damaged, or more than {WIDEST} pixels wide or high"))?;
    ensure!(picture.width() > 1 && picture.height() > 1, "it has no size");
    // (whole numbers of 16 bits, so that a fine one doesn't come out in steps)
    let (w, h) = (picture.width().min(KEPT), picture.height().min(KEPT));
    let small = image::imageops::resize(&picture.into_luma16(), w, h, image::imageops::FilterType::Triangle);
    // (a picture's first row is its north)
    let at = (0..h).rev().flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| f32::from(small.get_pixel(x, y).0[0]) / 65535.0).collect();
    Ok(Heights { w: w as usize, h: h as usize, at })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Bvh, Mat, Tri};

    /// Open ground, with a flat roof 5 m up at x 100 to 110.
    fn plain() -> Scene {
        let quad = |x: [f32; 2], z: f32| {
            let [a, b, c, d] = [Vec3::new(x[0], -500.0, z), Vec3::new(x[1], -500.0, z), Vec3::new(x[1], 500.0, z), Vec3::new(x[0], 500.0, z)];
            [[a, b, c], [a, c, d]]
        };
        let tris: Vec<Tri> = [quad([-500.0, 500.0], 0.0), quad([100.0, 110.0], 5.0)].concat().iter().enumerate().map(|(i, [a, b, c])| Tri { a: *a, e1: *b - *a, e2: *c - *a, mat: 0, id: i as u32 }).collect();
        Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![GROUND, GROUND, 0, 0], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX; 4], corners: vec![], mats: vec![Mat::default()], paint: vec![], pictures: vec![] }
    }

    #[test]
    fn each_shape_is_as_wide_and_high_as_it_is_set_and_comes_down_to_the_ground() {
        for form in Form::MADE {
            let l = Land::new(form, Vec3::new(30.0, -20.0, 1.0));
            let all = copies(std::slice::from_ref(&l));
            assert!(l.sane() && all.len() == 1 && all[0].sound(), "{l:?}");
            let (lo, hi) = all[0].extent();
            assert!((hi.z - 1.0 - l.tall).abs() < 0.05 && (lo.z - 1.0).abs() < 0.05, "{:?}: {lo} {hi}", l.form);
            assert!((hi.x - lo.x) <= l.wide * 1.001 && (hi.x - lo.x) > l.wide * 0.6);
            // (no wall where it ends)
            let edge = all[0].shape.bvh.tris.iter().flat_map(|t| [t.a, t.a + t.e1, t.a + t.e2]).filter(|p| p.truncate().length() > l.wide * 0.497);
            assert!(edge.map(|p| p.z).fold(0.0, f32::max) < l.tall * 0.03);
            // the same each time, and another with another seed
            let z = |l: &Land| height(&copies(std::slice::from_ref(l)), Vec2::new(30.0 + l.wide * 0.2, -20.0));
            assert!(z(&l) == z(&l) && z(&l) != z(&Land { seed: 5, ..l.clone() }));
        }
    }

    #[test]
    fn things_go_up_and_down_with_the_ground_and_a_roof_does_not() {
        let s = plain();
        let hill = |tall: f32| copies(&[Land { wide: 400.0, tall, ..Land::new(Form::Hill, Vec3::ZERO) }]);
        let p = Vec3::new(20.0, 10.0, 0.0);
        let up = follow(&s, &[], &hill(30.0), p);
        assert!(up.z > 20.0 && height(&hill(30.0), p.truncate()) == Some(up.z));
        let higher = follow(&s, &hill(30.0), &hill(60.0), up);
        assert!((higher.z - 2.0 * up.z).abs() < 0.1);
        assert!(follow(&s, &hill(60.0), &[], higher).z.abs() < 0.01);
        // what hangs in the air or stands on the model stays
        for still in [Vec3::new(20.0, 10.0, 3.0), Vec3::new(105.0, 0.0, 5.0)] {
            assert!(follow(&s, &[], &hill(30.0), still) == still);
        }
    }

    #[test]
    fn a_height_map_is_read_and_what_is_not_one_is_refused() {
        let dir = std::env::temp_dir().join(format!("rendercraft-land-{}", safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = dir.join("a.png");
        // (white in its north-east)
        image::ImageBuffer::from_fn(64, 64, |x, y| image::Luma([if x >= 32 && y < 32 { u16::MAX } else { 0 }])).save(&at).unwrap();
        let l = Land { soft: 0.0, ..Land::new(Form::Map(at.clone()), Vec3::ZERO) };
        let all = copies(std::slice::from_ref(&l));
        assert!((height(&all, Vec2::new(100.0, 100.0)).unwrap() - l.tall).abs() < 0.1);
        assert!(height(&all, Vec2::new(-100.0, 100.0)).is_none() && height(&all, Vec2::new(100.0, -100.0)).is_none());
        std::fs::write(&at, b"no picture").unwrap();
        assert!(Form::Map(at).check().is_err() && Form::Map(dir.join("none.png")).check().is_err() && Form::Map(dir.clone()).check().is_err());
        assert!(!Land::new(Form::Map(r"\\there\share\a.png".into()), Vec3::ZERO).sane());
        assert!(copies(&[Land::new(Form::Map(dir.join("none.png")), Vec3::ZERO)]).is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
