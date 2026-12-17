//! Opens a model and draws it, over and over as it is looked at, on a thread of its own: the window only says what it wants.

use crate::trace::{Camera, Card, Light, Scene, Shot, Sums, Uploaded};
use crate::{build, look, model, rooms, sun, surfaces};
use anyhow::{bail, Result};
use glam::{DVec3, Vec3};
use image::RgbImage;
use sketchcraft::render::{camera_for, CameraSpec, RenderOpts};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

pub const BOUNCES: u32 = 12;
/// Of the pictures it's made for.
const ASPECT: f32 = 16.0 / 9.0;

/// A model on the graphics card.
pub struct Stage {
    pub scene: Scene,
    pub up: Uploaded,
    /// the same with a ceiling on, when it has a room without one, and how high that is
    pub closed: Option<(Scene, Uploaded, f32)>,
    pub views: Vec<(String, Camera)>,
}

impl From<CameraSpec> for Camera {
    fn from(c: CameraSpec) -> Camera {
        Camera { eye: DVec3::from(c.eye).as_vec3(), target: DVec3::from(c.target).as_vec3(), fov: c.fov as f32, lens: 0.0, focus: None }
    }
}

/// A model without a saved view is seen from a corner, about as high as a person would.
fn from_the_corner(model: &sketchcraft::Model) -> CameraSpec {
    let (lo, hi) = model.world_bounds().unwrap_or((DVec3::splat(-1.0), DVec3::splat(1.0)));
    let (middle, far) = ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(0.05));
    let fov: f64 = 32.0;
    let eye = middle + DVec3::new(1.0, -1.25, 0.34).normalize() * far / (fov.to_radians() * 0.5).sin() * 0.82;
    CameraSpec { eye: eye.to_array(), target: (middle - DVec3::Z * far * 0.04).to_array(), fov }
}

impl Stage {
    /// The first of `views` is how the model is first seen. `eye`: flat people and trees turn to face it, if it isn't from there.
    pub fn open(card: &Card, path: &Path, eye: Option<[f64; 3]>) -> Result<Stage> {
        let m = model::open(path)?;
        let mut views: Vec<(String, Camera)> = m.views.iter().map(|v| (v.name.clone(), camera_for(&m, &RenderOpts { view: v.name.clone(), ..Default::default() }).into())).collect();
        let saved = !views.is_empty();
        if !saved {
            views.push(("From the corner".into(), from_the_corner(&m).into()));
        }
        let mut from = model::read(&m, eye.map_or(views[0].1.eye.as_dvec3(), DVec3::from));
        let mut scene = build::scene(&from);
        if scene.corners.is_empty() {
            bail!("there is nothing to see in this model");
        }
        let rooms = rooms::roofless(&from, &scene);
        let mut closed = None;
        if !rooms.is_empty() {
            // lights that hang where the ceiling would be are only in the way without it
            let (with, without) = (from.surfaces.len(), |s: &model::Surface| surfaces::lamp(&s.names) != Some(surfaces::Fitting::Ceiling));
            from.surfaces.extend(rooms.iter().map(rooms::Room::ceiling));
            let whole = build::scene(&from);
            from.surfaces.truncate(with);
            from.surfaces.retain(without);
            scene = build::scene(&from);
            let inside = rooms.iter().filter(|_| !saved).enumerate().filter_map(|(i, r)| Some((if i == 0 { "Inside".into() } else { format!("Inside {}", i + 1) }, r.view(&whole)?)));
            views = inside.collect::<Vec<_>>().into_iter().chain(views).collect();
            let up = card.upload(&whole)?;
            closed = Some((whole, up, rooms.iter().map(|r| r.top).fold(f64::NEG_INFINITY, f64::max) as f32));
        }
        let up = card.upload(&scene)?;
        Ok(Stage { scene, up, closed, views })
    }
}

impl Stage {
    /// What there is to see from a place: from over the walls, one looks into a room through its missing ceiling.
    pub fn seen(&self, camera: &Camera, ceiling: bool) -> (&Scene, &Uploaded) {
        match &self.closed {
            Some((scene, up, top)) if ceiling && camera.eye.z < *top => (scene, up),
            _ => (&self.scene, &self.up),
        }
    }
}

/// The picture so far. `gain`: 2 is twice as bright as it would be.
pub fn develop(sums: &Sums, gain: f32, dark: f32, exposure: Option<f32>) -> RgbImage {
    let (clean, sky) = (sums.clean(), sums.open_sky());
    let exposure = exposure.unwrap_or_else(|| look::exposure(&clean, &sky).min(look::most(dark)));
    // (an eye never quite gets used to lamplight, or to the moon's)
    let by: Vec3 = look::balance(&clean, &sums.colours(), &sky).lerp(Vec3::ONE, dark * 0.45) * exposure * gain;
    look::picture(&clean, sums.width, sums.height, by)
}

