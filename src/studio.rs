//! Opens a model and draws it, over and over as it is looked at, on a thread of its own: the window only says what it wants.

use crate::trace::{Camera, Card, Coats, Dials, Light, Scene, Shot, Sums, Uploaded};
use crate::film::Film;
use crate::props::Props;
use crate::setup::Setup;
use crate::steady::{Seen, Steady};
use crate::{build, look, model, rooms, sun, surfaces, video};
use anyhow::{bail, ensure, Result};
use glam::{DVec3, Vec3};
use image::{RgbImage, RgbaImage};
use sketchcraft::render::{camera_for, CameraSpec, RenderOpts};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};
use std::sync::Arc;

pub const BOUNCES: u32 = 12;
/// Of the pictures it's made for.
pub const ASPECT: f32 = 16.0 / 9.0;
/// How big a picture or film is when nobody says.
pub const DEFAULT_SIZE: [u32; 2] = [1280, 720];

/// Does the name of a file end in one of these kinds, whatever the case?
pub fn is_kind(to: &Path, kinds: &[&str]) -> bool {
    let kind = to.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    kinds.contains(&kind.as_str())
}

/// A model on the graphics card.
pub struct Stage {
    pub scene: Arc<Scene>,
    pub up: Uploaded,
    /// the same with a ceiling on, when it has a room without one, and how high that is
    pub closed: Option<(Arc<Scene>, Uploaded, f32)>,
    pub views: Vec<(String, Camera)>,
    /// where the model says it is on Earth, if it does (#841)
    pub location: Option<crate::place::Spot>,
}

impl From<CameraSpec> for Camera {
    fn from(c: CameraSpec) -> Camera {
        Camera { eye: DVec3::from(c.eye).as_vec3(), target: DVec3::from(c.target).as_vec3(), fov: c.fov as f32, lens: 0.0, focus: None, shape: Default::default(), cut: None }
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
        model::in_time(|| Stage::set(card, path, eye))
    }

    fn set(card: &Card, path: &Path, eye: Option<[f64; 3]>) -> Result<Stage> {
        let m = model::open(path)?;
        let mut views: Vec<(String, Camera)> = m.views.iter().map(|v| (v.name.clone(), camera_for(&m, &RenderOpts { view: v.name.clone(), ..Default::default() }).into())).collect();
        let saved = !views.is_empty();
        if !saved {
            views.push(("From the corner".into(), from_the_corner(&m).into()));
        }
        let mut from = model::read(&m, eye.map_or(views[0].1.eye.as_dvec3(), DVec3::from));
        let environment = card.environment(m.hdri.as_ref())?;
        let location = m.location.as_ref().map(crate::place::Spot::from).filter(crate::place::Spot::sane);
        // (a big one takes as much memory again as what's made of it)
        drop(m);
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
            let up = card.upload(&whole, &environment)?;
            closed = Some((Arc::new(whole), up, rooms.iter().map(|r| r.top).fold(f64::NEG_INFINITY, f64::max) as f32));
        }
        let up = card.upload(&scene, &environment)?;
        Ok(Stage { scene: Arc::new(scene), up, closed, views, location })
    }
}

impl Stage {
    /// The same for the window, which wants to know what is under the pointer.
    pub fn plain(&self) -> Plain {
        Plain { scene: self.scene.clone(), closed: self.closed.as_ref().map(|c| (c.0.clone(), c.2)) }
    }

    /// What there is to see from a place: from over the walls, one looks into a room through its missing ceiling.
    pub fn seen(&self, camera: &Camera, ceiling: bool) -> (&Scene, &Uploaded) {
        match &self.closed {
            Some((scene, up, top)) if ceiling && camera.eye.z < *top => (scene, up),
            _ => (&self.scene, &self.up),
        }
    }
}

/// A model, without the graphics card.
pub struct Plain {
    scene: Arc<Scene>,
    closed: Option<(Arc<Scene>, f32)>,
}

impl Plain {
    #[cfg(test)]
    pub fn of(scene: Scene) -> Plain {
        Plain { scene: Arc::new(scene), closed: None }
    }

    pub fn seen(&self, camera: &Camera, ceiling: bool) -> &Scene {
        match &self.closed {
            Some((scene, top)) if ceiling && camera.eye.z < *top => scene,
            _ => &self.scene,
        }
    }
}

/// How a picture is exposed.
#[derive(Clone, Copy)]
pub struct Metered {
    pub exposure: f32,
    /// what white is multiplied by
    white: Vec3,
}

/// The picture so far. `gain`: 2 is twice as bright as it would be. `post`: the finishing touches.
pub fn develop(sums: &Sums, gain: f32, dark: f32, by: Option<Metered>, post: &look::Post) -> RgbImage {
    develop_with(sums, gain, dark, by, post, true)
}

/// Same as `develop`, but skips CPU OIDN denoising when `clean` is false (used for intermediate live-preview updates).
fn develop_with(sums: &Sums, gain: f32, dark: f32, by: Option<Metered>, post: &look::Post, clean: bool) -> RgbImage {
    if !post.backdrop.is_sky() {
        return look::behind(&cut_out(sums, gain, dark, by, post), &post.backdrop);
    }
    let light = if clean { sums.clean() } else { sums.svgf() };
    let by = by.unwrap_or_else(|| look_at(&light, sums, dark));
    look::picture(&light, sums.width, sums.height, by.white * by.exposure * gain * post.tint(), post)
}

/// The model alone, see-through where the sky was (drawn with `Light::behind`).
pub fn cut_out(sums: &Sums, gain: f32, dark: f32, by: Option<Metered>, post: &look::Post) -> RgbaImage {
    let clean = sums.clean();
    let by = by.unwrap_or_else(|| look_at(&clean, sums, dark));
    look::cut_out(&clean, &sums.open_sky(), sums.width, sums.height, by.white * by.exposure * gain * post.tint(), post)
}

/// Saves a picture; one with nothing behind it keeps its see-through parts, so has to be a .png.
#[allow(clippy::too_many_arguments)]
/// And its passes beside it, if they're asked for (`post.passes`): `seen` is what it's of, and from where.
/// `replace`: the picture may be written over; `passes_over`: so may the passes beside it. (A person who chose a picture's
/// name in a window was asked only about the picture: theirs may not, and one already there stops the save.)
pub fn keep(sums: &Sums, gain: f32, dark: f32, by: Option<Metered>, post: &look::Post, picture: &RgbImage, to: &Path, (replace, passes_over): (bool, bool), seen: (&Scene, &Props, &Camera), dpi: Option<u32>) -> Result<()> {
    // (all that could stop it, before anything is written)
    let clear = post.backdrop == look::Backdrop::Clear;
    ensure!(!clear || is_kind(to, &["png"]), "a picture with nothing behind it has to be a .png, to keep what's see-through");
    if post.passes && !passes_over {
        if let Some(there) = crate::passes::names(to).into_iter().find(|p| p.symlink_metadata().is_ok()) {
            bail!("{} is there already: save the picture under another name, so its passes don't write over it", there.display());
        }
    }
    if post.passes {
        let clean = sums.clean();
        let by = by.unwrap_or_else(|| look_at(&clean, sums, dark));
        crate::passes::save(sums, seen.0, seen.1, seen.2, by.white * by.exposure * gain * post.tint(), !post.backdrop.is_sky(), to, passes_over)?;
    }
    if clear {
        return crate::safe::see_through(&cut_out(sums, gain, dark, by, post), to, replace);
    }
    crate::safe::picture_at(picture, to, replace, dpi)
}

fn look_at(clean: &[Vec3], sums: &Sums, dark: f32) -> Metered {
    let sky = sums.open_sky();
    // (an eye never quite gets used to lamplight, or to the moon's)
    Metered { exposure: look::exposure(clean, &sky).min(look::most(dark)), white: look::balance(clean, &sums.colours(), &sky).lerp(Vec3::ONE, dark * 0.45) }
}

/// How bright a scene is, from a small quick picture of it (no denoiser needed for global exposure/white balance).
pub fn meter(card: &Card, up: &Uploaded, camera: &Camera, light: &Light, size: [u32; 2]) -> Result<Metered> {
    let mut quick = card.start(up, camera, light, &Shot { width: size[0].div_ceil(5), height: size[1].div_ceil(5), bounces: BOUNCES, cap: f32::MAX, seed: 1, time: 0.0, pano: false })?;
    quick.add(48)?;
    let sums = quick.sums()?;
    Ok(look_at(&sums.raw(), &sums, light.dark))
}

pub fn shot(size: [u32; 2], exposure: f32) -> Shot {
    Shot { width: size[0], height: size[1], bounces: BOUNCES, cap: 12.0 / exposure, seed: 1, time: 0.0, pano: false }
}

