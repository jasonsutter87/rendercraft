//! The tracer's side of the graphics card: sends the scene, and asks for samples a piece at a time (the card also draws the
//! screen, and Windows stops one that is busy for 2 seconds). Grown from SketchCraft's pt/gpu.rs.

use super::lights::{self, Dials, Own, MOST_OWN};
use super::placed::{self, Copy, Shape};
use super::{Bvh, Camera, Coats, Corners, Decal, Kind, Lamp, Light, Mat, Picture, Scene, Shot, Sums, MOST_DECALS};
use crate::skies;
use anyhow::{bail, ensure, Context, Result};
use glam::{Vec3, Vec4};
use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long one piece of work should keep the card.
const PIECE: Duration = Duration::from_millis(60);
/// A piece that takes longer than this is given up on.
const GIVE_UP: Duration = Duration::from_secs(60);
const NONE: u32 = u32::MAX;
/// How many boxes the shader can put aside on its way down: its `stack`.
const STACK: usize = 64;

pub struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    /// the first thing that went wrong
    trouble: Arc<Mutex<Option<String>>>,
    pub name: String,
    /// the sky a person picked last, as it was when it was read
    picked: Mutex<Option<(skies::From, Option<SystemTime>, Environment)>>,
}

/// A scene in the card's memory.
impl Uploaded {
    /// Whether the model brought its own picture of the sky.
    pub fn has_sky(&self) -> bool {
        self.environment.params[0] > 0.0
    }
}

pub struct Uploaded {
    environment: Environment,
    /// boxes, triangles, their corners, materials (and pictures' places, and lamps), and pictures: the model's, and after
    /// them those of each shape that has been placed
    tables: RefCell<[wgpu::Buffer; 5]>,
    triangles: u32,
    /// how many, and where in the table of materials
    lamps: [Cell<u32>; 2],
    /// how many of them, the first ones, are seen themselves
    bare: Cell<u32>,
    /// how the lights are set
    dials: RefCell<Dials>,
    /// which materials a person has changed
    coats: RefCell<Coats>,
    /// triangles that are made of something else for now: shades with a bulb put in
    shades: RefCell<Vec<usize>>,
    /// pictures laid on surfaces, and as the shader has them, with the placed things after them
    decals: RefCell<(Vec<Decal>, wgpu::Buffer)>,
    /// the shapes that are on the card, and where the boxes of each start
    shapes: RefCell<Vec<(Arc<Shape>, u32)>>,
    /// the middle of the model
    middle: Vec3,
    /// how much of each table is the model's own (bytes)
    own: [u64; 5],
    /// the placed things as the shader has them, and how many rows of that are their tree
    placed: RefCell<(Vec<[u32; 4]>, u32)>,
    /// the lawns they were placed with last, and what grew in them here
    grown: RefCell<crate::props::Grown>,
}

impl Uploaded {
    /// How far one sees through the air. Usually it hides where the ground ends; with mountains round the model it's clearer,
    /// so that they're seen too.
    fn air(&self, usual: f32) -> f32 {
        let far = self.coats.borrow().props.lands.iter().filter(|l| !l.hidden).map(|l| l.at.distance(self.middle) + l.wide * 0.5).fold(0.0, f32::max);
        if usual > 0.0 { (far * 1.5).clamp(usual, usual.max(2500.0)) } else { usual }
    }
}

/// A picture being drawn.
pub struct Job<'a> {
    card: &'a Card,
    group: wgpu::BindGroup,
    params: wgpu::Buffer,
    sums: wgpu::Buffer,
    back: wgpu::Buffer,
    fixed: Vec<[f32; 4]>,
    shot: Shot,
    samples: u32,
    /// pixels x samples a piece holds, as last found
    pace: f64,
}

/// The futures here are done when they are made (only a browser's take time).
fn now<T>(f: impl std::future::Future<Output = T>) -> T {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
        std::thread::yield_now();
    }
}

fn bits(v: u32) -> f32 {
    f32::from_bits(v)
}
/// Plain numbers as bytes, as the card reads them.
fn bytes(v: &[[f32; 4]]) -> Vec<u8> {
    v.iter().flatten().flat_map(|x| x.to_bits().to_le_bytes()).collect()
}
/// Decals as the shader reads them: how many, then four rows of four for each, then their pictures, a texel (sRGB and
/// how solid, a byte each) to a number.
fn decal_rows(of: &[Decal], (placed, tree): &(Vec<[u32; 4]>, u32)) -> Vec<u32> {
    let shown: Vec<(&Decal, image::RgbaImage)> = of.iter().take(MOST_DECALS).filter_map(|d| Some((d, d.read()?))).collect();
    let mut out = vec![shown.len() as u32, 0, 0, 0];
    let mut at = (1 + 4 * shown.len()) as u32 * 4;
    let row = |v: Vec3, w: u32| [v.x.to_bits(), v.y.to_bits(), v.z.to_bits(), w];
    for (d, p) in &shown {
        let (w, h) = p.dimensions();
        // (across and up, so far that a dot with them is -0.5 to 0.5 over the picture)
        let [u, v] = d.sides(w as f32 / h as f32);
        out.extend(row(d.at, w));
        out.extend(row(u / u.length_squared(), h));
        out.extend(row(v / v.length_squared(), at));
        out.extend(row(d.facing.normalize_or(Vec3::Z), 0));
        at += w * h;
    }
    for (_, p) in &shown {
        out.extend(p.pixels().map(|c| u32::from_le_bytes(c.0)));
    }
    if !placed.is_empty() {
        out.resize(out.len().next_multiple_of(4), 0);
        let starts = out.len() as u32 / 4;
        (out[1], out[2]) = (starts, starts + tree);
        out.extend(placed.iter().flatten());
    }
    out
}

/// Boxes and triangles as the shader reads them, when `boxes` and `tris` of them are there already and the materials start at
/// `mats`: three tables.
fn tree_rows(of: &Bvh, corners: &[Corners], boxes: u32, tris: u32, mats: u32) -> [Vec<[f32; 4]>; 3] {
    let nodes = of.nodes.iter().flat_map(|n| [v4(n.b.lo, bits(n.start + if n.count > 0 { tris } else { boxes })), v4(n.b.hi, bits(n.count))]).collect();
    let all = of.tris.iter().flat_map(|t| [v4(t.a, bits(t.mat + mats)), v4(t.e1, 0.0), v4(t.e2, 0.0)]).collect();
    let corners = of.tris.iter().flat_map(|t| {
        let c = &corners[t.id as usize];
        [v4(c.normals[0], c.uv[0].x), v4(c.normals[1], c.uv[0].y), v4(c.normals[2], c.uv[1].x), [c.uv[1].y, c.uv[2].x, c.uv[2].y, 0.0]]
    });
    [nodes, all, corners.collect()]
}

