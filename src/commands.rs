//! The commands: everything RenderCraft can be asked to do without a window, as JSON like `{"cmd": "open_model", "model": "room.sketchcraft"}`.
//! One `Command`, one `Session::run`. The assistant's tools (`mcp`), `rendercraft run script.jsonl` and (later) plugins are all
//! thin ways of reaching it, so what one can do, all can.

use crate::film::{self, Film, MOVES};
use crate::props::{Lawn, Prop, Props, SIZES};
use crate::cover::{Cover, Mix};
use crate::land::{Form, Land};
use crate::rows::Row;
use crate::woods::{Growth, Layer, Wood, WOOD_SIZES};
use crate::setup::Setup;
use crate::studio::{self, Stage, Take};
use crate::trace::{Camera, Card, Coat, Dial, Own, Scene, MOST_OWN, READY};
use crate::scene_file::{self, Scene as Kept};
use crate::{output, place, safe, sun, views, window};
use anyhow::{bail, ensure, Context, Result};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct CameraArgs {
    view: Option<String>,
    eye: Option<[f32; 3]>,
    target: Option<[f32; 3]>,
    fov: Option<f32>,
    shape: Option<crate::trace::Shape>,
    /// a plan: everything above this height (metres) is cut away
    cut_above: Option<f32>,
    /// how blurred what's out of focus is, 0 to 100 (a view saved with a blur keeps it if this isn't said)
    blur: Option<f32>,
    /// how far from the camera is sharp, in metres (what it looks at, if not said)
    focus: Option<f32>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
struct LightArg {
    name: String,
    on: Option<bool>,
    brightness: Option<f32>,
    kelvin: Option<f32>,
    // (it was spelled "colour" up to 0.3.2)
    #[serde(rename = "color", alias = "colour")]
    colour: Option<String>,
    beam: Option<f32>,
    aim: Option<[f32; 3]>,
    /// a real fitting's shape of light: "downlight", "spot", "wall_wash", an IES file, or "none"
    profile: Option<String>,
}

/// A picture laid on a surface.
#[derive(Deserialize, Clone, Default)]
struct DecalArg {
    picture: String,
    at: [f32; 3],
    facing: Option<[f32; 3]>,
    width: Option<f32>,
    turn: Option<f32>,
}

/// A surface made another material for one picture: by the material's name as `scene_info` lists it. The model's file isn't touched.
#[derive(Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
struct MaterialArg {
    name: String,
    /// a ready-made one from the shelf (`scene_info` lists them), as a start that the rest changes
    ready: Option<String>,
    // (it was spelled "colour" up to 0.3.2)
    #[serde(rename = "color", alias = "colour")]
    colour: Option<String>,
    /// matte (1) to glossy (0)
    rough: Option<f32>,
    metal: Option<f32>,
    glass: Option<bool>,
    solid: Option<bool>,
    glow: Option<f32>,
    ripple: Option<f32>,
    caustics: Option<f32>,
}

/// As many materials as one picture may change.
const MOST_MATERIALS: usize = 200;

impl MaterialArg {
    fn coat(&self) -> Result<Coat> {
        let numbers = [self.rough, self.metal, self.glow, self.ripple, self.caustics];
        ensure!(numbers.iter().flatten().all(|v| v.is_finite()), "a material's numbers have to be numbers");
        let mut c = match self.ready.as_deref().map(str::trim) {
            None => Coat::default(),
            Some(name) => READY.iter().find(|r| r.name.eq_ignore_ascii_case(name)).with_context(|| format!("there is no ready-made material called \"{name}\"; there is: {}", names(READY.iter().map(|r| r.name))))?.coat(),
        };
        if let Some(h) = &self.colour {
            c.color = Some(colour(h)?);
        }
        c.rough = self.rough.map(|v| v.clamp(0.0, 1.0)).or(c.rough);
        c.metal = self.metal.map(|v| v.clamp(0.0, 1.0)).or(c.metal);
        c.glass = self.glass.or(c.glass);
        c.solid = self.solid.or(c.solid);
        c.glow = self.glow.map(|v| v.clamp(0.0, 1e4)).or(c.glow);
        c.ripple = self.ripple.map(|v| v.clamp(0.0, 1.0)).or(c.ripple);
        c.caustics = self.caustics.map(|v| v.clamp(0.0, 2.0)).or(c.caustics);
        ensure!(!c.bare() && c.sane(), "the material \"{}\" has to say what it becomes: ready, or color, rough, metal, glass, solid, glow, ripple or caustics", self.name);
        Ok(c)
    }
}

/// The surface nearest a place, if one is within half a metre of it, straight along one of the axes: the place on it, and
/// which way it faces.
fn surface_near(s: &Scene, at: Vec3) -> Option<(Vec3, Vec3)> {
    const NEAR: f32 = 0.5;
    let near = |n: Vec3| s.bvh.hit(at + n * NEAR, -n).filter(|h| h.0 < NEAR * 2.0).map(|h| ((h.0 - NEAR).abs(), at + n * (NEAR - h.0), n));
    let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
    axes.into_iter().filter_map(near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|h| (h.1, h.2))
}

/// Something from the library (people, plants, furniture), placed.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct PropArg {
    #[serde(default)]
    kind: String,
    /// or a model file, what its numbers are in, and which of its ways is up
    file: Option<PathBuf>,
    units: Option<String>,
    up: Option<String>,
    at: [f32; 3],
    turn: Option<f32>,
    scale: Option<f32>,
    #[serde(default)]
    walk: Vec<[f32; 3]>,
    pace: Option<f32>,
}

/// Grass over an area, from one corner to the one across from it.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct GrassArg {
    from: [f32; 3],
    to: [f32; 3],
    thick: Option<f32>,
    tall: Option<f32>,
    plants: Option<f32>,
}

/// Grass or planting over a surface of the model: the one at a place.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct CoverArg {
    at: [f32; 3],
    #[serde(default)]
    mix: Mix,
    thick: Option<f32>,
    tall: Option<f32>,
    #[serde(default)]
    seed: u32,
}

/// A hill or a mountain.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct LandArg {
    form: String,
    file: Option<PathBuf>,
    at: [f32; 3],
    turn: Option<f32>,
    wide: Option<f32>,
    tall: Option<f32>,
    soft: Option<f32>,
    #[serde(default)]
    earth: bool,
    #[serde(default)]
    seed: u32,
}

fn lands(all: &[LandArg]) -> Result<Vec<Land>> {
    use crate::land::{HEIGHTS, MOST_LANDS, WIDTHS};
    ensure!(all.len() <= MOST_LANDS, "not more than {MOST_LANDS} hills");
    all.iter().map(|l| {
        ensure!(l.at.iter().chain([&l.turn, &l.wide, &l.tall, &l.soft].into_iter().flatten()).all(|v| v.is_finite()), "a hill's numbers have to be numbers");
        let form = match (l.form.as_str(), &l.file) {
            ("map", Some(f)) => Form::Map(f.clone()),
            ("map", None) => bail!("a height map needs its \"file\""),
            (_, Some(_)) => bail!("only the form \"map\" has a \"file\""),
            (id, None) => Form::MADE.into_iter().find(|f| f.id() == id).with_context(|| format!("there's no hill called \"{id}\"; there is: {}, map", names(Form::MADE.iter().map(Form::id))))?,
        };
        form.check()?;
        let usual = Land::new(form, l.at.into());
        let of = |v: Option<f32>, usual: f32, most: std::ops::RangeInclusive<f32>| v.unwrap_or(usual).clamp(*most.start(), *most.end());
        let land = Land { turn: l.turn.unwrap_or(0.0).rem_euclid(360.0), wide: of(l.wide, usual.wide, WIDTHS), tall: of(l.tall, usual.tall, HEIGHTS), soft: of(l.soft, usual.soft, 0.0..=1.0), earth: l.earth, seed: l.seed, ..usual };
        ensure!(land.sane(), "a hill is too far away");
        Ok(land)
    }).collect()
}

/// All that's placed, on the hills if there are any.
/// (`there`: the hills a scene has already.)
fn placed(s: &Scene, a: &LightArgs, there: &[Land]) -> Result<Props> {
    let mut all = Props { covers: covers(&a.cover)?, rows: rows(&a.rows)?, lands: lands(&a.terrain)?, ..props(&a.props, &a.grass, a.breeze.unwrap_or(0.0))? };
    all.follow(s, &[]);
    let hills = crate::land::copies(&[there, &all.lands].concat());
    if let Some(c) = all.covers.iter().find(|c| !c.fits(s, &hills)) {
        bail!("there is no surface of the model at {:?} (within 25 cm) that can be covered: it has to face up, and not be too steep", c.at.to_array());
    }
    Ok(all)
}

/// Trees and shrubs over an area, in one layer of the picture.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct WoodArg {
    layer: Layer,
    #[serde(default)]
    mix: Growth,
    density: Option<f32>,
    clumping: Option<f32>,
    size: Option<f32>,
    #[serde(default)]
    seed: u32,
}

/// (They're set out from where the picture is taken.)
fn woods(all: &[WoodArg], camera: &Camera, s: &Scene) -> Result<Vec<Wood>> {
    all.iter().map(|w| {
        ensure!([w.density, w.clumping, w.size].into_iter().flatten().all(f32::is_finite), "a wood's numbers have to be numbers");
        let usual = Wood::new(w.layer, w.mix, camera, s);
        let of = |v: Option<f32>, usual: f32, most: std::ops::RangeInclusive<f32>| v.unwrap_or(usual).clamp(*most.start(), *most.end());
        Ok(Wood { density: of(w.density, usual.density, 0.0..=1.0), clumping: of(w.clumping, usual.clumping, 0.0..=1.0), size: of(w.size, usual.size, WOOD_SIZES), seed: w.seed, ..usual })
    }).collect()
}

/// Plants along a path.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct RowArg {
    path: Vec<[f32; 3]>,
    kinds: Vec<String>,
    spacing: Option<f32>,
    uneven: Option<f32>,
    aside: Option<f32>,
    turned: Option<f32>,
    size: Option<f32>,
    sizes: Option<f32>,
    #[serde(default)]
    seed: u32,
}

fn rows(all: &[RowArg]) -> Result<Vec<Row>> {
    use crate::rows::{grows, ASIDE, MOST_PLACES, MOST_ROWS, SPACINGS};
    ensure!(all.len() <= MOST_ROWS, "not more than {MOST_ROWS} rows of plants");
    all.iter().map(|r| {
        ensure!(r.path.iter().flatten().chain([&r.spacing, &r.uneven, &r.aside, &r.turned, &r.size, &r.sizes].into_iter().flatten()).all(|v| v.is_finite()), "a row's numbers have to be numbers");
        ensure!((2..=MOST_PLACES).contains(&r.path.len()), "a row's path has 2 to {MOST_PLACES} places");
        let plants = || names(crate::shapes::LIBRARY.iter().map(|e| e.id).filter(|k| grows(k)));
        ensure!(!r.kinds.is_empty(), "a row has to say its kinds; there is: {}", plants());
        if let Some(k) = r.kinds.iter().find(|k| !grows(k)) {
            bail!("\"{k}\" can't be planted in a row; these can: {}", plants());
        }
        let usual = Row::new(&[]);
        let of = |v: Option<f32>, usual: f32, most: std::ops::RangeInclusive<f32>| v.unwrap_or(usual).clamp(*most.start(), *most.end());
        let row = Row { path: r.path.iter().map(|p| Vec3::from(*p)).collect(), kinds: r.kinds.clone(), spacing: of(r.spacing, usual.spacing, SPACINGS), uneven: of(r.uneven, usual.uneven, 0.0..=1.0), aside: of(r.aside, usual.aside, ASIDE), turned: of(r.turned, usual.turned, 0.0..=1.0), size: of(r.size, usual.size, SIZES), sizes: of(r.sizes, usual.sizes, 0.0..=1.0), seed: r.seed, hidden: false };
        ensure!(row.sane(), "a row of plants is too far away");
        Ok(row)
    }).collect()
}

fn covers(all: &[CoverArg]) -> Result<Vec<Cover>> {
    ensure!(all.len() <= crate::cover::MOST_COVERS, "not more than {} surfaces can be covered", crate::cover::MOST_COVERS);
    all.iter().map(|c| {
        ensure!(c.at.iter().chain(&c.thick).chain(&c.tall).all(|v| v.is_finite()), "a cover's numbers have to be numbers");
        let cover = Cover { thick: c.thick.unwrap_or(1.0).clamp(0.0, 1.0), tall: c.tall.unwrap_or(1.0).clamp(0.1, 10.0), seed: c.seed, ..Cover::new(c.at.into(), c.mix) };
        ensure!(cover.sane(), "a cover is too far away");
        Ok(cover)
    }).collect()
}

/// Which thing it is: one of the library, one of the person's own by its name, or a model file, which is read and kept for next time.
fn kind_of(p: &PropArg) -> Result<String> {
    use crate::own::{self, Which, UNITS, UPS};
    let Some(from) = &p.file else {
        ensure!(p.units.is_none() && p.up.is_none(), "units and up are for a prop from a \"file\"");
        if crate::shapes::LIBRARY.iter().any(|e| e.id == p.kind) || own::name(&p.kind).is_some() {
            return Ok(p.kind.clone());
        }
        let own = own::list();
        let there = crate::shapes::LIBRARY.iter().map(|e| e.id).chain(own.iter().map(|e| e.name.as_str()));
        return own.iter().find(|e| e.name.eq_ignore_ascii_case(&p.kind)).map(|e| e.kind.clone()).with_context(|| format!("there is no prop called \"{}\"; there is: {}", p.kind, names(there)));
    };
    ensure!(p.kind.is_empty(), "a prop has a \"kind\" or a \"file\", not both");
    safe::here(from)?;
    // (read once, however often it's placed)
    type Read = (PathBuf, Option<std::time::SystemTime>);
    static READ: Mutex<Vec<(Read, String)>> = Mutex::new(vec![]);
    let key = (from.canonicalize().with_context(|| format!("there is no {}", from.display()))?, std::fs::metadata(from).and_then(|m| m.modified()).ok());
    let known = held(&READ).iter().find(|r| r.0 == key).map(|r| r.1.clone());
    let hash = match known {
        Some(h) => h,
        None => {
            let h = own::bring(from).with_context(|| format!("{} can't be placed", from.display()))?;
            let mut all = held(&READ);
            all.truncate(100);
            all.push((key, h.clone()));
            h
        }
    };
    let up = p.up.as_deref().map_or(Some(0), |u| UPS.iter().position(|x| x.eq_ignore_ascii_case(u))).with_context(|| format!("up is which way is up in the file: {}", UPS.join(", ")))? as u8;
    let unit = match &p.units {
        Some(u) => UNITS.iter().position(|x| x.0.eq_ignore_ascii_case(u)).with_context(|| format!("units is {}", names(UNITS.iter().map(|u| u.0))))? as u8,
        None => own::guess(own::look(&hash, up)?.0),
    };
    let kind = Which { hash, up, unit }.kind();
    own::named(&kind, &from.file_stem().unwrap_or_default().to_string_lossy());
    Ok(kind)
}

