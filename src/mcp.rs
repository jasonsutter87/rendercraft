//! `rendercraft mcp`: the same without a window, for an assistant to work (Model Context Protocol, over standard input and
//! output). Nothing listens on the network.

use crate::film::{self, Film, MOVES};
use crate::setup::Setup;
use crate::studio::{self, Stage, Take};
use crate::trace::{Camera, Card, Dial, Dials, Own, Scene, MOST_OWN};
use crate::{place, safe, sun, window};
use anyhow::{bail, ensure, Context, Result};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const ABOUT: &str = "RenderCraft draws realistic pictures and films of 3D models (.sketchcraft, .skp, .fbx, .obj). Start with open_model: it says which views and lights there are. Then render_picture, with few samples until it looks right. Lengths are metres, z is up, y is north. make_film comes back at once and works on; ask film_status how far it is. A minute of film can take hours.";

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct CameraArgs {
    view: Option<String>,
    eye: Option<[f32; 3]>,
    target: Option<[f32; 3]>,
    fov: Option<f32>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(default, deny_unknown_fields)]
struct LightArg {
    name: String,
    on: Option<bool>,
    brightness: Option<f32>,
    kelvin: Option<f32>,
    colour: Option<String>,
    beam: Option<f32>,
    aim: Option<[f32; 3]>,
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
    colour: Option<String>,
    beam: Option<f32>,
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
    sun: Option<[f32; 2]>,
    brighter: f32,
    haze: f32,
    lamps: Option<bool>,
    lights: Vec<LightArg>,
    add_lights: Vec<AddArg>,
}

#[derive(Deserialize)]
struct PictureArgs {
    model: PathBuf,
    #[serde(flatten)]
    camera: CameraArgs,
    #[serde(flatten)]
    light: LightArgs,
    ceiling: Option<bool>,
    /// the real sun at the place the model says it is: the day ("2026-06-21", today if not said) and the time ("15:30", 13:00)
    date: Option<String>,
    clock: Option<String>,
    size: Option<[u32; 2]>,
    samples: Option<u32>,
    save_to: Option<PathBuf>,
    #[serde(default)]
    replace: bool,
}

#[derive(Deserialize)]
struct FilmArgs {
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

fn camera(stage: &Stage, a: &CameraArgs) -> Result<Camera> {
    let mut c = match &a.view {
        Some(v) => stage.views.iter().find(|x| x.0.eq_ignore_ascii_case(v)).with_context(|| format!("there is no view called \"{v}\"; there is: {}", names(stage.views.iter().map(|v| v.0.as_str()))))?.1.clone(),
        None => stage.views[0].1.clone(),
    };
    ensure!(a.eye.iter().chain(&a.target).flatten().all(|v| v.is_finite()), "a place has to be three numbers");
    c.eye = a.eye.map_or(c.eye, Vec3::from);
    c.target = a.target.map_or(c.target, Vec3::from);
    c.fov = a.fov.unwrap_or(c.fov).clamp(5.0, 120.0);
    ensure!(c.eye.distance(c.target) > 1e-3, "the camera is where it's looking: eye and target have to differ");
    Ok(c)
}

fn names<'a>(of: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = of.collect();
    if all.is_empty() { "none".into() } else { all.join(", ") }
}

fn colour(text: &str) -> Result<Vec3> {
    let hex = text.trim_start_matches('#');
    let n = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6).with_context(|| format!("a colour is like #ff8800, not \"{text}\""))?;
    Ok(window::linear([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
}

impl LightArg {
    fn over(&self, d: Dial) -> Result<Dial> {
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
        })
    }
}

/// The sun for a date and a time of day at the model's place; nothing if neither was asked for, and a plain refusal if there's
/// no place to have a real sun at.
fn real_sun(stage: &Stage, date: &Option<String>, clock: &Option<String>) -> Result<Option<[f32; 2]>> {
    if date.is_none() && clock.is_none() {
        return Ok(None);
    }
    let day = date.as_deref().map(place::Date::parse).transpose().map_err(anyhow::Error::msg)?;
    let hours = clock.as_deref().map(place::parse_time).transpose().map_err(anyhow::Error::msg)?;
    let Some(spot) = stage.location else {
        bail!("this model doesn't say where it is, so there is no real sun for a date and clock time: give sun, or time (day, dusk or night), or set a location in SketchCraft and save it again")
    };
    Ok(place::Place { file: Some(spot), ..Default::default() }.sun_on(day, hours, place::local_offset()))
}