/// How bright a scene is, from a small quick picture of it.
pub fn meter(card: &Card, up: &Uploaded, camera: &Camera, light: &Light, size: [u32; 2]) -> Result<f32> {
    let mut quick = card.start(up, camera, light, &Shot { width: size[0].div_ceil(5), height: size[1].div_ceil(5), bounces: BOUNCES, cap: f32::MAX })?;
    quick.add(48)?;
    let sums = quick.sums()?;
    Ok(look::exposure(&sums.clean(), &sums.open_sky()).min(look::most(light.dark)))
}

pub fn shot(size: [u32; 2], exposure: f32) -> Shot {
    Shot { width: size[0], height: size[1], bounces: BOUNCES, cap: 12.0 / exposure }
}

/// What to draw.
#[derive(Clone)]
pub struct Wish {
    pub camera: Camera,
    pub light: Light,
    pub ceiling: bool,
    pub gain: f32,
    pub size: [u32; 2],
    pub samples: u32,
    /// still being dragged about: quick pictures, please
    pub moving: bool,
    /// the one to keep, and where
    pub save: Option<PathBuf>,
}

pub enum Ask {
    Open(PathBuf),
    Draw(Box<Wish>),
    /// never mind the picture that's being saved
    Stop,
    /// a good place for the sun, seen from here
    Sun { from: Camera, ceiling: bool },
}

pub enum Tell {
    Opened { name: String, views: Vec<(String, Camera)>, roofless: bool },
    Sun(Vec3),
    Drawn(RgbImage),
    /// what one of the views looks like
    Small(usize, RgbImage),
    /// how far the picture to keep has come
    Saving { done: u32, of: u32 },
    Saved(PathBuf),
    Stopped,
    Trouble(String),
}

/// A small picture of one of the views, in the light it would be seen in.
fn small(card: &Card, stage: &Stage, view: usize) -> Result<RgbImage> {
    let camera = &stage.views[view].1;
    let (scene, up) = stage.seen(camera, true);
    let light = Light { sun: sun::place(scene, camera, ASPECT).sun, ..Default::default() };
    let size = [256, 144];
    let exposure = meter(card, up, camera, &light, size)?;
    let mut job = card.start(up, camera, &light, &shot(size, exposure))?;
    job.add(16)?;
    Ok(develop(&job.sums()?, 1.0, light.dark, Some(exposure)))
}

/// The next of those, if there is one; a view that can't be drawn just goes without.
fn next_small(card: &Card, stage: &Stage, seen: &mut usize, tell: &impl Fn(Tell) -> bool) {
    if *seen < stage.views.len() {
        if let Ok(p) = small(card, stage, *seen) {
            tell(Tell::Small(*seen, p));
        }
        *seen += 1;
    }
}

/// Runs until the window is gone.
pub fn run(asks: Receiver<Ask>, tell: impl Fn(Tell) -> bool) {
    let card = match Card::open() {
        Ok(c) => c,
        Err(e) => {
            tell(Tell::Trouble(format!("{e:#}")));
            return;
        }
    };
    let mut stage: Option<Stage> = None;
    let mut wish: Option<Wish> = None;
    // how many of its views there are small pictures of
    let mut seen = 0;
    loop {
        if wish.is_none() || stage.is_none() {
            let ask = match &stage {
                Some(s) if seen < s.views.len() => match asks.try_recv() {
                    Ok(ask) => ask,
                    Err(TryRecvError::Empty) => {
                        next_small(&card, s, &mut seen, &tell);
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => return,
                },
                _ => match asks.recv() {
                    Ok(ask) => ask,
                    Err(_) => return,
                },
            };
            hear(ask, &card, &mut stage, &mut wish, &mut seen, &tell);
            continue;
        }
        let (Some(s), Some(w)) = (&stage, &wish) else { continue };
        match draw(&card, s, w, &mut seen, &asks, &tell) {
            Ok(Some(ask)) => hear(ask, &card, &mut stage, &mut wish, &mut seen, &tell),
            Ok(None) => wish = None,
            Err(e) => {
                wish = None;
                if !tell(Tell::Trouble(format!("{e:#}"))) {
                    return;
                }
            }
        }
    }
}

fn hear(ask: Ask, card: &Card, stage: &mut Option<Stage>, wish: &mut Option<Wish>, seen: &mut usize, tell: &impl Fn(Tell) -> bool) {
    match ask {
        Ask::Draw(w) => *wish = Some(*w),
        Ask::Stop => {}
        Ask::Sun { from, ceiling } => {
            if let Some(s) = stage {
                tell(Tell::Sun(sun::place(s.seen(&from, ceiling).0, &from, ASPECT).sun));
            }
        }
        Ask::Open(path) => match Stage::open(card, &path, None) {
            Ok(s) => {
                let first = s.views[0].1.clone();
                tell(Tell::Opened { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), views: s.views.clone(), roofless: s.closed.is_some() });
                tell(Tell::Sun(sun::place(s.seen(&first, true).0, &first, ASPECT).sun));
                (*stage, *wish, *seen) = (Some(s), None, 0);
            }
            Err(e) => {
                tell(Tell::Trouble(format!("{e:#}")));
            }
        },
    }
}