fn props(set: &[PropArg], grass: &[GrassArg], breeze: f32) -> Result<Props> {
    ensure!(breeze.is_finite(), "breeze has to be a number");
    ensure!(set.len() <= crate::props::MOST_PROPS, "not more than {} props", crate::props::MOST_PROPS);
    ensure!(grass.len() <= crate::props::MOST_LAWNS, "not more than {} areas of grass", crate::props::MOST_LAWNS);
    let mut out = Props { breeze: breeze.clamp(0.0, 1.0), ..Default::default() };
    for p in set {
        ensure!(p.at.iter().chain(&p.turn).chain(&p.scale).chain(&p.pace).chain(p.walk.iter().flatten()).all(|v| v.is_finite()), "a prop's numbers have to be numbers");
        let kind = kind_of(p)?;
        let walk: Vec<Vec3> = p.walk.iter().map(|w| Vec3::from(*w)).collect();
        ensure!(walk.len() <= crate::props::MOST_STEPS, "not more than {} places to walk to", crate::props::MOST_STEPS);
        ensure!(walk.is_empty() || Prop::new(&kind, Vec3::ZERO).can_walk(), "\"{}\" can't walk; these can: {}", p.kind, names(crate::shapes::LIBRARY.iter().filter(|e| e.walks).map(|e| e.id)));
        let pace = p.pace.unwrap_or(1.3).clamp(*crate::props::PACES.start(), *crate::props::PACES.end());
        out.set.push(Prop { walk, pace, turn: p.turn.unwrap_or(0.0).rem_euclid(360.0), scale: p.scale.unwrap_or(1.0).clamp(*SIZES.start(), *SIZES.end()), ..Prop::new(&kind, p.at.into()) });
    }
    for g in grass {
        ensure!(g.from.iter().chain(&g.to).chain(&g.thick).chain(&g.tall).chain(&g.plants).all(|v| v.is_finite()), "the grass's numbers have to be numbers");
        out.lawns.push(Lawn { thick: g.thick.unwrap_or(1.0).clamp(0.0, 1.0), tall: g.tall.unwrap_or(1.0).clamp(0.1, 10.0), plants: g.plants.unwrap_or(0.0).clamp(0.0, 1.0), ..Lawn::new(g.from.into(), g.to.into()) });
    }
    ensure!(out.sane(), "a prop or an area of grass is too far away");
    Ok(out)
}