/// What to draw.
#[derive(Clone)]
pub struct Wish {
    pub camera: Camera,
    pub light: Light,
    pub lamps: Dials,
    /// what it's exposed for: the lights as they came, or in a film, as far as they've come on
    pub plain: Dials,
    /// the materials a person has changed
    pub coats: Coats,
    /// the finishing touches: warmth, contrast, bloom
    pub post: look::Post,
    pub ceiling: bool,
    pub gain: f32,
    pub size: [u32; 2],
    /// dots an inch, written into a picture to keep, if it is for print
    pub dpi: Option<u32>,
    pub samples: u32,
    /// stop getting better after this long, if it hasn't done all its samples by then (for the picture on the screen, not for one to keep)
    pub seconds: Option<f32>,
    /// still being dragged about: quick pictures, please
    pub moving: bool,
    /// the one to keep, and where
    pub save: Option<PathBuf>,
}

/// One picture, all at once.
pub fn still(card: &Card, stage: &Stage, camera: &Camera, setup: &Setup, ceiling: bool, size: [u32; 2], samples: u32) -> Result<RgbImage> {
    still_kept(card, stage, camera, setup, ceiling, size, samples, None)
}

/// One picture, all at once, saved to `to` (writing over what's there if it may) if it's said.
#[allow(clippy::too_many_arguments)]
pub fn still_kept(card: &Card, stage: &Stage, camera: &Camera, setup: &Setup, ceiling: bool, size: [u32; 2], samples: u32, to: Option<(&Path, bool, Option<u32>)>) -> Result<RgbImage> {
    let (scene, up) = stage.seen(camera, ceiling);
    let light = setup.light();
    card.recoat(up, scene, &setup.coats)?;
    card.relight(up, scene, &Dials::default())?;
    let by = meter(card, up, camera, &Light { haze: 0.0, ..light.clone() }, size)?;
    card.relight(up, scene, &setup.dials)?;
    let mut job = card.start(up, camera, &light, &shot(size, by.exposure / setup.dials.loudest()))?;
    job.add(samples)?;
    let sums = job.sums()?;
    let picture = develop(&sums, setup.brighter.exp2(), light.dark, Some(by), &setup.post);
    if let Some((to, replace, dpi)) = to {
        keep(&sums, setup.brighter.exp2(), light.dark, Some(by), &setup.post, &picture, to, (replace, replace), (scene, &setup.coats.props, camera), dpi)?;
    }
    Ok(picture)
}

/// A 360 panorama from where the camera stands: a 2:1 equirectangular picture of all around, so many pixels tall.
pub fn panorama(card: &Card, stage: &Stage, camera: &Camera, setup: &Setup, height: u32, samples: u32) -> Result<RgbImage> {
    let size = [height * 2, height];
    let (scene, up) = stage.seen(camera, true);
    // (a panorama is all around: it keeps its sky)
    let light = Light { behind: false, ..setup.light() };
    card.recoat(up, scene, &setup.coats)?;
    card.relight(up, scene, &Dials::default())?;
    // meter across the whole sphere, not just the forward view
    let pano = |w: u32, h: u32, cap: f32| Shot { width: w, height: h, bounces: BOUNCES, cap, seed: 1, time: 0.0, pano: true };
    let mut quick = card.start(up, camera, &Light { haze: 0.0, ..light.clone() }, &pano(256, 128, f32::MAX))?;
    quick.add(48)?;
    let qsums = quick.sums()?;
    let by = look_at(&qsums.raw(), &qsums, light.dark);
    card.relight(up, scene, &setup.dials)?;
    let mut job = card.start(up, camera, &light, &pano(size[0], size[1], 12.0 / (by.exposure / setup.dials.loudest())))?;
    job.add(samples)?;
    Ok(develop(&job.sums()?, setup.brighter.exp2(), light.dark, Some(by), &look::Post { backdrop: look::Backdrop::Sky, ..setup.post.clone() }))
}

/// Renders a panorama a few samples at a time, saying how far it's come, and writes the web page. `on(done)` returns false to stop.
fn save_pano(card: &Card, stage: &Stage, pan: &Pan, on: impl FnMut(u32) -> bool) -> Result<bool> {
    let Some(img) = pano_picture(card, stage, &pan.camera, &pan.setup, pan.ceiling, pan.height, pan.samples, on)? else { return Ok(false) };
    crate::pano::save(&img, &pan.to)?;
    Ok(true)
}

/// The picture of a panorama, drawn a few samples at a time; nothing if `on(done)` said to stop.
pub fn pano_picture(card: &Card, stage: &Stage, camera: &Camera, setup: &Setup, ceiling: bool, height: u32, samples: u32, mut on: impl FnMut(u32) -> bool) -> Result<Option<RgbImage>> {
    let (scene, up) = stage.seen(camera, ceiling);
    let light = Light { behind: false, ..setup.light() };
    card.recoat(up, scene, &setup.coats)?;
    card.relight(up, scene, &Dials::default())?;
    let pano = |w: u32, h: u32, cap: f32| Shot { width: w, height: h, bounces: BOUNCES, cap, seed: 1, time: 0.0, pano: true };
    let mut quick = card.start(up, camera, &Light { haze: 0.0, ..light.clone() }, &pano(256, 128, f32::MAX))?;
    quick.add(48)?;
    let qsums = quick.sums()?;
    let by = look_at(&qsums.raw(), &qsums, light.dark);
    card.relight(up, scene, &setup.dials)?;
    let mut job = card.start(up, camera, &light, &pano(height * 2, height, 12.0 / (by.exposure / setup.dials.loudest())))?;
    let mut done = 0;
    while done < samples {
        let n = (done / 2).clamp(2, 32).min(samples - done);
        job.add(n)?;
        done += n;
        if !on(done) {
            return Ok(None);
        }
    }
    Ok(Some(develop(&job.sums()?, setup.brighter.exp2(), light.dark, Some(by), &look::Post { backdrop: look::Backdrop::Sky, ..setup.post.clone() })))
}

/// Runs one indirect-only lightmap bake pass and returns dilated RGBM bytes.
#[allow(clippy::too_many_arguments)]
fn bake_channel(
    card: &Card,
    scene: &Scene,
    up: &Uploaded,
    light: &Light,
    dials: &Dials,
    size: u32,
    texels: &[(Vec3, Vec3, bool)],
    valid: &[bool],
    samples: u32,
    mut on: impl FnMut(u32) -> bool,
) -> Result<Option<Vec<u8>>> {
    card.relight(up, scene, dials)?;
    let mut job = card.bake_start(up, light, size, texels, true)?;
    let mut done = 0;
    while done < samples {
        let n = (done / 2).clamp(2, 16).min(samples - done);
        job.add(n)?;
        done += n;
        if !on(done) {
            return Ok(None);
        }
    }
    let sums = job.sums()?;
    let inv = 1.0 / (sums.samples.max(1) as f32);
    let mut linear: Vec<Vec3> = sums.light.into_iter().map(|v| v * inv).collect();
    crate::bake::dilate(&mut linear, valid, size, 3);
    Ok(Some(crate::bake::encode_rgbm(&linear)))
}

/// Estimates a room's axis-aligned bounding box around `eye` by casting 6 axis rays into `bvh`.
fn probe_box(scene: &Scene, eye: Vec3) -> crate::bake::RoomProbe {
    let cast = |dir: Vec3| scene.bvh.hit(eye, dir).map_or(8.0, |h| h.0.clamp(0.4, 24.0));
    let lo = [
        eye.x - cast(Vec3::NEG_X),
        eye.y - cast(Vec3::NEG_Y),
        eye.z - cast(Vec3::NEG_Z),
    ];
    let hi = [
        eye.x + cast(Vec3::X),
        eye.y + cast(Vec3::Y),
        eye.z + cast(Vec3::Z),
    ];
    crate::bake::RoomProbe { lo, hi, center: eye.to_array() }
}