fn setup(stage: &Stage, camera: &Camera, ceiling: bool, a: &LightArgs, real: Option<[f32; 2]>) -> Result<Setup> {
    let scene = seen(stage, camera, ceiling);
    let mut at = sun::where_is(sun::place(scene, camera, studio::ASPECT).sun);
    at[1] = match a.time {
        Some(Time::Dusk) => sun::DUSK,
        Some(Time::Night) => sun::NIGHT,
        _ => at[1],
    };
    // (said outright, then the real sun, then the time of day)
    let at = a.sun.or(real).unwrap_or(at);
    ensure!(at.iter().all(|v| v.is_finite()), "the sun's direction and height are two numbers of degrees");
    let mut dials = Dials::default();
    for l in &a.lights {
        let of: Vec<_> = scene.fixtures.iter().filter(|f| f.name.eq_ignore_ascii_case(&l.name)).collect();
        ensure!(!of.is_empty(), "there is no light called \"{}\" in this model; there is: {}", l.name, names(scene.fixtures.iter().map(|f| f.name.as_str())));
        for f in of {
            dials.set.insert(f.key, l.over(Dial::default())?);
        }
    }
    ensure!(a.add_lights.len() <= MOST_OWN, "not more than {MOST_OWN} lights can be added");
    for (i, l) in a.add_lights.iter().enumerate() {
        let of = LightArg { name: String::new(), on: l.on, brightness: l.brightness, kelvin: l.kelvin, colour: l.colour.clone(), beam: if l.kind == Kind::Spotlight { l.beam.or(Some(40.0)) } else { l.beam }, aim: l.aim };
        let at = Vec3::from(l.at);
        let toward = (l.aim.map_or(at - Vec3::Z, Vec3::from) - at).normalize_or(-Vec3::Z);
        let mut own = Own { name: l.name.clone(), id: i as u64 + 1, ..Own::new(at, of.over(Dial { aim: Some(at - Vec3::Z), ..Dial::default() })?) };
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
    Ok(Setup { sun: [at[0].rem_euclid(360.0), at[1].clamp(sun::NIGHT, 90.0)], brighter: a.brighter.clamp(-8.0, 8.0), haze: a.haze.clamp(0.0, 100.0), lamps: a.lamps.unwrap_or(true), dials, ..Default::default() })
}

/// A path that's the same however it's written.
fn plain(to: &Path) -> PathBuf {
    let folder = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    folder.canonicalize().unwrap_or_else(|_| folder.into()).join(to.file_name().unwrap_or_default())
}

/// Only what it makes, and over nothing but what was made here before (`made`): the names in a model
/// from a stranger are read to the assistant too, and could talk it into anything.
fn may_write(to: &Path, kinds: &[&str], replace: bool, made: &HashSet<PathBuf>) -> Result<()> {
    ensure!(studio::is_kind(to, kinds), "save_to has to end in .{}", kinds.join(" or ."));
    let at = plain(to);
    ensure!(at.parent().is_some_and(Path::is_dir), "there is no folder {}", to.parent().unwrap_or(to).display());
    if to.symlink_metadata().is_ok() {
        ensure!(made.contains(&at), "{} is there already, and wasn't made here just now, so it can't be written over: give another name", to.display());
        ensure!(replace, "{} is there already; say replace: true to write over it", to.display());
    }
    Ok(())
}

fn size(of: Option<[u32; 2]>, usual: [u32; 2]) -> [u32; 2] {
    of.unwrap_or(usual).map(|s| s.clamp(64, 4096) & !1)
}

/// What's inside, even if a thread that had it came to grief.
fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn wrong(id: Value, code: i32, what: &str) -> Option<Value> {
    Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": what } }))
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
}

impl Studio {
    /// The model, opened again only if it has changed.
    fn stage(&mut self, path: &Path) -> Result<()> {
        let path = path.canonicalize().with_context(|| format!("there is no {}", path.display()))?;
        let when = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if self.open.as_ref().is_none_or(|o| o.0 != path || o.1 != when) {
            self.open = None;
            let stage = Stage::open(&self.card, &path, None)?;
            self.open = Some((path, when, stage));
        }
        Ok(())
    }

    fn now(&self) -> Result<&Stage> {
        Ok(&self.open.as_ref().context("no model is open")?.2)
    }
}

pub struct Server {
    jobs: Sender<Job>,
    film: Arc<Mutex<Option<Progress>>>,
    stop: Arc<AtomicBool>,
    /// the files made here: only those may be written over
    made: Arc<Mutex<HashSet<PathBuf>>>,
}

impl Server {
    fn new() -> Server {
        let (jobs, todo) = std::sync::mpsc::channel::<Job>();
        std::thread::spawn(move || {
            let mut studio: Option<Studio> = None;
            while let Ok(job) = todo.recv() {
                if studio.is_none() {
                    // (a job that's dropped unanswered says there's no graphics card)
                    studio = Card::open().ok().map(|card| Studio { card, open: None });
                }
                if let Some(s) = &mut studio {
                    job(s);
                }
            }
        });
        Server { jobs, film: Arc::default(), stop: Arc::default(), made: Arc::default() }
    }

    /// Does something with the model and waits for it.
    fn with<T: Send + 'static>(&self, work: impl FnOnce(&mut Studio) -> Result<T> + Send + 'static) -> Result<T> {
        ensure!(!self.busy(), "a film is being made: wait for it (film_status) or stop it (stop_film)");
        let (tell, told) = std::sync::mpsc::channel();
        self.jobs.send(Box::new(move |s| _ = tell.send(work(s)))).ok().context("the part that draws has stopped; start this again")?;
        told.recv().ok().context("there's no graphics card here that RenderCraft can use, or it stopped")?
    }

    fn busy(&self) -> bool {
        self.film.lock().is_ok_and(|f| f.as_ref().is_some_and(|f| f.state == "working"))
    }

    fn call(&self, name: &str, args: Value) -> Result<Vec<Value>> {
        match name {
            "open_model" => self.open_model(args),
            "render_picture" => self.render_picture(args),
            "make_film" => self.make_film(args),
            "film_status" | "stop_film" => self.film_status(name == "stop_film"),
            _ => bail!("there is no tool called {name}"),
        }
    }

    fn open_model(&self, args: Value) -> Result<Vec<Value>> {
        #[derive(Deserialize)]
        struct Args {
            model: PathBuf,
        }
        let a: Args = serde_json::from_value(args)?;
        let said = self.with(move |s| {
            s.stage(&a.model)?;
            let stage = s.now()?;
            let c = &stage.views[0].1;
            let scene = seen(stage, c, true);
            let (lo, hi) = scene.extent();
            let place = sun::place(scene, c, studio::ASPECT);
            Ok(json!({
                "views": stage.views.iter().map(|(n, c)| json!({ "name": n, "eye": c.eye, "target": c.target, "fov": c.fov })).collect::<Vec<_>>(),
                "lights": scene.fixtures.iter().map(|f| json!({ "name": f.name, "middle": (f.lo + f.hi) * 0.5 })).collect::<Vec<_>>(),
                "from": lo, "to": hi,
                "indoors": place.indoors,
                "good_sun": sun::where_is(place.sun),
                "location": stage.location.map(|l| json!({ "lat": l.lat, "lon": l.lon, "north": l.north })),
                "triangles": scene.bvh.tris.len(),
            }))
        })?;
        Ok(vec![text(&serde_json::to_string_pretty(&said)?)])
    }

    fn render_picture(&self, args: Value) -> Result<Vec<Value>> {
        let a: PictureArgs = serde_json::from_value(args)?;
        if let Some(to) = &a.save_to {
            may_write(to, &["png", "jpg"], a.replace, &held(&self.made))?;
        }
        let made = self.made.clone();
        let (p, sun) = self.with(move |s| {
            s.stage(&a.model)?;
            let (stage, ceiling) = (s.now()?, a.ceiling.unwrap_or(true));
            let camera = camera(stage, &a.camera)?;
            let real = real_sun(stage, &a.date, &a.clock)?;
            let setup = setup(stage, &camera, ceiling, &a.light, real)?;
            let p = studio::still(&s.card, stage, &camera, &setup, ceiling, size(a.size, studio::DEFAULT_SIZE), a.samples.unwrap_or(16).clamp(1, 1024))?;
            if let Some(to) = &a.save_to {
                safe::picture(&p, to, a.replace)?;
                held(&made).insert(plain(to));
            }
            Ok((p, (setup.sun, a.save_to)))
        })?;
        let mut said = format!("The sun is at {:.0}, {:.0}.", sun.0[0], sun.0[1]);
        if let Some(to) = sun.1 {
            said = format!("Saved {}. {said}", to.display());
        }
        Ok(vec![text(&said), picture(&p)?])
    }

    /// Checks the film, says yes, and works on by itself.
    fn make_film(&self, args: Value) -> Result<Vec<Value>> {
        let a: FilmArgs = serde_json::from_value(args)?;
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
            let _ = tell.send(Ok(format!("Making {}: {} pictures of {} x {}. Ask film_status how far it is.", take.to.display(), take.frames(), take.size[0], take.size[1])));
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
        Ok(vec![text(&told.recv().ok().context("there's no graphics card here that RenderCraft can use")??)])
    }

    /// How far the film is, or (`stop`) the same after stopping it.
    fn film_status(&self, stop: bool) -> Result<Vec<Value>> {
        if stop {
            self.stop.store(true, Ordering::Relaxed);
        }
        let now = self.film.lock().ok().and_then(|f| f.clone());
        let Some(mut p) = now else { return Ok(vec![text("No film has been made yet.")]) };
        if let Some(s) = p.since {
            p.seconds_so_far = s.elapsed().as_secs() as u32;
        }
        let said = serde_json::to_string_pretty(&p)?;
        Ok(vec![text(&if stop && p.state == "working" { format!("It stops now, and leaves no file.\n{said}") } else { said })])
    }

    /// The answer to one message, if it wants one.
    fn answer(&self, line: &str) -> Option<Value> {
        let Ok(m) = serde_json::from_str::<Value>(line) else { return wrong(Value::Null, -32700, "that isn't JSON") };
        let id = m.get("id").filter(|i| !i.is_null())?.clone();
        // (an answer, to something never asked)
        let method = m.get("method")?.as_str()?;
        let result = match method {
            "initialize" => {
                let asked = m["params"]["protocolVersion"].as_str().unwrap_or_default();
                let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
                json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": { "name": "rendercraft", "title": "RenderCraft", "version": env!("CARGO_PKG_VERSION") }, "instructions": ABOUT })
            }
            "ping" => json!({}),
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => {
                let args = m["params"].get("arguments").cloned().unwrap_or_else(|| json!({}));
                // (what goes wrong is for the one who asked to read, and put right)
                match self.call(m["params"]["name"].as_str().unwrap_or_default(), args) {
                    Ok(content) => json!({ "content": content, "isError": false }),
                    Err(e) => json!({ "content": [text(&format!("{e:#}"))], "isError": true }),
                }
            }
            _ => return wrong(id, -32601, "there is no such method"),
        };
        Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }
}