/// Lights set together, by their names.
#[derive(Deserialize, Clone, Default)]
struct GroupArg {
    name: String,
    lights: Vec<String>,
    on: Option<bool>,
    brightness: Option<f32>,
    kelvin: Option<f32>,
    // (it was spelled "colour" up to 0.3.2)
    #[serde(rename = "color", alias = "colour")]
    colour: Option<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Bulb,
    Spotlight,
    Panel,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct AddArg {
    kind: Kind,
    at: [f32; 3],
    #[serde(default)]
    name: String,
    aim: Option<[f32; 3]>,
    size: Option<f32>,
    width: Option<f32>,
    height: Option<f32>,
    on: Option<bool>,
    brightness: Option<f32>,
    kelvin: Option<f32>,
    // (it was spelled "colour" up to 0.3.2)
    #[serde(rename = "color", alias = "colour")]
    colour: Option<String>,
    beam: Option<f32>,
    profile: Option<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Time {
    Day,
    Dusk,
    Night,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct LightArgs {
    time: Option<Time>,
    /// a photographed sky in place of the sun: a ready-made one's name, or a .hdr file
    sky: Option<String>,
    sky_turn: f32,
    sky_light: Option<f32>,
    sky_behind: Option<f32>,
    sun: Option<[f32; 2]>,
    brighter: Option<f32>,
    haze: Option<f32>,
    /// 0 to 100: how much things far off fade into the air
    far_haze: Option<f32>,
    lamps: Option<bool>,
    lights: Vec<LightArg>,
    add_lights: Vec<AddArg>,
    light_groups: Vec<GroupArg>,
    decals: Vec<DecalArg>,
    /// surfaces made another material, by the names `scene_info` gives (a film takes them from the top, not from light_points)
    materials: Vec<MaterialArg>,
    props: Vec<PropArg>,
    cover: Vec<CoverArg>,
    rows: Vec<RowArg>,
    woods: Vec<WoodArg>,
    terrain: Vec<LandArg>,
    grass: Vec<GrassArg>,
    breeze: Option<f32>,
    /// what's behind the model where the sky would be: "sky", "clear", "#rrggbb" or a picture's file
    backdrop: Option<String>,
    /// a saved picture has its passes saved beside it
    passes: bool,
    /// as if it were painted
    watercolor: Option<bool>,
    paint: Option<PaintArg>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct PaintArg {
    lines: Option<f32>,
    wash: Option<f32>,
    color: Option<f32>,
    texture: Option<f32>,
}

#[derive(Deserialize)]
pub struct PictureArgs {
    /// (the model that's open, if it isn't said)
    model: Option<PathBuf>,
    #[serde(flatten)]
    camera: CameraArgs,
    #[serde(flatten)]
    light: LightArgs,
    ceiling: Option<bool>,
    /// the real sun at the place the model says it is: the day ("2026-06-21", today if not said) and the time ("15:30", 13:00)
    date: Option<String>,
    clock: Option<String>,
    size: Option<[u32; 2]>,
    /// or a sheet to print on ("A4", "Letter"), which way up (upright if not said) and the dots an inch (300): the picture then says them
    print: Option<String>,
    landscape: Option<bool>,
    dpi: Option<u32>,
    samples: Option<u32>,
    /// or how clean by name: draft, good, better, best or finest; samples, if said, wins
    quality: Option<String>,
    save_to: Option<PathBuf>,
    #[serde(default)]
    replace: bool,
    /// send the picture back in the answer too (small, as a jpeg)
    #[serde(default)]
    image: bool,
}

#[derive(Deserialize)]
pub struct FilmArgs {
    #[serde(flatten)]
    shot: PictureArgs,
    seconds: Option<f32>,
    #[serde(rename = "move")]
    how: Option<String>,
    #[serde(default)]
    day: bool,
    /// how it starts and stops: smooth (if not said), soft or even
    ease: Option<String>,
    /// pictures a second in an .mp4: 24 (if not said), 30 or 60
    fps: Option<f32>,
    #[serde(default)]
    camera_points: Vec<CameraPoint>,
    #[serde(default)]
    light_points: Vec<LightPoint>,
    /// pack an .mp4 as AV1 instead of H.264
    #[serde(default)]
    av1: bool,
}

/// A walkthrough: 360 panoramas from several places, linked in one web page.
#[derive(Deserialize)]
pub struct WalkArgs {
    /// (the model that's open, if it isn't said)
    model: Option<PathBuf>,
    /// the places, as views of the model or saved in the window, by name; "all" is every one (what is used if no place is said)
    #[serde(default)]
    views: Vec<String>,
    /// and places of your own: where the eye is, and what to call it
    #[serde(default)]
    places: Vec<StandArg>,
    #[serde(flatten)]
    light: LightArgs,
    ceiling: Option<bool>,
    date: Option<String>,
    clock: Option<String>,
    samples: Option<u32>,
    quality: Option<String>,
    /// how tall each panorama is, 512, 1024 (if not said) or 2048
    height: Option<u32>,
    save_to: Option<PathBuf>,
    #[serde(default)]
    replace: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StandArg {
    name: Option<String>,
    eye: [f32; 3],
}

#[derive(Deserialize)]
struct CameraPoint {
    at: f32,
    #[serde(flatten)]
    camera: CameraArgs,
}

#[derive(Deserialize)]
struct LightPoint {
    at: f32,
    #[serde(flatten)]
    light: LightArgs,
}

fn seen<'a>(stage: &'a Stage, c: &Camera, ceiling: bool) -> &'a Scene {
    stage.seen(c, ceiling).0
}

fn camera(stage: &Stage, mine: &[(String, Camera)], scene: Option<&Kept>, a: &CameraArgs) -> Result<Camera> {
    camera_in(&stage.views, mine, scene.and_then(|s| s.camera.as_ref()), a)
}

/// `from`: where it's looked at from if no view is said.
fn camera_in(views: &[(String, Camera)], mine: &[(String, Camera)], from: Option<&Camera>, a: &CameraArgs) -> Result<Camera> {
    let mut c = match &a.view {
        Some(v) => views::find(views, mine, v).with_context(|| format!("there is no view called \"{v}\"; there is: {}", names(views.iter().chain(mine).map(|v| v.0.as_str()))))?.clone(),
        // (a scene is looked at from where it was saved)
        None => from.unwrap_or_else(|| &views[0].1).clone(),
    };
    ensure!(a.eye.iter().chain(&a.target).flatten().all(|v| v.is_finite()), "a place has to be three numbers");
    c.eye = a.eye.map_or(c.eye, Vec3::from);
    c.target = a.target.map_or(c.target, Vec3::from);
    c.fov = a.fov.unwrap_or(c.fov).clamp(5.0, 120.0);
    c.shape = a.shape.unwrap_or(c.shape);
    if let Some(h) = a.cut_above {
        ensure!(h.is_finite(), "cut_above is a height in meters");
        c.cut = Some(crate::trace::Cut { toward: Vec3::Z, at: h });
    }
    ensure!(c.eye.distance(c.target) > 1e-3, "the camera is where it's looking: eye and target have to differ");
    ensure!(a.focus.is_none_or(|f| f.is_finite() && f > 0.0), "focus is how far from the camera is sharp, in meters, more than 0");
    ensure!(a.blur.is_none_or(f32::is_finite), "blur is a number from 0 to 100");
    // (the blur a view was saved with is kept, as how much of it there is, wherever what's sharp is moved to)
    let blur = a.blur.map_or_else(|| c.blur(), |b| b.clamp(0.0, 100.0) / 100.0);
    if let Some(f) = a.focus {
        c.focus = Some(f);
    }
    c.set_blur(blur);
    Ok(c)
}

/// A linear colour as the "#rrggbb" it's written as.
fn hex(c: Vec3) -> String {
    let part = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    format!("#{:02x}{:02x}{:02x}", part(c.x), part(c.y), part(c.z))
}

fn names<'a>(of: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = of.collect();
    if all.is_empty() { "none".into() } else { all.join(", ") }
}

fn colour(text: &str) -> Result<Vec3> {
    let hex = text.trim_start_matches('#');
    let n = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6).with_context(|| format!("a color is like #ff8800, not \"{text}\""))?;
    Ok(window::linear([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
}

impl LightArg {
    fn over(&self, d: Dial) -> Result<Dial> {
        ensure!(self.aim.iter().flatten().chain(&self.brightness).chain(&self.kelvin).chain(&self.beam).all(|v| v.is_finite()), "a light's numbers have to be numbers");
        Ok(Dial {
            on: self.on.unwrap_or(d.on),
            stops: self.brightness.unwrap_or(d.stops).clamp(-8.0, 8.0),
            kelvin: self.kelvin.unwrap_or(d.kelvin).clamp(1000.0, 12_000.0),
            colour: match &self.colour {
                Some(c) => Some(colour(c)?),
                None if self.kelvin.is_some() => None,
                None => d.colour,
            },
            beam: self.beam.map(|b| b.clamp(5.0, 170.0)).or(d.beam),
            aim: self.aim.map(Vec3::from).or(d.aim),
            group: d.group,
            profile: match self.profile.as_deref() {
                None => d.profile,
                Some("none" | "") => None,
                Some(p) => Some(profile(p)?),
            },
        })
    }
}

/// A light's shape by its name, or read from an IES file.
fn built_in(said: &str) -> Option<crate::trace::Profile> {
    let plain = said.to_ascii_lowercase().replace([' ', '-'], "_");
    crate::trace::Profile::BUILT_IN.into_iter().find(|p| serde_json::to_value(p).ok().and_then(|v| v.as_str().map(str::to_string)) == Some(plain.clone()))
}

fn profile(said: &str) -> Result<crate::trace::Profile> {
    if let Some(p) = built_in(said) {
        return Ok(p);
    }
    let text = safe::read_text(Path::new(said), 1 << 20).with_context(|| format!("\"{said}\" is neither downlight, spot nor wall_wash, nor an IES file that can be read"))?;
    crate::trace::read_ies(&text).map_err(anyhow::Error::msg)
}

/// The sun for a date and a time of day at the model's place; nothing if neither was asked for, and a plain refusal if there's
/// no place to have a real sun at.
fn real_sun(stage: &Stage, date: &Option<String>, clock: &Option<String>) -> Result<Option<[f32; 2]>> {
    real_sun_at(stage.location, date, clock)
}

fn real_sun_at(location: Option<place::Spot>, date: &Option<String>, clock: &Option<String>) -> Result<Option<[f32; 2]>> {
    if date.is_none() && clock.is_none() {
        return Ok(None);
    }
    let day = date.as_deref().map(place::Date::parse).transpose().map_err(anyhow::Error::msg)?;
    let hours = clock.as_deref().map(place::parse_time).transpose().map_err(anyhow::Error::msg)?;
    let Some(spot) = location else {
        bail!("this model doesn't say where it is, so there is no real sun for a date and clock time: give sun, or time (day, dusk or night), or set a location in SketchCraft and save it again")
    };
    Ok(place::Place { file: Some(spot), ..Default::default() }.sun_on(day, hours, place::local_offset()))
}

/// How it's lit and what's in it, as asked for; `kept`: on top of how a scene has it, where lists are added to, and the rest is replaced by what's said.
fn setup(stage: &Stage, camera: &Camera, ceiling: bool, kept: Option<&Setup>, a: &LightArgs, real: Option<[f32; 2]>) -> Result<Setup> {
    setup_in(seen(stage, camera, ceiling), camera, kept, a, real)
}

fn setup_in(scene: &Scene, camera: &Camera, kept: Option<&Setup>, a: &LightArgs, real: Option<[f32; 2]>) -> Result<Setup> {
    let mut at = sun::where_is(sun::place(scene, camera, studio::ASPECT).sun);
    at[1] = match a.time {
        Some(Time::Dusk) => sun::DUSK,
        Some(Time::Night) => sun::NIGHT,
        _ => at[1],
    };
    // (said outright, then the real sun, then the time of day)
    let new_sun = a.sun.is_some() || real.is_some() || a.time.is_some();
    let at = a.sun.or(real).or(kept.filter(|_| !new_sun).map(|k| k.sun)).unwrap_or(at);
    ensure!(at.iter().all(|v| v.is_finite()), "the sun's direction and height are two numbers of degrees");
    let mut dials = kept.map(|k| k.dials.clone()).unwrap_or_default();
    let had = dials.own.iter().map(|o| o.id).max().unwrap_or(0);
    for l in &a.lights {
        let of: Vec<_> = scene.fixtures.iter().filter(|f| f.name.eq_ignore_ascii_case(&l.name)).collect();
        // (one that was added in the scene goes by its name too)
        let mut own = false;
        for o in dials.own.iter_mut().filter(|o| !o.name.is_empty() && o.name.eq_ignore_ascii_case(&l.name)) {
            (o.dial, own) = (l.over(o.dial)?, true);
        }
        ensure!(own || !of.is_empty(), "there is no light called \"{}\" in this model; there is: {}", l.name, names(scene.fixtures.iter().map(|f| f.name.as_str())));
        for f in of {
            let was = dials.set.get(&f.key).copied().unwrap_or_default();
            dials.set.insert(f.key, l.over(was)?);
        }
    }
    ensure!(dials.own.len() + a.add_lights.len() <= MOST_OWN, "not more than {MOST_OWN} lights can be added");
    for (i, l) in a.add_lights.iter().enumerate() {
        ensure!(l.at.iter().chain(&l.size).chain(&l.width).chain(&l.height).all(|v| v.is_finite()), "a light's numbers have to be numbers");
        let of = LightArg { name: String::new(), on: l.on, brightness: l.brightness, kelvin: l.kelvin, colour: l.colour.clone(), beam: if l.kind == Kind::Spotlight { l.beam.or(Some(40.0)) } else { l.beam }, aim: l.aim, profile: l.profile.clone() };
        let at = Vec3::from(l.at);
        let toward = (l.aim.map_or(at - Vec3::Z, Vec3::from) - at).normalize_or(-Vec3::Z);
        let mut own = Own { name: l.name.clone(), id: had + i as u64 + 1, ..Own::new(at, of.over(Dial { aim: Some(at - Vec3::Z), ..Dial::default() })?) };
        if let Some(s) = l.size {
            own.radius = (s * 0.5).clamp(0.005, 2.0);
        }
        if l.kind == Kind::Panel {
            let [u, v] = window::along(toward);
            let half = |s: Option<f32>| s.unwrap_or(0.6).clamp(0.02, 50.0) * 0.5;
            own.panel = Some([u * half(l.width), v * half(l.height)]);
            own.dial.beam = None;
        }
        dials.own.push(own);
    }
    let groups = dials.groups.len();
    ensure!(groups + a.light_groups.len() < 250, "that's too many groups of lights");
    for (i, g) in a.light_groups.iter().enumerate() {
        ensure!(g.brightness.iter().chain(&g.kelvin).all(|v| v.is_finite()), "a group's numbers have to be numbers");
        let n = (groups + i) as u8 + 1;
        for name in &g.lights {
            let mut found = false;
            for f in scene.fixtures.iter().filter(|f| f.name.eq_ignore_ascii_case(name)) {
                dials.set.entry(f.key).or_default().group = n;
                found = true;
            }
            for o in dials.own.iter_mut().filter(|o| o.name.eq_ignore_ascii_case(name)) {
                (o.dial.group, found) = (n, true);
            }
            ensure!(found, "the group \"{}\" has \"{name}\" in it, but there is no light called that; there is: {}", g.name, names(scene.fixtures.iter().map(|f| f.name.as_str()).chain(dials.own.iter().map(|o| o.name.as_str()).filter(|n| !n.is_empty()))));
        }
        dials.groups.push(crate::trace::LightGroup {
            name: g.name.clone(),
            on: g.on.unwrap_or(true),
            stops: g.brightness.unwrap_or(0.0).clamp(-8.0, 8.0),
            kelvin: g.kelvin.map_or(crate::trace::Dial::default().kelvin, |k| k.clamp(1000.0, 12_000.0)),
            colour: g.colour.as_deref().map(colour).transpose()?,
        });
    }
    let mut coats = kept.map(|k| k.coats.clone()).unwrap_or_default();
    ensure!(coats.decals.len() + a.decals.len() <= crate::trace::MOST_DECALS, "not more than {} decals", crate::trace::MOST_DECALS);
    let mut new = placed(scene, a, &coats.props.lands)?;
    new.woods = woods(&a.woods, camera, scene)?;
    coats.props.add(new);
    ensure!(coats.props.sane(), "that's more than a scene can have in it");
    for d in &a.decals {
        let (at, facing) = match d.facing {
            Some(f) => (Vec3::from(d.at), Vec3::from(f).try_normalize().context("a decal's facing is which way it faces, not nothing")?),
            None => surface_near(scene, Vec3::from(d.at)).with_context(|| format!("there's no surface within half a meter of {:?} for a decal to go on", d.at))?,
        };
        let picture = PathBuf::from(&d.picture);
        ensure!(d.at.iter().chain(d.facing.iter().flatten()).chain(&d.width).chain(&d.turn).all(|v| v.is_finite()), "a decal's numbers have to be numbers");
        safe::readable(&picture, safe::MOST_PICTURE)?;
        ensure!(image::image_dimensions(&picture).is_ok(), "\"{}\" isn't a picture that can be read", d.picture);
        coats.decals.push(crate::trace::Decal { width: d.width.unwrap_or(1.0).clamp(0.01, 100.0), turn: d.turn.unwrap_or(0.0), ..crate::trace::Decal::new(picture, at, facing) });
    }
    ensure!(a.materials.len() <= MOST_MATERIALS, "not more than {MOST_MATERIALS} materials can be changed at once");
    for m in &a.materials {
        let known = scene.paints();
        let id = known.iter().map(|p| p.0).find(|p| p.eq_ignore_ascii_case(m.name.trim())).with_context(|| format!("there is no material called \"{}\" in this model (scene_info lists them); there is: {}", m.name, names(known.iter().map(|p| p.0).take(30))))?;
        coats.set.insert(id.to_string(), m.coat()?);
    }
    let sky = match &a.sky {
        Some(said) => {
            let of = |v: Option<f32>| v.unwrap_or(1.0).clamp(*crate::skies::STRENGTHS.start(), *crate::skies::STRENGTHS.end());
            let sky = crate::skies::Sky { turn: a.sky_turn, light: of(a.sky_light), behind: of(a.sky_behind), ..crate::skies::Sky::new(crate::skies::said(said)) };
            ensure!(sky.sane(), "a sky's numbers have to be numbers, and its file on this computer");
            sky.from.get()?;
            Some(sky)
        }
        // (a time or a sun that's asked for is seen by: a photographed sky would hide it)
        None => kept.filter(|_| !new_sun).and_then(|k| k.sky.clone()),
    };
    let backdrop = a.backdrop.as_deref().map(crate::look::Backdrop::parse).transpose().map_err(anyhow::Error::msg)?;
    let mut post = kept.map(|k| k.post.clone()).unwrap_or_default();
    post.backdrop = backdrop.unwrap_or(post.backdrop);
    post.passes = a.passes;
    // (to say how it's painted is to ask for it)
    post.watercolor = a.watercolor.unwrap_or(post.watercolor || a.paint.is_some());
    if let Some(p) = &a.paint {
        let of = |said: Option<f32>, was: f32| said.unwrap_or(was).clamp(0.0, crate::watercolor::MOST);
        let was = post.paint;
        post.paint = crate::watercolor::Paint { lines: of(p.lines, was.lines), wash: of(p.wash, was.wash), color: of(p.color, was.color), texture: of(p.texture, was.texture) };
    }
    let mut weather = kept.map(|k| k.weather).unwrap_or_default();
    weather.clear = a.far_haze.map_or(weather.clear, |v| 1.0 - v.clamp(0.0, 100.0) / 100.0);
    let of = |said: Option<f32>, kept: Option<f32>| said.or(kept).unwrap_or(0.0);
    Ok(Setup { weather, sun: [at[0].rem_euclid(360.0), at[1].clamp(sun::NIGHT, 90.0)], brighter: of(a.brighter, kept.map(|k| k.brighter)).clamp(-8.0, 8.0), haze: of(a.haze, kept.map(|k| k.haze)).clamp(0.0, 100.0), lamps: a.lamps.unwrap_or(kept.is_none_or(|k| k.lamps)), dials, post, coats, sky, ..kept.cloned().unwrap_or_default() })
}

/// What the scene is made of, as it looks with the person's changes on it (`coats`).
fn materials_in(scene: &Scene, coats: Option<&crate::trace::Coats>) -> Vec<Value> {
    scene.paints().into_iter().map(|(name, m)| {
        let mut m = m.clone();
        if let Some(c) = coats.and_then(|c| c.get(name)) {
            c.apply(&mut m);
        }
            // (a grain's picture is kept dark, and its colour multiplied back in)
            let c = if m.picture.is_some() { m.color / crate::trace::GRAIN_TOP } else { m.color };
            json!({ "name": name, "color": hex(c), "colour": hex(c), "kind": match m.kind { crate::trace::Kind::Solid => "solid", crate::trace::Kind::Glass => "glass", crate::trace::Kind::Light => "light" }, "rough": m.rough, "metal": m.metal, "solid_glass": m.solid, "glow": m.glow, "ripple": m.ripple, "picture": m.picture.is_some() })
        }).collect()
}

/// The scene that's open in the window, for an assistant that works in it (see `window::assistant`).
pub struct Here {
    pub name: String,
    pub scene: Arc<Scene>,
    pub views: Vec<(String, Camera)>,
    pub mine: Vec<(String, Camera)>,
    pub location: Option<place::Spot>,
    pub setup: Setup,
    pub camera: Camera,
}

/// A prop, by what it is and about where it stands.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct There {
    kind: String,
    at: [f32; 3],
}

#[derive(Deserialize)]
struct ChangeArgs {
    #[serde(flatten)]
    camera: CameraArgs,
    #[serde(flatten)]
    light: LightArgs,
    date: Option<String>,
    clock: Option<String>,
    #[serde(default)]
    remove_props: Vec<There>,
    #[serde(default)]
    remove_lights: Vec<String>,
    #[serde(default)]
    restore_materials: Vec<String>,
}

/// What's in the window: what `change_window` can change, and how it is now.
pub fn window_scene(h: &Here) -> Value {
    let (lo, hi) = h.scene.extent();
    let (s, p) = (&h.setup, &h.setup.coats.props);
    let dial = |d: &Dial| json!({ "on": d.on, "brightness": d.stops, "kelvin": d.kelvin, "aim": d.aim });
    let sky = s.sky.as_ref().map(|k| k.from.name());
    json!({
        "model": h.name,
        "from": lo, "to": hi,
        "camera": { "eye": h.camera.eye, "target": h.camera.target, "fov": h.camera.fov },
        "views": h.views.iter().chain(&h.mine).map(|v| v.0.as_str()).collect::<Vec<_>>(),
        "sun": s.sun, "sky": sky, "brighter": s.brighter, "haze": s.haze, "far_haze": ((1.0 - s.weather.clear) * 100.0).round(), "lamps": s.lamps,
        "lights": h.scene.fixtures.iter().map(|f| json!({ "name": f.name, "middle": (f.lo + f.hi) * 0.5, "now": dial(&s.dials.set.get(&f.key).copied().unwrap_or_default()) }))
            .chain(s.dials.own.iter().map(|o| json!({ "name": o.name, "middle": o.at, "added": true, "now": dial(&o.dial) }))).collect::<Vec<_>>(),
        "materials": materials_in(&h.scene, Some(&s.coats)),
        "ready_materials": READY.iter().map(|r| r.name).collect::<Vec<_>>(),
        "props": p.set.iter().map(|p| json!({ "kind": crate::own::name(&p.kind).unwrap_or_else(|| p.kind.clone()), "at": p.at, "turn": p.turn, "scale": p.scale })).collect::<Vec<_>>(),
        "prop_kinds": crate::shapes::LIBRARY.iter().map(|e| e.id.to_string()).chain(crate::own::list().into_iter().map(|e| e.name)).collect::<Vec<_>>(),
        "location": h.location.map(|l| json!({ "lat": l.lat, "lon": l.lon, "north": l.north })),
    })
}

/// The window's assistant works with the scene, and not with the person's files: nothing it says may name one. (An own model
/// or a picture that's in the scene already stays.)
fn names_no_file(a: &LightArgs) -> Result<()> {
    let shape = |p: &Option<String>| p.as_deref().is_none_or(|p| p.eq_ignore_ascii_case("none") || built_in(p).is_some());
    ensure!(a.props.iter().all(|p| p.file.is_none()), "a prop can't come from a file here: the person can add it with \"Add your own…\", and then it has a name");
    ensure!(a.terrain.iter().all(|t| t.file.is_none()), "terrain can't come from a file here: the person can add it");
    ensure!(a.decals.is_empty(), "a decal can't be put up from here, since its picture is a file: the person can do it");
    ensure!(a.lights.iter().map(|l| &l.profile).chain(a.add_lights.iter().map(|l| &l.profile)).all(shape), "a light's shape is downlight, spot, wall_wash or none here, and not a file");
    ensure!(a.sky.as_deref().is_none_or(|s| crate::skies::said(s).ready().is_some()), "the sky is one of the ready-made ones here, and not a file: {}", crate::skies::READY.map(|r| r.id).join(", "));
    ensure!(a.backdrop.as_deref().is_none_or(|b| ["sky", "clear"].contains(&b.trim()) || b.trim().starts_with('#')), "what's behind the model is \"sky\", \"clear\" or a color as #rrggbb here, and not a file");
    Ok(())
}

/// How the scene in the window is with what's asked for on top.
pub fn window_change(h: &Here, args: Value) -> Result<(Setup, Camera)> {
    let known = window_tools();
    let known = known[1]["inputSchema"]["properties"].as_object().context("there are no arguments")?;
    let said = args.as_object().context("the arguments are an object")?;
    ensure!(!said.is_empty(), "say what to change: {}", names(known.keys().map(String::as_str)));
    // (a word that isn't known would do nothing, and nobody would know)
    if let Some(odd) = said.keys().find(|k| !known.contains_key(*k)) {
        bail!("change_window has no \"{odd}\"; it has: {}", names(known.keys().map(String::as_str)));
    }
    let a: ChangeArgs = serde_json::from_value(args)?;
    names_no_file(&a.light)?;
    let camera = camera_in(&h.views, &h.mine, Some(&h.camera), &a.camera)?;
    let mut kept = h.setup.clone();
    for r in &a.remove_props {
        ensure!(r.at.iter().all(|v| v.is_finite()), "a place has to be three numbers");
        let set = &mut kept.coats.props.set;
        let called = |k: &str| k.eq_ignore_ascii_case(&r.kind) || crate::own::name(k).is_some_and(|n| n.eq_ignore_ascii_case(&r.kind));
        let far = |i: &usize| set[*i].at.distance(Vec3::from(r.at));
        let i = (0..set.len()).filter(|i| called(&set[*i].kind) && far(i) < 0.5).min_by(|a, b| far(a).total_cmp(&far(b))).with_context(|| format!("there is no {} within half a meter of {:?} (window_scene lists the props)", r.kind, r.at))?;
        set.remove(i);
    }
    for name in &a.remove_lights {
        let had = kept.dials.own.len();
        kept.dials.own.retain(|o| o.name.is_empty() || !o.name.eq_ignore_ascii_case(name));
        ensure!(kept.dials.own.len() < had, "no light called \"{name}\" was added here (the model's own can be put out with lights: on false)");
    }
    for name in &a.restore_materials {
        let id = kept.coats.set.keys().find(|k| k.eq_ignore_ascii_case(name.trim())).cloned().with_context(|| format!("\"{name}\" is as the model has it"))?;
        kept.coats.set.remove(&id);
    }
    let real = real_sun_at(h.location, &a.date, &a.clock)?;
    let mut new = setup_in(&h.scene, &camera, Some(&kept), &a.light, real)?;
    // (that's asked for when a picture is saved, which isn't done from here)
    new.post.passes = kept.post.passes;
    if new.sun != kept.sun {
        // (the sun is where it was put now, and not where it really is)
        new.place.real = false;
        // (nor behind a sky the model brought)
        new.drawn_sky = true;
    }
    ensure!(crate::setup::Sane::sane(&new), "that's more than a scene can have in it");
    Ok((new, camera))
}

/// The tools that work in the open window. What they take is what `render_picture` does.
pub fn window_tools() -> Value {
    let all = catalog();
    let picture = all.as_array().into_iter().flatten().find(|t| t["name"] == "render_picture").map(|t| t["inputSchema"]["properties"].clone()).unwrap_or_default();
    let mut takes = picture.as_object().cloned().unwrap_or_default();
    takes.retain(|k, _| !["model", "ceiling", "size", "print", "landscape", "dpi", "samples", "quality", "replace", "image", "save_to", "passes", "decals"].contains(&k.as_str()));
    let text = |what: &str| json!({ "type": "array", "items": { "type": "string" }, "description": what });
    takes.insert("remove_props".into(), json!({ "type": "array", "description": "props to take away, each by its kind and where it stands, as window_scene says", "items": { "type": "object", "required": ["kind", "at"], "properties": { "kind": { "type": "string" }, "at": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } } } }));
    takes.insert("remove_lights".into(), text("lights that were added here, by name, to take away"));
    takes.insert("restore_materials".into(), text("materials to put back as the model has them, by name"));
    let tool = |name: &str, what: &str, takes: Value, reads: bool| json!({ "name": name, "description": what, "inputSchema": { "type": "object", "properties": takes }, "annotations": { "readOnlyHint": reads, "openWorldHint": false } });
    json!([
        tool("window_scene", "What's open in RenderCraft's window right now, which the person is looking at: the camera, the sun, lights, materials and props. Works only while the person has switched on \"Work with an assistant\" in the Edit menu.", json!({}), true),
        tool("change_window", "Changes the scene in the open window; the person sees it straight away, and can undo it. What's said goes on top of what's there: props and lights are added, materials and the sun are changed, and the rest stays. No files can be named here: only what's ready-made or in the scene already.", Value::Object(takes), false),
        tool("see_window", "The picture in the open window, as the person sees it, once it's drawn.", json!({}), true),
    ])
}

/// A path that's the same however it's written.
pub fn plain(to: &Path) -> PathBuf {
    let folder = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    folder.canonicalize().unwrap_or_else(|_| folder.into()).join(to.file_name().unwrap_or_default())
}

/// Only what it makes, and over nothing but what was made here before (`made`): the names in a model
/// from a stranger are read to the assistant too, and could talk it into anything.
pub fn may_write(to: &Path, kinds: &[&str], replace: bool, made: &HashSet<PathBuf>) -> Result<()> {
    ensure!(studio::is_kind(to, kinds), "save_to has to end in .{}", kinds.join(" or ."));
    safe::here(to)?;
    let at = plain(to);
    ensure!(at.parent().is_some_and(Path::is_dir), "there is no folder {}", to.parent().unwrap_or(to).display());
    if to.symlink_metadata().is_ok() {
        ensure!(made.contains(&at), "{} is there already, and wasn't made here just now, so it can't be written over: give another name", to.display());
        ensure!(replace, "{} is there already; say replace: true to write over it", to.display());
    }
    Ok(())
}

/// How many samples were asked for: said outright, or by the name of a quality; else `usual`.
fn samples_of(a: &PictureArgs, usual: u32) -> Result<u32> {
    let named = a.quality.as_deref().map(output::quality).transpose()?;
    Ok(a.samples.or(named).unwrap_or(usual).clamp(1, 1024))
}

fn size(of: Option<[u32; 2]>, usual: [u32; 2]) -> [u32; 2] {
    of.unwrap_or(usual).map(|s| s.clamp(64, 4096) & !1)
}

/// What's inside, even if a thread that had it came to grief.
pub fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One thing to be done. In JSON it is an object with the name in `cmd` and the rest as arguments:
/// `{"cmd": "render_picture", "model": "room.sketchcraft", "save_to": "a.png"}`. `commands` lists them all.
#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    OpenModel(OpenArgs),
    SceneInfo(InfoArgs),
    SaveScene(SceneArgs),
    RenderPicture(PictureArgs),
    MakeFilm(FilmArgs),
    MakeWalkthrough(WalkArgs),
    FilmStatus,
    StopFilm,
    WaitFilm,
    Plugins,
    RunPlugin(PluginArgs),
    Commands,
}

#[derive(Deserialize)]
pub struct OpenArgs {
    model: PathBuf,
}

/// The model with what's asked for, as one file that opens in the window.
#[derive(Deserialize)]
pub struct SceneArgs {
    #[serde(flatten)]
    shot: PictureArgs,
    /// put the model in it too, so that it opens anywhere
    #[serde(default = "yes")]
    with_model: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
pub struct PluginArgs {
    /// the name of a plugin in RenderCraft's plugins folder
    name: String,
    #[serde(default)]
    inputs: serde_json::Map<String, Value>,
}

#[derive(Deserialize)]
pub struct InfoArgs {
    /// (the model that's open, if it isn't said)
    model: Option<PathBuf>,
}

impl Command {
    /// A command from its JSON, with plain words for what is wrong with it.
    pub fn parse(v: Value) -> Result<Command> {
        let Some(name) = v.get("cmd").and_then(Value::as_str) else {
            bail!("a command is an object with its name in \"cmd\", like {{\"cmd\": \"open_model\", \"model\": \"room.sketchcraft\"}}; {{\"cmd\": \"commands\"}} lists them")
        };
        let name = name.to_string();
        serde_json::from_value(v).map_err(|e| anyhow::anyhow!("{e} (in the command \"{name}\")"))
    }
}

/// A command given as arguments for the tool of the same name (what an MCP tool call is).
pub fn named(name: &str, args: Value) -> Result<Command> {
    let mut args = match args {
        Value::Object(o) => o,
        Value::Null => Default::default(),
        _ => bail!("the arguments are an object"),
    };
    args.insert("cmd".into(), name.into());
    Command::parse(Value::Object(args))
}

/// The film being made, or the last one.
#[derive(Clone, Serialize)]
struct Progress {
    file: PathBuf,
    state: &'static str,
    percent: u32,
    seconds_so_far: u32,
    seconds_left: Option<u32>,
    trouble: Option<String>,
    #[serde(skip)]
    since: Option<Instant>,
}

type Job = Box<dyn FnOnce(&mut Studio) + Send>;

/// What's on the graphics card, on a thread of its own.
struct Studio {
    card: Card,
    open: Option<(PathBuf, Option<std::time::SystemTime>, Stage)>,
    /// if that's a scene: what's in it, and where its model is
    scene: Option<(Kept, PathBuf)>,
}

impl Studio {
    /// The model, opened again only if it has changed.
    fn stage(&mut self, path: &Path) -> Result<()> {
        // (a model a person picks in the window may be on a share; one a command names may not: before it's even looked at)
        safe::here(path)?;
        let path = path.canonicalize().with_context(|| format!("there is no {}", path.display()))?;
        let when = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.open.as_ref().is_none_or(|o| o.0 != path || o.1 != when) {
            (self.open, self.scene) = (None, None);
            let stage = if scene_file::is_scene(&path) {
                let o = scene_file::open(&path)?;
                let model = o.model.with_context(|| format!("this scene's model, {}, isn't in it: put it beside the scene", o.called))?;
                let stage = Stage::open(&self.card, &model, None)?;
                self.scene = Some((o.scene, model));
                stage
            } else {
                Stage::open(&self.card, &path, None)?
            };
            self.open = Some((path, when, stage));
        }
        Ok(())
    }