/// Pre-bakes indirect-only LightMix GI channels and multi-room reflection probes (with OS disk cache).
pub fn bake_scene(card: &Card, stage: &Stage, setup: &Setup, ceiling: bool, size: u32, samples: u32, mut on: impl FnMut(u32, u32) -> bool) -> Result<Option<crate::bake::CachedBake>> {
    let cam = &stage.views[0].1;
    let (scene, up) = stage.seen(cam, ceiling);
    let Some(atlas) = scene.sketch.atlas.as_ref() else {
        bail!("No lightmap atlas for this model");
    };
    let size = if size >= 2048 && atlas.size >= 2048 { 2048 } else { 1024.min(atlas.size) };

    let mut key_buf = Vec::new();
    key_buf.extend_from_slice(&size.to_le_bytes());
    key_buf.extend_from_slice(&[u8::from(ceiling), u8::from(setup.lamps)]);
    key_buf.extend_from_slice(&(atlas.charts.len() as u32).to_le_bytes());
    key_buf.extend_from_slice(&(scene.fixtures.len() as u32).to_le_bytes());
    key_buf.extend_from_slice(&(scene.bvh.tris.len() as u32).to_le_bytes());
    for v in setup.sun.iter().copied().chain([setup.haze]).chain(cam.eye.to_array()) {
        key_buf.extend_from_slice(&v.to_le_bytes());
    }
    let key = crate::bake::cache_key(&[&key_buf]);
    if let Some(cached) = crate::bake::load_cache(key) {
        if cached.size == size && !cached.channels.is_empty() && !cached.probes.is_empty() {
            return Ok(Some(cached));
        }
    }

    let texels = atlas.texels_at(size);
    let valid: Vec<bool> = texels.iter().map(|t| t.2).collect();
    let light = setup.light();
    card.recoat(up, scene, &setup.coats)?;
    card.relight(up, scene, &setup.dials)?;
    let by = meter(card, up, cam, &Light { haze: 0.0, ..light.clone() }, [256, 144])?;
    let samples = samples.max(1);

    // Determine LightMix channels: Sun+Sky (-1) + up to 4 Lamp Groups (0..4) or all lamps (99)
    let group_count = if setup.lamps { setup.dials.groups.len().min(4) } else { 0 };
    let has_ungrouped = setup.lamps && group_count == 0 && (!scene.fixtures.is_empty() || !setup.dials.own.is_empty());
    let n_lamp_channels = group_count + usize::from(has_ungrouped);

    // Multi-room probes: up to 8 views/rooms
    let mut probe_eyes: Vec<Vec3> = Vec::new();
    for (_, vcam) in &stage.views {
        if probe_eyes.len() >= 8 {
            break;
        }
        if probe_eyes.iter().all(|&e| e.distance_squared(vcam.eye) > 4.0) {
            probe_eyes.push(vcam.eye);
        }
    }
    if probe_eyes.is_empty() {
        probe_eyes.push(cam.eye);
    }

    let lamp_samples = (samples / 2).max(4);
    let probe_steps = (probe_eyes.len() as u32) * 8;
    let total_steps = samples + (n_lamp_channels as u32) * lamp_samples + probe_steps;
    let mut step_base = 0u32;

    // Channel -1: Sun + Sky indirect only (all lamps off)
    let mut lamps_off = Dials::default();
    for f in &scene.fixtures {
        lamps_off.set.insert(f.key, crate::trace::Dial { on: false, ..Default::default() });
    }
    let Some(sun_rgbm) = bake_channel(
        card, scene, up,
        &Light { lamps: false, ..light.clone() },
        &lamps_off, size, &texels, &valid, samples,
        |d| on(step_base + d, total_steps),
    )? else {
        return Ok(None);
    };
    step_base += samples;

    let mut channels = vec![crate::bake::LightMixChannel { group: -1, rgbm: sun_rgbm }];
    let lamp_only_light = Light {
        sun_strength: Vec3::ZERO,
        dark: 0.0,
        sky: 0.0,
        map: false,
        lamps: true,
        ..light.clone()
    };

    for gi in 0..group_count {
        let gid = (gi + 1) as u8;
        let mut gd = Dials {
            own: setup.dials.own.iter().filter(|o| o.dial.group == gid).cloned().collect(),
            ..Default::default()
        };
        for f in &scene.fixtures {
            let src = setup.dials.set.get(&f.key).copied().unwrap_or_default();
            gd.set.insert(f.key, crate::trace::Dial { on: src.group == gid && src.on, stops: 0.0, colour: None, kelvin: 0.0, group: 0, ..src });
        }
        let Some(rgbm) = bake_channel(
            card, scene, up, &lamp_only_light, &gd, size, &texels, &valid, lamp_samples,
            |d| on(step_base + d, total_steps),
        )? else {
            return Ok(None);
        };
        step_base += lamp_samples;
        channels.push(crate::bake::LightMixChannel { group: gi as i32, rgbm });
    }

    if has_ungrouped {
        let Some(rgbm) = bake_channel(
            card, scene, up, &lamp_only_light, &setup.dials, size, &texels, &valid, lamp_samples,
            |d| on(step_base + d, total_steps),
        )? else {
            return Ok(None);
        };
        step_base += lamp_samples;
        channels.push(crate::bake::LightMixChannel { group: 99, rgbm });
    }

    let mut probes = Vec::with_capacity(probe_eyes.len());
    let mut probe_atlas = Vec::new();
    let mut probe_w = 128u32;
    let mut probe_h = 64u32;
    for &eye in &probe_eyes {
        let probe_cam = Camera {
            eye,
            target: eye + Vec3::Y,
            fov: 90.0,
            lens: 0.0,
            focus: None,
            shape: Default::default(),
            cut: None,
        };
        let Some(probe_img) = pano_picture(card, stage, &probe_cam, setup, ceiling, 64, 8, |p| on(step_base + p, total_steps))? else {
            return Ok(None);
        };
        step_base += 8;
        probe_w = probe_img.width();
        probe_h = probe_img.height();
        probe_atlas.extend_from_slice(&probe_img.into_raw());
        probes.push(probe_box(scene, eye));
    }

    let result = crate::bake::CachedBake {
        size,
        channels,
        probes,
        probe_size: [probe_w, probe_h * (probe_eyes.len() as u32)],
        probe_atlas,
        gain: (by.white * by.exposure).to_array(),
    };
    crate::bake::save_cache(key, &result);
    Ok(Some(result))
}

/// A film to make.
#[derive(Clone)]
pub struct Take {
    pub film: Film,
    /// where it's seen from and how it's lit, if the film doesn't say
    pub camera: Camera,
    pub setup: Setup,
    pub ceiling: bool,
    pub size: [u32; 2],
    pub samples: u32,
    pub to: PathBuf,
    /// over a file that's there
    pub replace: bool,
    /// which encoder packs the MP4 (ignored for a .gif)
    pub codec: crate::codec::Codec,
}

/// One picture of it.
struct Frame {
    camera: Camera,
    setup: Setup,
    /// as it is, for how it's exposed
    plain: Setup,
}

impl Take {
    /// Pictures a second: that of the kind of file it is.
    fn rate(&self) -> f32 {
        video::rate(video::is_gif(&self.to), self.film.fps)
    }

    pub fn frames(&self) -> u32 {
        ((self.film.length * self.rate()).round() as u32).max(2)
    }

    fn at(&self, t: f32, all: &[u64]) -> Frame {
        // (a coat isn't part of a film's keyframes; the model keeps the one it's wearing all the way through)
        let mut coats = self.setup.coats.clone();
        coats.props = coats.props.at_time(t);
        let setup = Setup { coats: coats.clone(), ..self.film.light_at(t, all).unwrap_or_else(|| self.setup.clone()) };
        let plain = Setup { coats, ..self.film.plain_at(t, all).unwrap_or_else(|| Setup { dials: Dials::default(), haze: 0.0, ..self.setup.clone() }) };
        Frame { camera: self.film.camera_at(t).unwrap_or_else(|| self.camera.clone()), setup, plain }
    }
}

/// How often a film's exposure is looked at (seconds), and over how long it changes, as an eye does.
const LOOKS: f32 = 0.25;
const SLOWLY: f32 = 0.4;
/// How much of a film (seconds), on each side, a picture borrows from to be steadied.
const STEADIED_BY: f32 = 0.25;

/// How a film is exposed at a moment: what it was metered at around then, the nearer the more.
fn exposed_at(seen: &[Metered], t: f32) -> Metered {
    let (mut stops, mut white, mut sum) = (0.0, Vec3::ZERO, 0.0);
    for (i, m) in seen.iter().enumerate() {
        let w = (-0.5 * ((i as f32 * LOOKS - t) / SLOWLY).powi(2)).exp();
        (stops, white, sum) = (stops + m.exposure.log2() * w, white + m.white * w, sum + w);
    }
    if sum > 0.0 { Metered { exposure: (stops / sum).exp2(), white: white / sum } } else { seen[seen.len() - 1] }
}

/// Cleans and steadies the pictures as they come, and sends them on (with the gain each is developed by).
fn steady_pictures(take: &Take, drawn: Receiver<Option<(Seen, Vec3)>>, ready: Sender<RgbImage>) {
    let around = (take.rate() * STEADIED_BY).round() as usize;
    let (mut steady, mut gains) = (Steady::new(take.size, around), std::collections::VecDeque::new());
    while let Ok(next) = drawn.recv() {
        let last = next.is_none();
        let next = next.map(|(seen, gain)| {
            gains.push_back(gain);
            seen
        });
        for p in steady.take(next) {
            let gain = gains.pop_front().unwrap_or(Vec3::ONE);
            if ready.send(look::picture(&p, take.size[0], take.size[1], gain * take.setup.post.tint(), &take.setup.post)).is_err() {
                return;
            }
        }
        if last {
            return;
        }
    }
}