/// Draws until it's done (None), or something else is asked for. A picture to keep is finished first.
fn draw(card: &Card, stage: &Stage, w: &Wish, seen: &mut usize, asks: &Receiver<Ask>, tell: &impl Fn(Tell) -> bool) -> Result<Option<Ask>> {
    let (_, up) = stage.seen(&w.camera, w.ceiling);
    let exposure = meter(card, up, &w.camera, &w.light, if w.moving { [400, 240] } else { w.size })?;
    let mut job = card.start(up, &w.camera, &w.light, &shot(w.size, exposure))?;
    let (mut done, mut more) = (0, if w.save.is_some() { 1 } else if w.moving { 2 } else { 4 });
    let mut held: Vec<Ask> = vec![];
    while done < w.samples {
        let n = more.min(w.samples - done);
        job.add(n)?;
        done += n;
        // pictures come further apart as they change less
        more = if w.save.is_some() { 1 } else { (done / 2).clamp(2, 48) };
        let last = done == w.samples;
        // cleaning up a big picture takes as long as several samples of it: one to keep is cleaned once
        if w.save.is_some() {
            if !tell(Tell::Saving { done, of: w.samples }) {
                return Ok(None);
            }
            match asks.try_recv() {
                Ok(Ask::Stop) if !last => {
                    tell(Tell::Stopped);
                    return Ok(None);
                }
                Ok(ask) => held.push(ask),
                Err(_) => {}
            }
            if !last {
                continue;
            }
        }
        let picture = develop(&job.sums()?, w.gain, w.light.dark, (!last).then_some(exposure));
        if let (true, Some(to)) = (last, &w.save) {
            picture.save(to)?;
        }
        if !tell(Tell::Drawn(picture)) {
            return Ok(None);
        }
        if w.save.is_none() {
            if let Some(ask) = latest(asks) {
                return Ok(Some(ask));
            }
            if !w.moving {
                next_small(card, stage, seen, tell);
            }
        }
    }
    if let Some(to) = &w.save {
        tell(Tell::Saved(to.clone()));
    }
    Ok(held.pop())
}

/// The newest thing asked; what it replaces is dropped, if it's only a drawing: opening, saving and finding the sun are always done.
fn latest(asks: &Receiver<Ask>) -> Option<Ask> {
    let mut found = None;
    loop {
        match asks.try_recv() {
            Ok(Ask::Draw(w)) if w.save.is_none() => found = Some(Ask::Draw(w)),
            Ok(ask) => return Some(ask),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => return found,
        }
    }
}

pub fn start(tell: impl Fn(Tell) -> bool + Send + 'static) -> Sender<Ask> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || run(rx, tell));
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the window does: open a model, drag about in it, stop, and save.
    #[test]
    fn opens_draws_and_saves() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let (tx, told) = std::sync::mpsc::channel();
        let ask = start(move |t| tx.send(t).is_ok());
        let all = || told.recv_timeout(std::time::Duration::from_secs(60)).expect("an answer");
        let pictures = std::cell::Cell::new(0);
        let next = || loop {
            match all() {
                Tell::Small(..) => pictures.set(pictures.get() + 1),
                other => break other,
            }
        };
        ask.send(Ask::Open("scene/nothing.sketchcraft".into())).unwrap();
        assert!(matches!(next(), Tell::Trouble(_)));
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        let Tell::Opened { name, views, roofless: false } = next() else { panic!("not opened") };
        assert_eq!((name.as_str(), views[0].0.as_str()), ("room", "Sofa"));
        let Tell::Sun(sun) = next() else { panic!("no sun") };
        let to = std::env::temp_dir().join(format!("rendercraft-test-{}.png", std::process::id()));
        let wish = |samples, moving, save| Ask::Draw(Box::new(Wish { camera: views[0].1.clone(), light: Light { sun, ..Default::default() }, ceiling: true, gain: 1.0, size: [160, 90], samples, moving, save }));
        for _ in 0..5 {
            ask.send(wish(2, true, None)).unwrap();
        }
        ask.send(wish(16, false, Some(to.clone()))).unwrap();
        // asked while it saves: it must wait its turn, not stop it
        ask.send(wish(2, true, None)).unwrap();
        let (mut drawn, mut steps) = (0, 0);
        loop {
            match next() {
                Tell::Drawn(picture) => {
                    assert_eq!(picture.dimensions(), (160, 90));
                    drawn += 1;
                }
                Tell::Saving { done, of: 16 } => {
                    steps += 1;
                    assert_eq!(done, steps);
                }
                Tell::Saved(at) => break assert_eq!(at, to),
                Tell::Trouble(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert!(drawn >= 1 && steps == 16 && image::open(&to).unwrap().width() == 160);
        let _ = std::fs::remove_file(&to);
        assert!(matches!(next(), Tell::Drawn(_)));
        // and changing one's mind
        ask.send(wish(500, false, Some(to.clone()))).unwrap();
        assert!(matches!(next(), Tell::Saving { .. }));
        ask.send(Ask::Stop).unwrap();
        while !matches!(next(), Tell::Stopped) {}
        assert!(!to.exists());
    }
}