    /// The model said, or else the one that's open (opened again if its file has changed).
    fn stage_or_open(&mut self, path: Option<&Path>) -> Result<()> {
        match path {
            Some(p) => self.stage(p),
            None => {
                let open = self.open.as_ref().map(|o| o.0.clone()).context("no model is open: open_model first, or say which model")?;
                self.stage(&open)
            }
        }
    }

    /// The views that were saved in the window for the model that's open.
    fn mine(&self) -> Vec<(String, Camera)> {
        if let Some((s, _)) = &self.scene {
            return s.mine.clone();
        }
        self.open.as_ref().map(|o| views::load(&o.0)).unwrap_or_default()
    }

    /// The scene that's open, if it is one.
    fn kept(&self) -> Option<&Kept> {
        self.scene.as_ref().map(|s| &s.0)
    }

    /// Whether a room without a ceiling gets one.
    fn ceiling(&self, said: Option<bool>) -> bool {
        said.unwrap_or(self.kept().is_none_or(|k| k.ceiling))
    }

    fn now(&self) -> Result<&Stage> {
        Ok(&self.open.as_ref().context("no model is open")?.2)
    }
}

/// Where commands are done: the graphics card, the open model, the film being made, and the files made so far.
pub struct Session {
    jobs: Sender<Job>,
    film: Arc<Mutex<Option<Progress>>>,
    stop: Arc<AtomicBool>,
    /// the files made here: only those may be written over
    made: Arc<Mutex<HashSet<PathBuf>>>,
}

impl Session {
    pub fn new() -> Session {
        let (jobs, todo) = std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let mut studio: Option<Studio> = None;
            while let Ok(job) = todo.recv() {
                if studio.is_none() {
                    // (a job that's dropped unanswered says there's no graphics card)
                    studio = Card::open().ok().map(|card| Studio { card, open: None, scene: None });
                }
                if let Some(s) = &mut studio {
                    job(s);
                }
            }
        });
        Session { jobs, film: Arc::default(), stop: Arc::default(), made: Arc::default() }
    }