/// The most a film may be: samples of dots, in all its pictures. (10 s at 1920 x 1080 with 512 samples is a third of it.)
const MOST_WORK: u64 = 1_000_000_000_000;

/// A film from what was asked for.
fn take(s: &mut Studio, a: FilmArgs, to: PathBuf) -> Result<Take> {
    s.stage(&a.shot.model)?;
    let (stage, ceiling) = (s.now()?, a.shot.ceiling.unwrap_or(true));
    let from = camera(stage, &a.shot.camera)?;
    let lit = setup(stage, &from, ceiling, &a.shot.light, real_sun(stage, &a.shot.date, &a.shot.clock)?)?;
    let length = a.seconds.unwrap_or(5.0);
    ensure!((film::SHORTEST..=film::LONGEST).contains(&length), "a film is {} to {} seconds", film::SHORTEST, film::LONGEST);
    let ease = match &a.ease {
        Some(name) => film::eased(name).with_context(|| format!("there is no \"{name}\" way to ease; there is: {}", film::EASES.map(|e| film::called(e.1)).join(", ")))?,
        None => 1.0,
    };
    let fps = a.fps.unwrap_or(film::FRAME_RATES[0]);
    ensure!(film::FRAME_RATES.contains(&fps), "a film has 24, 30 or 60 pictures a second");
    let mut f = Film { length, ease, fps, ..Default::default() };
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
    for p in &a.camera_points {
        f.put_camera(within(p.at)?, camera(stage, &p.camera)?);
    }
    for p in &a.light_points {
        f.put_light(within(p.at)?, setup(stage, &from, ceiling, &p.light, None)?);
    }
    let gif = crate::video::is_gif(&to);
    let size = size(a.shot.size, if gif { crate::video::GIF_SIZE } else { studio::DEFAULT_SIZE });
    let samples = a.shot.samples.unwrap_or(32).clamp(1, 1024);
    let codec = if a.av1 { crate::codec::Codec::Av1 } else { crate::codec::Codec::H264 };
    let take = Take { film: f, camera: from, setup: lit, ceiling, size, samples, to, replace: a.shot.replace, codec };
    let work = [take.size[0], take.size[1], take.samples, take.frames()].map(u64::from).iter().product::<u64>();
    ensure!(work <= MOST_WORK, "that film would take far too long: make it smaller, shorter, or with fewer samples");
    Ok(take)
}

fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

/// To look at: small enough to send.
fn picture(p: &image::RgbImage) -> Result<Value> {
    let (w, h) = p.dimensions();
    let part = (1024.0 / w.max(h) as f32).min(1.0);
    let small = image::imageops::resize(p, ((w as f32 * part) as u32).max(1), ((h as f32 * part) as u32).max(1), image::imageops::FilterType::Triangle);
    let mut jpg = vec![];
    small.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 88))?;
    Ok(json!({ "type": "image", "mimeType": "image/jpeg", "data": base64(&jpg) }))
}

fn base64(of: &[u8]) -> String {
    const ALL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    of.chunks(3).flat_map(|c| {
        let n = c.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - c.len()));
        (0..4).map(move |i| if i <= c.len() { ALL[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}

fn tools() -> Value {
    let place = |what: &str| json!({ "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": what });
    let number = |what: &str| json!({ "type": "number", "description": what });
    let dial = json!({
        "on": { "type": "boolean" },
        "brightness": number("in stops: 1 is twice as bright, -1 half"),
        "kelvin": number("1800 is candlelight, 2700 a warm bulb, 6500 daylight"),
        "colour": { "type": "string", "description": "like #ff8800, in place of kelvin" },
        "beam": number("how wide a spotlight's beam is, in degrees; a lamp given one shines only that way"),
        "aim": place("what it shines at"),
    });
    let join = |parts: &[&Value]| Value::Object(parts.iter().filter_map(|p| p.as_object()).flatten().map(|(k, v)| (k.clone(), v.clone())).collect());
    let camera = json!({
        "view": { "type": "string", "description": "a view of the model, by its name (the first if not said)" },
        "eye": place("where the camera is, in place of a view's"),
        "target": place("what it looks at"),
        "fov": number("how much it sees from top to bottom, in degrees"),
    });
    let light = json!({
        "time": { "type": "string", "enum": ["day", "dusk", "night"] },
        "sun": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2, "description": "degrees clockwise from north, and above the horizon (-4 is dusk, -14 night); if not said, where it looks good" },
        "brighter": number("the whole picture, in stops"),
        "haze": number("0 to 100: smoke in the air, which shows beams"),
        "lamps": { "type": "boolean", "description": "false puts out every lamp" },
        "lights": { "type": "array", "description": "changes to the model's own lights", "items": { "type": "object", "required": ["name"], "properties": join(&[&json!({ "name": { "type": "string", "description": "as open_model says" } }), &dial]) } },
        "add_lights": { "type": "array", "description": "more lights", "items": { "type": "object", "required": ["kind", "at"], "properties": join(&[&json!({
            "kind": { "type": "string", "enum": ["bulb", "spotlight", "panel"], "description": "a panel is a glowing rectangle" },
            "at": place("where"), "name": { "type": "string" }, "size": number("how wide a bulb is (metres); a bigger one has softer shadows"), "width": number("of a panel"), "height": number("of a panel"),
        }), &dial]) } },
    });
    let model = json!({ "model": { "type": "string", "description": "the model's file (.sketchcraft, .skp, .fbx or .obj), best as a whole path" } });
    let real = json!({
        "date": { "type": "string", "description": "for the real sun at the place the model says it is (open_model says if it does): the day, like 2026-06-21 (today if not said). sun said outright wins over it" },
        "clock": { "type": "string", "description": "the time of day for the real sun, like 15:30 (13:00 if not said); a model with no place has no real sun" },
    });
    let out = json!({
        "ceiling": { "type": "boolean", "description": "false leaves a room open that was drawn without a ceiling" },
        "size": { "type": "array", "items": { "type": "integer" }, "minItems": 2, "maxItems": 2, "description": "width and height, 1280 x 720 if not said" },
        "samples": { "type": "integer", "description": "more is slower and cleaner: 4 to try out, 16 usually (32 for a film), 128 the best" },
        "replace": { "type": "boolean", "description": "write over a file that was made here before" },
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
    let tool = |name: &str, what: &str, props: Value, needs: &[&str], reads: bool| json!({ "name": name, "description": what, "inputSchema": { "type": "object", "properties": props, "required": needs }, "annotations": { "readOnlyHint": reads, "openWorldHint": false } });
    let save = |what: &str| json!({ "save_to": { "type": "string", "description": what } });
    json!([
        tool("open_model", "Opens a model, and says which views and lights it has, how big it is, where the sun would be good, and where on Earth it says it is (location), if it does.", model.clone(), &["model"], true),
        tool("render_picture", "Draws a picture of a model and shows it. It's only kept if save_to says where.", join(&[&model, &camera, &light, &real, &out, &save("where to keep it, ending in .png or .jpg")]), &["model"], false),
        tool("make_film", "Makes a film of a model: the camera moves, the sun goes round, lights change. It works on after it answers.", join(&[&model, &camera, &light, &real, &out, &film, &save("where to put it, ending in .mp4 or .gif")]), &["model", "save_to"], false),
        tool("film_status", "How far the film is.", json!({}), &[], true),
        tool("stop_film", "Stops the film that's being made. Nothing of it is kept.", json!({}), &[], false),
    ])
}

/// Until whoever started it is gone.
/// The longest message that's read. What can be asked for takes a few thousand letters.
const LONGEST_LINE: u64 = 4 << 20;

/// The next message; Some(None) for one that's too long, which is passed over without being kept.
fn line(from: &mut impl BufRead) -> Result<Option<Option<String>>> {
    let mut l = Vec::new();
    if from.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut l)? == 0 {
        return Ok(None);
    }
    if l.len() as u64 == LONGEST_LINE && !l.ends_with(b"\n") {
        from.skip_until(b'\n')?;
        return Ok(Some(None));
    }
    Ok(Some(Some(String::from_utf8_lossy(&l).into_owned())))
}

pub fn run() -> Result<()> {
    let server = Server::new();
    let mut out = std::io::stdout().lock();
    let mut input = std::io::stdin().lock();
    while let Some(line) = line(&mut input)? {
        let answer = match &line {
            Some(l) if l.trim().is_empty() => None,
            Some(l) => server.answer(l),
            None => wrong(Value::Null, -32600, "that message is too long"),
        };
        if let Some(a) = answer {
            writeln!(out, "{a}")?;
            out.flush()?;
        }
    }
    // a film that's half done is given up, and leaves nothing
    server.stop.store(true, Ordering::Relaxed);
    for _ in 0..200 {
        if !server.busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(s: &Server, method: &str, params: Value) -> Value {
        s.answer(&json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string()).unwrap()
    }

    fn call(s: &Server, name: &str, args: Value) -> (bool, Vec<Value>) {
        let a = ask(s, "tools/call", json!({ "name": name, "arguments": args }));
        (a["result"]["isError"] == true, a["result"]["content"].as_array().unwrap().clone())
    }

    #[test]
    fn it_speaks_the_protocol() {
        let s = Server::new();
        let hello = ask(&s, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }));
        assert!(hello["result"]["protocolVersion"] == "2025-06-18" && hello["id"] == 7 && hello["result"]["serverInfo"]["name"] == "rendercraft");
        assert!(ask(&s, "initialize", json!({ "protocolVersion": "1999" }))["result"]["protocolVersion"] == VERSIONS[0]);
        assert!(s.answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
        assert!(s.answer("{oh").unwrap()["error"]["code"] == -32700 && ask(&s, "resources/list", json!({}))["error"]["code"] == -32601);
        assert!(ask(&s, "ping", json!({}))["result"] == json!({}));
        let list = ask(&s, "tools/list", json!({}));
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["open_model", "render_picture", "make_film", "film_status", "stop_film"]);
        assert!(call(&s, "nothing", json!({})).0 && !call(&s, "film_status", json!({})).0);
        assert_eq!([base64(b"M"), base64(b"Ma"), base64(b"Man")], ["TQ==", "TWE=", "TWFu"]);
    }

    #[test]
    fn it_draws_films_and_stops() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let at = |n: &str| dir.join(n).to_string_lossy().into_owned();
        let s = Server::new();
        let room = "scene/room.sketchcraft";
        let (bad, said) = call(&s, "open_model", json!({ "model": room }));
        let about: Value = serde_json::from_str(said[0]["text"].as_str().unwrap()).unwrap();
        assert!(!bad && about["views"][0]["name"] == "Sofa" && about["lights"].as_array().unwrap().iter().any(|l| l["name"] == "Table lamp"), "{about}");
        // (the whole room, and neither its lamps nor the ground around it)
        let wide = about["to"][0].as_f64().unwrap() - about["from"][0].as_f64().unwrap();
        assert!((4.0..20.0).contains(&wide), "{about}");
        let small = json!({ "model": room, "size": [160, 90], "samples": 4, "time": "night" });
        let with = |more: Value| Value::Object(small.as_object().unwrap().clone().into_iter().chain(more.as_object().unwrap().clone()).collect());
        let (bad, said) = call(&s, "render_picture", with(json!({ "save_to": at("a.png"), "lights": [{ "name": "table lamp", "on": false }], "add_lights": [{ "kind": "panel", "at": [3.2, 4.2, 1.5], "aim": [3.2, 0.0, 1.5], "colour": "#2050ff" }, { "kind": "spotlight", "at": [2.4, 2.5, 2.3] }] })));
        assert!(!bad && said[1]["mimeType"] == "image/jpeg" && said[1]["data"].as_str().unwrap().starts_with("/9j/"), "{:?}", said[0]);
        assert_eq!(image::open(at("a.png")).unwrap().width(), 160);
        // what's wrong is said so that it can be put right
        for (args, says) in [(json!({ "save_to": at("a.png") }), "replace: true"), (json!({ "save_to": at("a.txt") }), ".png"), (json!({ "view": "Attic" }), "Sofa"), (json!({ "lights": [{ "name": "Sun" }] }), "Floor lamp"), (json!({ "model": "no.skp" }), "there is no")] {
            let (bad, said) = call(&s, "render_picture", with(args));
            assert!(bad && said[0]["text"].as_str().unwrap().contains(says), "{said:?}");
        }
        let (bad, said) = call(&s, "make_film", with(json!({ "save_to": at("b.gif"), "seconds": 1, "camera_points": [{ "at": 0 }, { "at": 1, "target": [2.0, 4.0, 1.0] }], "light_points": [{ "at": 0, "time": "day" }, { "at": 1, "time": "night" }] })));
        assert!(!bad, "{said:?}");
        assert!(call(&s, "render_picture", small.clone()).0 || !s.busy());
        while s.busy() {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(call(&s, "film_status", json!({})).1[0]["text"].as_str().unwrap().contains("\"done\"") && Path::new(&at("b.gif")).exists());
        assert!(!call(&s, "make_film", with(json!({ "save_to": at("c.mp4"), "seconds": 60, "move": "pan-left", "day": true }))).0);
        assert!(!call(&s, "stop_film", json!({})).0);
        while s.busy() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!Path::new(&at("c.mp4")).exists() && std::fs::read_dir(&dir).unwrap().count() == 2);
        assert!(call(&s, "make_film", with(json!({ "save_to": at("d.mp4"), "move": "fly" }))).1[0]["text"].as_str().unwrap().contains("go-round"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_real_sun_needs_a_place_to_be_at() {
        if Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-sun-{}", safe::fresh()));
        let located = place::tests::located_room(&dir, 15.0);
        let s = Server::new();
        let model = located.to_string_lossy().into_owned();
        let about: Value = serde_json::from_str(call(&s, "open_model", json!({ "model": model })).1[0]["text"].as_str().unwrap()).unwrap();
        assert!((about["location"]["lat"].as_f64().unwrap() + 23.5614).abs() < 1e-9 && about["location"]["north"] == 15.0, "{about}");
        let room: Value = serde_json::from_str(call(&s, "open_model", json!({ "model": "scene/room.sketchcraft" })).1[0]["text"].as_str().unwrap()).unwrap();
        assert!(room["location"].is_null());
        let draw = |model: &str, more: Value| call(&s, "render_picture", Value::Object(json!({ "model": model, "size": [64, 36], "samples": 1 }).as_object().unwrap().clone().into_iter().chain(more.as_object().unwrap().clone()).collect()));
        // a model with a place has a real sun; "sun" said outright still wins
        let (bad, said) = draw(&model, json!({ "date": "2026-06-21", "clock": "13:00" }));
        let expected = place::sun_at(&place::Spot { lat: -23.5614, lon: -46.6559, north: 15.0 }, place::Date::parse("2026-06-21").unwrap(), 13.0, place::zone(-46.6559, place::local_offset()));
        assert!(!bad && said[0]["text"].as_str().unwrap().starts_with(&format!("The sun is at {:.0}, {:.0}", expected[0], expected[1])), "{said:?}");
        let (bad, said) = draw(&model, json!({ "date": "2026-06-21", "sun": [100, 20] }));
        assert!(!bad && said[0]["text"].as_str().unwrap().starts_with("The sun is at 100, 20"), "{said:?}");
        // one without a place is told so, and a day that isn't one is too
        let (bad, said) = draw("scene/room.sketchcraft", json!({ "clock": "15:30" }));
        assert!(bad && said[0]["text"].as_str().unwrap().contains("doesn't say where it is"), "{said:?}");
        let (bad, said) = draw(&model, json!({ "date": "2026-02-31" }));
        assert!(bad && said[0]["text"].as_str().unwrap().contains("year-month-day"), "{said:?}");
        assert!(!draw("scene/room.sketchcraft", json!({})).0);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_what_was_made_here_is_written_over() {
        let dir = std::env::temp_dir().join(format!("rendercraft-mcp-{}", safe::fresh()));
        let (theirs, ours) = (dir.join("holiday.png"), dir.join("ours.png"));
        safe::write(&theirs, b"").unwrap();
        safe::write(&ours, b"").unwrap();
        // (however it's written)
        let made = HashSet::from([plain(&dir.join(".").join("ours.png"))]);
        let may = |to: &Path, replace| may_write(to, &["png"], replace, &made).map_err(|e| e.to_string());
        assert!(may(&theirs, true).unwrap_err().contains("wasn't made here"));
        assert!(may(&ours, false).unwrap_err().contains("replace: true"));
        assert!(may(&ours, true).is_ok() && may(&dir.join("new.png"), false).is_ok());
        assert!(may(&dir.join("no/new.png"), false).unwrap_err().contains("no folder"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_message_without_end_is_passed_over() {
        let long = vec![b'x'; 2 * LONGEST_LINE as usize];
        let mut all = &[b"one\n", &long[..], b"\ntwo"].concat()[..];
        assert_eq!(line(&mut all).unwrap(), Some(Some("one\n".into())));
        assert_eq!(line(&mut all).unwrap(), Some(None));
        assert_eq!(line(&mut all).unwrap(), Some(Some("two".into())));
        assert_eq!(line(&mut all).unwrap(), None);
    }
}