/// Pictures as the shader reads them: a row for each, that says where it starts (`at` numbers are there already), and the texels.
fn picture_rows(of: &[Picture], mut at: u32) -> Result<(Vec<[f32; 4]>, Vec<u8>)> {
    let (mut rows, mut texels) = (vec![], Vec::new());
    for p in of {
        rows.push([bits(at), bits(p.w), bits(p.h), 0.0]);
        at = at.checked_add(p.px.len() as u32).context("the pictures on this model are too big")?;
        let part = |v: f32| (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
        texels.extend(p.px.iter().flat_map(|c| [part(c.x), part(c.y), part(c.z), 0]).flat_map(u16::to_le_bytes));
    }
    Ok((rows, texels))
}

fn v4(v: Vec3, w: f32) -> [f32; 4] {
    [v.x, v.y, v.z, w]
}

/// How many materials there's room for: one more for each shade a bulb may be put in.
fn places(s: &Scene) -> usize {
    s.mats.len() + MOST_OWN
}

/// How much slower light is in glass.
const BENDS: f32 = 1.5;

/// A material as the shader reads it, in a table that starts with `of` of them.
fn mat_rows(m: &Mat, of: usize) -> [[f32; 4]; 4] {
    mat_rows_from(m, of as u32 * 4)
}

/// The same, when the pictures' places start at the row `pictures`.
fn mat_rows_from(m: &Mat, pictures: u32) -> [[f32; 4]; 4] {
    let pic = |i: Option<u32>| bits(i.map_or(NONE, |i| pictures + i));
    let kind = match m.kind {
        Kind::Solid => 0,
        Kind::Glass => 1,
        Kind::Light => 2,
    };
    // (glass has no sheen: how much it bends light is there, 0 for a pane)
    let sheen = match m.kind {
        Kind::Glass if m.solid && m.ripple == 0.0 => BENDS,
        Kind::Glass => 0.0,
        _ => m.sheen,
    };
    [v4(m.color, m.rough), [m.metal, bits(kind), pic(m.picture), m.bumps], [pic(m.rough_map), pic(m.metal_map), pic(m.normal_map), m.through], [sheen, m.glow, m.ripple, m.caustics]]
}

/// The lamps that shine, as the shader reads them, and how many. `at`: where in the table they go; a lamp's profile comes
/// after all of them, `STEPS` numbers four to a row.
fn lamp_rows(of: &[Lamp], at: u32) -> (u32, Vec<[f32; 4]>) {
    let lamps: Vec<(&Lamp, f32)> = of.iter().map(|l| (l, l.power())).filter(|l| l.1 > 0.0 && l.1.is_finite()).collect();
    let all: f32 = lamps.iter().map(|l| l.1).sum();
    let mut so_far = 0.0;
    let mut curves: Vec<[f32; 4]> = vec![];
    let after = at + lamps.len() as u32 * 4;
    let rows: Vec<[f32; 4]> = lamps.iter().enumerate().flat_map(|(i, (l, power))| {
        let chance = power / all;
        so_far = if i + 1 == lamps.len() { 2.0 } else { so_far + chance };
        match l {
            Lamp::Ball { at, radius, light } => [v4(*at, 0.0), v4(Vec3::X, so_far), v4(Vec3::Y, chance), v4(*light, *radius)],
            Lamp::Beam { at, radius, to, cos, light } => [v4(*at, 2.0), v4(*to, so_far), [*cos, 0.0, 0.0, chance], v4(*light, *radius)],
            Lamp::Globe { at, radius, light } => [v4(*at, 4.0), v4(Vec3::X, so_far), v4(Vec3::Y, chance), v4(*light, *radius)],
            Lamp::Panel { a, e1, e2, light } => [v4(*a, 3.0), v4(*e1, so_far), v4(*e2, chance), v4(*light, e1.cross(*e2).length())],
            Lamp::Face { a, e1, e2, light } => [v4(*a, 1.0), v4(*e1, so_far), v4(*e2, chance), v4(*light, e1.cross(*e2).length() * 0.5)],
            Lamp::Shaped { at, radius, aim, profile, light } => {
                let starts = after + curves.len() as u32;
                curves.extend(profile.curve().chunks(4).map(|c| [c[0], c[1], c[2], c[3]]));
                [v4(*at, 5.0), v4(*aim, so_far), [bits(starts), 0.0, 0.0, chance], v4(*light, *radius)]
            }
        }
    }).collect();
    (lamps.len() as u32, [rows, curves].concat())
}

/// Shared by the open and closed versions of a room. A zero width selects the procedural sky.
#[derive(Clone)]
pub struct Environment {
    pixels: wgpu::Buffer,
    params: [f32; 4],
}

/// Linear radiance and a cumulative distribution over pixels. Weight each latitude by its solid
/// angle so a bright patch near a pole doesn't get sampled as often as one on the equator.
fn sky_pixels(hdr: sketchcraft::hdri::Hdr, strength: f32) -> Vec<[f32; 4]> {
    let mut pixels = Vec::with_capacity(hdr.px.len());
    let mut total = 0.0;
    for (y, row) in hdr.px.chunks_exact(hdr.w).enumerate() {
        let area = (std::f64::consts::PI * (y as f64 + 0.5) / hdr.h as f64).sin();
        for c in row {
            // Keep extreme RGBE exponents finite through weighting and shading.
            let rgb = (Vec3::from_array(c.to_array()) * strength).min(Vec3::splat(1e15));
            total += area * rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722)) as f64;
            pixels.push(v4(rgb, total as f32));
        }
    }
    let end = total as f32;
    if end > 0.0 {
        for pixel in &mut pixels {
            pixel[3] /= end;
        }
    }
    pixels
}

/// The card a person chose, by name (this run's; else the RENDERCRAFT_GPU variable, which is how commands and scripts say it).
static PREFERRED: Mutex<Option<String>> = Mutex::new(None);

/// Choose which card `Card::open` uses; none is the fastest there is. If it isn't there, the fastest is used all the same.
pub fn prefer(name: Option<String>) {
    *PREFERRED.lock().unwrap_or_else(|e| e.into_inner()) = name.filter(|n| !n.trim().is_empty());
}

fn wanted() -> Option<String> {
    let said = PREFERRED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    said.or_else(|| std::env::var("RENDERCRAFT_GPU").ok().filter(|n| !n.trim().is_empty()))
}

fn instance() -> wgpu::Instance {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::METAL | wgpu::Backends::DX12 | wgpu::Backends::VULKAN;
    desc.flags = wgpu::InstanceFlags::empty();
    wgpu::Instance::new(desc)
}

/// The cards, each by a name to pick it with: the card's own, and when the same one shows up through two ways of reaching it, which.
fn labelled(instance: &wgpu::Instance) -> Vec<(String, wgpu::Adapter)> {
    let all = now(instance.enumerate_adapters(wgpu::Backends::METAL | wgpu::Backends::DX12 | wgpu::Backends::VULKAN));
    let infos: Vec<wgpu::AdapterInfo> = all.iter().map(|a| a.get_info()).collect();
    all.into_iter().zip(&infos).map(|(a, i)| (if infos.iter().filter(|o| o.name == i.name).count() > 1 { format!("{} ({:?})", i.name, i.backend) } else { i.name.clone() }, a)).collect()
}

/// The names of the graphics cards in this computer, to choose from.
pub fn cards() -> Vec<String> {
    labelled(&instance()).into_iter().map(|c| c.0).collect()
}

/// Which of `names` is meant by `want`: the same name (capitals don't matter), else the first that has it in its name.
pub fn pick(names: &[String], want: &str) -> Option<usize> {
    let want = want.trim().to_lowercase();
    let low: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    low.iter().position(|n| *n == want).or_else(|| (!want.is_empty()).then(|| low.iter().position(|n| n.contains(&want))).flatten())
}

impl Card {
    /// The card that was chosen, if one was and it's here and works; else the fastest card here (a computer without one has a
    /// (slow) stand-in on most systems).
    pub fn open() -> Result<Card> {
        let Some(want) = wanted() else { return Card::open_on(None) };
        Card::open_on(Some(&want)).or_else(|e| {
            eprintln!("couldn't use the graphics card \"{want}\" ({e:#}): using the usual one");
            Card::open_on(None)
        })
    }