    /// Does something with the model and waits for it.
    fn with<T: Send + 'static>(&self, work: impl FnOnce(&mut Studio) -> Result<T> + Send + 'static) -> Result<T> {
        ensure!(!self.busy(), "a film is being made: wait for it (film_status) or stop it (stop_film)");
        let (tell, told) = std::sync::mpsc::channel();
        self.jobs.send(Box::new(move |s| _ = tell.send(work(s)))).ok().context("the part that draws has stopped; start this again")?;
        told.recv().ok().context("there's no graphics card here that RenderCraft can use, or it stopped")?
    }

    pub fn busy(&self) -> bool {
        self.film.lock().is_ok_and(|f| f.as_ref().is_some_and(|f| f.state == "working"))
    }

    /// Does one command. What comes back is JSON; what goes wrong is said in plain words.
    pub fn run(&self, command: Command) -> Result<Value> {
        match command {
            Command::OpenModel(a) => self.open_model(a),
            Command::SceneInfo(a) => self.scene_info(a),
            Command::SaveScene(a) => self.save_scene(a),
            Command::RenderPicture(a) => self.render_picture(a),
            Command::MakeFilm(a) => self.make_film(a),
            Command::MakeWalkthrough(a) => self.make_walkthrough(a),
            Command::FilmStatus => self.film_status(false),
            Command::StopFilm => self.film_status(true),
            Command::WaitFilm => {
                while self.busy() {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                self.film_status(false)
            }
            Command::Plugins => {
                let (found, trouble) = crate::plugin::all(&[]);
                Ok(json!({ "plugins": found.iter().map(|p| p.about()).collect::<Vec<_>>(), "trouble": trouble, "folder": crate::plugin::folder() }))
            }
            Command::RunPlugin(a) => self.run_plugin(&crate::plugin::Plugin::installed(&a.name)?, &a.inputs),
            Command::Commands => Ok(json!({ "commands": catalog() })),
        }
    }

    /// Runs a plugin, which asks for commands like any other way of reaching them does, and gets the same checks. It can't run
    /// plugins itself, and is never sent a picture.
    pub fn run_plugin(&self, plugin: &crate::plugin::Plugin, inputs: &serde_json::Map<String, Value>) -> Result<Value> {
        let mut host = |mut c: Value| {
            if let Some(name) = c.get("cmd").and_then(Value::as_str).filter(|n| ["run_plugin", "plugins"].contains(n)) {
                bail!("a plugin can't use {name}: plugins are run by a person, or an assistant");
            }
            if let Some(o) = c.as_object_mut() {
                o.remove("image");
            }
            self.run_json(c)
        };
        let done = plugin.run(inputs, &mut host)?;
        Ok(json!({ "plugin": plugin.manifest.name, "message": format!("{} did {} commands.", plugin.manifest.name, done.commands), "result": done.result, "log": done.log, "commands": done.commands }))
    }

    /// One command from its JSON.
    pub fn run_json(&self, v: Value) -> Result<Value> {
        self.run(Command::parse(v)?)
    }

    /// Commands in order, stopping at the first that goes wrong and saying which it was.
    pub fn run_all(&self, list: Vec<Value>) -> Result<Vec<Value>> {
        let mut done = Vec::new();
        for (i, c) in list.into_iter().enumerate() {
            let name = c.get("cmd").and_then(Value::as_str).unwrap_or("?").to_string();
            match self.run_json(c) {
                Ok(r) => done.push(r),
                Err(e) => bail!("command {} ({name}) went wrong, after {} done: {e:#}", i + 1, i),
            }
        }
        Ok(done)
    }

    /// Gives up a film that's half done (it leaves nothing), or, with `wait`, lets it finish.
    pub fn finish(&self, wait: bool) {
        if !wait {
            self.stop.store(true, Ordering::Relaxed);
        }
        for _ in 0..if wait { u32::MAX } else { 200 } {
            if !self.busy() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn open_model(&self, a: OpenArgs) -> Result<Value> {
        self.with(move |s| {
            s.stage(&a.model)?;
            let stage = s.now()?;
            let c = &stage.views[0].1;
            let mine = s.mine();
            let own: Vec<Value> = s.kept().iter().flat_map(|k| &k.setup.dials.own).filter(|o| !o.name.is_empty()).map(|o| json!({ "name": o.name, "middle": o.at, "added": true })).collect();
            let scene = seen(stage, c, true);
            let (lo, hi) = scene.extent();
            let place = sun::place(scene, c, studio::ASPECT);
            Ok(json!({
                // (the ones saved in the window too, which can be used by name all the same)
                "views": stage.views.iter().map(|v| (v, false)).chain(mine.iter().map(|v| (v, true))).map(|((n, c), saved)| json!({ "name": n, "eye": c.eye, "target": c.target, "fov": c.fov, "saved": saved, "blur": (c.blur() * 100.0).round(), "focus": c.focus })).collect::<Vec<_>>(),
                "lights": scene.fixtures.iter().map(|f| json!({ "name": f.name, "middle": (f.lo + f.hi) * 0.5 })).chain(own).collect::<Vec<_>>(),
                "scene": s.kept().is_some(),
                "from": lo, "to": hi,
                "indoors": place.indoors,
                "good_sun": sun::where_is(place.sun),
                "location": stage.location.map(|l| json!({ "lat": l.lat, "lon": l.lon, "north": l.north })),
                "triangles": scene.bvh.tris.len(),
                "not_drawn": stage.unknown,
            }))
        })
    }

    /// What's in the model that a picture can be changed by: its materials, lights and views, and how big it is.
    fn scene_info(&self, a: InfoArgs) -> Result<Value> {
        self.with(move |s| {
            s.stage_or_open(a.model.as_deref())?;
            let (stage, mine) = (s.now()?, s.mine());
            let scene = seen(stage, &stage.views[0].1, true);
            let (lo, hi) = scene.extent();
            let things: HashSet<u32> = scene.things.iter().copied().filter(|t| *t != crate::trace::GROUND).collect();
            let materials = materials_in(scene, None);
            Ok(json!({
                "model": s.open.as_ref().map(|o| o.0.clone()),
                "size": if lo.is_finite() { json!(hi - lo) } else { Value::Null },
                "triangles": scene.bvh.tris.len(),
                "objects": things.len(),
                "materials": materials,
                "ready_materials": READY.iter().map(|r| json!({ "name": r.name, "group": r.group.name(), "color": hex(window::linear(r.chip())), "colour": hex(window::linear(r.chip())) })).collect::<Vec<_>>(),
                "lights": scene.fixtures.iter().map(|f| json!({ "name": f.name, "middle": (f.lo + f.hi) * 0.5, "size": f.hi - f.lo })).collect::<Vec<_>>(),
                "your_props": crate::own::list().iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
                "views": stage.views.iter().chain(&mine).map(|v| v.0.as_str()).collect::<Vec<_>>(),
            }))
        })
    }

    /// Saves the model with what's asked for (on top of the scene that's open, if one is) as a scene.
    fn save_scene(&self, a: SceneArgs) -> Result<Value> {
        let (a, inside) = (a.shot, a.with_model);
        let to = a.save_to.clone().context("a scene needs save_to: where to put it, ending in .rendercraft")?;
        may_write(&to, &[scene_file::KIND], a.replace, &held(&self.made))?;
        let made = self.made.clone();
        self.with(move |s| {
            s.stage_or_open(a.model.as_deref())?;
            let (stage, ceiling, mine) = (s.now()?, s.ceiling(a.ceiling), s.mine());
            let camera = camera(stage, &mine, s.kept(), &a.camera)?;
            let setup = setup(stage, &camera, ceiling, s.kept().map(|k| &k.setup), &a.light, real_sun(stage, &a.date, &a.clock)?)?;
            let model = s.scene.as_ref().map(|s| &s.1).or(s.open.as_ref().map(|o| &o.0)).context("no model is open")?;
            let scene = Kept { setup, film: s.kept().map(|k| k.film.clone()).unwrap_or_default(), mine, camera: Some(camera), ceiling };
            let done = scene_file::save(scene, model, inside, &to, a.replace)?;
            held(&made).insert(plain(&to));
            let missing = scene_file::lacks(&done.missing).map_or(String::new(), |m| format!(" {m}"));
            Ok(json!({ "message": format!("Saved {}{}.{missing}", to.display(), if inside { ", with the model in it" } else { "; the model isn't in it" }), "saved": to, "missing": done.missing }))
        })
    }

    fn render_picture(&self, a: PictureArgs) -> Result<Value> {
        if let Some(to) = &a.save_to {
            may_write(to, &["png", "jpg"], a.replace, &held(&self.made))?;
            // (the passes beside it are held to the same: one made here before, and replace said, or none there)
            for p in crate::passes::names(to).iter().filter(|_| a.light.passes) {
                may_write(p, &["png", "exr"], a.replace, &held(&self.made))?;
            }
        }
        // (said before the work, and the size it comes to even if it was asked for too big)
        let shape = output::asked(a.size, a.print.as_deref(), a.landscape, a.dpi, studio::DEFAULT_SIZE)?;
        let samples = samples_of(&a, 16)?;
        let made = self.made.clone();
        let want = a.image;
        let (p, sun, saved) = self.with(move |s| {
            s.stage_or_open(a.model.as_deref())?;
            let (stage, ceiling, mine) = (s.now()?, s.ceiling(a.ceiling), s.mine());
            let camera = camera(stage, &mine, s.kept(), &a.camera)?;
            let real = real_sun(stage, &a.date, &a.clock)?;
            let setup = setup(stage, &camera, ceiling, s.kept().map(|k| &k.setup), &a.light, real)?;
            let p = studio::still_kept(&s.card, stage, &camera, &setup, ceiling, shape.size, samples, a.save_to.as_deref().map(|to| (to, a.replace, shape.dpi)))?;
            if let Some(to) = &a.save_to {
                held(&made).insert(plain(to));
                if a.light.passes {
                    held(&made).extend(crate::passes::names(to).iter().map(|p| plain(p)));
                }
            }
            Ok((p, setup.sun, a.save_to))
        })?;
        let mut said = format!("The sun is at {:.0}, {:.0}.", sun[0], sun[1]);
        if let Some(to) = &saved {
            said = format!("Saved {}. {said}", to.display());
        }
        if shape.limited {
            said = format!("{said} It is {} x {}: more than that can't be made.", p.width(), p.height());
        }
        let mut r = json!({ "message": said, "sun": sun, "saved": saved, "size": [p.width(), p.height()], "dpi": shape.dpi });
        if want {
            r["image"] = picture(&p)?;
        }
        Ok(r)
    }

    /// Draws a panorama of each place and links them in one web page. It answers when it's done.
    fn make_walkthrough(&self, a: WalkArgs) -> Result<Value> {
        let to = a.save_to.clone().context("a walkthrough needs save_to: where to put it, ending in .html")?;
        may_write(&to, &["html"], a.replace, &held(&self.made))?;
        let samples = a.samples.or(a.quality.as_deref().map(output::quality).transpose()?).unwrap_or(16).clamp(1, 1024);
        let made = self.made.clone();
        let size = a.height.unwrap_or(crate::walk::USUAL_HEIGHT);
        let place = self.with(move |s| {
            s.stage_or_open(a.model.as_deref())?;
            let (stage, ceiling, mine) = (s.now()?, s.ceiling(a.ceiling), s.mine());
            let stands: Vec<_> = a.places.iter().map(|p| crate::walkthrough::Stand { name: p.name.clone(), eye: Vec3::from(p.eye) }).collect();
            let places = crate::walkthrough::choose(&stage.views, &mine, &a.views, &stands)?;
            let setup = setup(stage, &places.first().context("a walkthrough needs places")?.1, ceiling, s.kept().map(|k| &k.setup), &a.light, real_sun(stage, &a.date, &a.clock)?)?;
            let name = s.open.as_ref().and_then(|o| o.0.file_stem().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            let walk = crate::walkthrough::Walk { name, places, setup, ceiling, height: size, samples, to: a.save_to.clone().unwrap_or_default(), replace: a.replace };
            walk.check()?;
            ensure!(walk.work() <= 4096, "that would take far too long: fewer places, or fewer samples");
            crate::walkthrough::make(&s.card, stage, &walk, |_| true)?;
            held(&made).insert(plain(&walk.to));
            Ok((walk.places.iter().map(|p| p.0.clone()).collect::<Vec<_>>(), walk.to))
        })?;
        let bytes = std::fs::metadata(&place.1).map_or(0, |m| m.len());
        Ok(json!({ "message": format!("Saved {} ({:.1} MB): {} places, {}. Open it in a browser, on a phone, or in a headset's browser.", place.1.display(), bytes as f64 / 1e6, place.0.len(), place.0.join(", ")), "saved": place.1, "places": place.0, "bytes": bytes }))
    }

    /// Checks the film, says yes, and works on by itself.
    fn make_film(&self, a: FilmArgs) -> Result<Value> {
        let to = a.shot.save_to.clone().context("a film needs save_to: where to put it, ending in .mp4 or .gif")?;
        may_write(&to, &["mp4", "gif"], a.shot.replace, &held(&self.made))?;
        let (film, stop, made) = (self.film.clone(), self.stop.clone(), self.made.clone());
        let (tell, told) = std::sync::mpsc::channel();
        ensure!(!self.busy(), "a film is being made already: wait for it (film_status) or stop it (stop_film)");
        stop.store(false, Ordering::Relaxed);
        // (it's checked before it says yes; then it works on by itself)
        let work = move |s: &mut Studio| {
            let take = match take(s, a, to) {
                Ok(t) => t,
                Err(e) => {
                    let _ = tell.send(Err(e));
                    return;
                }
            };
            let set = |p: Progress| {
                if let Ok(mut f) = film.lock() {
                    *f = Some(p);
                }
            };
            let since = Instant::now();
            let mut p = Progress { file: take.to.clone(), state: "working", percent: 0, seconds_so_far: 0, seconds_left: None, trouble: None, since: Some(since) };
            set(p.clone());
            let _ = tell.send(Ok(json!({
                "message": format!("Making {}: {} pictures of {} x {}. Ask film_status how far it is.", take.to.display(), take.frames(), take.size[0], take.size[1]),
                "file": take.to, "pictures": take.frames(), "size": take.size,
            })));
            let done = s.now().and_then(|stage| studio::shoot(&s.card, stage, &take, |done, of, _| {
                let part = f64::from(done) / f64::from(of.max(1));
                p.percent = (part * 100.0) as u32;
                p.seconds_left = (done > 0).then(|| (since.elapsed().as_secs_f64() * (1.0 - part) / part) as u32);
                set(p.clone());
                !stop.load(Ordering::Relaxed)
            }));
            if matches!(done, Ok(true)) {
                held(&made).insert(plain(&take.to));
            }
            (p.state, p.seconds_left) = (match done { Ok(true) => "done", Ok(false) => "stopped", Err(_) => "failed" }, None);
            p.seconds_so_far = since.elapsed().as_secs() as u32;
            (p.trouble, p.since) = (done.err().map(|e| format!("{e:#}")), None);
            set(p);
        };
        self.jobs.send(Box::new(work)).ok().context("the part that draws has stopped; start this again")?;
        told.recv().ok().context("there's no graphics card here that RenderCraft can use")?
    }

    /// How far the film is, or (`stop`) the same after stopping it.
    fn film_status(&self, stop: bool) -> Result<Value> {
        if stop {
            self.stop.store(true, Ordering::Relaxed);
        }
        let now = self.film.lock().ok().and_then(|f| f.clone());
        let Some(mut p) = now else { return Ok(json!({ "state": "none", "message": "No film has been made yet." })) };
        if let Some(s) = p.since {
            p.seconds_so_far = s.elapsed().as_secs() as u32;
        }
        let mut said = serde_json::to_value(&p)?;
        if stop && p.state == "working" {
            said["message"] = "It stops now, and leaves no file.".into();
        }
        Ok(said)
    }
}

/// The most a film may be: samples of dots, in all its pictures. (10 s at 1920 x 1080 with 512 samples is a third of it.)
const MOST_WORK: u64 = 1_000_000_000_000;

/// A film from what was asked for.
fn take(s: &mut Studio, a: FilmArgs, to: PathBuf) -> Result<Take> {
    s.stage_or_open(a.shot.model.as_deref())?;
    let (stage, ceiling, mine) = (s.now()?, s.ceiling(a.shot.ceiling), s.mine());
    let from = camera(stage, &mine, s.kept(), &a.shot.camera)?;
    let lit = setup(stage, &from, ceiling, s.kept().map(|k| &k.setup), &a.shot.light, real_sun(stage, &a.shot.date, &a.shot.clock)?)?;
    let length = a.seconds.unwrap_or(5.0);
    ensure!((film::SHORTEST..=film::LONGEST).contains(&length), "a film is {} to {} seconds", film::SHORTEST, film::LONGEST);
    let ease = match &a.ease {
        Some(name) => film::eased(name).with_context(|| format!("there is no \"{name}\" way to ease; there is: {}", film::EASES.map(|e| film::called(e.1)).join(", ")))?,
        None => 1.0,
    };
    let fps = a.fps.unwrap_or(film::FRAME_RATES[0]);
    ensure!(film::FRAME_RATES.contains(&fps), "a film has 24, 30 or 60 pictures a second");
    // (a scene's own film, if no other is asked for)
    let own = s.kept().map(|k| &k.film).filter(|f| !(f.camera.is_empty() && f.light.is_empty()) && a.how.is_none() && !a.day && a.camera_points.is_empty() && a.light_points.is_empty() && a.seconds.is_none());
    let mut f = own.map_or_else(|| Film { length, ease, fps, ..Default::default() }, |f| Film { ease: if a.ease.is_some() { ease } else { f.ease }, fps: a.fps.unwrap_or(f.fps), ..f.clone() });
    if let Some(name) = &a.how {
        ensure!(a.camera_points.is_empty(), "either a move or camera_points, not both");
        let how = film::named(name).with_context(|| format!("there is no move called \"{name}\"; there is: {}", MOVES.map(|m| film::called(m.1)).join(", ")))?;
        let scene = seen(stage, &from, ceiling);
        f.go(from.clone(), how, |p, d| scene.bvh.hit(p, d).map_or(f32::MAX, |h| h.0));
    }
    if a.day {
        ensure!(a.light_points.is_empty(), "either day or light_points, not both");
        f.day(&lit);
    }
    let within = |t: f32| if (0.0..=length).contains(&t) { Ok(t) } else { bail!("a point at {t} s isn't in a film of {length} s") };
    ensure!(a.camera_points.len().max(a.light_points.len()) <= 1000, "not more than 1000 points in a film");
    for p in &a.camera_points {
        f.put_camera(within(p.at)?, camera(stage, &mine, s.kept(), &p.camera)?);
    }
    for p in &a.light_points {
        ensure!(p.light.materials.is_empty(), "materials are for the whole film: say them beside camera_points, not in a light point");
        f.put_light(within(p.at)?, setup(stage, &from, ceiling, s.kept().map(|k| &k.setup), &p.light, None)?);
    }
    let gif = crate::video::is_gif(&to);
    let size = size(a.shot.size, if gif { crate::video::GIF_SIZE } else { studio::DEFAULT_SIZE });
    ensure!(a.shot.print.is_none() && a.shot.dpi.is_none(), "a film has no paper size: print and dpi are for a picture");
    let samples = samples_of(&a.shot, 32)?;
    let codec = if a.av1 { crate::codec::Codec::Av1 } else { crate::codec::Codec::H264 };
    let take = Take { film: f, camera: from, setup: lit, ceiling, size, samples, to, replace: a.shot.replace, codec };
    let work = [take.size[0], take.size[1], take.samples, take.frames()].map(u64::from).iter().product::<u64>();
    ensure!(work <= MOST_WORK, "that film would take far too long: make it smaller, shorter, or with fewer samples");
    Ok(take)
}

/// To look at: small enough to send.
pub fn picture(p: &image::RgbImage) -> Result<Value> {
    let (w, h) = p.dimensions();
    let part = (1024.0 / w.max(h) as f32).min(1.0);
    let small = image::imageops::resize(p, ((w as f32 * part) as u32).max(1), ((h as f32 * part) as u32).max(1), image::imageops::FilterType::Triangle);
    let mut jpg = vec![];
    small.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 88))?;
    Ok(json!({ "type": "image", "mimeType": "image/jpeg", "data": base64(&jpg) }))
}

pub fn base64(of: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    of.chunks(3).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        (0..4).map(move |i| if i <= c.len() { ALL[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}

/// Every command, with what it does and the arguments it takes (a JSON schema each): what the assistant is shown as tools, and what `commands` lists.
pub fn catalog() -> Value {
    let place = |what: &str| json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": what });
    let number = |what: &str| json!({ "type": "number", "description": what });
    let dial = json!({
        "on": { "type": "boolean" },
        "brightness": number("in stops: 1 is twice as bright, -1 half"),
        "kelvin": number("1800 is candlelight, 2700 a warm bulb, 6500 daylight"),
        "color": { "type": "string", "description": "like #ff8800, in place of kelvin" },
        "beam": number("how wide a spotlight's beam is, in degrees; a lamp given one shines only that way"),
        "aim": place("what it shines at"),
        "profile": { "type": "string", "description": "a real fitting's shape of light, pointing at aim (straight down if not said): \"downlight\", \"spot\", \"wall_wash\", the path of an IES file (LM-63, type C), or \"none\"" },
    });
    let join = |parts: &[&Value]| Value::Object(parts.iter().filter_map(|p| p.as_object()).flatten().map(|(k, v)| (k.clone(), v.clone())).collect());
    let camera = json!({
        "view": { "type": "string", "description": "a view of the model, or one saved in the window, by its name (the first if not said)" },
        "eye": place("where the camera is, in place of a view's"),
        "target": place("what it looks at"),
        "fov": number("how much it sees from top to bottom, in degrees"),
        "cut_above": number("a section: everything above this height (meters) is cut away, to see in from above like a plan; cut walls are filled in"),
        "shape": { "type": "string", "enum": ["usual", "upright", "flat"], "description": "usual: as the eye sees; upright: walls stay upright however the camera tips (two-point perspective); flat: no perspective (orthographic), as big far off as near" },
        "blur": number("0 to 100: how blurred what's out of focus is (a view saved with a blur keeps it)"),
        "focus": number("how far from the camera is sharp, in meters (what it looks at, if not said). The picture is sharp there and soft in front and behind, if there's any blur"),
    });
    let air = json!({
        "woods": { "type": "array", "description": "trees and shrubs over an area, set out from where the camera is: they grow on open ground, lawns and soil, not on paths or in the house. One of each mix in each layer", "items": { "type": "object", "required": ["layer"], "additionalProperties": false, "properties": {
            "layer": { "type": "string", "enum": ["foreground", "middle", "background"], "description": "foreground: close to the camera, at the sides of the picture; middle: round what it looks at; background: behind that" },
            "mix": { "type": "string", "enum": ["forest", "shrub_border"], "description": "forest (if not said): mixed trees with shrubs under them; shrub_border: shrubs and grasses" },
            "density": number("0 (a few) to 1 (as many as there's room for)"),
            "clumping": number("0 (evenly) to 1 (in groups, with gaps, of different sizes); 0.5 if not said"),
            "size": number("1 is life size (0.3 to 2)"),
            "seed": { "type": "integer", "minimum": 0, "description": "another number, another arrangement" },
        } } },
        "far_haze": number("0 to 100: how much things far off fade into the air (100 as usual)"),
    });
    let light = json!({
        "time": { "type": "string", "enum": ["day", "dusk", "night"] },
        "sun": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "degrees clockwise from north, and above the horizon (-4 is dusk, -14 night); if not said, where it looks good" },
        "sky": { "type": "string", "description": "a photographed sky (HDRI) that lights the scene in place of the sun and the time: \"clear\", \"clouds\", \"overcast\", \"golden\", \"dusk\" or \"night\" (by Poly Haven, fetched from polyhaven.com the first time one is used), or the path of a .hdr file" },
        "sky_turn": number("turns that sky, in degrees, anticlockwise from above"),
        "sky_light": number("how strongly it lights the scene, 0 to 4 (1 as it is)"),
        "sky_behind": number("how bright it is where the camera sees it, 0 to 4 (1 as it is)"),
        "brighter": number("the whole picture, in stops"),
        "passes": { "type": "boolean", "description": "with save_to: also save the picture's passes beside it, named after it: \"<name> passes.exr\" (the light before the film curve, high range, with A, Z depth, N.X/N.Y/N.Z normals, albedo and material and object ids) and \"<name> depth.png\", \"normal.png\", \"material id.png\", \"object id.png\"" },
        "watercolor": { "type": "boolean", "description": "the picture (or film) as if it were painted: flat washes of color, and dark lines round the model" },
        "paint": { "type": "object", "additionalProperties": false, "description": "how the watercolor is painted (and it's painted, if this is said): each is 1 as usual, 0 for none and up to 2 for twice as much", "properties": {
            "lines": number("how dark the lines are"),
            "wash": number("how far the paint runs"),
            "color": number("how strong the colors are: 0 is ink and gray wash"),
            "texture": number("the grain of the paper, and darker paint at the edge of a wash"),
        } },
        "backdrop": { "type": "string", "description": "what's behind the model where the sky would be (pictures only): \"sky\" (as usual), \"clear\" (see-through; save as .png), a color \"#rrggbb\", or a picture's file" },
        "haze": number("0 to 100: smoke in the air, which shows beams"),
        "lamps": { "type": "boolean", "description": "false puts out every lamp" },
        "lights": { "type": "array", "description": "changes to the model's own lights", "items": { "type": "object", "required": ["name"], "properties": join(&[&json!({ "name": { "type": "string", "description": "as open_model says" } }), &dial]) } },
        "add_lights": { "type": "array", "description": "more lights", "items": { "type": "object", "required": ["kind", "at"], "properties": join(&[&json!({
            "kind": { "type": "string", "enum": ["bulb", "spotlight", "panel"], "description": "a panel is a glowing rectangle" },
            "at": place("where"), "name": { "type": "string" }, "size": number("how wide a bulb is (meters); a bigger one has softer shadows"), "width": number("of a panel"), "height": number("of a panel"),
        }), &dial]) } },
        "decals": { "type": "array", "description": "pictures laid on surfaces, like a sign, a logo or a poster (pictures only)", "items": { "type": "object", "required": ["picture", "at"], "properties": {
            "picture": { "type": "string", "description": "a picture's file; what's see-through in a PNG is left as the surface was" },
            "at": place("its middle: it goes onto the surface nearest there, within half a meter"),
            "facing": place("which way it faces, with at right on the surface; if not said, as the nearest surface does"),
            "width": number("meters across (1 if not said); it's as tall as its picture makes it"),
            "turn": number("degrees, anticlockwise as one faces it"),
        } } },
        "materials": { "type": "array", "description": "surfaces made another material for this picture only (the model's file is left alone), by the names scene_info gives: a ready-made one, a color, or how glossy, metal, see-through or glowing", "items": { "type": "object", "required": ["name"], "properties": {
            "name": { "type": "string", "description": "the material, as scene_info lists it (capitals don't matter)" },
            "ready": { "type": "string", "description": "a ready-made material to start from, like \"Brass\", \"Walnut\" or \"Clear glass\" (scene_info lists them); the rest below changes it" },
            "color": { "type": "string", "description": "like #ff8800" },
            "rough": number("0 (glossy) to 1 (matte)"),
            "metal": number("0 (not) to 1 (bright metal)"),
            "glass": { "type": "boolean", "description": "see-through; how clear comes from the color (white is clearest); rough above 0.15 is frosted" },
            "solid": { "type": "boolean", "description": "for glass: true bends light and gets darker the thicker it is (a vase, a block), false is a thin pane; if not said, the shape tells" },
            "glow": number("how brightly it shines by itself (0 for not)"),
            "ripple": number("0 to 1: makes it water, with ripples this choppy"),
            "caustics": number("0 to 2: how much a water's ripples gather light into bright lines (1 as real water)"),
        } } },
        "props": { "type": "array", "description": "things placed beside the model: people, plants, furniture, or a model file of your own; each has a kind or a file", "items": { "type": "object", "required": ["at"], "properties": {
            "kind": { "type": "string", "description": format!("one of the library: {}; or the name of one the person added themselves (your_props in scene_info)", names(crate::shapes::LIBRARY.iter().map(|e| e.id))) },
            "file": { "type": "string", "description": "or a model file (.glb, .obj, .skp, .fbx, .sketchcraft...), placed with its middle at `at`, standing on its lowest point" },
            "units": { "type": "string", "enum": crate::own::UNITS.map(|u| u.0), "description": "with file: what its numbers are in (guessed from its size if not said)" },
            "up": { "type": "string", "enum": crate::own::UPS, "description": "with file: which of its ways is up, if it comes out lying down (z if not said)" },
            "at": place("where it stands: on the floor, or on the ground outside, whose height is the last number of `from` in what open_model says"),
            "turn": number("degrees, anticlockwise from above; at 0 its front is to the south (-y)"),
            "scale": number("1 is life size (0.1 to 10)"),
            "walk": { "type": "array", "description": "in a film: the places this person walks to, one after the other, from `at`; then they stand (the four grown-ups who stand can)", "items": place("where to") },
            "pace": number("how fast they walk, meters a second (1.3 if not said)"),
        } } },
        "grass": { "type": "array", "description": "grass over level pieces of ground; it doesn't come up through floors", "items": { "type": "object", "required": ["from", "to"], "properties": {
            "from": place("one corner"),
            "to": place("the corner across from it"),
            "thick": number("0 (hardly any) to 1 (a full lawn, if not said)"),
            "tall": number("how long it is: 1 is an ordinary lawn's"),
            "plants": number("small plants among it, 0 (none, if not said) to 1 (a meadow)"),
        } } },
        "cover": { "type": "array", "description": "grass or planting over surfaces of the model, whatever their outline, up and down slopes: each goes over the surface at a place, and what joins on to it and is of the same material", "items": { "type": "object", "required": ["at"], "properties": {
            "at": place("a place on the surface"),
            "mix": { "type": "string", "enum": ["lawn", "meadow", "groundcover", "forest"], "description": "lawn if not said" },
            "thick": number("0 (hardly any) to 1 (if not said)"),
            "tall": number("how tall it is: 1 is as it usually is"),
            "seed": { "type": "integer", "minimum": 0, "description": "another number, another arrangement" },
        } } },
        "rows": { "type": "array", "description": "plants along paths: rows of trees, or a hedge (which goes from end to end, whatever the spacing). Each stands on the ground under it", "items": { "type": "object", "required": ["path", "kinds"], "properties": {
            "path": { "type": "array", "minItems": 2, "items": place("a place on the path"), "description": "from one place to the next" },
            "kinds": { "type": "array", "items": { "type": "string", "enum": crate::shapes::LIBRARY.iter().map(|e| e.id).filter(|k| crate::rows::grows(k)).collect::<Vec<_>>() }, "description": "which plants, mixed by chance (one said twice is twice as likely)" },
            "spacing": number("meters from one to the next, more or less (4 if not said)"),
            "uneven": number("how much that differs, 0 to 1 (0.5 if not said)"),
            "aside": number("how far to the side of the path they may be, meters (0.8 if not said)"),
            "turned": number("0 (all the same way round) to 1 (any way, if not said)"),
            "size": number("1 is life size (0.1 to 10)"),
            "sizes": number("how much their sizes differ, 0 to 1 (0.3 if not said)"),
            "seed": { "type": "integer", "minimum": 0, "description": "another number, another arrangement" },
        } } },
        "terrain": { "type": "array", "description": "hills and mountains round the model, rock where they're steep. Props, plants and people that are given places on the open ground stand on them", "items": { "type": "object", "required": ["form", "at"], "properties": {
            "form": { "type": "string", "enum": Form::MADE.iter().map(Form::id).chain(["map"]).collect::<Vec<_>>(), "description": "map: from a height map of yours" },
            "file": { "type": "string", "description": "for a map: a grayscale PNG or JPEG, black for low and white for high, north at its top" },
            "at": place("the middle of it, on the ground"),
            "turn": number("degrees, from above and to the left"),
            "wide": number("meters across (5 to 5000)"),
            "tall": number("meters high (0.2 to 2000)"),
            "soft": number("how gently its edge meets the ground, 0 to 1 (0.5 if not said)"),
            "earth": { "type": "boolean", "description": "bare earth where it isn't rock, and not grass" },
            "seed": { "type": "integer", "minimum": 0, "description": "another number, another one of its kind" },
        } } },
        "breeze": number("in a film: how much plants and grass move, 0 (not at all, if not said) to 1"),
        "light_groups": { "type": "array", "description": "lights set together (a light mix): each group dials all its lights up, down, or to one color, on top of how each is set", "items": { "type": "object", "required": ["name", "lights"], "properties": {
            "name": { "type": "string" },
            "lights": { "type": "array", "items": { "type": "string" }, "description": "the names of the model's lights (as open_model says) and of added ones" },
            "on": { "type": "boolean" },
            "brightness": number("in stops, on top of each light's own: 1 is twice as bright"),
            "kelvin": number("all of them this warm (2700) or cool (6500)"),
            "color": { "type": "string", "description": "all of them this color, \"#rrggbb\"" },
        } } },
    });
    let light = join(&[&light, &air]);
    let model = json!({ "model": { "type": "string", "description": "the model's file (.sketchcraft, .skp, .fbx, .obj, .glb, .gltf or .dxf), best as a whole path" } });
    let model_or_open = json!({ "model": { "type": "string", "description": "the model's file (.sketchcraft, .skp, .fbx, .obj, .glb, .gltf or .dxf), best as a whole path; if not said, the one opened last" } });
    let real = json!({
        "date": { "type": "string", "description": "for the real sun at the place the model says it is (open_model says if it does): the day, like 2026-06-21 (today if not said). sun said outright wins over it" },
        "clock": { "type": "string", "description": "the time of day for the real sun, like 15:30 (13:00 if not said); a model with no place has no real sun" },
    });
    let out = json!({
        "ceiling": { "type": "boolean", "description": "false leaves a room open that was drawn without a ceiling" },
        "size": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2, "description": "width and height, 1280 x 720 if not said; a picture up to 8192 across and 36 million pixels (a bigger one is made smaller, in its shape)" },
        "print": { "type": "string", "enum": output::PAPERS.map(|p| p.0), "description": "in place of size: the size of a sheet to print on, in pixels at dpi (a picture only). The picture says its dots an inch, so it prints at the size of the sheet" },
        "landscape": { "type": "boolean", "description": "with print: the sheet lies flat (it stands upright if not said)" },
        "dpi": { "type": "integer", "description": "with print: dots an inch, 36 to 1200 (300 if not said)" },
        "samples": { "type": "integer", "description": "more is slower and cleaner: 4 to try out, 16 usually (32 for a film), 128 the best" },
        "quality": { "type": "string", "enum": output::QUALITIES.map(|q| q.0.to_lowercase()), "description": "in place of samples: draft is 8, good 32, better 64, best 128 and finest 512; samples wins if both are said" },
        "replace": { "type": "boolean", "description": "write over a file that was made here before" },
        "image": { "type": "boolean", "description": "send a small copy of the picture back in the answer: the tool does unless this is false; in a script, only if true" },
    });
    let film = json!({
        "seconds": number("how long it is, 1 to 60 (5 if not said)"),
        "move": { "type": "string", "enum": MOVES.map(|m| film::called(m.1)), "description": "a ready-made camera move" },
        "day": { "type": "boolean", "description": "a whole day goes by, from sunrise to night" },
        "av1": { "type": "boolean", "description": "pack an .mp4 as AV1 (patent-free, smaller); the default is H.264, which plays everywhere" },
        "ease": { "type": "string", "enum": film::EASES.map(|e| film::called(e.1)), "description": "how the camera starts and stops: smooth (if not said), soft, or even for one speed all the way" },
        "fps": { "type": "number", "enum": film::FRAME_RATES, "description": "pictures a second in an .mp4: 24 (if not said), 30 or 60; a .gif keeps its own" },
        "camera_points": { "type": "array", "description": "or where the camera is at some moments; it moves smoothly between them", "items": { "type": "object", "required": ["at"], "properties": join(&[&json!({ "at": number("seconds from the start") }), &camera]) } },
        "light_points": { "type": "array", "description": "or how it's lit at some moments", "items": { "type": "object", "required": ["at"], "properties": join(&[&json!({ "at": number("seconds from the start") }), &light]) } },
    });
    let walk = json!({
        "views": { "type": "array", "items": { "type": "string" }, "description": "the places, as views of the model or saved in the window, by name; \"all\" is every one, and is what's used if no place is said. Up to 12 places (8 at height 2048)" },
        "places": { "type": "array", "description": "and places of your own, each looking north to begin with", "items": { "type": "object", "required": ["eye"], "properties": { "eye": place("where the eye is, in meters"), "name": { "type": "string", "description": "what to call it (Place 2, Place 3... if not said)" } } } },
        "height": { "type": "integer", "enum": crate::walk::HEIGHTS, "description": "how tall each panorama is in pixels, and twice that wide: 512 (a small file), 1024 (if not said; about 0.3 MB a place) or 2048 (sharper in a headset; about 1 MB a place, and up to 8 places)" },
    });
    let tool = |name: &str, what: &str, props: Value, needs: &[&str], reads: bool| json!({ "name": name, "description": what, "inputSchema": { "type": "object", "properties": props, "required": needs }, "annotations": { "readOnlyHint": reads, "openWorldHint": false } });
    let save = |what: &str| json!({ "save_to": { "type": "string", "description": what } });
    json!([
        tool("open_model", "Opens a model, or a scene that was saved (.rendercraft: then pictures and films start from what's in it, and what a command says goes on top), and says which views and lights it has, how big it is, where the sun would be good, and where on Earth it says it is (location), if it does.", model.clone(), &["model"], true),
        tool("scene_info", "Says what's in a model that a picture can be changed by: its materials (names to use in materials, with their color and finish), the ready-made ones, its lights and views, and how big it is. Opens the model if it isn't the one open.", model_or_open.clone(), &[], true),
        tool("render_picture", "Draws a picture of a model and shows it. It's only kept if save_to says where.", join(&[&model_or_open, &camera, &light, &real, &out, &save("where to keep it, ending in .png or .jpg")]), &[], false),
        tool("save_scene", "Saves the model with everything that's asked for (lights, props, materials, sky...) as one .rendercraft file, which opens in RenderCraft's window, in open_model and with the model on any computer. If the model that's open is a scene, what's asked for goes on top of what's in it.", join(&[&model_or_open, &camera, &light, &real, &json!({ "with_model": { "type": "boolean", "description": "put the model in the file too, so that it opens anywhere (true if not said)" } }), &save("where to put it, ending in .rendercraft")]), &["save_to"], false),
        tool("make_film", "Makes a film of a model: the camera moves, the sun goes round, lights change. It works on after it answers.", join(&[&model_or_open, &camera, &light, &real, &out, &film, &save("where to put it, ending in .mp4 or .gif")]), &["save_to"], false),
        tool("make_walkthrough", "Makes a walkthrough of a model: a web page of 360 panoramas from several places (views of the model, saved ones, or places to stand), with rings to go from one to the next. It works offline on a computer, a phone and in a headset's browser (not live: each place is a picture). It answers when it's done, which takes a while.", join(&[&model_or_open, &walk, &light, &real, &json!({
            "ceiling": { "type": "boolean", "description": "false leaves a room open that was drawn without a ceiling" },
            "samples": { "type": "integer", "description": "for each place: more is slower and cleaner, 16 if not said" },
            "quality": { "type": "string", "enum": output::QUALITIES.map(|q| q.0.to_lowercase()), "description": "in place of samples; samples wins if both are said" },
            "replace": { "type": "boolean", "description": "write over a file that was made here before" },
        }), &save("where to put it, ending in .html")]), &["save_to"], false),
        tool("film_status", "How far the film is.", json!({}), &[], true),
        tool("stop_film", "Stops the film that's being made. Nothing of it is kept.", json!({}), &[], false),
        tool("wait_film", "For scripts: waits until the film being made is done (or stopped), then says how it went.", json!({}), &[], true),
        tool("plugins", "Lists the plugins that are installed (small JavaScript programs that run sandboxed and can only do commands), what each does and what it asks for.", json!({}), &[], true),
        tool("run_plugin", "Runs an installed plugin, with the inputs it asks for (plugins lists them). It does its commands like any others, so the same checks apply; it says what the plugin gave back.", json!({ "name": { "type": "string", "description": "the plugin's name" }, "inputs": { "type": "object", "description": "what the plugin asks for, by name" } }), &["name"], false),
        tool("commands", "Lists the commands and their arguments.", json!({}), &[], true),
    ])
}

/// The commands as text to read: each with its arguments, what they are for, and what they must have.
pub fn describe() -> String {
    let mut out = String::from("A command is one line of JSON with its name in \"cmd\", like {\"cmd\": \"open_model\", \"model\": \"scene/room.sketchcraft\"}.\n");
    for c in catalog().as_array().into_iter().flatten() {
        let (props, needs) = (&c["inputSchema"]["properties"], &c["inputSchema"]["required"]);
        out += &format!("\n{}\n    {}\n", c["name"].as_str().unwrap_or_default(), c["description"].as_str().unwrap_or_default());
        for (name, p) in props.as_object().into_iter().flatten() {
            let kind = match (p["type"].as_str(), p["enum"].as_array()) {
                (_, Some(e)) => e.iter().map(|v| v.as_str().map_or(v.to_string(), str::to_string)).collect::<Vec<_>>().join(" | "),
                (Some("array"), _) => format!("list of {}", p["items"]["type"].as_str().unwrap_or("things")),
                (Some(t), _) => t.to_string(),
                _ => "value".into(),
            };
            let must = if needs.as_array().is_some_and(|n| n.iter().any(|n| n == name)) { ", needed" } else { "" };
            out += &format!("    {name} ({kind}{must}){}\n", p["description"].as_str().map_or(String::new(), |d| format!(": {d}")));
        }
    }
    out
}

/// A script of commands, one JSON object a line (blank lines and lines starting `//` are skipped), done in order. Each answer
/// is written as one line of JSON. The first that goes wrong stops it, with its line number.
pub fn script(from: impl std::io::BufRead, session: &Session, mut out: impl std::io::Write) -> Result<()> {
    for (i, line) in from.lines().enumerate() {
        let line = line.with_context(|| format!("line {}: it can't be read", i + 1))?;
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let said = serde_json::from_str::<Value>(line).map_err(|e| anyhow::anyhow!("that isn't JSON: {e}")).and_then(|v| session.run_json(v));
        match said {
            Ok(r) => writeln!(out, "{r}")?,
            Err(e) => bail!("line {}: {e:#}", i + 1),
        }
    }
    Ok(())
}

/// `rendercraft serve`: commands as they come, one JSON object a line, each answered with a line of JSON that says `"ok": true`
/// and the answer, or `"ok": false` and what's wrong, in plain words. Unlike a script, it carries on after a command that goes wrong,
/// and ends when what's read from ends. Nothing listens on the network.
pub fn serve(mut from: impl std::io::BufRead, session: &Session, mut out: impl std::io::Write) -> Result<()> {
    while let Some(line) = crate::mcp::line(&mut from)? {
        let said = match line.as_deref().map(str::trim) {
            None => Err(anyhow::anyhow!("that line is too long: a command is far shorter")),
            Some(l) if l.is_empty() || l.starts_with("//") => continue,
            Some(l) => serde_json::from_str::<Value>(l).map_err(|e| anyhow::anyhow!("that isn't JSON: {e}")).and_then(|v| session.run_json(v)),
        };
        let said = match said {
            Ok(Value::Object(mut o)) => {
                o.insert("ok".into(), true.into());
                Value::Object(o)
            }
            Ok(other) => json!({ "ok": true, "result": other }),
            Err(e) => json!({ "ok": false, "error": format!("{e:#}") }),
        };
        writeln!(out, "{said}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One of each, as JSON.
    fn examples() -> Vec<Value> {
        vec![
            json!({ "cmd": "open_model", "model": "scene/room.sketchcraft" }),
            json!({ "cmd": "scene_info", "model": "scene/room.sketchcraft" }),
            json!({ "cmd": "render_picture", "model": "m.sketchcraft", "view": "Sofa", "materials": [{ "name": "fabric", "ready": "Walnut", "color": "#ff8800" }], "eye": [1, 2, 3], "blur": 40, "focus": 2.5, "size": [64, 36], "samples": 1, "time": "dusk", "cover": [{ "at": [1, 2, 0], "mix": "forest", "seed": 3 }], "terrain": [{ "form": "mountain", "at": [0, 900, 0] }], "rows": [{ "path": [[0, 0, 0], [9, 0, 0]], "kinds": ["tree-pine"], "spacing": 3 }], "woods": [{ "layer": "background", "mix": "forest", "density": 0.6, "clumping": 0.5, "size": 1, "seed": 2 }], "sky": "sky.hdr", "sky_turn": 90, "sky_behind": 0.5, "lights": [{ "name": "Lamp", "on": false }], "date": "2026-06-21", "clock": "15:30", "image": true }),
            json!({ "cmd": "save_scene", "model": "scene/room.sketchcraft", "save_to": "a.rendercraft", "haze": 20, "far_haze": 25, "with_model": false }),
            json!({ "cmd": "make_film", "model": "m.sketchcraft", "save_to": "f.mp4", "seconds": 2, "move": "push-in", "ease": "soft", "fps": 30, "camera_points": [{ "at": 0 }] }),
            json!({ "cmd": "make_walkthrough", "model": "m.sketchcraft", "save_to": "w.html", "views": ["all", "Sofa"], "places": [{ "eye": [1, 2, 1.6], "name": "Hall" }], "height": 512, "samples": 4, "time": "dusk" }),
            json!({ "cmd": "film_status" }),
            json!({ "cmd": "stop_film" }),
            json!({ "cmd": "wait_film" }),
            json!({ "cmd": "plugins" }),
            json!({ "cmd": "run_plugin", "name": "every-view", "inputs": { "folder": "views" } }),
            json!({ "cmd": "commands" }),
        ]
    }

    #[test]
    fn every_command_is_read_from_json_and_listed() {
        let listed: Vec<String> = catalog().as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        let used: Vec<String> = examples().iter().map(|e| e["cmd"].as_str().unwrap().to_string()).collect();
        assert_eq!(listed, used);
        for e in examples() {
            let c = Command::parse(e.clone()).unwrap_or_else(|x| panic!("{e}: {x}"));
            // (and the name it was read as is the one asked for)
            let said = match c {
                Command::OpenModel(_) => "open_model",
                Command::SceneInfo(_) => "scene_info",
                Command::SaveScene(_) => "save_scene",
                Command::RenderPicture(_) => "render_picture",
                Command::MakeFilm(_) => "make_film",
                Command::MakeWalkthrough(_) => "make_walkthrough",
                Command::FilmStatus => "film_status",
                Command::StopFilm => "stop_film",
                Command::WaitFilm => "wait_film",
                Command::Plugins => "plugins",
                Command::RunPlugin(_) => "run_plugin",
                Command::Commands => "commands",
            };
            assert_eq!(said, e["cmd"]);
        }
        // anything the schemas list is an argument that is read
        for t in catalog().as_array().unwrap() {
            assert!(!t["description"].as_str().unwrap().is_empty() && t["inputSchema"]["type"] == "object");
        }
        let text = describe();
        assert!(listed.iter().all(|n| text.contains(n.as_str())) && text.contains("save_to (string, needed)"), "{text}");
    }

    #[test]
    fn what_is_wrong_with_a_command_is_said() {
        let says = |v: Value| Command::parse(v).err().unwrap().to_string();
        assert!(says(json!({ "model": "a" })).contains("\"cmd\""));
        assert!(says(json!("open_model")).contains("\"cmd\""));
        assert!(says(json!({ "cmd": "fly" })).contains("unknown variant"));
        assert!(says(json!({ "cmd": "open_model" })).contains("model") && says(json!({ "cmd": "open_model" })).contains("open_model"));
        assert!(named("open_model", json!(5)).is_err() && named("film_status", Value::Null).is_ok());
    }

    #[test]
    fn a_script_is_done_a_line_at_a_time() {
        let s = Session::new();
        let mut out = Vec::new();
        let text = "// look at the film\n\n  {\"cmd\": \"film_status\"}  \n{\"cmd\": \"commands\"}\n";
        script(text.as_bytes(), &s, &mut out).unwrap();
        let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["state"], "none");
        assert!(lines[1]["commands"].as_array().unwrap().len() >= 5);
        // the line number, counting the ones skipped
        for (bad, says) in [("{\"cmd\": \"film_status\"}\n\n{oh\n", "line 3: that isn't JSON"), ("// x\n{\"cmd\": \"fly\"}", "line 2: unknown variant"), ("{\"cmd\": \"film_status\"}\n{\"cmd\": \"open_model\", \"model\": \"/no/such.skp\"}", "line 2: ")] {
            let mut out = Vec::new();
            let e = script(bad.as_bytes(), &s, &mut out).unwrap_err().to_string();
            assert!(e.starts_with(says), "{e}");
        }
        // what was done before the failure was still said
        let mut out = Vec::new();
        assert!(script("{\"cmd\": \"film_status\"}\n{oh".as_bytes(), &s, &mut out).is_err());
        assert_eq!(String::from_utf8(out).unwrap().lines().count(), 1);
    }

    #[test]
    fn serve_answers_every_line_and_carries_on() {
        let s = Session::new();
        let long = format!("{{\"cmd\": \"film_status\", \"x\": \"{}\"}}\n", "y".repeat(5 << 20));
        let text = format!("// serving\n{{\"cmd\": \"film_status\"}}\n\n{{oh\n{{\"cmd\": \"fly\"}}\n{{\"cmd\": \"open_model\", \"model\": \"/no/such.skp\"}}\n{long}{{\"cmd\": \"commands\"}}\n{{\"cmd\": \"run_plugin\", \"name\": \"no-such-plugin-here\"}}\n");
        let mut out = Vec::new();
        serve(text.as_bytes(), &s, &mut out).unwrap();
        let answers: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(answers.len(), 7, "{answers:?}");
        let says = |i: usize| answers[i]["error"].as_str().unwrap_or_default().to_string();
        assert!(answers[0]["ok"] == true && answers[0]["state"] == "none");
        assert!(answers[1]["ok"] == false && says(1).contains("that isn't JSON"));
        assert!(says(2).contains("unknown variant") && says(3).len() > 5);
        assert!(says(4).contains("too long") && answers[5]["ok"] == true && answers[5]["commands"].is_array());
        assert!(says(6).contains("no-such-plugin-here"));
    }

    #[test]
    fn a_plugin_that_asks_for_commands_gets_the_checks_a_command_has() {
        let dir = std::env::temp_dir().join(format!("rendercraft-plugin-commands-{}", safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let theirs = dir.join("theirs.png");
        std::fs::write(&theirs, b"someone's").unwrap();
        let script = format!("const tries = [{{ cmd: 'render_picture', save_to: {}, replace: true }}, {{ cmd: 'render_picture', save_to: {} }}, {{ cmd: 'run_plugin', name: 'x' }}, {{ cmd: 'render_picture', decals: [{{ picture: '/etc/passwd', at: [0, 0, 0], facing: [0, 0, 1] }}] }}, {{ cmd: 'open_model', model: '\\\\\\\\server\\\\share\\\\m.skp' }}];\nreturn tries.map((c) => {{ try {{ rendercraft.run(c); return 'done'; }} catch (e) {{ return e.message; }} }});", json!(theirs), json!(dir.join("no/such.png")));
        let at = dir.join("t.js");
        std::fs::write(&at, format!("/*plugin {{\"name\": \"t\", \"version\": \"1\", \"description\": \"d\"}} */\n{script}")).unwrap();
        let said = Session::new().run_plugin(&crate::plugin::Plugin::load(&at).unwrap(), &Default::default()).unwrap();
        let r: Vec<String> = said["result"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert!(r[0].contains("wasn't made here"), "{r:?}");
        assert!(r[1].contains("no folder"), "{r:?}");
        assert!(r[2].contains("can't use run_plugin"), "{r:?}");
        assert!(r[3] != "done" && r[4] != "done", "{r:?}");
        assert_eq!(std::fs::read(&theirs).unwrap(), b"someone's");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// "colour" is how it was spelled up to 0.3.2: what was written for that goes on working.
    #[test]
    fn both_spellings_of_color_are_understood_and_one_is_told() {
        for key in ["color", "colour"] {
            let m: MaterialArg = serde_json::from_value(json!({ "name": "x", key: "#ff0000" })).unwrap();
            assert_eq!(m.colour.as_deref(), Some("#ff0000"));
            let l: LightArg = serde_json::from_value(json!({ "name": "x", key: "#ff0000" })).unwrap();
            assert_eq!(l.colour.as_deref(), Some("#ff0000"));
        }
        let told = format!("{}{}", catalog(), include_str!("../docs/COMMANDS.md")).to_lowercase();
        for word in ["colour", "metre", "grey"] {
            assert!(!told.contains(word), "{word}");
        }
    }

    #[test]
    fn a_material_is_made_from_what_is_said() {
        let m = |v: Value| serde_json::from_value::<MaterialArg>(v).unwrap().coat().map_err(|e| e.to_string());
        let c = m(json!({ "name": "x", "ready": " brass ", "rough": 0.9 })).unwrap();
        assert_eq!((c.metal, c.rough, c.glass), (Some(1.0), Some(0.9), Some(false)));
        let c = m(json!({ "name": "x", "color": "#ff0000", "rough": 5, "glass": true })).unwrap();
        assert!(c.rough == Some(1.0) && c.glass == Some(true) && c.color.unwrap().x > 0.9);
        assert!(m(json!({ "name": "x" })).unwrap_err().contains("has to say what it becomes"));
        assert!(m(json!({ "name": "x", "ready": "Gold leaf" })).unwrap_err().contains("Brass"));
        assert!(m(json!({ "name": "x", "color": "red" })).unwrap_err().contains("#ff8800"));
        assert!(m(json!({ "name": "x", "metal": f64::MAX })).unwrap_err().contains("numbers") && m(json!({ "name": "x", "metal": 1e9 })).is_ok() && serde_json::from_value::<MaterialArg>(json!({ "name": "x", "shiny": 1 })).is_err());
        assert_eq!(hex(window::linear([160, 48, 32])), "#a03020");
    }

    #[test]
    fn scene_info_and_materials_change_a_picture() {
        let Ok(_card) = Card::open() else { return println!("no graphics card here: not tested") };
        let s = Session::new();
        let room = "scene/room.sketchcraft";
        let info = s.run_json(json!({ "cmd": "scene_info", "model": room })).unwrap();
        let materials = info["materials"].as_array().unwrap();
        assert!(!materials.is_empty() && info["triangles"].as_u64().unwrap() > 0 && info["lights"].as_array().unwrap().iter().any(|l| l["name"] == "Table lamp"), "{info}");
        assert!(info["ready_materials"].as_array().unwrap().iter().any(|r| r["name"] == "Brass") && info["views"][0] == "Sofa");
        let name = materials.iter().find(|m| m["kind"] == "solid").unwrap()["name"].as_str().unwrap().to_string();
        let draw = |more: Value| s.run_json(Value::Object([("cmd".to_string(), json!("render_picture")), ("size".into(), json!([96, 54])), ("samples".into(), json!(4)), ("image".into(), json!(true))].into_iter().chain(more.as_object().unwrap().clone()).collect()));
        let (plain, painted) = (draw(json!({})).unwrap(), draw(json!({ "materials": [{ "name": name.to_uppercase(), "ready": "Brass" }] })).unwrap());
        assert_ne!(plain["image"]["data"], painted["image"]["data"], "{name}");
        let e = draw(json!({ "materials": [{ "name": "no such surface", "ready": "Brass" }] })).unwrap_err().to_string();
        assert!(e.contains("scene_info") && e.contains(&name), "{e}");
    }

    #[test]
    fn a_list_stops_at_the_first_that_goes_wrong() {
        let s = Session::new();
        let all = s.run_all(vec![json!({ "cmd": "film_status" }), json!({ "cmd": "film_status" })]).unwrap();
        assert_eq!(all.len(), 2);
        let e = s.run_all(vec![json!({ "cmd": "film_status" }), json!({ "cmd": "open_model", "model": "/no/such.skp" }), json!({ "cmd": "film_status" })]).unwrap_err().to_string();
        assert!(e.starts_with("command 2 (open_model) went wrong, after 1 done:") && e.contains("there is no") || e.contains("graphics card"), "{e}");
    }

    #[test]
    fn commands_draw_and_make_films() {
        let Ok(_card) = Card::open() else { return println!("no graphics card here: not tested") };
        let dir = std::env::temp_dir().join(format!("rendercraft-commands-{}", safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let s = Session::new();
        let room = "scene/room.sketchcraft";
        // with nothing open, a picture has to say which model
        let e = s.run_json(json!({ "cmd": "render_picture", "size": [96, 54], "samples": 1 })).unwrap_err().to_string();
        assert!(e.contains("no model is open"), "{e}");
        // after that, the one that's open is used if none is said
        let done = s.run_all(vec![
            json!({ "cmd": "open_model", "model": room }),
            json!({ "cmd": "render_picture", "size": [96, 54], "samples": 1, "save_to": at("a.png") }),
            json!({ "cmd": "render_picture", "model": room, "size": [96, 54], "samples": 1, "image": true }),
            json!({ "cmd": "make_film", "size": [96, 54], "samples": 1, "seconds": 1, "save_to": at("b.gif") }),
            json!({ "cmd": "wait_film" }),
        ]).unwrap();
        assert_eq!(done[0]["views"][0]["name"], "Sofa");
        assert_eq!(done[1]["saved"], at("a.png").as_str());
        assert!(done[1].get("image").is_none() && done[2]["image"]["mimeType"] == "image/jpeg");
        assert!(done[3]["message"].as_str().unwrap().starts_with("Making") && done[4]["state"] == "done", "{:?}", done[4]);
        assert!(Path::new(&at("a.png")).exists() && Path::new(&at("b.gif")).exists());
        // a script does it too, and says the line of what went wrong
        let mut out = Vec::new();
        let text = format!("// two pictures\n{{\"cmd\": \"open_model\", \"model\": \"{room}\"}}\n{{\"cmd\": \"render_picture\", \"model\": \"{room}\", \"size\": [64, 36], \"samples\": 1, \"save_to\": {}}}\n{{\"cmd\": \"render_picture\", \"model\": \"{room}\", \"save_to\": {}}}\n", json!(at("c.png")), json!(at("c.png")));
        let e = script(text.as_bytes(), &s, &mut out).unwrap_err().to_string();
        assert!(e.starts_with("line 4:") && e.contains("replace: true"), "{e}");
        assert_eq!(out.iter().filter(|b| **b == b'\n').count(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_walkthrough_is_made_by_command_and_only_over_what_was_made_here() {
        let Ok(_card) = Card::open() else { return println!("no graphics card here: not tested") };
        let dir = std::env::temp_dir().join(format!("rendercraft-walk-{}", safe::fresh()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let s = Session::new();
        let walk = |save: String, extra: Value| {
            let mut c = json!({ "cmd": "make_walkthrough", "model": "scene/room.sketchcraft", "height": 512, "samples": 1, "save_to": save, "views": ["Sofa"], "places": [{ "eye": [1.0, 1.0, 1.5], "name": "Back" }] });
            c.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            c
        };
        // (only a web page, and two places at least)
        assert!(s.run_json(walk(at("w.png"), json!({}))).unwrap_err().to_string().contains("save_to has to end in .html"));
        let e = s.run_json(walk(at("w.html"), json!({ "places": [] }))).unwrap_err().to_string();
        assert!(e.contains("at least two"), "{e}");
        let e = s.run_json(walk(at("w.html"), json!({ "views": ["Kitchen"] }))).unwrap_err().to_string();
        assert!(e.contains("no view called \"Kitchen\"") && e.contains("Sofa"), "{e}");
        assert!(!Path::new(&at("w.html")).exists());
        let said = s.run_json(walk(at("w.html"), json!({}))).unwrap();
        assert_eq!(said["places"], json!(["Sofa", "Back"]));
        let page = std::fs::read_to_string(at("w.html")).unwrap();
        assert!(page.contains("data:image/jpeg;base64,") && page.contains("Back") && said["message"].as_str().unwrap().starts_with("Saved"), "{said}");
        // a second time needs replace, and a page that was there before isn't written over at all
        assert!(s.run_json(walk(at("w.html"), json!({}))).unwrap_err().to_string().contains("replace: true"));
        s.run_json(walk(at("w.html"), json!({ "replace": true }))).unwrap();
        std::fs::write(at("old.html"), "mine").unwrap();
        assert!(s.run_json(walk(at("old.html"), json!({ "replace": true }))).unwrap_err().to_string().contains("wasn't made here"));
        assert_eq!(std::fs::read_to_string(at("old.html")).unwrap(), "mine");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What's saved as a scene is drawn the same when it's opened somewhere else, and more can go on top of it.
    #[test]
    fn a_scene_that_is_opened_draws_the_same_picture() {
        let at = std::env::temp_dir().join(format!("rendercraft-kept-{}", safe::fresh()));
        std::fs::create_dir_all(&at).unwrap();
        let s = Session::new();
        let (scene, plainly) = (at.join("a.rendercraft"), json!({ "size": [160, 90], "samples": 8, "image": false }));
        let with = |more: Value| Value::Object(plainly.as_object().unwrap().clone().into_iter().chain(more.as_object().unwrap().clone()).collect());
        let draw = |more: Value, to: &str| {
            let mut c = with(more);
            (c["cmd"], c["save_to"]) = ("render_picture".into(), json!(at.join(to)));
            s.run_json(c).unwrap();
            image::open(at.join(to)).unwrap().to_rgb8()
        };
        let put = json!({ "model": "scene/room.sketchcraft", "sun": [200, 20], "add_lights": [{ "kind": "bulb", "at": [3, 2, 2], "name": "Mine", "color": "#ff2000", "brightness": 3 }], "props": [{ "kind": "shrub", "at": [3, 2, 0] }] });
        let first = draw(put.clone(), "a.png");
        let mut save = put;
        (save["cmd"], save["save_to"]) = ("save_scene".into(), json!(scene));
        let said = s.run_json(save).unwrap();
        assert!(said["message"].as_str().unwrap().contains("with the model in it"));
        let info = s.run_json(json!({ "cmd": "open_model", "model": scene })).unwrap();
        assert!(info["scene"] == true && info["lights"].as_array().unwrap().iter().any(|l| l["name"] == "Mine"));
        let apart = |a: &image::RgbImage, b: &image::RgbImage| a.iter().zip(b.iter()).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64;
        let again = draw(json!({}), "b.png");
        assert!(apart(&first, &again) < 1.0, "{}", apart(&first, &again));
        // a light of the scene is changed by its name, and the rest stays
        let out = draw(json!({ "lights": [{ "name": "mine", "on": false }] }), "c.png");
        assert!(apart(&first, &out) > 3.0, "{}", apart(&first, &out));
        assert!(s.run_json(json!({ "cmd": "save_scene", "save_to": at.join("a.png") })).is_err());
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn a_prop_can_be_a_file_of_ones_own() {
        let at = std::env::temp_dir().join(format!("rendercraft-car-{}.obj", safe::fresh()));
        std::fs::write(&at, "v 0 0 0\nv 4000 0 0\nv 4000 0 1500\nv 0 1800 1500\nf 1 2 3\nf 1 3 4\n").unwrap();
        let of = |v: Value| kind_of(&serde_json::from_value(v).unwrap());
        let a = of(json!({ "file": at, "at": [0, 0, 0] })).unwrap();
        assert_eq!(of(json!({ "file": at, "at": [1, 0, 0] })).unwrap(), a);
        assert_ne!(of(json!({ "file": at, "at": [1, 0, 0], "up": "y", "units": "ft" })).unwrap(), a);
        crate::own::add(&a, "Wedge of mine").unwrap();
        assert_eq!(of(json!({ "kind": "wedge of MINE", "at": [0, 0, 0] })).unwrap(), a);
        for bad in [json!({ "at": [0, 0, 0] }), json!({ "kind": "sofa", "file": at, "at": [0, 0, 0] }), json!({ "file": at, "at": [0, 0, 0], "units": "leagues" }), json!({ "file": r"\\\\far\\a.obj", "at": [0, 0, 0] }), json!({ "file": "/no/such.obj", "at": [0, 0, 0] }), json!({ "kind": "sofa", "units": "cm", "at": [0, 0, 0] })] {
            assert!(of(bad.clone()).is_err(), "{bad}");
        }
        std::fs::remove_file(&at).unwrap();
    }
}