/// Makes a film. `say`: samples done, of how many, and each picture as it's finished; false stops it, and leaves nothing.
pub fn shoot(card: &Card, stage: &Stage, take: &Take, mut say: impl FnMut(u32, u32, Option<RgbImage>) -> bool) -> Result<bool> {
    let all: Vec<u64> = stage.scene.fixtures.iter().chain(stage.closed.iter().flat_map(|c| &c.0.fixtures)).map(|f| f.key).collect();
    let n = take.frames();
    let of = n * take.samples;
    let mut file = video::Film::new(&take.to, take.size, take.replace, take.codec, take.film.fps)?;
    // exposed for what's coming as well as for what was, or it would flicker
    let still = take.film.camera.len() < 2 && take.film.light.len() < 2;
    let looks = if still { 1 } else { (take.film.length / LOOKS).ceil() as usize + 1 };
    let mut seen = vec![];
    for i in 0..looks {
        let f = take.at(i as f32 * LOOKS, &all);
        let (scene, up) = stage.seen(&f.camera, take.ceiling);
        card.recoat(up, scene, &f.setup.coats)?;
        card.relight(up, scene, &f.plain.dials)?;
        seen.push(meter(card, up, &f.camera, &f.plain.light(), take.size)?);
        if !say(0, of, None) {
            return Ok(false);
        }
    }
    // they're cleaned and steadied while the next are drawn
    let whole = std::thread::scope(|threads| -> Result<bool> {
        let (give, drawn) = std::sync::mpsc::sync_channel::<Option<(Seen, Vec3)>>(1);
        let (ready, pictures) = std::sync::mpsc::channel();
        threads.spawn(move || steady_pictures(take, drawn, ready));
        for i in 0..n {
            let t = i as f32 / (n - 1) as f32 * take.film.length;
            let f = take.at(t, &all);
            let (scene, up) = stage.seen(&f.camera, take.ceiling);
            card.recoat(up, scene, &f.setup.coats)?;
            card.relight(up, scene, &f.setup.dials)?;
            // (films keep the sky: what's behind a still picture isn't made for each frame of one)
            let (by, light) = (exposed_at(&seen, t), Light { behind: false, ..f.setup.light() });
            let mut job = card.start(up, &f.camera, &light, &Shot { seed: i + 1, time: t, ..shot(take.size, by.exposure / f.setup.dials.loudest()) })?;
            for s in 0..take.samples {
                job.add(1)?;
                if !say(i * take.samples + s + 1, of, None) {
                    return Ok(false);
                }
            }
            let gain = by.white * by.exposure * f.setup.brighter.exp2();
            if give.send(Some((Seen::of(&job.sums()?, &f.camera, &f.setup), gain))).is_err() {
                bail!("the pictures couldn't be cleaned");
            }
            for p in pictures.try_iter() {
                file.add(&p)?;
                if !say((i + 1) * take.samples, of, Some(p)) {
                    return Ok(false);
                }
            }
        }
        let _ = give.send(None);
        for p in pictures.iter() {
            file.add(&p)?;
            if !say(of, of, Some(p)) {
                return Ok(false);
            }
        }
        Ok(true)
    })?;
    if !whole {
        return Ok(false);
    }
    file.finish()?;
    Ok(true)
}

pub enum Ask {
    Open(PathBuf),
    Draw(Box<Wish>),
    Film(Box<Take>),
    /// a 360 panorama to save as a web page
    Pano(Box<Pan>),
    /// a walkthrough of linked panoramas to save as a web page
    Walk(Box<crate::walkthrough::Walk>),
    /// several pictures to keep, one after the other (each has somewhere to go)
    Batch(Vec<Wish>),
    /// never mind the picture that's being saved
    Stop,
    /// a good place for the sun, seen from here
    Sun { from: Camera, ceiling: bool },
    /// switch to another graphics card (or CPU) without restarting
    Device(Option<String>),
    /// pre-bake global illumination lightmap + interior reflection probes for 60 FPS Baked 3D
    Bake { setup: Setup, ceiling: bool, size: u32, samples: u32 },
}

/// A 360 panorama to make: where it's seen from, how it's lit, how tall (the width is twice), how clean, and where it goes.
pub struct Pan {
    pub camera: Camera,
    pub setup: Setup,
    pub ceiling: bool,
    pub height: u32,
    pub samples: u32,
    pub to: PathBuf,
}

pub enum Tell {
    /// `sky`: the model brought its own picture of the sky; `location`: where it says it is
    Opened { name: String, views: Vec<(String, Camera)>, roofless: bool, plain: Plain, sky: bool, location: Option<crate::place::Spot> },
    Sun(Vec3),
    /// the picture so far, where it's seen from, and how far it has come (1 when it's as good as it will get)
    Drawn(RgbImage, Camera, f32),
    /// what one of the views looks like
    Small(usize, RgbImage),
    /// how far the picture to keep has come
    Saving { done: u32, of: u32 },
    Saved(PathBuf),
    /// all the pictures of a batch that were kept
    SavedMany(Vec<PathBuf>),
    /// the graphics card or CPU now in use
    Device(String),
    /// how far pre-baking the 3D lightmap has come
    Baking { done: u32, of: u32 },
    /// pre-baked LightMix lightmaps + multi-room equirectangular probes
    Baked(Box<crate::bake::CachedBake>),
    Stopped,
    Trouble(String),
}

/// A small picture of one of the views, in the light it would be seen in.
fn small(card: &Card, stage: &Stage, view: usize) -> Result<RgbImage> {
    let camera = &stage.views[view].1;
    let (scene, up) = stage.seen(camera, true);
    let light = Light { sun: sun::place(scene, camera, ASPECT).sun, ..Default::default() };
    let size = [256, 144];
    let by = meter(card, up, camera, &light, size)?;
    let mut job = card.start(up, camera, &light, &shot(size, by.exposure))?;
    job.add(16)?;
    Ok(develop(&job.sums()?, 1.0, light.dark, Some(by), &look::Post::default()))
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
    let mut card = match Card::open() {
        Ok(c) => c,
        Err(e) => {
            tell(Tell::Trouble(format!("{e:#}")));
            return;
        }
    };
    tell(Tell::Device(card.name.clone()));
    let mut open_path: Option<PathBuf> = None;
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
            hear(ask, &mut card, &mut open_path, &mut stage, &mut wish, &mut seen, &asks, &tell);
            continue;
        }
        let (Some(s), Some(w)) = (&stage, &wish) else { continue };
        match draw(&card, s, w, &mut seen, &asks, &tell) {
            Ok(then) => {
                wish = None;
                // (all of what was asked meanwhile, in order: opening and saving are not to be lost)
                for ask in then {
                    hear(ask, &mut card, &mut open_path, &mut stage, &mut wish, &mut seen, &asks, &tell);
                }
            }
            Err(e) => {
                wish = None;
                if !tell(Tell::Trouble(format!("{e:#}"))) {
                    return;
                }
            }
        }
    }
}