    fn open_on(want: Option<&str>) -> Result<Card> {
        let instance = instance();
        let ask = |fallback| now(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, force_fallback_adapter: fallback, ..Default::default() }));
        let chosen = want.map(|w| {
            let mut all = labelled(&instance);
            pick(&all.iter().map(|c| c.0.clone()).collect::<Vec<_>>(), w).map(|i| all.swap_remove(i).1).with_context(|| format!("there is no graphics card called \"{w}\""))
        });
        let adapter = match chosen {
            Some(found) => found?,
            None => ask(false).or_else(|_| ask(true)).context("this computer has no graphics card RenderCraft can use")?,
        };
        let has = adapter.limits();
        let limits = wgpu::Limits { max_buffer_size: has.max_buffer_size, max_storage_buffer_binding_size: has.max_storage_buffer_binding_size, ..Default::default() };
        let (device, queue) = now(adapter.request_device(&wgpu::DeviceDescriptor { label: Some("render"), required_limits: limits, ..Default::default() })).context("the graphics card wouldn't start")?;
        let trouble = Arc::new(Mutex::new(None::<String>));
        let note = |t: &Arc<Mutex<Option<String>>>, what: String| {
            t.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(what);
        };
        let (a, b) = (trouble.clone(), trouble.clone());
        device.on_uncaptured_error(Arc::new(move |e| note(&a, e.to_string())));
        device.set_device_lost_callback(move |_, why| note(&b, why));
        let source = wgpu::ShaderModuleDescriptor { label: Some("trace"), source: wgpu::ShaderSource::Wgsl(include_str!("trace.wgsl").into()) };
        // SAFETY: the shader is ours, every index in it comes from the tables `upload` makes (or is held to their size), and
        // its loops end. The checks this leaves out cost a good part of the time.
        let module = unsafe { device.create_shader_module_trusted(source, wgpu::ShaderRuntimeChecks::unchecked()) };
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("trace"), layout: None, module: &module, entry_point: Some("main"), compilation_options: Default::default(), cache: None });
        let card = Card { device, queue, pipeline, trouble, name: adapter.get_info().name, picked: Mutex::default() };
        card.fine()?;
        Ok(card)
    }

    fn fine(&self) -> Result<()> {
        match &*self.trouble.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(what) => bail!("the graphics card: {what}"),
            None => Ok(()),
        }
    }

    fn buffer(&self, data: &[u8], usage: wgpu::BufferUsages) -> Result<wgpu::Buffer> {
        let size = data.len().max(16).next_multiple_of(16) as u64;
        let most = self.device.limits().max_storage_buffer_binding_size as u64;
        ensure!(size <= most, "this model is too big for the graphics card: it needs {} MB in one piece, and {} MB fits", size >> 20, most >> 20);
        let b = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        self.queue.write_buffer(&b, 0, data);
        Ok(b)
    }

    pub fn environment(&self, map: Option<&sketchcraft::model::Hdri>) -> Result<Environment> {
        use sketchcraft::hdri::{decode_data, parse};
        let (pixels, params) = if let Some(map) = map {
            let hdr = decode_data(&map.data).and_then(|data| parse(&data)).context("could not read the model’s HDRI")?;
            // Guard a degenerate map: sky_pixels would otherwise divide by the height and
            // chunk the pixels by a zero width (which panics). A clear error beats a crash.
            ensure!(hdr.w > 0 && hdr.h > 0, "the model’s HDRI has no pixels");
            let params = [hdr.w as f32, hdr.h as f32, map.rotation.to_radians(), 0.0];
            (sky_pixels(hdr, map.strength), params)
        } else {
            (vec![[0.0; 4]], [0.0; 4])
        };
        Ok(Environment { pixels: self.buffer(&bytes(&pixels), wgpu::BufferUsages::STORAGE)?, params })
    }

    /// The sky a person picked, read again only if it's another one, or its file has changed.
    fn picked(&self, from: &skies::From) -> Result<Environment> {
        let changed = match from {
            skies::From::File(p) => p.metadata().and_then(|m| m.modified()).ok(),
            skies::From::Ready(_) => None,
        };
        let mut last = self.picked.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, _, e)) = last.as_ref().filter(|l| l.0 == *from && l.1 == changed) {
            return Ok(e.clone());
        }
        // (the last one goes first: two may be more than fits)
        *last = None;
        let hdr = from.read()?;
        let params = [hdr.w as f32, hdr.h as f32, 0.0, 0.0];
        let e = Environment { pixels: self.buffer(&bytes(&sky_pixels(hdr, 1.0)), wgpu::BufferUsages::STORAGE)?, params };
        self.fine()?;
        *last = Some((from.clone(), changed, e.clone()));
        Ok(e)
    }

    pub fn upload(&self, s: &Scene, environment: &Environment) -> Result<Uploaded> {
        ensure!(s.bvh.depth() <= STACK, "this model is nested too deep to draw");
        let [nodes, tris, corners] = tree_rows(&s.bvh, &s.corners, 0, 0, 0);
        // the pictures' places come after the materials (4 entries each) in the same table
        let mut mats: Vec<[f32; 4]> = s.mats.iter().flat_map(|m| mat_rows(m, places(s))).collect();
        mats.resize(places(s) * 4, [0.0; 4]);
        let (rows, texels) = picture_rows(&s.pictures, 0)?;
        mats.extend(rows);
        let lamps_at = mats.len() as u32;
        let (lamps, rows) = lamp_rows(&s.lamps, lamps_at);
        mats.extend(rows);
        // (room for all of them, and for those added by hand; a beam may be a second one)
        // (and room for a profile for each light that could have one)
        mats.resize(lamps_at as usize + (s.lamps.len() + s.fixtures.len() + 2 * MOST_OWN) * 4 + (s.fixtures.len() + MOST_OWN) * super::profile::STEPS / 4, [0.0; 4]);
        // (copied from, when shapes are added after them)
        let st = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC;
        let tables = [self.buffer(&bytes(&nodes), st)?, self.buffer(&bytes(&tris), st)?, self.buffer(&bytes(&corners), st)?, self.buffer(&bytes(&mats), st)?, self.buffer(&texels, st)?];
        self.fine()?;
        // (the ground goes as far each way from the model)
        let middle = s.bvh.nodes.first().map_or(Vec3::ZERO, |n| (n.b.lo + n.b.hi) * 0.5);
        Ok(Uploaded { environment: environment.clone(), middle, own: std::array::from_fn(|i| tables[i].size()), tables: RefCell::new(tables), shapes: Default::default(), placed: Default::default(), grown: Default::default(), triangles: s.bvh.tris.len() as u32, lamps: [Cell::new(lamps), Cell::new(lamps_at)], bare: Cell::new(0), dials: Default::default(), coats: Default::default(), shades: Default::default(), decals: RefCell::new((vec![], self.buffer(&[0; 16], st)?)) })
    }

    /// Places things in a scene that's already there: `all` of them, instead of those that were. A shape is sent the first time
    /// it's used, and stays; after that, moving things about is quick. (One that nothing else has any more, such as a hill that
    /// has since been changed, goes when the next new one comes.)
    pub fn place(&self, up: &Uploaded, all: &[Copy]) -> Result<()> {
        let mut shapes = up.shapes.borrow_mut();
        let there = |shapes: &[(Arc<Shape>, u32)], s: &Arc<Shape>| shapes.iter().find(|x| Arc::ptr_eq(&x.0, s)).map(|x| x.1);
        let mut new: Vec<&Arc<Shape>> = vec![];
        let fresh = all.iter().any(|c| c.sound() && there(&shapes, &c.shape).is_none());
        let begin_anew = fresh && shapes.iter().any(|s| Arc::strong_count(&s.0) == 1);
        if begin_anew {
            shapes.clear();
        }
        for c in all.iter().filter(|c| c.sound()) {
            if there(&shapes, &c.shape).is_none() && !new.iter().any(|n| Arc::ptr_eq(n, &c.shape)) {
                ensure!(c.shape.bvh.depth() <= STACK, "one of the things placed here is nested too deep to draw");
                new.push(&c.shape);
            }
        }
        if !new.is_empty() {
            let mut tables = up.tables.borrow_mut();
            let mut more: [Vec<u8>; 5] = Default::default();
            // (every table is a whole number of rows: how many are there, with those to come)
            let had: [u64; 5] = std::array::from_fn(|i| if begin_anew { up.own[i] } else { tables[i].size() });
            let rows = |more: &[Vec<u8>; 5], i: usize| (had[i] + more[i].len() as u64) / 16;
            let mut roots = vec![];
            for s in new {
                let (boxes, tris, mats) = (rows(&more, 0) as u32 / 2, rows(&more, 1) as u32 / 3, rows(&more, 3) as u32);
                debug_assert!(rows(&more, 1) % 3 == 0 && rows(&more, 2) == u64::from(tris) * 4);
                // (materials are counted four rows at a time)
                let pad = mats.next_multiple_of(4) - mats;
                let first = (mats + pad) / 4;
                let pictures = mats + pad + s.mats.len() as u32 * 4;
                let [a, b, c] = tree_rows(&s.bvh, &s.corners, boxes, tris, first);
                let (places, texels) = picture_rows(&s.pictures, (rows(&more, 4) * 2) as u32)?;
                let own = s.mats.iter().flat_map(|m| mat_rows_from(m, pictures));
                let d: Vec<[f32; 4]> = std::iter::repeat_n([0.0; 4], pad as usize).chain(own).chain(places).collect();
                for (to, from) in more.iter_mut().zip([bytes(&a), bytes(&b), bytes(&c), bytes(&d), texels]) {
                    to.extend(from);
                    to.resize(to.len().next_multiple_of(16), 0);
                }
                roots.push((s.clone(), boxes));
            }
            let most = self.device.limits().max_storage_buffer_binding_size as u64;
            ensure!((0..5).all(|i| rows(&more, i) * 16 <= most), "there are too many different things placed here for the graphics card");
            let mut enc = self.device.create_command_encoder(&Default::default());
            for (i, m) in more.iter().enumerate().filter(|(_, m)| !m.is_empty()) {
                let whole = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: had[i] + m.len() as u64, usage: tables[i].usage(), mapped_at_creation: false });
                self.queue.write_buffer(&whole, had[i], m);
                enc.copy_buffer_to_buffer(&tables[i], 0, &whole, 0, had[i]);
                tables[i] = whole;
            }
            self.queue.submit([enc.finish()]);
            self.fine()?;
            shapes.extend(roots);
        }
        let now = placed::rows(all, |s| there(&shapes, s));
        if *up.placed.borrow() != now {
            *up.placed.borrow_mut() = now;
            self.lay(up)?;
        }
        self.fine()
    }

    /// Sends the decals and the placed things, which are in one table.
    fn lay(&self, up: &Uploaded) -> Result<()> {
        let mut decals = up.decals.borrow_mut();
        let rows: Vec<u8> = decal_rows(&decals.0, &up.placed.borrow()).iter().flat_map(|x| x.to_le_bytes()).collect();
        decals.1 = self.buffer(&rows, wgpu::BufferUsages::STORAGE)?;
        Ok(())
    }

    /// Puts a person's changed materials over a scene that's already on the card. Only the rows that differ are rewritten,
    /// so a nudged slider shows at once; a material no longer changed goes back to how the program had it. The lights
    /// (`relight`) write their own rows, which are never any a person can paint, so the two don't tread on each other.
    pub fn recoat(&self, up: &Uploaded, s: &Scene, to: &Coats) -> Result<()> {
        if *up.coats.borrow() == *to {
            return Ok(());
        }
        let was = up.coats.borrow().clone();
        let tables = up.tables.borrow();
        let table = &tables[3];
        for (i, (m, id)) in s.mats.iter().zip(&s.paint).enumerate() {
            let Some(id) = id else { continue };
            let (now, before) = (to.get(id), was.get(id));
            if now == before {
                continue;
            }
            let mut m = m.clone();
            if let Some(c) = now {
                c.apply(&mut m);
            }
            self.queue.write_buffer(table, i as u64 * 64, &bytes(&mat_rows(&m, places(s))));
        }
        if up.decals.borrow().0 != to.decals {
            up.decals.borrow_mut().0 = to.decals.clone();
            self.lay(up)?;
        }
        // (placing may swap the tables for bigger ones)
        drop(tables);
        if was.props != to.props {
            let all = to.props.copies_after(s, &mut up.grown.borrow_mut());
            self.place(up, &all)?;
        }
        *up.coats.borrow_mut() = to.clone();
        self.fine()
    }

    /// Sets the lights of a scene that's already there.
    pub fn relight(&self, up: &Uploaded, s: &Scene, to: &Dials) -> Result<()> {
        if *up.dials.borrow() == *to {
            return Ok(());
        }
        let tables = up.tables.borrow();
        let table = &tables[3];
        for (i, m) in s.mats.iter().enumerate().filter(|(_, m)| m.fixture.is_some()) {
            let now = lights::glowing(m, s, to);
            self.queue.write_buffer(table, i as u64 * 64, &bytes(&mat_rows(now.as_ref().unwrap_or(m), places(s))));
        }
        let made_of = |tri: usize, mat: u32| self.queue.write_buffer(&tables[1], tri as u64 * 48 + 12, &mat.to_le_bytes());
        let mut shades = up.shades.borrow_mut();
        for i in shades.drain(..) {
            made_of(i, s.bvh.tris[i].mat);
        }
        for (n, o) in to.own.iter().take(MOST_OWN).enumerate().filter(|(_, o)| o.dial.on) {
            let Some((tris, _)) = o.shade.as_ref().and_then(|w| lights::shade(s, w.ray)) else { continue };
            let new = s.mats.len() + n;
            let Some(m) = tris.first().map(|i| &s.mats[s.bvh.tris[*i].mat as usize]) else { continue };
            let o = Own { dial: to.in_group(&o.dial), ..o.clone() };
            self.queue.write_buffer(table, new as u64 * 64, &bytes(&mat_rows(&lights::lit(m, &o), places(s))));
            for i in tris {
                made_of(i, new as u32);
                shades.push(i);
            }
        }
        let lamps = lights::lamps(s, to);
        let (n, rows) = lamp_rows(&lamps, up.lamps[1].get());
        up.bare.set(lamps.iter().filter(|l| matches!(l, Lamp::Globe { .. } | Lamp::Panel { .. }) && l.power() > 0.0).count() as u32);
        if n > 0 {
            self.queue.write_buffer(table, up.lamps[1].get() as u64 * 16, &bytes(&rows));
        }
        up.lamps[0].set(n);
        *up.dials.borrow_mut() = to.clone();
        self.fine()
    }

    pub fn start(&self, up: &Uploaded, camera: &Camera, light: &Light, shot: &Shot) -> Result<Job<'_>> {
        let (w, h) = (shot.width as usize, shot.height as usize);
        let size = (w * h * 48) as u64;
        ensure!(size > 0 && size <= self.device.limits().max_storage_buffer_binding_size as u64, "a picture of {w} x {h} doesn't fit on the graphics card");
        let make = |usage| self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false });
        let sums = make(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let back = make(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let params = self.buffer(&[0; 240], wgpu::BufferUsages::UNIFORM)?;
        let picked = light.picked.as_ref().map(|s| Ok::<_, anyhow::Error>((s, self.picked(&s.from)?))).transpose()?;
        let environment = picked.as_ref().map_or(&up.environment, |p| &p.1);
        let (decals, tables) = (up.decals.borrow(), up.tables.borrow());
        let parts: Vec<&wgpu::Buffer> = std::iter::once(&params).chain(tables.iter()).chain([&sums, &environment.pixels, &decals.1]).collect();
        let entries: Vec<_> = parts.iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry { binding: i as u32, resource: b.as_entire_binding() }).collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &self.pipeline.get_bind_group_layout(0), entries: &entries });

        (camera.target - camera.eye).try_normalize().context("the camera is where it's looking")?;
        let f = camera.frame(w as f32 / h as f32);
        // (a zero width is the sky drawn here)
        let mut sky = if light.map || picked.is_some() { environment.params } else { [0.0; 4] };
        let mut skies = [1.0, 1.0, 0.0, 0.0];
        if let Some((s, _)) = &picked {
            sky[2] = s.turn.to_radians();
            [skies[0], skies[1]] = s.levels();
        }
        sky[3] = if light.behind { 1.0 } else { 0.0 };
        let fixed = vec![
            // (a panorama only needs which way is forward)
            v4(camera.eye, if shot.pano { -1.0 } else { 1.0 }),
            v4(f.fwd, 0.0),
            v4(f.right, if f.flat && !shot.pano { 1.0 } else { 0.0 }),
            v4(f.up, light.sky),
            v4(light.sun.normalize(), (light.sun_size.to_radians() * 0.5).cos()),
            v4(if sky[0] > 0.0 { Vec3::ZERO } else { light.sun_strength }, shot.cap),
            [up.air(light.air), light.haze, shot.time, light.clouds],
        ];
        let lens = [camera.lens, camera.focus.unwrap_or(camera.eye.distance(camera.target)).max(0.01), light.grey, bits(up.triangles)];
        // (a plane no point is past, when there's no cut)
        let cut = camera.cut.map_or([0.0, 0.0, 0.0, 1.0], |c| v4(c.toward, c.at));
        let fixed = [fixed, vec![lens, [bits(if light.lamps { up.lamps[0].get() } else { 0 }), bits(up.lamps[1].get()), light.dark, bits(if light.lamps { up.bare.get() } else { 0 })], sky, cut, skies, v4(shot.rest, 0.0)]].concat();
        self.fine()?;
        Ok(Job { card: self, group, params, sums, back, fixed, shot: shot.clone(), samples: 0, pace: 20_000.0 })
    }

    /// Wait for what was sent.
    fn wait(&self) -> Result<()> {
        if self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(GIVE_UP) }).is_err() {
            bail!("the graphics card stopped answering");
        }
        self.fine()
    }
}

impl Job<'_> {
    /// Adds `n` samples to every pixel.
    pub fn add(&mut self, n: u32) -> Result<()> {
        let (w, h) = (self.shot.width as usize, self.shot.height as usize);
        let end = self.samples + n;
        // pieces: some rows of one sample, or whole samples of the picture, as many as `PIECE` allows
        let mut y = 0;
        while self.samples < end {
            let whole = ((self.pace / (w * h) as f64) as u32).clamp(1, end - self.samples);
            let rows = if y == 0 && self.pace >= (w * h) as f64 { h } else { ((self.pace / w as f64) as usize).max(4).min(h - y) };
            let samples = if rows == h { whole } else { 1 };
            let mut p = self.fixed[..7].to_vec();
            p.push([w as u32, h as u32, self.shot.bounces, self.shot.seed].map(bits));
            p.push([y as u32, rows as u32, self.samples, samples].map(bits));
            p.extend(&self.fixed[7..]);
            self.card.queue.write_buffer(&self.params, 0, &bytes(&p));
            let t = Instant::now();
            let mut enc = self.card.device.create_command_encoder(&Default::default());
            {
                let mut c = enc.begin_compute_pass(&Default::default());
                c.set_pipeline(&self.card.pipeline);
                c.set_bind_group(0, &self.group, &[]);
                c.dispatch_workgroups((w as u32).div_ceil(8), (rows as u32).div_ceil(4), 1);
            }
            self.card.queue.submit([enc.finish()]);
            self.card.wait()?;
            // the next piece: what would take `PIECE` at this speed (not more than 4 times this one: rows differ)
            let did = (w * rows) as f64 * samples as f64;
            self.pace = (did * PIECE.as_secs_f64() / t.elapsed().as_secs_f64().max(1e-4)).clamp(did / 8.0, did * 4.0).clamp(1_000.0, 1e9);
            y += rows;
            if y >= h {
                y = 0;
                self.samples += samples;
            }
        }
        Ok(())
    }

    pub fn sums(&self) -> Result<Sums> {
        let mut enc = self.card.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.sums, 0, &self.back, 0, self.back.size());
        self.card.queue.submit([enc.finish()]);
        self.back.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.card.wait()?;
        let px: Vec<Vec4> = {
            let data = self.back.slice(..).get_mapped_range().ok().context("the picture didn't come back from the graphics card")?;
            data.chunks_exact(16).map(|b| Vec4::from_array(std::array::from_fn(|i| f32::from_le_bytes([b[4 * i], b[4 * i + 1], b[4 * i + 2], b[4 * i + 3]])))).collect()
        };
        self.back.unmap();
        let part = |k: usize| px.iter().skip(k).step_by(3).map(|v| v.truncate()).collect();
        Ok(Sums { width: self.shot.width, height: self.shot.height, samples: self.samples, light: part(0), albedo: part(1), normal: part(2), sky: px.iter().step_by(3).map(|v| v.w).collect(), sunlit: px.iter().skip(1).step_by(3).map(|v| v.w).collect(), far: px.iter().skip(2).step_by(3).map(|v| v.w).collect() })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_card_is_picked_by_name() {
        let names: Vec<String> = ["Apple M2 Max", "NVIDIA GeForce RTX 4070 (Vulkan)", "NVIDIA GeForce RTX 4070 (Dx12)"].map(String::from).to_vec();
        assert_eq!(super::pick(&names, "apple m2 max"), Some(0));
        assert_eq!(super::pick(&names, "nvidia"), Some(1));
        assert_eq!(super::pick(&names, "rtx 4070 (dx12)"), Some(2));
        assert_eq!(super::pick(&names, "radeon"), None);
        assert_eq!(super::pick(&names, "  "), None);
    }

    use super::super::{Bvh, Coat, Corners, Mat, Tri};
    use super::*;

    #[test]
    fn trace_shader_parses_without_a_graphics_card() {
        let source = include_str!("trace.wgsl");
        if let Err(error) = wgpu::naga::front::wgsl::parse_str(source) {
            panic!("{}", error.emit_to_string(source));
        }
    }

    /// What a camera in the middle of a closed white box, or over a sheet, sees on average. Says nothing without a card.
    type Quad = ([f32; 3], [f32; 3], [f32; 3], u32);
    fn seen(card: &Card, mats: Vec<Mat>, quads: &[Quad], lamps: Vec<Lamp>, camera: Camera, light: Light) -> Vec3 {
        seen_with_sky(card, mats, quads, lamps, camera, light, None)
    }

    fn seen_with_sky(card: &Card, mats: Vec<Mat>, quads: &[Quad], lamps: Vec<Lamp>, camera: Camera, light: Light, sky: Option<&sketchcraft::model::Hdri>) -> Vec3 {
        let (mut tris, mut corners) = (vec![], vec![]);
        for (a, e1, e2, mat) in quads {
            let (a, e1, e2) = (Vec3::from(*a), Vec3::from(*e1), Vec3::from(*e2));
            for (a, e1, e2) in [(a, e1, e1 + e2), (a, e1 + e2, e2)] {
                tris.push(Tri { a, e1, e2, mat: *mat, id: corners.len() as u32 });
                corners.push(Corners { normals: [e1.cross(e2).normalize(); 3], uv: Default::default() });
            }
        }
        let up = card.upload(&Scene { bvh: Bvh::build(tris), lamps, things: vec![], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![], corners, mats, paint: vec![], pictures: vec![] }, &card.environment(sky).unwrap()).unwrap();
        let mut job = card.start(&up, &camera, &light, &Shot { width: 32, height: 32, bounces: 40, cap: f32::MAX, seed: 1, time: 0.0, pano: false, rest: Vec3::ZERO }).unwrap();
        job.add(256).unwrap();
        let s = job.sums().unwrap();
        s.light.iter().sum::<Vec3>() / (s.light.len() as f32 * s.samples as f32)
    }

    /// The floor of a pool, from above through its water: its light, pixel by pixel.
    fn pool_floor(card: &Card, caustics: f32, show: Option<&str>) -> Vec<f32> {
        let mats = vec![Mat { color: Vec3::new(0.6, 0.75, 0.8), rough: 1.0, ..Default::default() }, Mat { kind: Kind::Glass, color: Vec3::ONE, ripple: 0.6, caustics, ..Default::default() }];
        let quads = [([-6.0, -6.0, -1.5], [12.0, 0.0, 0.0], [0.0, 12.0, 0.0]), ([-6.0, -6.0, 0.0], [12.0, 0.0, 0.0], [0.0, 12.0, 0.0])];
        let (mut tris, mut corners) = (vec![], vec![]);
        for (i, (a, e1, e2)) in quads.into_iter().enumerate() {
            let (a, e1, e2) = (Vec3::from(a), Vec3::from(e1), Vec3::from(e2));
            for (a, e1, e2) in [(a, e1, e1 + e2), (a, e1 + e2, e2)] {
                tris.push(Tri { a, e1, e2, mat: i as u32, id: corners.len() as u32 });
                corners.push(Corners { normals: [Vec3::Z; 3], uv: Default::default() });
            }
        }
        let scene = Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![], corners, mats, paint: vec![], pictures: vec![] };
        let up = card.upload(&scene, &card.environment(None).unwrap()).unwrap();
        let camera = Camera { eye: Vec3::new(0.0, -0.5, 2.5), target: Vec3::new(0.0, 0.0, -1.5), fov: 50.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let light = Light { sun: Vec3::new(0.7, 0.3, 0.8).normalize(), sun_strength: Vec3::splat(4.0), sky: 0.2, air: 0.0, ..Default::default() };
        let size = if show.is_some() { 384 } else { 96 };
        let mut job = card.start(&up, &camera, &light, &Shot { width: size, height: size, bounces: 4, cap: f32::MAX, seed: 1, time: 3.0, pano: false, rest: Vec3::ZERO }).unwrap();
        job.add(32).unwrap();
        let s = job.sums().unwrap();
        let light: Vec<f32> = s.light.iter().map(|l| crate::look::luminance(*l) / s.samples as f32).collect();
        if let Some(to) = show {
            let top = light.iter().copied().fold(0.0, f32::max).max(1e-6);
            let grey: Vec<u8> = light.iter().map(|l| ((l / top).powf(1.0 / 2.2) * 255.0) as u8).collect();
            image::GrayImage::from_raw(size, size, grey).unwrap().save(to).unwrap();
        }
        light
    }

    #[test]
    fn rippled_water_gathers_light_into_lines_on_what_is_under_it() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let show = std::env::var("RENDERCRAFT_SHOW_CAUSTICS").ok();
        let spread = |l: &[f32]| {
            let mean = l.iter().sum::<f32>() / l.len() as f32;
            (mean, (l.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / l.len() as f32).sqrt() / mean)
        };
        let (plain, flat) = spread(&pool_floor(&card, 0.0, None));
        let (lit, lines) = spread(&pool_floor(&card, 1.0, show.as_deref()));
        eprintln!("caustics: contrast {flat} -> {lines}, light {plain} -> {lit} ({:.2})", lit / plain);
        // a pattern, with about as much light in all
        assert!(lines > flat * 3.0 && lines > 0.25, "{flat} {lines}");
        assert!((lit / plain - 1.0).abs() < 0.3, "{plain} {lit}");
    }

    /// A block of glass this thick in the middle of a room that shines alike all over (brightness 1), looked at from the front.
    fn through_glass(card: &Card, thick: f32, glass: Mat, lamps: Vec<Lamp>, room: f32) -> Vec3 {
        let (mut tris, mut corners) = (vec![], vec![]);
        crate::solid::tests::boxed(Vec3::splat(-4.0), Vec3::splat(4.0), &mut tris, &mut corners);
        let from = tris.len();
        crate::solid::tests::boxed(Vec3::new(-0.5, -thick * 0.5, -0.5), Vec3::new(0.5, thick * 0.5, 0.5), &mut tris, &mut corners);
        tris[from..].iter_mut().for_each(|t| t.mat = 1);
        crate::solid::find(&mut tris, &mut corners, &(from..from + 12).collect::<Vec<_>>(), 1.0);
        let mats = vec![Mat { kind: Kind::Light, color: Vec3::ONE, glow: room, ..Default::default() }, glass];
        let up = card.upload(&Scene { bvh: Bvh::build(tris), lamps, things: vec![], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![], corners, mats, paint: vec![], pictures: vec![] }, &card.environment(None).unwrap()).unwrap();
        let camera = Camera { eye: Vec3::new(0.0, -2.0, 0.0), target: Vec3::ZERO, fov: 14.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let mut job = card.start(&up, &camera, &Light { sun_strength: Vec3::ZERO, sky: 0.0, air: 0.0, ..Default::default() }, &Shot { width: 32, height: 32, bounces: 20, cap: f32::MAX, seed: 1, time: 0.0, pano: false, rest: Vec3::ZERO }).unwrap();
        job.add(256).unwrap();
        let s = job.sums().unwrap();
        s.light.iter().sum::<Vec3>() / (s.light.len() as f32 * s.samples as f32)
    }

    #[test]
    fn solid_glass_loses_no_light_and_is_darker_the_thicker_it_is() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let glass = |color: Vec3, rough| Mat { kind: Kind::Glass, solid: true, color, rough, ..Default::default() };
        // where all is as bright, so is what's seen through clear glass, frosted or not
        for (rough, thick) in [(0.0, 0.2), (0.0, 0.8), (0.45, 0.2)] {
            let l = through_glass(&card, thick, glass(Vec3::ONE, rough), vec![], 1.0);
            eprintln!("clear, rough {rough}, {thick} m: {l}");
            assert!((l.x - 1.0).abs() < 0.04, "{rough} {thick}: {l}");
        }
        let green = Vec3::new(0.5, 0.9, 0.5);
        let [thin, thick] = [0.1, 0.4].map(|m| through_glass(&card, m, glass(green, 0.0), vec![], 1.0));
        eprintln!("green: {thin} {thick}");
        assert!((thin.x - 0.52).abs() < 0.05 && (thick.x - 0.10).abs() < 0.04 && thick.y > 0.6, "{thin} {thick}");
        // a lamp right behind frosted glass lights all of it up; through clear glass there's only the lamp to see
        let lamp = || vec![Lamp::Ball { at: Vec3::new(0.0, 1.5, 0.0), radius: 0.03, light: Vec3::splat(5.0) }];
        let pane = |rough, solid| through_glass(&card, 0.1, Mat { solid, ..glass(Vec3::ONE, rough) }, lamp(), 0.0).x;
        let (frosted, solid, clear) = (pane(0.6, false), pane(0.6, true), pane(0.0, false));
        eprintln!("a lamp behind: frosted {frosted}, solid {solid}, clear {clear}");
        assert!(frosted > 0.02 && solid > 0.01 && clear < 0.01, "{frosted} {solid} {clear}");
    }

    /// A floor, with `built` things made part of it, and `placed` ones placed on it: its light, colours and normals.
    fn floor_with(card: &Card, built: &[Copy], placed: &[&[Copy]], cut: Option<super::super::Cut>) -> Sums {
        let (mut tris, mut corners, mut mats) = (vec![], vec![], vec![Mat { color: Vec3::splat(0.5), rough: 0.9, ..Default::default() }]);
        for [a, b, c] in [[[-20.0, -20.0], [20.0, -20.0], [20.0, 20.0]], [[-20.0, -20.0], [20.0, 20.0], [-20.0, 20.0]]] {
            let [a, b, c] = [a, b, c].map(|p| Vec3::new(p[0], p[1], 0.0));
            tris.push(Tri { a, e1: b - a, e2: c - a, mat: 0, id: corners.len() as u32 });
            corners.push(Corners { normals: [Vec3::Z; 3], uv: Default::default() });
        }
        for c in built {
            let turned = glam::Mat3::from(c.at.matrix3).inverse().transpose();
            for t in &c.shape.bvh.tris {
                let own = &c.shape.corners[t.id as usize];
                tris.push(Tri { a: c.at.transform_point3(t.a), e1: c.at.transform_vector3(t.e1), e2: c.at.transform_vector3(t.e2), mat: mats.len() as u32 + t.mat, id: corners.len() as u32 });
                corners.push(Corners { normals: own.normals.map(|n| (turned * n).normalize()), uv: own.uv });
            }
            mats.extend(c.shape.mats.iter().map(|m| Mat { color: m.color * c.tint, ..m.clone() }));
        }
        let up = card.upload(&Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![], corners, mats, paint: vec![], pictures: vec![] }, &card.environment(None).unwrap()).unwrap();
        placed.iter().for_each(|p| card.place(&up, p).unwrap());
        let camera = Camera { eye: Vec3::new(1.0, -7.0, 3.0), target: Vec3::new(0.0, 0.0, 0.6), fov: 45.0, lens: 0.0, focus: None, shape: Default::default(), cut };
        let mut job = card.start(&up, &camera, &Light { sun: Vec3::new(0.5, -0.6, 0.7).normalize(), ..Default::default() }, &Shot { width: 96, height: 64, bounces: 6, cap: 50.0, seed: 1, time: 0.0, pano: false, rest: Vec3::ZERO }).unwrap();
        job.add(64).unwrap();
        job.sums().unwrap()
    }

    #[test]
    fn what_is_placed_looks_as_if_it_were_part_of_the_model() {
        use super::super::placed::tests::{block, copy};
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let red = block(Vec3::new(1.0, 1.0, 1.5), Mat { color: Vec3::new(0.8, 0.2, 0.1), ..Default::default() });
        let pane = block(Vec3::new(1.2, 0.1, 1.2), Mat { kind: Kind::Glass, color: Vec3::new(0.6, 0.9, 0.7), ..Default::default() });
        let mut all = vec![copy(&red, Vec3::new(-1.2, 0.0, 0.0), 0.5, 1.0), copy(&red, Vec3::new(1.4, 1.0, 0.0), -0.3, 1.6), copy(&pane, Vec3::new(0.6, -1.5, 0.0), 0.2, 1.0)];
        all[1].tint = Vec3::new(0.2, 1.0, 1.0);
        let off = |a: &[Vec3], b: &[Vec3]| a.iter().zip(b).map(|(a, b)| (*a - *b).length()).sum::<f32>() / b.iter().map(|b| b.length()).sum::<f32>();
        for cut in [None, Some(super::super::Cut { toward: Vec3::Z, at: 0.8 })] {
            let whole = floor_with(&card, &all, &[], cut);
            let placed = floor_with(&card, &[], &[&all], cut);
            // (one at a time, so that shapes are added to a card that has some, and moved from elsewhere)
            let elsewhere = [copy(&red, Vec3::new(0.0, 5.0, 0.0), 0.0, 1.0)];
            let later = floor_with(&card, &[], &[&elsewhere, &all], cut);
            for (name, p) in [("placed", &placed), ("moved", &later)] {
                let [colour, normal, light] = [off(&p.albedo, &whole.albedo), off(&p.normal, &whole.normal), off(&p.light, &whole.light)];
                eprintln!("{name}, cut {}: colour {colour}, normal {normal}, light {light}", cut.is_some());
                assert!(colour < 0.005 && normal < 0.005 && light < 0.02, "{name}: {colour} {normal} {light}");
            }
            // nothing placed any more: the floor alone (the light's last bits can differ from one drawing of the same thing to the next)
            let bare = floor_with(&card, &[], &[], cut);
            let cleared = floor_with(&card, &[], &[&all, &[]], cut);
            assert!(off(&cleared.light, &bare.light) < 1e-6 && off(&cleared.albedo, &bare.albedo) < 1e-6, "something is left of what was placed: {}", off(&cleared.light, &bare.light));
            assert!(off(&bare.albedo, &whole.albedo) > 0.02, "what was placed can't be seen: {}", off(&bare.albedo, &whole.albedo));
        }
    }

    fn even_sky(sun: f32) -> Light {
        Light { sun: Vec3::Z, sun_strength: Vec3::splat(sun), sky: 0.0, air: 0.0, ..Default::default() }
    }

    #[test]
    fn sky_sampling_accounts_for_solid_angle_and_black_maps() {
        use sketchcraft::hdri::Hdr;
        let pixels = |strength| sky_pixels(Hdr { w: 8, h: 4, px: vec![Vec3::ONE; 32] }, strength);
        let sky = pixels(1.0);
        assert!((sky[7][3] - 0.146447).abs() < 1e-5);
        assert!((sky[15][3] - 0.5).abs() < 1e-5);
        assert_eq!(sky[31][3], 1.0);
        assert!(pixels(0.0).iter().all(|p| *p == [0.0; 4]));
    }

    #[test]
    fn embedded_sky_turns_and_scales_the_light_on_a_wall() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        // A 4 x 2 Radiance image. Both rows are black, blue, blue, black, so only +X is lit.
        let data = "Iz9SQURJQU5DRQpGT1JNQVQ9MzItYml0X3JsZV9yZ2JlCgotWSAyICtYIDQKAAAAAAAAgIEAAICBAAAAAAAAAAAAAICBAACAgQAAAAA=";
        let wall = [([0.0, -5.0, -5.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0], 0)];
        let measure = |rotation, strength| {
            let sky = sketchcraft::model::Hdri { data: data.into(), rotation, strength };
            let camera = Camera { eye: Vec3::X, target: Vec3::ZERO, fov: 20.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
            let wall_mat = Mat { color: Vec3::splat(0.5), rough: 1.0, ..Default::default() };
            let sun = Light { sun: Vec3::X, sun_strength: Vec3::splat(10.0), ..Default::default() };
            seen_with_sky(&card, vec![wall_mat], &wall, vec![], camera, sun, Some(&sky))
        };
        let lit = measure(0.0, 1.0);
        assert!(lit.x < 0.001 && lit.y < 0.001 && (0.44..0.56).contains(&lit.z), "{lit}");
        assert!((measure(0.0, 2.0).z - 2.0 * lit.z).abs() < 0.02);
        assert!(measure(180.0, 1.0).length() < 0.001);
        assert_eq!(measure(0.0, 0.0), Vec3::ZERO);
    }

    /// With the model's sky set aside (#50), the scene is lit as if it had none: by the sun and the sky drawn here.
    #[test]
    fn a_model_sky_set_aside_lights_nothing() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let data = "Iz9SQURJQU5DRQpGT1JNQVQ9MzItYml0X3JsZV9yZ2JlCgotWSAyICtYIDQKAAAAAAAAgIEAAICBAAAAAAAAAAAAAICBAACAgQAAAAA=";
        let sky = sketchcraft::model::Hdri { data: data.into(), rotation: 0.0, strength: 1.0 };
        let wall = [([0.0, -5.0, -5.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0], 0)];
        let measure = |map, with: Option<&sketchcraft::model::Hdri>| {
            let camera = Camera { eye: Vec3::X, target: Vec3::ZERO, fov: 20.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
            let wall_mat = Mat { color: Vec3::splat(0.5), rough: 1.0, ..Default::default() };
            let sun = Light { sun: Vec3::X, sun_strength: Vec3::splat(10.0), map, ..Default::default() };
            seen_with_sky(&card, vec![wall_mat], &wall, vec![], camera, sun, with)
        };
        let (own, aside, none) = (measure(true, Some(&sky)), measure(false, Some(&sky)), measure(true, None));
        assert!((aside - none).length() < 0.02 * none.length(), "{aside} {none}");
        // (the map is blue and the drawn sky and sun are not, so they can't be mistaken for each other)
        assert!(own.z > own.x * 10.0 && none.x > none.z * 0.5, "{own} {none}");
    }

    /// A sky a person picked (#84) goes before the model's own; how it lights the scene and how it looks behind it are apart.
    #[test]
    fn a_picked_sky_lights_turns_and_is_seen_as_it_is_set() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        // (red toward +X, as in the one above that is blue, and black elsewhere)
        let mut file = b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 2 +X 4\n".to_vec();
        for _ in 0..2 {
            file.extend([[0, 0, 0, 0], [128, 0, 0, 129], [128, 0, 0, 129], [0, 0, 0, 0]].concat());
        }
        let at = std::env::temp_dir().join(format!("rendercraft-sky-{}.hdr", crate::safe::fresh()));
        std::fs::write(&at, file).unwrap();
        let own = "Iz9SQURJQU5DRQpGT1JNQVQ9MzItYml0X3JsZV9yZ2JlCgotWSAyICtYIDQKAAAAAAAAgIEAAICBAAAAAAAAAAAAAICBAACAgQAAAAA=";
        let own = sketchcraft::model::Hdri { data: own.into(), rotation: 0.0, strength: 1.0 };
        let wall = [([0.0, -5.0, -5.0], [0.0, 10.0, 0.0], [0.0, 0.0, 10.0], 0)];
        let look = |toward: f32, turn, light, behind| {
            let camera = Camera { eye: Vec3::X, target: Vec3::X * (1.0 + toward), fov: 20.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
            let wall_mat = Mat { color: Vec3::splat(0.5), rough: 1.0, ..Default::default() };
            let picked = skies::Sky { turn, light, behind, ..skies::Sky::new(skies::From::File(at.clone())) };
            seen_with_sky(&card, vec![wall_mat], &wall, vec![], camera, Light { picked: Some(picked), air: 0.0, ..Default::default() }, Some(&own))
        };
        let lit = look(-1.0, 0.0, 1.0, 1.0);
        assert!((0.44..0.56).contains(&lit.x) && lit.z < 0.001, "{lit}");
        assert!((look(-1.0, 0.0, 2.0, 1.0).x - 2.0 * lit.x).abs() < 0.03 && look(-1.0, 180.0, 1.0, 1.0).length() < 0.001);
        assert!((look(-1.0, 0.0, 1.0, 3.0) - lit).length() < 0.03, "how it looks behind lights nothing");
        let sky = look(1.0, 0.0, 1.0, 1.0);
        assert!((0.95..1.05).contains(&sky.x), "{sky}");
        assert!((look(1.0, 0.0, 3.0, 0.5).x - 0.5 * sky.x).abs() < 0.02);
        std::fs::remove_file(at).unwrap();
    }

    /// A lit sheet looks as bright from below as the light it lets through, and what it lets through it doesn't send back.
    #[test]
    fn thin_cloth_shares_its_light_between_its_sides() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let sheet = |through| vec![Mat { color: Vec3::splat(0.5), rough: 1.0, through, ..Default::default() }];
        let quad = [([-50.0, -50.0, 0.0], [100.0, 0.0, 0.0], [0.0, 100.0, 0.0], 0)];
        let from = |z: f32, through| seen(&card, sheet(through), &quad, vec![], Camera { eye: Vec3::new(0.0, 0.1, z), target: Vec3::ZERO, fov: 20.0, lens: 0.0, focus: None, shape: Default::default(), cut: None }, even_sky(std::f32::consts::PI)).x;
        let (above, below) = (from(1.0, 0.0), from(-1.0, 0.0));
        assert!((0.47..0.56).contains(&above) && below == 0.0, "solid: {above} above, {below} below");
        let (above, below) = (from(1.0, 0.4), from(-1.0, 0.4));
        assert!((below - 0.2).abs() < 0.02 && (0.28..0.36).contains(&above), "thin: {above} above, {below} below");
    }

    /// A lamp lights a surface as much whether it is asked for directly or only found by chance, and a bulb obeys the inverse
    /// square.
    #[test]
    fn lamps_give_the_light_they_should() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let floor: Quad = ([-50.0, -50.0, 0.0], [100.0, 0.0, 0.0], [0.0, 100.0, 0.0], 0);
        let panel: Quad = ([-1.0, -1.0, 2.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0], 1);
        let mats = vec![Mat { color: Vec3::splat(0.5), rough: 1.0, ..Default::default() }, Mat { kind: Kind::Light, color: Vec3::ONE, glow: 3.0, ..Default::default() }];
        let cam = || Camera { eye: Vec3::new(0.0, 0.3, 1.0), target: Vec3::ZERO, fov: 10.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let (a, e1, e2) = (Vec3::new(-1.0, -1.0, 2.0), Vec3::X * 2.0, Vec3::Y * 2.0);
        let faces = [(e1, e1 + e2), (e1 + e2, e2)].map(|(e1, e2)| Lamp::Face { a, e1, e2, light: Vec3::splat(3.0) });
        let (asked, found) = (seen(&card, mats.clone(), &[floor, panel], faces.to_vec(), cam(), even_sky(0.0)).x, seen(&card, mats.clone(), &[floor, panel], vec![], cam(), even_sky(0.0)).x);
        assert!((asked / found - 1.0).abs() < 0.03, "asked for {asked}, found {found}");
        let bulb = |z: f32| seen(&card, mats.clone(), &[floor], vec![Lamp::Ball { at: Vec3::Z * z, radius: 0.01, light: Vec3::ONE }], cam(), even_sky(0.0)).x;
        let (near, far) = (bulb(2.0), bulb(4.0));
        assert!((near / far - 4.0).abs() < 0.15 && (near - 0.5 / std::f32::consts::PI / 4.0).abs() < 0.004, "{near} at 2 m, {far} at 4 m");
    }

    /// A coat changes just its material's rows on the card, at once, and putting it back leaves it as it was. Raw light is
    /// read, before any exposure, so a real change can't be hidden by the picture adapting to it.
    #[test]
    fn a_coat_changes_a_material_on_the_card() {
        let Ok(card) = Card::open() else { return println!("no graphics card here: not tested") };
        let (a, e1, e2) = (Vec3::new(-50.0, -50.0, 0.0), Vec3::new(100.0, 0.0, 0.0), Vec3::new(0.0, 100.0, 0.0));
        let (mut tris, mut corners) = (vec![], vec![]);
        for (e1, e2) in [(e1, e1 + e2), (e1 + e2, e2)] {
            tris.push(Tri { a, e1, e2, mat: 0, id: corners.len() as u32 });
            corners.push(Corners { normals: [Vec3::Z; 3], uv: Default::default() });
        }
        let scene = Scene {
            bvh: Bvh::build(tris), lamps: vec![], things: vec![0; 2], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![NONE; 2],
            corners, mats: vec![Mat { color: Vec3::splat(0.5), rough: 1.0, ..Default::default() }], paint: vec![Some("floor".into())], pictures: vec![],
        };
        let up = card.upload(&scene, &card.environment(None).unwrap()).unwrap();
        let cam = Camera { eye: Vec3::new(0.0, 0.0, 2.0), target: Vec3::ZERO, fov: 40.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        let light = even_sky(std::f32::consts::PI);
        let mean = |up: &Uploaded| {
            let mut job = card.start(up, &cam, &light, &Shot { width: 16, height: 16, bounces: 3, cap: f32::MAX, seed: 1, time: 0.0, pano: false, rest: Vec3::ZERO }).unwrap();
            job.add(64).unwrap();
            let s = job.sums().unwrap();
            s.light.iter().sum::<Vec3>() / (s.light.len() as f32 * s.samples as f32)
        };
        let coat = |c: Coat| Coats { set: [("floor".to_string(), c)].into(), ..Default::default() };
        let before = mean(&up);
        card.recoat(&up, &scene, &coat(Coat { color: Some(Vec3::new(1.0, 0.0, 0.0)), glow: Some(6.0), ..Default::default() })).unwrap();
        let red = mean(&up);
        assert!(red.x > before.x + 0.2 && red.x > red.z * 4.0, "a red glow should show: {before} -> {red}");
        card.recoat(&up, &scene, &Coats::default()).unwrap();
        let back = mean(&up);
        assert!((back - before).length() < 0.03, "putting it back: {before} -> {back}");
        // painted again after things were placed (which gives the card bigger tables): the paint is on the new ones
        let mut both = coat(Coat { color: Some(Vec3::new(1.0, 0.0, 0.0)), glow: Some(6.0), ..Default::default() });
        both.props.set.push(crate::props::Prop::new("sofa", Vec3::new(0.0, 30.0, 0.0)));
        card.recoat(&up, &scene, &both).unwrap();
        assert!((mean(&up) - red).length() < 0.05 * red.length(), "{red} -> {}", mean(&up));
        both.set.clear();
        card.recoat(&up, &scene, &both).unwrap();
        assert!((mean(&up) - before).length() < 0.03);
        // and a thing in front of the camera is seen
        both.props.set[0].at = Vec3::ZERO;
        card.recoat(&up, &scene, &both).unwrap();
        assert!((mean(&up) - before).length() > 0.03, "the sofa can't be seen");
    }

    /// A hill whose height is dragged is another shape at each step: those that nobody has any more don't stay on the card.
    #[test]
    fn shapes_that_are_gone_are_taken_off_the_card() {
        use super::super::placed::tests::{block, copy};
        let Ok(card) = Card::open() else { return };
        let e = Vec3::X * 9.0;
        let tris = vec![Tri { a: -e, e1: e * 2.0, e2: Vec3::Y * 9.0, mat: 0, id: 0 }];
        let corners = vec![Corners { normals: [Vec3::Z; 3], uv: [glam::Vec2::ZERO; 3] }];
        let s = Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![0], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX], corners, mats: vec![Mat::default()], paint: vec![None], pictures: vec![] };
        let up = card.upload(&s, &card.environment(None).unwrap()).unwrap();
        let sizes = || up.tables.borrow().iter().map(|t| t.size()).collect::<Vec<_>>();
        let stays = block(Vec3::ONE, Mat::default());
        let place = |size: f32| card.place(&up, &[copy(&stays, Vec3::ZERO, 0.0, 1.0), copy(&block(Vec3::splat(size), Mat::default()), Vec3::X, 0.0, 1.0)]).unwrap();
        place(1.0);
        let once = sizes();
        (2..9).for_each(|i| place(i as f32));
        assert!(sizes() == once && up.shapes.borrow().len() == 2 && once[0] > up.own[0]);
    }
}