/// While a film is made: true to stop it, false if something else was asked, which is kept for later.
fn then_stop(asks: &Receiver<Ask>, then: &mut Vec<Ask>) -> Option<bool> {
    match asks.try_recv() {
        Ok(Ask::Stop) => Some(true),
        Ok(ask) => {
            then.push(ask);
            Some(false)
        }
        Err(_) => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn hear(ask: Ask, card: &mut Card, open_path: &mut Option<PathBuf>, stage: &mut Option<Stage>, wish: &mut Option<Wish>, seen: &mut usize, asks: &Receiver<Ask>, tell: &impl Fn(Tell) -> bool) {
    match ask {
        Ask::Draw(w) => *wish = Some(*w),
        Ask::Stop => *wish = None,
        Ask::Device(gpu) => {
            *stage = None;
            *wish = None;
            crate::trace::prefer(gpu);
            match Card::open() {
                Ok(new_card) => {
                    *card = new_card;
                    tell(Tell::Device(card.name.clone()));
                    if let Some(path) = open_path.clone() {
                        hear(Ask::Open(path), card, open_path, stage, wish, seen, asks, tell);
                    }
                }
                Err(e) => {
                    tell(Tell::Trouble(format!("{e:#}")));
                }
            }
        }
        Ask::Film(take) => {
            let Some(s) = stage else { return };
            let mut then = vec![];
            let done = shoot(card, s, &take, |done, of, picture| {
                loop {
                    match then_stop(asks, &mut then) {
                        Some(true) => return false,
                        Some(false) => continue,
                        None => break,
                    }
                }
                picture.is_none_or(|p| tell(Tell::Drawn(p, take.camera.clone(), done as f32 / of.max(1) as f32))) && tell(Tell::Saving { done, of })
            });
            tell(match done {
                Ok(true) => Tell::Saved(take.to.clone()),
                Ok(false) => Tell::Stopped,
                Err(e) => Tell::Trouble(format!("{e:#}")),
            });
            // (what was asked meanwhile)
            for ask in then {
                hear(ask, card, open_path, stage, wish, seen, asks, tell);
            }
        }
        Ask::Pano(pan) => {
            let Some(s) = stage else { return };
            let mut then = vec![];
            let done = save_pano(card, s, &pan, |done| {
                loop {
                    match then_stop(asks, &mut then) {
                        Some(true) => return false,
                        Some(false) => continue,
                        None => break,
                    }
                }
                tell(Tell::Saving { done, of: pan.samples })
            });
            tell(match done {
                Ok(true) => Tell::Saved(pan.to.clone()),
                Ok(false) => Tell::Stopped,
                Err(e) => Tell::Trouble(format!("{e:#}")),
            });
            for ask in then {
                hear(ask, card, open_path, stage, wish, seen, asks, tell);
            }
        }
        Ask::Walk(walk) => {
            let Some(s) = stage else { return };
            let mut then = vec![];
            let done = crate::walkthrough::make(card, s, &walk, |done| {
                loop {
                    match then_stop(asks, &mut then) {
                        Some(true) => return false,
                        Some(false) => continue,
                        None => break,
                    }
                }
                tell(Tell::Saving { done, of: walk.work() })
            });
            tell(match done {
                Ok(true) => Tell::Saved(walk.to.clone()),
                Ok(false) => Tell::Stopped,
                Err(e) => Tell::Trouble(format!("{e:#}")),
            });
            for ask in then {
                hear(ask, card, open_path, stage, wish, seen, asks, tell);
            }
        }
        Ask::Batch(wishes) => {
            let Some(s) = stage else { return };
            let total: u32 = wishes.iter().map(|w| w.samples).sum();
            let (mut then, mut kept, mut before, mut stopped) = (vec![], vec![], 0, false);
            for w in &wishes {
                let (saved, stopped_here) = (std::cell::Cell::new(false), std::cell::Cell::new(false));
                // (it is one long save to the window: the pictures are counted together)
                let said = |t: Tell| match t {
                    Tell::Saving { done, .. } => tell(Tell::Saving { done: before + done, of: total }),
                    Tell::Saved(_) => {
                        saved.set(true);
                        true
                    }
                    Tell::Stopped => {
                        stopped_here.set(true);
                        true
                    }
                    t => tell(t),
                };
                match draw(card, s, w, seen, asks, &said) {
                    Ok(held) => then.extend(held),
                    Err(e) => {
                        tell(Tell::Trouble(format!("{e:#}")));
                        break;
                    }
                }
                // (a stop that came as the picture was finished is for the ones after it)
                if let Some(at) = then.iter().position(|a| matches!(a, Ask::Stop)) {
                    then.remove(at);
                    stopped = true;
                }
                loop {
                    match then_stop(asks, &mut then) {
                        Some(true) => stopped = true,
                        Some(false) => continue,
                        None => break,
                    }
                }
                if saved.get() {
                    kept.extend(w.save.clone());
                }
                if stopped_here.get() || stopped {
                    tell(Tell::Stopped);
                    break;
                }
                if !saved.get() {
                    // (the window has gone)
                    return;
                }
                before += w.samples;
                if kept.len() == wishes.len() {
                    tell(Tell::SavedMany(std::mem::take(&mut kept)));
                }
            }
            for ask in then {
                hear(ask, card, open_path, stage, wish, seen, asks, tell);
            }
        }
        Ask::Sun { from, ceiling } => {
            if let Some(s) = stage {
                tell(Tell::Sun(sun::place(s.seen(&from, ceiling).0, &from, ASPECT).sun));
            }
        }
        Ask::Bake { setup, ceiling, size, samples } => {
            let Some(s) = stage else { return };
            let mut then = vec![];
            let res = bake_scene(card, s, &setup, ceiling, size, samples, |done, of| {
                loop {
                    match then_stop(asks, &mut then) {
                        Some(true) => return false,
                        Some(false) => continue,
                        None => break,
                    }
                }
                tell(Tell::Baking { done, of })
            });
            match res {
                Ok(Some(baked)) => {
                    tell(Tell::Baked(Box::new(baked)));
                }
                Ok(None) => {
                    tell(Tell::Stopped);
                }
                Err(e) => {
                    tell(Tell::Trouble(format!("{e:#}")));
                }
            }
            for ask in then {
                hear(ask, card, open_path, stage, wish, seen, asks, tell);
            }
        }
        Ask::Open(path) => match Stage::open(card, &path, None) {
            Ok(s) => {
                *open_path = Some(path.clone());
                let first = s.views[0].1.clone();
                tell(Tell::Opened { name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(), views: s.views.clone(), roofless: s.closed.is_some(), plain: s.plain(), sky: s.up.has_sky(), location: s.location });
                tell(Tell::Sun(sun::place(s.seen(&first, true).0, &first, ASPECT).sun));
                (*stage, *wish, *seen) = (Some(s), None, 0);
            }
            Err(e) => {
                tell(Tell::Trouble(format!("{e:#}")));
            }
        },
    }
}

/// Draws until it's done, or something else is asked for, which comes back (all of it, if it was saving). A picture to keep is finished first.
fn draw(card: &Card, stage: &Stage, w: &Wish, seen: &mut usize, asks: &Receiver<Ask>, tell: &impl Fn(Tell) -> bool) -> Result<Vec<Ask>> {
    let began = std::time::Instant::now();
    let (scene, up) = stage.seen(&w.camera, w.ceiling);
    // it is exposed for the lights as they came: otherwise turning one down would only turn up all the rest
    let changed = w.lamps != w.plain || w.light.haze > 0.0;
    card.recoat(up, scene, &w.coats)?;
    card.relight(up, scene, &w.plain)?;
    let by = meter(card, up, &w.camera, &Light { haze: 0.0, ..w.light.clone() }, if w.moving { [400, 240] } else { w.size })?;
    card.relight(up, scene, &w.lamps)?;
    // (a lamp turned up may bring more than one as it came)
    let can_halve = w.size[0] >= 320 && w.size[1] >= 180;
    let half_size = w.size.map(|s| (s / 2).max(64));
    if w.save.is_none() && can_halve && (w.moving || (w.samples > 4 && w.seconds.is_none_or(|s| s > 0.0))) {
        let mut quick = card.start(up, &w.camera, &w.light, &shot(half_size, by.exposure / w.lamps.loudest()))?;
        let n = if w.moving { w.samples } else { 2 };
        quick.add(n)?;
        let sums = quick.sums()?;
        let picture = develop_with(&sums, w.gain, w.light.dark, Some(by), &w.post, false);
        let far = if w.moving { 1.0 } else { shown_fraction(n, w.samples, began.elapsed().as_secs_f32(), w.seconds, false) };
        if !tell(Tell::Drawn(picture, w.camera.clone(), far)) {
            return Ok(vec![]);
        }
        if let Some(ask) = latest(asks) {
            return Ok(vec![ask]);
        }
        if w.moving {
            return Ok(vec![]);
        }
    }

    let mut job = card.start(up, &w.camera, &w.light, &shot(w.size, by.exposure / w.lamps.loudest()))?;
    let (mut done, mut more) = (0, if w.save.is_some() { 1 } else if w.moving { 2 } else { 4 });
    let mut held: Vec<Ask> = vec![];
    while done < w.samples {
        let n = more.min(w.samples - done);
        job.add(n)?;
        done += n;
        // pictures come further apart as they change less; with a time limit, not much past it (as fast as they've gone so far)
        more = if w.save.is_some() { 1 } else { (done / 2).clamp(2, 48) };
        if let (Some(s), None) = (w.seconds, &w.save) {
            let (gone, each) = (began.elapsed().as_secs_f32(), began.elapsed().as_secs_f32() / done as f32);
            more = more.min((((s - gone) / each.max(1e-6)).ceil() as u32).max(1));
        }
        let last = done == w.samples;
        // cleaning up a big picture takes as long as several samples of it: one to keep is cleaned once
        if w.save.is_some() {
            if !tell(Tell::Saving { done, of: w.samples }) {
                return Ok(vec![]);
            }
            match asks.try_recv() {
                Ok(Ask::Stop) if !last => {
                    tell(Tell::Stopped);
                    return Ok(vec![]);
                }
                Ok(ask) => held.push(ask),
                Err(_) => {}
            }
            if !last {
                continue;
            }
        }
        // (the picture on the screen can be given a time to stop at, though it hasn't got all its samples)
        let late = w.save.is_none() && !last && w.seconds.is_some_and(|s| began.elapsed().as_secs_f32() >= s);
        let sums = job.sums()?;
        let metered = (!last || changed).then_some(by);
        // Only run the CPU OIDN denoiser when saving or when the live preview has settled
        let clean = w.save.is_some() || last || late;
        let picture = develop_with(&sums, w.gain, w.light.dark, metered, &w.post, clean);
        if let (true, Some(to)) = (last, &w.save) {
            // (the window has asked, if there was one)
            keep(&sums, w.gain, w.light.dark, metered, &w.post, &picture, to, (true, false), (scene, &w.coats.props, &w.camera), w.dpi)?;
        }
        let far = shown_fraction(done, w.samples, began.elapsed().as_secs_f32(), w.seconds.filter(|_| w.save.is_none()), late);
        if !tell(Tell::Drawn(picture, w.camera.clone(), far)) {
            return Ok(vec![]);
        }
        if w.save.is_none() {
            if let Some(ask) = latest(asks) {
                return Ok(vec![ask]);
            }
            if !w.moving {
                next_small(card, stage, seen, tell);
            }
            if late {
                break;
            }
        }
    }
    if let Some(to) = &w.save {
        tell(Tell::Saved(to.clone()));
    }
    Ok(held)
}

/// How far a picture on the screen has come, as it is said to the window: of its samples, or of its time, whichever is further;
/// 1 when it's all it will be.
fn shown_fraction(done: u32, samples: u32, elapsed: f32, seconds: Option<f32>, late: bool) -> f32 {
    if late {
        return 1.0;
    }
    let by_time = seconds.map_or(0.0, |s| elapsed / s.max(1e-3));
    let by_samples = done as f32 / samples.max(1) as f32;
    // (until it is all done it isn't quite one)
    if by_samples >= 1.0 { 1.0 } else { by_samples.max(by_time).min(0.99) }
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
        let all = || told.recv_timeout(std::time::Duration::from_secs(400)).expect("an answer");
        let pictures = std::cell::Cell::new(0);
        let next = || loop {
            match all() {
                Tell::Small(..) => pictures.set(pictures.get() + 1),
                Tell::Device(..) => {}
                other => break other,
            }
        };
        ask.send(Ask::Open("scene/nothing.sketchcraft".into())).unwrap();
        assert!(matches!(next(), Tell::Trouble(_)));
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        let Tell::Opened { name, views, roofless: false, .. } = next() else { panic!("not opened") };
        assert_eq!((name.as_str(), views[0].0.as_str()), ("room", "Sofa"));
        let Tell::Sun(sun) = next() else { panic!("no sun") };
        let to = std::env::temp_dir().join(format!("rendercraft-test-{}.png", std::process::id()));
        let wish = |samples, moving, save| Ask::Draw(Box::new(Wish { camera: views[0].1.clone(), light: Light { sun, ..Default::default() }, lamps: Dials::default(), plain: Dials::default(), coats: Coats::default(), post: look::Post::default(), ceiling: true, gain: 1.0, size: [160, 90], dpi: None, samples, seconds: None, moving, save }));
        for _ in 0..5 {
            ask.send(wish(2, true, None)).unwrap();
        }
        ask.send(wish(16, false, Some(to.clone()))).unwrap();
        // asked while it saves: it must wait its turn, not stop it
        ask.send(wish(2, true, None)).unwrap();
        let (mut drawn, mut steps) = (0, 0);
        loop {
            match next() {
                Tell::Drawn(picture, ..) => {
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
        assert!(matches!(next(), Tell::Drawn(..)));
        // and changing one's mind
        ask.send(wish(500, false, Some(to.clone()))).unwrap();
        assert!(matches!(next(), Tell::Saving { .. }));
        ask.send(Ask::Stop).unwrap();
        while !matches!(next(), Tell::Stopped) {}
        assert!(!to.exists());
    }

    #[test]
    fn the_picture_on_the_screen_stops_at_its_samples_or_its_seconds() {
        // (the time comes first when it's further along than the samples are)
        assert_eq!(shown_fraction(5, 20, 1.0, None, false), 0.25);
        assert_eq!(shown_fraction(5, 20, 4.0, Some(8.0), false), 0.5);
        assert_eq!(shown_fraction(15, 20, 1.0, Some(8.0), false), 0.75);
        assert_eq!(shown_fraction(5, 20, 9.0, Some(8.0), false), 0.99);
        assert_eq!(shown_fraction(5, 20, 9.0, Some(8.0), true), 1.0);
        assert_eq!(shown_fraction(20, 20, 1.0, Some(8.0), false), 1.0);
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        drop(card);
        let (tx, told) = std::sync::mpsc::channel();
        let ask = start(move |t| tx.send(t).is_ok());
        let next = || loop {
            match told.recv_timeout(std::time::Duration::from_secs(400)).expect("an answer") {
                Tell::Small(..) | Tell::Device(..) => {}
                other => break other,
            }
        };
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        let Tell::Opened { views, .. } = next() else { panic!("not opened") };
        let Tell::Sun(sun) = next() else { panic!("no sun") };
        let wish = |samples, seconds| Ask::Draw(Box::new(Wish { camera: views[0].1.clone(), light: Light { sun, ..Default::default() }, lamps: Dials::default(), plain: Dials::default(), coats: Coats::default(), post: look::Post::default(), ceiling: true, gain: 1.0, size: [160, 90], dpi: None, samples, seconds, moving: false, save: None }));
        // the samples first: it ends at one
        ask.send(wish(6, Some(3600.0))).unwrap();
        let ends = |at: u32| loop {
            if let Tell::Drawn(_, _, f) = next() {
                if f >= 1.0 {
                    break at;
                }
            }
        };
        assert_eq!(ends(6), 6);
        // the seconds first: no time at all, so it's cut short but is told to be done; and it isn't drawn again
        ask.send(wish(100_000, Some(0.0))).unwrap();
        let mut pictures = 0;
        loop {
            match next() {
                Tell::Drawn(_, _, f) => {
                    pictures += 1;
                    if f >= 1.0 {
                        break;
                    }
                }
                Tell::Trouble(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert_eq!(pictures, 1);
        ask.send(Ask::Stop).unwrap();
    }

    /// What's asked while a picture is saved isn't lost: all of it is done after.
    #[test]
    fn everything_asked_while_a_picture_is_saved_is_kept() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        drop(card);
        let (tx, told) = std::sync::mpsc::channel();
        let ask = start(move |t| tx.send(t).is_ok());
        let next = || loop {
            match told.recv_timeout(std::time::Duration::from_secs(400)).expect("an answer") {
                Tell::Small(..) | Tell::Device(..) => {}
                other => break other,
            }
        };
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        let Tell::Opened { views, .. } = next() else { panic!("not opened") };
        let Tell::Sun(sun) = next() else { panic!("no sun") };
        let to = std::env::temp_dir().join(format!("rendercraft-kept-{}.png", std::process::id()));
        let wish = |samples, save| Ask::Draw(Box::new(Wish { camera: views[0].1.clone(), light: Light { sun, ..Default::default() }, lamps: Dials::default(), plain: Dials::default(), coats: Coats::default(), post: look::Post::default(), ceiling: true, gain: 1.0, size: [160, 90], dpi: None, samples, seconds: None, moving: false, save }));
        ask.send(wish(24, Some(to.clone()))).unwrap();
        // (opening a model finds its sun too) a sun to find, and a model to open, and a picture: the last of them used to be all there was left of it
        ask.send(Ask::Sun { from: views[0].1.clone(), ceiling: true }).unwrap();
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        ask.send(wish(2, None)).unwrap();
        let (mut saved, mut suns, mut opened, mut drawn_after) = (false, 0, 0, false);
        while !(saved && suns == 2 && opened == 1 && drawn_after) {
            match next() {
                Tell::Saved(_) => saved = true,
                Tell::Sun(_) if saved => suns += 1,
                Tell::Opened { .. } if saved => opened += 1,
                Tell::Drawn(..) if saved && opened == 1 => drawn_after = true,
                Tell::Trouble(e) => panic!("{e}"),
                _ => {}
            }
        }
        let _ = std::fs::remove_file(&to);
    }

    /// Several pictures to keep in one go: all of them, counted together, and a stop that keeps what is done.
    #[test]
    fn saves_several_pictures_at_once() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let (tx, told) = std::sync::mpsc::channel();
        let ask = start(move |t| tx.send(t).is_ok());
        let next = || loop {
            match told.recv_timeout(std::time::Duration::from_secs(400)).expect("an answer") {
                Tell::Small(..) | Tell::Drawn(..) | Tell::Device(..) => {}
                other => break other,
            }
        };
        drop(card);
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        let Tell::Opened { views, .. } = next() else { panic!("not opened") };
        let Tell::Sun(sun) = next() else { panic!("no sun") };
        let dir = std::env::temp_dir().join(format!("rendercraft-batch-{}", crate::safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let wish = |samples, name: &str| Wish { camera: views[0].1.clone(), light: Light { sun, ..Default::default() }, lamps: Dials::default(), plain: Dials::default(), coats: Coats::default(), post: look::Post::default(), ceiling: true, gain: 1.0, size: [64, 36], dpi: None, samples, seconds: None, moving: false, save: Some(dir.join(name)) };
        ask.send(Ask::Batch(vec![wish(4, "a.png"), wish(4, "b.png"), wish(4, "c.png")])).unwrap();
        let mut seen = vec![];
        let kept = loop {
            match next() {
                Tell::Saving { done, of } => {
                    assert_eq!(of, 12);
                    seen.push(done);
                }
                Tell::SavedMany(all) => break all,
                Tell::Trouble(e) => panic!("{e}"),
                _ => {}
            }
        };
        assert_eq!(seen, (1..=12).collect::<Vec<_>>());
        assert_eq!(kept, ["a.png", "b.png", "c.png"].map(|n| dir.join(n)));
        assert!(kept.iter().all(|k| image::open(k).unwrap().width() == 64));
        // changing one's mind keeps the ones that are done
        ask.send(Ask::Batch(vec![wish(2, "d.png"), wish(500, "e.png"), wish(2, "f.png")])).unwrap();
        while !matches!(next(), Tell::Saving { done: 3, .. }) {}
        ask.send(Ask::Stop).unwrap();
        while !matches!(next(), Tell::Stopped) {}
        assert!(dir.join("d.png").exists() && !dir.join("e.png").exists() && !dir.join("f.png").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Renders the room before and after a few coats, to a folder named by RENDERCRAFT_MATERIALS, to look at by eye.
    #[test]
    #[ignore = "writes pictures to look at; run with --ignored and RENDERCRAFT_MATERIALS set"]
    fn materials_before_and_after() {
        use crate::trace::{Coat, Coats};
        let Some(dir) = std::env::var_os("RENDERCRAFT_MATERIALS").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let names: Vec<&str> = stage.scene.paints().iter().map(|(id, _)| *id).collect();
        println!("materials: {names:?}");
        let base = Setup { sun: [250.0, 32.0], lamps: true, ..Default::default() };
        let coat = |id: &str, c: Coat, s: &mut Coats| if names.contains(&id) { s.set.insert(id.to_string(), c); };
        let mut coats = Coats::default();
        coat("fabric", Coat { color: Some(Vec3::new(0.02, 0.18, 0.22)), rough: Some(0.9), ..Default::default() }, &mut coats);
        coat("glass", Coat { glass: Some(true), color: Some(Vec3::new(0.3, 0.9, 0.8)), ..Default::default() }, &mut coats);
        coat("brass", Coat { metal: Some(1.0), rough: Some(0.08), ..Default::default() }, &mut coats);
        for (name, setup) in [("before", &base), ("after", &Setup { coats: coats.clone(), ..base.clone() })] {
            let img = still(&card, &stage, &camera, setup, true, [960, 540], 96).unwrap();
            img.save(dir.join(format!("{name}.png"))).unwrap();
        }
    }

    /// Renders the room with and without the finishing touches, to a folder named by RENDERCRAFT_LOOK, to look at by eye.
    #[test]
    #[ignore = "writes pictures to look at; run with --ignored and RENDERCRAFT_LOOK set"]
    fn look_before_and_after() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_LOOK").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let base = Setup { sun: [250.0, 30.0], lamps: true, ..Default::default() };
        let warm = Setup { post: look::Post { warmth: 0.6, contrast: 0.35, bloom: 0.6, ..Default::default() }, ..base.clone() };
        for (name, setup) in [("look-before", &base), ("look-after", &warm)] {
            let img = still(&card, &stage, &camera, setup, true, [960, 540], 96).unwrap();
            img.save(dir.join(format!("{name}.png"))).unwrap();
        }
    }

    /// Renders the room with the floor turned to water, to a folder named by RENDERCRAFT_WATER, to look at by eye.
    #[test]
    #[ignore = "writes pictures to look at; run with --ignored and RENDERCRAFT_WATER set"]
    fn water_before_and_after() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_WATER").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let base = Setup { sun: [250.0, 22.0], lamps: true, ..Default::default() };
        let mut flooded = base.clone();
        // the oak floor becomes a still-ish pool: see-through, reflective, gently rippled, tinted a watery green
        flooded.coats.set.insert("oak floor".into(), crate::trace::Coat { ripple: Some(0.3), color: Some(glam::vec3(0.02, 0.06, 0.07)), ..Default::default() });
        for (name, setup) in [("water-before", &base), ("water-after", &flooded)] {
            let img = still(&card, &stage, &camera, setup, true, [960, 540], 128).unwrap();
            img.save(dir.join(format!("{name}.png"))).unwrap();
        }
    }

    /// Renders the room under each named sky, to a folder named by RENDERCRAFT_SKY, to look at by eye.
    #[test]
    #[ignore = "writes pictures to look at; run with --ignored and RENDERCRAFT_SKY set"]
    fn weather_before_and_after() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_SKY").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        for (name, w) in crate::weather::SKIES {
            let setup = Setup { sun: [250.0, 28.0], lamps: true, weather: w, ..Default::default() };
            let img = still(&card, &stage, &camera, &setup, true, [960, 540], 128).unwrap();
            img.save(dir.join(format!("sky-{}.png", name.replace(' ', "-")))).unwrap();
        }
    }

    /// Renders the open sky from outside under each sky, to RENDERCRAFT_SKY, so the clouds themselves can be looked at.
    #[test]
    #[ignore = "writes pictures to look at; run with --ignored and RENDERCRAFT_SKY set"]
    fn sky_dome() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_SKY").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let eye = glam::vec3(26.0, -26.0, 10.0);
        let camera = Camera { eye, target: eye + glam::vec3(-0.5, 0.5, 0.25), fov: 60.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        for (name, w) in crate::weather::SKIES {
            let setup = Setup { sun: [250.0, 30.0], weather: w, ..Default::default() };
            let img = still(&card, &stage, &camera, &setup, true, [960, 540], 64).unwrap();
            img.save(dir.join(format!("dome-{}.png", name.replace(' ', "-")))).unwrap();
        }
    }

    /// A panorama is a 2:1 picture whose left and right edges meet, so it wraps all the way round with no seam.
    #[test]
    fn a_panorama_wraps_all_the_way_round() {
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let setup = Setup { sun: [250.0, 28.0], lamps: true, ..Default::default() };
        let img = panorama(&card, &stage, &camera, &setup, 128, 24).unwrap();
        assert_eq!((img.width(), img.height()), (256, 128));
        // the first and last columns are neighbours on the sphere, so they look about the same
        let diff: f32 = (0..img.height())
            .map(|y| img.get_pixel(0, y).0.iter().zip(&img.get_pixel(img.width() - 1, y).0).map(|(p, q)| (f32::from(*p) - f32::from(*q)).abs()).sum::<f32>())
            .sum::<f32>()
            / (img.height() * 3) as f32;
        assert!(diff < 16.0, "the panorama's edges should meet, but the mean difference across them was {diff}");
    }

    /// Renders a panorama of the room and writes the web page beside it, under RENDERCRAFT_PANO, to open and look around.
    #[test]
    #[ignore = "writes a panorama to look at; run with --ignored and RENDERCRAFT_PANO set"]
    fn panorama_to_look_at() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_PANO").map(PathBuf::from) else { return };
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        std::fs::create_dir_all(&dir).unwrap();
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let setup = Setup { sun: [250.0, 28.0], lamps: true, ..Default::default() };
        let img = panorama(&card, &stage, &camera, &setup, 1024, 128).unwrap();
        img.save(dir.join("pano.png")).unwrap();
        crate::pano::save(&img, &dir.join("pano.html")).unwrap();
    }

    /// Water ripples drift with the time, so the same view a moment later is not the same picture.
    #[test]
    fn water_ripples_move_with_time() {
        let Ok(card) = Card::open() else { return println!("no graphics card here") };
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let (scene, up) = stage.seen(&camera, true);
        let setup = Setup { sun: [250.0, 22.0], lamps: true, coats: Coats { set: [("oak floor".into(), crate::trace::Coat { ripple: Some(0.6), ..Default::default() })].into(), ..Default::default() }, ..Default::default() };
        card.recoat(up, scene, &setup.coats).unwrap();
        let light = setup.light();
        let frame = |time: f32| {
            let mut job = card.start(up, &camera, &light, &Shot { width: 240, height: 135, bounces: 6, cap: f32::MAX, seed: 1, time, pano: false }).unwrap();
            job.add(24).unwrap();
            job.sums().unwrap().clean()
        };
        let (a, b) = (frame(0.0), frame(2.5));
        let moved = a.iter().zip(&b).filter(|(x, y)| (**x - **y).length() > 0.05).count();
        assert!(moved > 200, "the water should look different as it ripples over time, but only {moved} pixels changed");
    }

    /// A film changes smoothly, in light and in view, and one that's stopped leaves nothing.
    #[test]
    fn films_are_shot_and_stopped() {
        use crate::film::Move;
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let camera = stage.views[0].1.clone();
        let setup = Setup { sun: [250.0, 30.0], lamps: true, ..Default::default() };
        let mut film = Film { length: 3.0, ..Default::default() };
        film.go(camera.clone(), Move::TrackRight, |p, d| stage.scene.bvh.hit(p, d).map_or(f32::MAX, |h| h.0));
        film.day(&setup);
        let dir = std::env::temp_dir().join(format!("rendercraft-shoot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let take = Take { film, camera, setup, ceiling: true, size: [160, 90], samples: 8, to: dir.join("day.gif"), replace: false, codec: crate::codec::Codec::default() };
        let (mut shown, mut last) = (vec![], 0);
        assert!(shoot(&card, &stage, &take, |done, of, p| {
            assert!(done >= last && of == take.frames() * 8);
            last = done;
            shown.extend(p);
            true
        }).unwrap());
        assert_eq!(shown.len(), take.frames() as usize);
        let mean = |p: &RgbImage| p.as_raw().iter().map(|c| f32::from(*c)).sum::<f32>() / p.as_raw().len() as f32;
        let all: Vec<f32> = shown.iter().map(mean).collect();
        let most = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        // (a card that's only software, as on the Linux machines that test this, draws it a little differently: 17)
        assert!(most < 20.0 && all.iter().all(|m| *m > 8.0), "{all:.0?}");
        assert!(take.to.exists());
        let never = Take { to: dir.join("never.mp4"), ..take };
        assert!(!shoot(&card, &stage, &never, |done, _, _| done < 20).unwrap());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Each light does what its dial says, and only that. With RENDERCRAFT_LOOK set to a folder, the pictures are kept there.
    #[test]
    fn lights_do_as_they_are_told() {
        use crate::trace::{shade, Dial, Own, GROUND};
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let stage = Stage::open(&card, Path::new("scene/room.sketchcraft"), None).unwrap();
        let s = &stage.scene;
        let names: Vec<&str> = s.fixtures.iter().map(|f| f.name.as_str()).collect();
        let lamp = |n: &str| s.fixtures.iter().find(|f| f.name == n).unwrap_or_else(|| panic!("no {n} in {names:?}"));
        let (floor, table) = (lamp("Floor lamp"), lamp("Table lamp"));
        assert_eq!(names.iter().filter(|n| n.contains("andle")).count(), 3, "{names:?}");
        // its pole is part of it, and nothing else is
        let low = |f: &crate::trace::Fixture| s.bvh.tris.iter().filter(|t| s.part_of[t.id as usize] != GROUND && s.fixtures[s.part_of[t.id as usize] as usize].key == f.key).map(|t| t.a.z).fold(f32::MAX, f32::min);
        assert!(low(floor) < 0.1 && low(table) > 0.3, "{} {}", low(floor), low(table));

        let keep = std::env::var_os("RENDERCRAFT_LOOK").map(PathBuf::from);
        let size = if keep.is_some() { [960, 540] } else { [160, 90] };
        let camera = &stage.views[0].1;
        let shown = |name: &str, dials: Dials, haze: f32, height: f32| {
            let light = Light { haze, ..sun::light(250.0, height) };
            let w = Wish { camera: camera.clone(), light, lamps: dials, plain: Dials::default(), coats: Coats::default(), post: look::Post::default(), ceiling: true, gain: 1.0, size, dpi: None, samples: if keep.is_some() { 64 } else { 16 }, seconds: None, moving: false, save: None };
            let (_tx, asks) = std::sync::mpsc::channel();
            let last = std::cell::RefCell::new(None);
            let mut seen = usize::MAX;
            draw(&card, &stage, &w, &mut seen, &asks, &|t| {
                if let Tell::Drawn(p, ..) = t {
                    *last.borrow_mut() = Some(p);
                }
                true
            }).unwrap();
            let p = last.into_inner().unwrap();
            if let Some(k) = &keep {
                p.save(k.join(format!("{name}.png"))).unwrap();
            }
            let n = (p.width() * p.height()) as f32;
            p.pixels().fold(Vec3::ZERO, |sum, p| sum + Vec3::from(p.0.map(f32::from)) / n)
        };
        let set = |of: &[(u64, Dial)]| Dials { set: of.iter().copied().collect(), ..Default::default() };
        let d = Dial::default();
        let usual = shown("usual", set(&[]), 0.0, sun::NIGHT);
        let off = shown("floor-off", set(&[(floor.key, Dial { on: false, ..d })]), 0.0, sun::NIGHT);
        let cool = shown("cool", set(&[(floor.key, Dial { kelvin: 6500.0, ..d }), (table.key, Dial { kelvin: 6500.0, ..d })]), 0.0, sun::NIGHT);
        let bright = shown("bright", set(&[(table.key, Dial { stops: 3.0, ..d })]), 0.0, sun::NIGHT);
        let smoky = shown("smoky", set(&[]), 0.1, sun::NIGHT);
        let top = Vec3::new(2.4, 2.6, 2.3);
        let spot = |at: Vec3, colour| Own::new(at, Dial { beam: Some(34.0), aim: Some(Vec3::new(2.6, 2.4, 0.4)), colour: Some(colour), stops: 2.0, ..d });
        let off2 = Dial { on: false, ..d };
        let staged = Dials { set: [(floor.key, off2), (table.key, off2)].into(), own: vec![spot(top, Vec3::new(1.0, 0.05, 0.3)), spot(top - Vec3::X * 1.6, Vec3::new(0.05, 0.25, 1.0)), spot(top + Vec3::X * 1.6, Vec3::new(1.0, 0.5, 0.05))], groups: vec![] };
        let stagey = shown("stage", staged, 0.12, sun::NIGHT);
        shown("sunbeams", set(&[]), 0.05, 26.0);
        assert!(usual.length() > off.length() * 1.1 && off.length() > 5.0, "{usual} {off}");
        assert!(cool.z / cool.x > usual.z / usual.x * 1.2, "{cool} {usual}");
        assert!(bright.length() > usual.length() * 1.2, "{bright} {usual}");
        assert!((smoky - usual).length() > 1.0 && stagey.length() > 1.0);
        // a bulb in the fruit bowl makes it glow, though nobody called it a lamp
        let aim = |to: Vec3| [camera.eye, (to - camera.eye).normalize()];
        let vase = s.bvh.tris.iter().map(|t| t.a).filter(|p| p.x > 4.5 && p.z > 0.1 && p.z < 0.3).max_by(|a, b| a.x.total_cmp(&b.x)).map(|p| [p + Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0).normalize()]);
        let found = [Some(aim(Vec3::new(2.4, 2.5, 0.47))), vase].into_iter().flatten().find_map(|ray| shade(s, ray)).expect("something small");
        let (tris, within) = found;
        assert!(tris.len() > 4 && (within.hi - within.lo).max_element() < 1.5);
        let own = Own { shade: Some(within.clone()), ..Own::new((within.lo + within.hi) * 0.5, Dial { stops: 2.0, ..d }) };
        let glows = shown("bulb", Dials { own: vec![own], ..Default::default() }, 0.0, sun::NIGHT);
        assert!((glows - usual).length() > 0.3, "{glows} {usual}");
        shown("lamp-beam", set(&[(table.key, Dial { beam: Some(60.0), ..d })]), 0.0, sun::NIGHT);
        // a panel on the back wall shines into the room, and is seen; turned round it does neither
        let sheet = |u: Vec3| Dials { own: vec![Own { panel: Some([u, Vec3::Z * 0.3]), ..Own::new(Vec3::new(3.2, 4.3, 1.5), d) }], ..Default::default() };
        let on = shown("panel", sheet(Vec3::X * 0.5), 0.0, sun::NIGHT);
        let away = shown("panel-away", sheet(Vec3::X * -0.5), 0.0, sun::NIGHT);
        assert!((on - away).length() > 2.0, "{on} {away}");
        let globe = shown("globe", Dials { own: vec![Own { radius: 0.12, ..Own::new(Vec3::new(2.6, 2.4, 1.5), d) }], ..Default::default() }, 0.0, sun::NIGHT);
        assert!(globe.length() > usual.length() * 1.05);
        // and back again
        assert!((shown("again", set(&[]), 0.0, sun::NIGHT) - usual).length() < 0.5);
    }

    #[test]
    fn switching_device_reopens_the_open_model() {
        let Ok(_) = Card::open() else { return println!("no graphics card here: not tested") };
        let (tx, told) = std::sync::mpsc::channel();
        let ask = start(move |t| tx.send(t).is_ok());
        let next = || told.recv_timeout(std::time::Duration::from_secs(400)).expect("an answer");
        assert!(matches!(next(), Tell::Device(_)));
        ask.send(Ask::Open("scene/room.sketchcraft".into())).unwrap();
        while !matches!(next(), Tell::Sun(_)) {}
        ask.send(Ask::Device(None)).unwrap();
        let mut got_device = false;
        let mut got_opened = false;
        while !(got_device && got_opened) {
            match next() {
                Tell::Device(_) => got_device = true,
                Tell::Opened { name, .. } => {
                    assert_eq!(name, "room");
                    got_opened = true;
                }
                Tell::Trouble(e) => panic!("{e}"),
                _ => {}
            }
        }
        while !matches!(next(), Tell::Sun(_)) {}
    }
}
