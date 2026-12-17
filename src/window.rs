//! The window: the picture, drawn as you look around in it, and the few things worth changing beside it.

use crate::codec;
use crate::film::{self, Film, MOVES};
use crate::studio::{self, Ask, Plain, Take, Tell, Wish};
use crate::video;
use crate::style::{self, button, colours, heading, hint, strong, Art, WIDE};
use crate::setup::{self, usual, Sane, Setup};
use crate::sketch::{self, Look, Pen};
use crate::sun;
use crate::update::{self, Newer};
use crate::trace::{lamp_toward, shade, Camera, Dial, Dials, Fixture, Lamp, Light, Own, Scene, MOST_OWN};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, TextureHandle, TextureOptions};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIZES: [(&str, [u32; 2]); 4] = [("1280 × 720", [1280, 720]), ("1920 × 1080", [1920, 1080]), ("2560 × 1440", [2560, 1440]), ("3840 × 2160", [3840, 2160])];
/// Round the controls.
const EDGE: f32 = 20.0;
/// To try it out with.
const EXAMPLE: &[u8] = include_bytes!("../scene/room.sketchcraft");
const EXAMPLE_NAME: &str = "Living room";
/// Times to see it at, and how high the sun is then; by day, wherever is good.
const TIMES: [(&str, f32); 3] = [("Day", 0.0), ("Dusk", -5.0), ("Night", sun::NIGHT)];
const QUALITIES: [(&str, u32, &str); 3] = [("Draft", 8, "Quick, with a little grain"), ("Good", 32, "Right for most pictures"), ("Best", 128, "The cleanest, and the slowest")];

/// Of a film every picture is cleaned up too, and there are many.
const FILM_QUALITIES: [(&str, u32, &str); 3] = [("Draft", 8, "To see how it moves"), ("Good", 32, "Right for most films"), ("Best", 128, "The cleanest. It can take hours")];

/// What stays when a model that changed is taken in again.
struct Again {
    camera: Camera,
    view: Option<String>,
    /// what the model's first view was: if it's another now, that's what they want to see
    first: Option<Camera>,
    /// where in the film, if that was open
    film: Option<f32>,
}

/// When a file was last written, and how big it is.
fn written(at: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(at).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// How often a file that's followed is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(300);
/// One that never stops changing is taken in this often all the same.
const LONGEST_WAIT: Duration = Duration::from_secs(5);

/// Tells when a file that changed is done changing, so that it isn't read half way, or over and over.
struct Settled<T> {
    taken: T,
    last: T,
    since: Option<Instant>,
}

impl<T: PartialEq + Clone> Settled<Option<T>> {
    fn new(now: Option<T>) -> Self {
        Settled { taken: now.clone(), last: now, since: None }
    }

    /// Is there something new to take in? (None: it isn't there, for now.)
    fn changed(&mut self, now: Option<T>, at: Instant) -> bool {
        let still = now == self.last;
        self.last = now.clone();
        if now.is_none() || now == self.taken {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(at);
        if !still && at - since < LONGEST_WAIT {
            return false;
        }
        (self.taken, self.since) = (now, None);
        true
    }
}

/// Where a panel is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Place {
    /// on the left, or at the top
    First,
    /// on the right, or at the bottom
    Last,
    Window,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Panel {
    place: Place,
    /// where its window is on the desk, and how big
    at: Option<[f32; 4]>,
}

/// The controls, and the timeline.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Desk {
    panels: [Panel; 2],
}

impl Sane for Desk {
    fn sane(&self) -> bool {
        self.panels.iter().all(|p| p.at.is_none_or(|a| a.into_iter().all(usual)))
    }
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { panels: [Panel { place: Place::Last, at: None }; 2] }
    }
}

const CONTROLS: usize = 0;
const TIMELINE: usize = 1;
/// What they're called, where they can be, and how big a window of their own is.
const PANELS: [(&str, [&str; 2], [f32; 2]); 2] = [("Controls", ["On the left", "On the right"], [WIDE + 2.0 * EDGE, 760.0]), ("Timeline", ["At the top", "At the bottom"], [1000.0, 160.0])];

/// What there are moments of in a film.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Track {
    Camera,
    Light,
}

/// Making a film, and where in it we are.
#[derive(Default)]
struct Filming {
    on: bool,
    film: Film,
    /// as it was last kept
    kept: Film,
    at: f32,
    /// since when it plays, and from where
    playing: Option<(Instant, f32)>,
    /// a point being dragged along
    hold: Option<(Track, usize)>,
    /// how the picture was, to go back to
    still: Option<(Camera, Setup)>,
    /// where the camera was before it was given a move
    home: Option<Camera>,
    gif: bool,
    size: usize,
    quality: usize,
}

/// One of the lights.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    /// one that came with the model, by its key
    Found(u64),
    /// one put there by hand
    Own(usize),
}

/// What the next click in the picture is for.
#[derive(Clone, Copy, PartialEq)]
enum Click {
    Look,
    /// where the light that's picked should shine
    Aim,
    /// what a new spotlight should shine on
    Add,
    /// the shade a new bulb goes in
    Lamp,
    /// what a new bare bulb hangs over
    Bulb,
    /// a panel is dragged out
    Panel,
}

/// The kinds of light to add, and what the next click is for then.
const KINDS: [(&str, &str, Click); 4] = [("Lamp", "Lights up the shade you click", Click::Lamp), ("Bulb", "Hangs bare and shines all round", Click::Bulb), ("Spotlight", "A beam on what you click", Click::Add), ("Panel", "A glowing rectangle you drag out", Click::Panel)];

/// What's being dragged in the picture, when it isn't the view.
#[derive(Clone, Copy)]
enum Grab {
    /// a light, held so far from its middle
    Move(usize, Vec3),
    /// a bulb by a corner of its box: how big it was, and how far from its middle it was taken
    Size(usize, f32, f32),
    /// a panel by a corner; the one across from it stays
    Corner(usize, Vec3),
    /// a new panel, from here on something that faces so
    New(Vec3, Vec3),
}

enum Note {
    Saved(PathBuf),
    Trouble(String),
}

struct App {
    art: Art,
    ask: Sender<Ask>,
    told: Receiver<Tell>,
    name: Option<String>,
    opening: bool,
    /// for where the sun goes in a model just opened: drawing it before would be for nothing
    waiting: bool,
    views: Vec<(String, Camera)>,
    /// what they look like, once there's been time to draw them
    small: Vec<Option<TextureHandle>>,
    /// the one we're at; none after looking round
    view: Option<usize>,
    camera: Camera,
    /// degrees from north, and above the horizon
    sun: [f32; 2],
    /// in stops
    brighter: f32,
    lamps: bool,
    /// how each is set, the one being changed, and what a click does
    dials: Dials,
    pick: Option<Pick>,
    /// the one under the pointer in the picture, and the one in the list
    under: Option<Pick>,
    pointed: Option<Pick>,
    /// the model's lights that were given a name, and the one being given one now
    names: HashMap<u64, String>,
    naming: Option<(Pick, String)>,
    /// where this model's setup is kept, the last one kept, and how the model came
    keep: Option<PathBuf>,
    kept: Setup,
    came: Setup,
    /// what the list is narrowed to
    find: String,
    click: Click,
    /// the list is to show the one that's picked
    reveal: bool,
    grab: Option<Grab>,
    update: Update,
    news: Receiver<Update>,
    tell_news: Sender<Update>,
    /// the panel's page: the scene, or the lights
    tab: usize,
    /// smoke in the air, 0..100
    haze: f32,
    model: Option<Plain>,
    /// it has a room drawn without a ceiling; and whether to give it one
    roofless: bool,
    ceiling: bool,
    size: usize,
    quality: usize,
    picture: Option<TextureHandle>,
    /// a picture being saved: samples done, of how many, and since when
    progress: Option<(u32, u32, Instant)>,
    stopping: bool,
    note: Option<Note>,
    /// they've found out how to look round
    knows: bool,
    /// something changed: when, and whether it still is changing
    changed: Option<Instant>,
    moving: bool,
    asked_for: [u32; 2],
    reel: Filming,
    /// Cisco's, for .mp4: whether it may be used
    encoder: bool,
    /// the file that's followed, and word that it changed
    followed: Option<(PathBuf, Receiver<()>)>,
    changed_there: bool,
    /// how it was looked at before the model was taken in again
    again: Option<Again>,
    /// draws the sketch, and whether that's all that's wanted
    pen: Arc<Pen>,
    sketch: bool,
    /// where the picture on the screen is seen from, and the one that's being drawn
    shown: Option<Camera>,
    asked: Option<Camera>,
    desk: Desk,
    /// as it was last kept, and where the windows were when they opened
    desk_kept: Desk,
    opened: [Option<[f32; 4]>; 2],
}

/// `follow`: the model is another program's, and is taken in again whenever its file changes.
pub fn open(model: Option<PathBuf>, follow: bool) -> anyhow::Result<()> {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 840.0]).with_min_inner_size([760.0, 480.0]).with_drag_and_drop(true).with_icon(icon()), ..Default::default() };
    eframe::run_native("RenderCraft", options, Box::new(|cc| {
        style::dress(&cc.egui_ctx);
        let (tx, told) = std::sync::mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        let ask = studio::start(move |t| {
            let heard = tx.send(t).is_ok();
            ctx.request_repaint();
            heard
        });
        let mut app = App::new(&cc.egui_ctx, ask, told);
        app.look_for_newer(&cc.egui_ctx);
        if let Some(d) = setup::layout().and_then(|l| setup::read::<Desk>(&l)) {
            (app.desk, app.desk_kept, app.opened) = (d, d, d.panels.map(|p| p.at));
        }
        if let Some(m) = model {
            app.load(m.clone());
            if follow {
                app.follow(m, &cc.egui_ctx);
            }
        }
        Ok(Box::new(app))
    }))
    .map_err(|e| anyhow::anyhow!("the window wouldn't open: {e}"))
}

/// How far a newer version has come.
#[derive(Clone)]
enum Update {
    None,
    Ready(Newer),
    Coming,
    /// in place, and to be started
    Done(PathBuf),
    Failed(String),
}

impl App {
    fn new(ctx: &egui::Context, ask: Sender<Ask>, told: Receiver<Tell>) -> App {
        let (tell_news, news) = std::sync::mpsc::channel();
        App {
            art: Art::load(ctx), ask, told, name: None, opening: false, waiting: false, views: vec![], small: vec![], view: None,
            camera: Camera { eye: Vec3::ZERO, target: Vec3::Y, fov: 45.0, lens: 0.0, focus: None },
            sun: [135.0, 35.0], brighter: 0.0, lamps: true, dials: Dials::default(), pick: None, under: None, pointed: None, names: HashMap::new(), naming: None, keep: None, kept: Setup::default(), came: Setup::default(), find: String::new(), click: Click::Look, reveal: false, grab: None, update: Update::None, news, tell_news, tab: 0, haze: 0.0, model: None, roofless: false, ceiling: true, size: 1, quality: 1,
            picture: None, progress: None, stopping: false, note: None, knows: false, changed: None, moving: false, asked_for: [0, 0], reel: Filming { quality: 1, ..Default::default() }, encoder: codec::allowed(), followed: None, changed_there: false, again: None, pen: Arc::default(), sketch: false, shown: None, asked: None, desk: Desk::default(), desk_kept: Desk::default(), opened: [None; 2],
        }
    }

    /// Watches the file the model came from.
    fn follow(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (tell, told) = std::sync::mpsc::channel();
        let (ctx, at) = (ctx.clone(), path.clone());
        let mut settled = Settled::new(written(&at));
        std::thread::spawn(move || loop {
            std::thread::sleep(LOOK_AGAIN);
            if settled.changed(written(&at), Instant::now()) {
                if tell.send(()).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        self.followed = Some((path, told));
    }

    /// Takes the model in again if its file changed, once there's nothing else going on.
    fn take_in(&mut self, ctx: &egui::Context) {
        let Some((path, told)) = &self.followed else { return };
        self.changed_there |= told.try_iter().count() > 0;
        if !self.changed_there || self.saving() || self.opening || self.waiting {
            return;
        }
        let path = path.clone();
        self.changed_there = false;
        // (they just asked for it in the other program)
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        if self.name.is_none() {
            let followed = self.followed.take();
            self.load(path);
            self.followed = followed;
            return;
        }
        let film = self.reel.on.then_some(self.reel.at);
        self.turn_film(false);
        self.keep_setup();
        self.again = Some(Again { camera: self.camera.clone(), view: self.view.and_then(|v| Some(self.views.get(v)?.0.clone())), first: self.views.first().map(|v| v.1.clone()), film });
        (self.pick, self.naming, self.click, self.grab, self.opening) = (None, None, Click::Look, None, true);
        self.note = None;
        let _ = self.ask.send(Ask::Open(path));
    }

    fn load(&mut self, path: PathBuf) {
        (self.followed, self.changed_there, self.again) = (None, false, None);
        self.keep_setup();
        self.keep = setup::file(&path);
        self.names.clear();
        self.naming = None;
        (self.opening, self.note, self.picture, self.name, self.brighter) = (true, None, None, None, 0.0);
        (self.dials, self.pick, self.click, self.haze) = (Dials::default(), None, Click::Look, 0.0);
        self.find.clear();
        self.lamps = true;
        (self.shown, self.asked, self.model) = (None, None, None);
        self.reel = Filming { gif: self.reel.gif, size: self.reel.size, quality: self.reel.quality, ..Default::default() };
        let _ = self.ask.send(Ask::Open(path));
    }

    /// Asks, out of the way, whether there is a newer version. Nothing is fetched until they say so.
    fn look_for_newer(&self, ctx: &egui::Context) {
        let (tell, ctx) = (self.tell_news.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(n) = update::look() {
                let _ = tell.send(Update::Ready(n));
                ctx.request_repaint();
            }
            // (by then it has shown that it starts)
            std::thread::sleep(Duration::from_secs(10));
            update::tidy();
        });
    }

    fn update(&mut self, ctx: &egui::Context, new: Newer) {
        self.update = Update::Coming;
        let (tell, ctx) = (self.tell_news.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tell.send(match update::install(&new) {
                Ok(app) => Update::Done(app),
                Err(e) => Update::Failed(format!("{e:#}")),
            });
            ctx.request_repaint();
        });
    }

    /// In the top bar, when there's a newer version.
    fn newer(&mut self, ui: &mut egui::Ui) {
        match self.update.clone() {
            Update::None => {}
            Update::Ready(n) => {
                if button(ui, None, "Update RenderCraft", false, None).on_hover_text(format!("Version {} is out. It takes a moment, and your lights are kept.", n.version)).clicked() {
                    self.update(ui.ctx(), n);
                }
            }
            Update::Coming => hint(ui, "Getting the new version…"),
            Update::Done(app) => {
                if ui.add_enabled_ui(!self.saving(), |ui| button(ui, None, "Restart to finish", false, None)).inner.clicked() {
                    self.keep_setup();
                    match update::open(&app) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.update = Update::Failed(format!("{e:#}")),
                    }
                }
            }
            Update::Failed(why) => {
                if button(ui, None, "Get the new version", false, None).on_hover_text(format!("It couldn't be put in by itself: {why}. This opens the page to download it from.")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://tryrendercraft.com/"));
                }
            }
        }
    }

    fn setup(&self) -> Setup {
        Setup { sun: self.sun, brighter: self.brighter, haze: self.haze, lamps: self.lamps, dials: self.dials.clone(), names: self.names.clone() }
    }

    fn put(&mut self, s: Setup) {
        (self.sun, self.brighter, self.haze, self.lamps, self.dials, self.names) = (s.sun, s.brighter, s.haze, s.lamps, s.dials, s.names);
        (self.pick, self.naming, self.click) = (None, None, Click::Look);
    }

    /// Keeps how it's lit for next time, if that changed.
    fn keep_setup(&mut self) {
        if let Some(at) = self.keep.as_ref().filter(|_| self.name.is_some() && !self.waiting && self.reel.film != self.reel.kept) {
            if let Err(e) = setup::write(&at.with_extension("film.json"), &self.reel.film) {
                eprintln!("the film couldn't be kept in {}: {e}", at.display());
            }
            self.reel.kept = self.reel.film.clone();
        }
        // (in a film with light of its own, that of the picture is put aside)
        let now = match &self.reel.still {
            Some((_, s)) if !self.reel.film.light.is_empty() => Setup { names: self.names.clone(), ..s.clone() },
            _ => self.setup(),
        };
        let Some(at) = self.keep.as_ref().filter(|_| self.name.is_some() && !self.waiting && now != self.kept) else { return };
        // (it can't be helped, and there's a picture to make: said once, where it can be read)
        if let Err(e) = setup::write(at, &now) {
            eprintln!("the lights couldn't be kept in {}: {e}", at.display());
        }
        self.kept = now;
    }

    fn pick(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Models", &["sketchcraft", "skp", "fbx", "obj"]).pick_file() {
            self.load(p);
        }
    }

    fn example(&mut self) {
        // (with what else is kept here, and not where everyone's temporary files are; always the same place, so that its
        // lights are remembered too)
        let Some(to) = setup::place().map(|p| p.join(format!("{EXAMPLE_NAME}.sketchcraft"))) else { return };
        match crate::safe::write(&to, EXAMPLE) {
            Ok(()) => self.load(to),
            Err(e) => self.note = Some(Note::Trouble(format!("The example couldn't be opened: {e}"))),
        }
    }

    fn light(&self) -> Light {
        self.setup().light()
    }

    fn touch(&mut self, moving: bool) {
        self.changed = Some(Instant::now());
        self.moving = moving;
    }

    fn listen(&mut self, ctx: &egui::Context) {
        while let Ok(u) = self.news.try_recv() {
            self.update = u;
        }
        while let Ok(t) = self.told.try_recv() {
            match t {
                Tell::Opened { name, views, roofless, plain } => {
                    style::can_write(ctx, &name);
                    views.iter().for_each(|v| style::can_write(ctx, &v.0));
                    plain.seen(&views[0].1, true).fixtures.iter().for_each(|f| style::can_write(ctx, &f.name));
                    self.model = Some(plain);
                    self.roofless = roofless;
                    self.camera = views[0].1.clone();
                    self.small = vec![None; views.len()];
                    (self.name, self.views, self.view, self.opening) = (Some(name), views, Some(0), false);
                    if let Some(a) = &self.again {
                        // (another program writes the same place down a little differently)
                        let near = |a: &Camera, b: &Camera| a.eye.distance(b.eye) < 1e-3 && a.target.distance(b.target) < 1e-3 && (a.fov - b.fov).abs() < 1e-2;
                        if a.first.as_ref().is_some_and(|f| near(f, &self.views[0].1)) {
                            self.view = a.view.as_ref().and_then(|n| self.views.iter().position(|v| v.0 == *n));
                            self.camera = a.camera.clone();
                        }
                        (self.shown, self.asked) = (None, None);
                    }
                    self.waiting = true;
                }
                Tell::Sun(to) => {
                    self.sun = sun::where_is(to).map(f32::round);
                    if std::mem::take(&mut self.waiting) {
                        self.came = self.setup();
                        self.kept = self.came.clone();
                        if let Some(s) = self.keep.as_deref().and_then(setup::read::<Setup>) {
                            s.names.values().for_each(|n| style::can_write(ctx, n));
                            self.kept = s.clone();
                            self.put(s);
                        }
                        if let Some(f) = self.keep.as_deref().and_then(|k| setup::read::<Film>(&k.with_extension("film.json"))) {
                            (self.reel.kept, self.reel.film) = (f.clone(), f);
                        }
                        if let Some(at) = self.again.take().and_then(|a| a.film) {
                            self.reel.at = at;
                            self.turn_film(true);
                        }
                    }
                    self.touch(false);
                }
                Tell::Small(i, p) => {
                    if let Some(s) = self.small.get_mut(i) {
                        *s = Some(ctx.load_texture(format!("view {i}"), pixels(&p), TextureOptions::LINEAR));
                    }
                }
                Tell::Drawn(picture, from) => {
                    self.shown = Some(from);
                    let img = pixels(&picture);
                    match &mut self.picture {
                        Some(t) => t.set(img, TextureOptions::LINEAR),
                        None => self.picture = Some(ctx.load_texture("picture", img, TextureOptions::LINEAR)),
                    }
                }
                Tell::Saving { done, of } => {
                    if let Some(p) = &mut self.progress {
                        (p.0, p.1) = (done, of);
                    }
                }
                Tell::Saved(to) => {
                    (self.note, self.progress, self.stopping) = (Some(Note::Saved(to)), None, false);
                    if self.reel.on {
                        self.touch(false);
                    }
                }
                Tell::Stopped => {
                    (self.progress, self.stopping) = (None, false);
                    self.touch(false);
                }
                Tell::Trouble(what) => (self.note, self.opening, self.progress, self.stopping) = (Some(Note::Trouble(what)), false, None, false),
            }
        }
    }

    fn saving(&self) -> bool {
        self.progress.is_some()
    }

    /// What's being made: how big it is.
    fn out(&self) -> [u32; 2] {
        match &self.reel {
            f if f.on && f.gif => video::GIF_SIZE,
            f if f.on => SIZES[f.size].1,
            _ => SIZES[self.size].1,
        }
    }

    fn save_film(&mut self) {
        self.settle();
        self.reel.playing = None;
        let name = self.name.clone().unwrap_or_default();
        let (kind, says) = if self.reel.gif { ("gif", "GIF") } else { ("mp4", "MP4 video") };
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.{kind}")).add_filter(says, &[kind]).save_file() {
            // (what it's called says what it is)
            let to = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind)) { to } else { PathBuf::from(format!("{}.{kind}", to.display())) };
            let take = self.take_of(to);
            (self.progress, self.note, self.changed) = (Some((0, take.frames() * take.samples, Instant::now())), None, None);
            let _ = self.ask.send(Ask::Film(Box::new(take)));
        }
    }

    fn take_of(&self, to: PathBuf) -> Take {
        Take { film: self.reel.film.clone(), camera: self.camera.clone(), setup: self.setup(), ceiling: self.ceiling, size: self.out(), samples: FILM_QUALITIES[self.reel.quality].1, to, replace: true }
    }

    /// Between making a picture and making a film.
    fn turn_film(&mut self, on: bool) {
        if on == self.reel.on {
            return;
        }
        (self.pick, self.naming, self.click, self.note) = (None, None, Click::Look, None);
        if on {
            self.number_lights();
            self.reel.still = Some((self.camera.clone(), self.setup()));
            self.reel.on = true;
            self.go_to(self.reel.at, false);
        } else {
            self.settle();
            (self.reel.on, self.reel.playing) = (false, None);
            if let Some((camera, s)) = self.reel.still.take() {
                if !self.reel.film.camera.is_empty() {
                    (self.camera, self.view) = (camera, None);
                }
                if !self.reel.film.light.is_empty() {
                    let names = std::mem::take(&mut self.names);
                    self.put(Setup { names, ..s });
                }
            }
        }
        self.touch(false);
    }

    /// Each light that was added gets a number, to know it by at every moment of a film.
    fn number_lights(&mut self) {
        let mut most = self.dials.own.iter().chain(self.reel.film.light.iter().flat_map(|l| &l.1.dials.own)).map(|o| o.id).max().unwrap_or(0);
        for o in self.dials.own.iter_mut().filter(|o| o.id == 0) {
            most += 1;
            o.id = most;
        }
    }

    /// The point of a track that we're at.
    fn on_point(&self, track: Track) -> Option<usize> {
        let at = |t: f32| (t - self.reel.at).abs() < 1e-4;
        match track {
            Track::Camera => self.reel.film.camera.iter().position(|k| at(k.0)),
            Track::Light => self.reel.film.light.iter().position(|k| at(k.0)),
        }
    }

    /// What was changed at a point is part of the film.
    fn settle(&mut self) {
        if !self.reel.on || self.reel.playing.is_some() || self.grab.is_some() {
            return;
        }
        self.number_lights();
        for o in &self.dials.own {
            self.reel.film.know(o);
            if let Some((_, s)) = self.reel.still.as_mut().filter(|s| s.1.dials.own.iter().all(|x| x.id != o.id)) {
                s.dials.own.push(o.clone());
            }
        }
        if let Some(i) = self.on_point(Track::Camera) {
            self.reel.film.camera[i].1 = self.camera.clone();
        }
        if let Some(i) = self.on_point(Track::Light) {
            self.reel.film.light[i].1 = self.setup();
        }
    }

    fn fixtures(&self) -> Vec<u64> {
        self.seen().map(|s| s.fixtures.iter().map(|f| f.key).collect()).unwrap_or_default()
    }

    /// Shows the film at a moment.
    fn go_to(&mut self, t: f32, moving: bool) {
        self.reel.at = t.clamp(0.0, self.reel.film.length);
        if let Some(c) = self.reel.film.camera_at(self.reel.at) {
            (self.camera, self.view) = (c, None);
        }
        if let Some(s) = self.reel.film.light_at(self.reel.at, &self.fixtures()) {
            (self.sun, self.brighter, self.haze, self.lamps, self.dials) = (s.sun, s.brighter, s.haze, s.lamps, s.dials);
            if matches!(self.pick, Some(Pick::Own(i)) if i >= self.dials.own.len()) {
                self.pick = None;
            }
        }
        self.touch(moving);
    }

    fn play(&mut self, on: bool) {
        self.settle();
        if on {
            let from = if self.reel.at >= self.reel.film.length - 0.02 { 0.0 } else { self.reel.at };
            self.reel.playing = Some((Instant::now(), from));
            self.go_to(from, true);
        } else {
            self.reel.playing = None;
            self.touch(false);
        }
    }

    /// The next picture: as many as the screen shows.
    fn play_on(&mut self) {
        let Some((since, from)) = self.reel.playing else { return };
        let t = from + since.elapsed().as_secs_f32();
        let done = t >= self.reel.film.length;
        if done {
            self.reel.playing = None;
        }
        self.go_to(t, !done);
    }

    /// Is what's shown not what the film has here?
    fn loose(&self, track: Track) -> bool {
        let f = &self.reel.film;
        self.reel.playing.is_none() && self.on_point(track).is_none() && match track {
            Track::Camera => f.camera_at(self.reel.at).is_some_and(|c| c != self.camera),
            Track::Light => f.light_at(self.reel.at, &self.fixtures()).is_some_and(|s| Setup { names: HashMap::new(), ..s } != Setup { names: HashMap::new(), ..self.setup() }),
        }
    }

    fn add_point(&mut self, track: Track) {
        self.number_lights();
        let t = self.reel.at;
        match track {
            Track::Camera => {
                self.reel.home = None;
                self.reel.film.put_camera(t, self.camera.clone());
            }
            Track::Light => self.reel.film.put_light(t, self.setup()),
        }
        self.snap();
        self.touch(false);
    }

    /// Onto the point that's here, if one nearly is.
    fn snap(&mut self) {
        let f = &self.reel.film;
        let near = f.camera.iter().map(|k| k.0).chain(f.light.iter().map(|k| k.0)).min_by(|a, b| (a - self.reel.at).abs().total_cmp(&(b - self.reel.at).abs()));
        if let Some(t) = near.filter(|t| (t - self.reel.at).abs() < 0.05) {
            self.reel.at = t;
        }
    }

    fn remove_points(&mut self) {
        if let Some(i) = self.on_point(Track::Camera) {
            self.reel.film.camera.remove(i);
        }
        if let Some(i) = self.on_point(Track::Light) {
            self.reel.film.light.remove(i);
        }
        self.reel.home = None;
        self.go_to(self.reel.at, false);
    }

    fn give_move(&mut self, how: film::Move) {
        self.settle();
        let moved = self.reel.film.camera_at(self.reel.at).is_some_and(|c| c != self.camera);
        let from = self.reel.home.take().filter(|_| !moved).unwrap_or_else(|| self.camera.clone());
        let scene = self.model.as_ref().map(|m| m.seen(&from, self.ceiling));
        self.reel.film.go(from.clone(), how, |p, d| scene.and_then(|s| s.bvh.hit(p, d)).map_or(f32::MAX, |h| h.0));
        self.reel.home = Some(from);
        self.go_to(0.0, true);
        self.play(true);
    }

    fn give_day(&mut self) {
        self.settle();
        self.number_lights();
        let now = self.setup();
        self.reel.film.day(&now);
        self.go_to(0.0, true);
        self.play(true);
    }

    /// Puts a panel somewhere else.
    fn put_panel(&mut self, which: usize, place: Place) {
        self.desk.panels[which].place = place;
        self.opened[which] = self.desk.panels[which].at;
    }

    fn keep_desk(&mut self) {
        if self.desk == self.desk_kept {
            return;
        }
        if let Some(Err(e)) = setup::layout().map(|l| setup::write(&l, &self.desk)) {
            eprintln!("the layout couldn't be kept: {e}");
        }
        self.desk_kept = self.desk;
    }

    /// Where a panel can go, for a menu.
    fn places(&mut self, ui: &mut egui::Ui, which: usize) {
        let now = self.desk.panels[which].place;
        let [first, last] = PANELS[which].1;
        for (place, name) in [(Place::First, first), (Place::Last, last), (Place::Window, "In its own window"), (Place::Hidden, "Hidden")] {
            if ui.selectable_label(now == place, name).clicked() && now != place {
                self.put_panel(which, place);
            }
        }
    }

    /// The dots on a panel.
    fn panel_menu(&mut self, ui: &mut egui::Ui, which: usize) {
        let dots = style::dots(ui, "Move or hide this panel");
        egui::Popup::menu(&dots).show(|ui| self.places(ui, which));
    }

    /// A panel, if it's in its place: at a side, or in a window. (The middle comes after, and fills what's left.)
    fn panel(&mut self, ui: &mut egui::Ui, which: usize) {
        let Panel { place, .. } = self.desk.panels[which];
        let (name, _, size) = PANELS[which];
        let fill = egui::Frame::NONE.fill(colours(ui).panel);
        let inside = |app: &mut App, ui: &mut egui::Ui| match which {
            CONTROLS => app.side(ui),
            _ => _ = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| ui.add_enabled_ui(!app.saving(), |ui| app.timeline(ui))),
        };
        match place {
            Place::Hidden => {}
            Place::First | Place::Last => {
                let first = place == Place::First;
                let id = (name, first);
                let p = match (which, first) {
                    (CONTROLS, true) => egui::Panel::left(id),
                    (CONTROLS, false) => egui::Panel::right(id),
                    (_, true) => egui::Panel::top(id),
                    (_, false) => egui::Panel::bottom(id),
                };
                p.resizable(false).exact_size(size[usize::from(which != CONTROLS)]).frame(fill).show(ui, |ui| inside(self, ui));
            }
            Place::Window => {
                let mut w = egui::ViewportBuilder::default().with_title(format!("{name} · RenderCraft")).with_icon(icon()).with_min_inner_size(if which == CONTROLS { [size[0], 420.0] } else { [640.0, size[1]] }).with_inner_size(size);
                if let Some([x, y, wide, high]) = self.opened[which] {
                    w = w.with_position([x, y]).with_inner_size([wide, high]);
                }
                let ctx = ui.ctx().clone();
                ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(name), w, |ui, _| {
                    let (closed, outer, inner) = ui.input(|i| (i.viewport().close_requested(), i.viewport().outer_rect, i.viewport().inner_rect));
                    if let (Some(o), Some(i)) = (outer, inner) {
                        self.desk.panels[which].at = Some([o.left(), o.top(), i.width(), i.height()]);
                    }
                    if closed {
                        self.put_panel(which, Place::Last);
                    }
                    egui::CentralPanel::default().frame(fill).show(ui, |ui| inside(self, ui));
                });
            }
        }
    }

    /// Everything beside the picture.
    fn side(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let pad = |x: f32, y: f32| egui::Margin::symmetric(x as i8, y as i8);
        egui::Panel::bottom("finish").resizable(false).frame(egui::Frame::NONE.fill(c.panel).inner_margin(pad(EDGE, 16.0))).show(ui, |ui| self.finish(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: EDGE as i8, right: EDGE as i8, top: 14, bottom: 0 }).show(ui, |ui| {
                let mut film = usize::from(self.reel.on);
                if ui.add_enabled_ui(!self.saving(), |ui| style::choose(ui, &mut film, &["Picture", "Video"])).inner {
                    self.turn_film(film == 1);
                }
                ui.horizontal(|ui| {
                    style::tabs(ui, &mut self.tab, &["Scene", "Lights"]);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.panel_menu(ui, CONTROLS));
                });
            });
            ui.add(egui::Separator::default().spacing(0.0));
            let tab = self.tab;
            egui::ScrollArea::vertical().id_salt(("page", tab)).auto_shrink(false).show(ui, |ui| {
                egui::Frame::NONE.inner_margin(pad(EDGE, 4.0)).show(ui, |ui| ui.add_enabled_ui(!self.saving(), |ui| if tab == 1 { self.lights_page(ui) } else { self.controls(ui) }));
            });
        });
    }

    /// Under the picture: the film, from its beginning to its end.
    fn timeline(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let length = self.reel.film.length;
        ui.horizontal(|ui| {
            let on = self.reel.playing.is_some();
            let (b, r) = ui.allocate_exact_size(egui::vec2(44.0, 34.0), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), if on { "Pause" } else { "Play" }));
            ui.painter().rect_filled(b, 4.0, if r.hovered() { c.brand_hover } else { c.brand });
            let m = b.center();
            if on {
                for x in [-4.0, 4.0] {
                    ui.painter().rect_filled(egui::Rect::from_center_size(m + egui::vec2(x, 0.0), egui::vec2(4.0, 13.0)), 1.0, c.on_brand);
                }
            } else {
                ui.painter().add(egui::Shape::convex_polygon(vec![m + egui::vec2(-5.0, -7.0), m + egui::vec2(7.0, 0.0), m + egui::vec2(-5.0, 7.0)], c.on_brand, Stroke::NONE));
            }
            let space = ui.ctx().memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Space));
            if r.on_hover_text("A quick look at how it moves (space)").clicked() || space {
                self.play(!on);
            }
            ui.add_sized([86.0, 20.0], egui::Label::new(RichText::new(format!("{:.1} / {length:.0} s", self.reel.at)).font(strong(14.0))));
            let moves = button(ui, None, "Camera move", false, None);
            egui::Popup::menu(&moves).width(WIDE).show(|ui| {
                for (how, name, what) in MOVES {
                    if style::choice(ui, name, what).clicked() {
                        self.give_move(how);
                        ui.close();
                    }
                }
            });
            if button(ui, None, "Sunrise to night", false, None).on_hover_text("A whole day goes by, and the lamps come on at dusk").clicked() {
                self.give_day();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.panel_menu(ui, TIMELINE);
                let mut long = length;
                let r = ui.add(egui::DragValue::new(&mut long).range(film::SHORTEST..=film::LONGEST).speed(0.1).max_decimals(0).suffix(" s"));
                if r.on_hover_text("How long the film is").changed() && long != length {
                    self.reel.film.stretch(long);
                    self.reel.at *= self.reel.film.length / length;
                    self.snap();
                }
                ui.label("Length");
                let here = self.on_point(Track::Camera).is_some() || self.on_point(Track::Light).is_some();
                if here && self.reel.playing.is_none() && button(ui, None, "Remove point", false, None).clicked() {
                    self.remove_points();
                }
            });
        });
        ui.add_space(2.0);
        let all = ui.available_rect_before_wrap();
        let names = 96.0;
        let (ruler, row) = (18.0, 34.0);
        for (i, (track, name, what)) in [(Track::Camera, "+ Camera", "Be here, at this moment"), (Track::Light, "+ Light", "Be lit like this, at this moment")].into_iter().enumerate() {
            let at = egui::Rect::from_min_size(all.min + egui::vec2(0.0, ruler + row * i as f32 + 2.0), egui::vec2(names - 12.0, 30.0));
            let loose = self.loose(track);
            ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                let r = ui.add(egui::Button::new(RichText::new(name).font(strong(13.0)).color(if loose { c.on_brand } else { c.text })).fill(if loose { c.brand } else { c.surface }).min_size(at.size()));
                if r.on_hover_text(what).clicked() {
                    self.add_point(track);
                }
            });
        }
        let lane = egui::Rect::from_min_max(all.min + egui::vec2(names + 10.0, 0.0), egui::pos2(all.right() - 10.0, all.top() + ruler + 2.0 * row));
        let x = |t: f32| egui::lerp(lane.x_range(), t / length);
        let r = ui.interact(lane.expand2(egui::vec2(10.0, 0.0)), ui.scope_id().with("film"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        let every = [1.0, 2.0, 5.0, 10.0].into_iter().find(|e| lane.width() / length * e > 44.0).unwrap_or(10.0);
        for s in (0..).map(|i| i as f32 * every).take_while(|s| *s <= length + 1e-3) {
            p.text(egui::pos2(x(s), lane.top()), egui::Align2::CENTER_TOP, format!("{s:.0}"), egui::FontId::proportional(12.0), c.muted);
        }
        let middle = |track: Track| lane.top() + ruler + row * (if track == Track::Camera { 0.5 } else { 1.5 });
        let points: Vec<(Track, usize, f32)> = self.reel.film.camera.iter().enumerate().map(|(i, k)| (Track::Camera, i, k.0)).chain(self.reel.film.light.iter().enumerate().map(|(i, k)| (Track::Light, i, k.0))).collect();
        for (track, words) in [(Track::Camera, "The camera stays where it is"), (Track::Light, "The light stays as it is")] {
            let y = middle(track);
            p.rect_filled(egui::Rect::from_x_y_ranges(lane.x_range().expand(10.0), y - 13.0..=y + 13.0), 4.0, c.bg);
            let of: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
            if let (Some(a), Some(b)) = (of.first(), of.last()) {
                p.line_segment([egui::pos2(x(*a), y), egui::pos2(x(*b), y)], Stroke::new(2.0, c.control));
            } else {
                p.text(egui::pos2(lane.left() + 8.0, y), egui::Align2::LEFT_CENTER, words, egui::FontId::proportional(13.0), c.muted);
            }
        }
        let now = x(self.reel.at);
        p.line_segment([egui::pos2(now, lane.top() + ruler - 4.0), egui::pos2(now, lane.bottom())], Stroke::new(2.0, c.brand));
        p.add(egui::Shape::convex_polygon(vec![egui::pos2(now - 6.0, lane.top() + 8.0), egui::pos2(now + 6.0, lane.top() + 8.0), egui::pos2(now, lane.top() + ruler - 1.0)], c.brand, Stroke::NONE));
        for (track, _, t) in &points {
            let m = egui::pos2(x(*t), middle(*track));
            let here = (t - self.reel.at).abs() < 1e-4;
            let big = if here { 8.0 } else { 6.5 };
            p.add(egui::Shape::convex_polygon([[0.0, -big], [big, 0.0], [0.0, big], [-big, 0.0]].map(|[a, b]| m + egui::vec2(a, b)).to_vec(), if *track == Track::Light { style::SUN } else { c.brand }, Stroke::new(1.5, if here { c.text } else { c.surface })));
        }

        // what the pointer does in it: takes a point along, or goes there
        let Some(at) = r.interact_pointer_pos() else {
            self.reel.hold = None;
            return;
        };
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.settle();
            self.reel.playing = None;
            let near = points.iter().map(|q| (q, at.distance(egui::pos2(x(q.2), middle(q.0))))).filter(|q| q.1 < 12.0).min_by(|a, b| a.1.total_cmp(&b.1));
            self.reel.hold = near.map(|(q, _)| (q.0, q.1));
            if let Some((q, _)) = near {
                self.go_to(q.2, false);
            }
        }
        let t = ((at.x - lane.left()) / lane.width()).clamp(0.0, 1.0) * length;
        match self.reel.hold {
            Some((track, i)) if r.dragged() && r.drag_delta().x != 0.0 => {
                // (never past the ones beside it)
                let times: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
                let low = i.checked_sub(1).map_or(0.0, |j| times[j] + 0.1);
                let high = times.get(i + 1).map_or(length, |n| n - 0.1);
                if low <= high {
                    let t = t.clamp(low, high);
                    match track {
                        Track::Camera => self.reel.film.camera[i].0 = t,
                        Track::Light => self.reel.film.light[i].0 = t,
                    }
                    self.go_to(t, true);
                }
            }
            Some(_) => {}
            None => {
                let was = self.reel.at;
                self.reel.at = t;
                // (onto a point when it's that close)
                let near = points.iter().map(|q| q.2).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|n| (x(*n) - x(t)).abs() < 6.0);
                let t = near.unwrap_or(t);
                if t != was {
                    self.go_to(t, true);
                }
            }
        }
        if r.drag_stopped() || r.clicked() {
            self.touch(false);
        }
    }

    fn save(&mut self) {
        let name = self.name.clone().unwrap_or_default();
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.png")).add_filter("PNG picture", &["png"]).save_file() {
            let samples = QUALITIES[self.quality].1;
            let w = Wish { camera: self.camera.clone(), light: self.light(), lamps: self.dials.clone(), plain: Dials::default(), ceiling: self.ceiling, gain: self.brighter.exp2(), size: SIZES[self.size].1, samples, moving: false, save: Some(to) };
            (self.progress, self.note, self.changed) = (Some((0, samples, Instant::now())), None, None);
            let _ = self.ask.send(Ask::Draw(Box::new(w)));
        }
    }

    fn top(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new((self.art.logo.id(), egui::Vec2::splat(30.0))));
            ui.label(RichText::new(self.name.as_deref().unwrap_or("RenderCraft")).font(strong(if self.name.is_some() { 15.0 } else { 18.0 })));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.name.is_some() && ui.add_enabled_ui(!self.saving(), |ui| button(ui, Some(&self.art.open), "Open a model", false, None)).inner.clicked() {
                    self.pick();
                }
                if self.name.as_deref().is_some_and(|n| n != EXAMPLE_NAME) && ui.add_enabled_ui(!self.saving(), |ui| button(ui, None, "Example room", false, None)).inner.clicked() {
                    self.example();
                }
                if self.name.is_some() {
                    let all = button(ui, None, "Panels", false, None);
                    egui::Popup::menu(&all).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        for (which, p) in PANELS.iter().enumerate() {
                            if which == TIMELINE && !self.reel.on {
                                continue;
                            }
                            ui.label(RichText::new(p.0).font(strong(14.0)));
                            self.places(ui, which);
                            ui.separator();
                        }
                        if ui.button("Put them all back").clicked() {
                            (self.desk, self.opened) = (Desk::default(), [None; 2]);
                            ui.close();
                        }
                    });
                }
                self.newer(ui);
            });
        });
    }

    /// Which of `TIMES` it is.
    fn time(&self) -> usize {
        if self.sun[1] >= 0.0 { 0 } else if self.sun[1] > -9.0 { 1 } else { 2 }
    }

    fn find_sun(&self) {
        let _ = self.ask.send(Ask::Sun { from: self.camera.clone(), ceiling: self.ceiling });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        heading(ui, if self.views.len() == 1 { "View" } else { "Views" });
        ui.add_space(2.0);
        let mut to = None;
        egui::Grid::new("views").spacing([10.0, 10.0]).show(ui, |ui| {
            for (i, (name, _)) in self.views.iter().enumerate() {
                if style::view(ui, name, self.small[i].as_ref(), self.view == Some(i)).clicked() {
                    to = Some(i);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        if let Some(i) = to {
            (self.camera, self.view) = (self.views[i].1.clone(), Some(i));
            // (it stays the time of day it is)
            if self.time() == 0 {
                self.find_sun();
            } else {
                self.touch(false);
            }
        }
        if slider(ui, "Width", &mut self.camera.fov, 15.0..=90.0, 1.0, |v| format!("{v:.0}°")) {
            self.touch(true);
        }

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            // (as tall without the button, so nothing moves under the pointer)
            ui.set_min_height(34.0);
            ui.label(RichText::new("Time of day").font(strong(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.time() == 0 && button(ui, Some(&self.art.sun), "Find a good spot", false, None).clicked() {
                    self.find_sun();
                }
            });
        });
        let mut time = self.time();
        if style::choose(ui, &mut time, &TIMES.map(|t| t.0)) {
            self.brighter = 0.0;
            if time == 0 {
                self.find_sun();
            } else {
                (self.sun[1], self.lamps) = (TIMES[time].1, true);
                self.touch(false);
            }
        }
        if style::sky(ui, &mut self.sun) {
            self.touch(true);
        }
        if slider(ui, "Brightness", &mut self.brighter, -3.0..=3.0, 0.1, signed) {
            self.touch(true);
        }
        if slider(ui, "Haze", &mut self.haze, 0.0..=100.0, 1.0, |v| format!("{v:.0}%")) {
            self.touch(true);
        }
        if self.roofless && style::row(ui, &self.art.ceiling, "Ceiling", |ui| style::switch(ui, &mut self.ceiling, "Ceiling").on_hover_text("This room was drawn without one. From above, you always see in.")).changed() {
            self.touch(false);
        }

        ui.add_space(4.0);
        let film = self.reel.on;
        if film {
            let mut kind = usize::from(self.reel.gif);
            style::choose(ui, &mut kind, &["MP4 video", "GIF"]);
            self.reel.gif = kind == 1;
            if !self.reel.gif {
                // (Cisco asks for the switch, and for these words beside it: see codec.rs)
                let says = "It writes the MP4. It's fetched from Cisco the first time you save one, and turning this off takes it away. Its licence is in NOTICES.txt, which came with RenderCraft.";
                let r = ui.allocate_ui_with_layout(egui::vec2(WIDE, 34.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.label("Cisco's encoder");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| style::switch(ui, &mut self.encoder, "Cisco's encoder")).inner
                }).inner.on_hover_text(says);
                if r.changed() {
                    if let Err(e) = codec::allow(self.encoder) {
                        (self.encoder, self.note) = (codec::allowed(), Some(Note::Trouble(format!("{e:#}"))));
                    }
                }
                ui.label(RichText::new(codec::CREDIT).size(12.0).color(colours(ui).muted));
            }
        }
        let size = if film { &mut self.reel.size } else { &mut self.size };
        if film && self.reel.gif {
            style::row(ui, &self.art.size, "Video size", |ui| hint(ui, "640 × 360"));
        } else {
            style::row(ui, &self.art.size, if film { "Video size" } else { "Picture size" }, |ui| egui::ComboBox::from_id_salt("size").width(124.0).selected_text(SIZES[*size].0).show_index(ui, size, SIZES.len(), |i| SIZES[i].0));
        }
        let (quality, all) = if film { (&mut self.reel.quality, FILM_QUALITIES) } else { (&mut self.quality, QUALITIES) };
        ui.scope(|ui| style::choose(ui, quality, &all.map(|q| q.0))).response.on_hover_text(all[*quality].2);
        ui.add_space(12.0);
    }

    /// Every light there is: those of the model, then those added.
    fn all_lights(&self) -> Vec<Pick> {
        let found = self.seen().into_iter().flat_map(|s| &s.fixtures).map(|f| Pick::Found(f.key));
        found.chain((0..self.dials.own.len()).map(Pick::Own)).collect()
    }

    /// The list of lights, and under it how the one that's picked is set.
    fn lights_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        ui.add_space(6.0);
        let all = self.all_lights();
        if style::row(ui, &self.art.lamp, "All lights", |ui| style::switch(ui, &mut self.lamps, "All lights")).changed() {
            self.touch(false);
        }
        let add = ui.add_enabled_ui(self.dials.own.len() < MOST_OWN, |ui| button(ui, None, "Add a light", false, Some(WIDE))).inner;
        egui::Popup::menu(&add).width(WIDE).show(|ui| {
            for (name, what, click) in KINDS {
                if style::choice(ui, name, what).clicked() {
                    (self.click, self.pick, self.lamps) = (click, None, true);
                    ui.close();
                }
            }
        });
        if all.len() > 8 {
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("Search lights").desired_width(WIDE - 12.0).margin(egui::Margin::symmetric(8, 7)));
        } else {
            self.find.clear();
        }
        ui.add_space(2.0);
        let find = self.find.to_lowercase();
        let rows: Vec<(Pick, String)> = all.iter().filter_map(|p| Some((*p, self.about(*p)?.0))).filter(|(_, n)| n.to_lowercase().contains(&find)).collect();
        if rows.is_empty() {
            hint(ui, if all.is_empty() { "There are no lamps in this model. Add a light to start." } else { "No light is called that." });
        }
        self.pointed = None;
        let before = self.pick;
        // (with one picked, room is left for its settings)
        let most = if self.pick.is_some() { 172.0 } else { f32::INFINITY };
        egui::ScrollArea::vertical().id_salt("lights").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (p, name) in rows {
                if self.naming.as_ref().is_some_and(|n| n.0 == p) {
                    self.name_box(ui);
                    continue;
                }
                let Some(mut d) = self.dial(p) else { continue };
                let shines = self.lamps && d.on;
                let mut on = shines;
                let (r, turned) = style::light(ui, &name, gel(&d), &mut on, self.pick == Some(p), self.under == Some(p));
                if r.hovered() {
                    self.pointed = Some(p);
                }
                if turned {
                    if !self.lamps {
                        // only this one, out of the dark
                        for other in &all {
                            if let Some(o) = self.dial(*other).filter(|_| *other != p) {
                                self.set_dial(*other, Dial { on: false, ..o });
                            }
                        }
                        self.lamps = true;
                    }
                    d.on = on;
                    self.set_dial(p, d);
                    self.touch(false);
                } else if r.double_clicked() {
                    (self.pick, self.naming) = (Some(p), Some((p, name)));
                } else if r.clicked() {
                    self.pick = if self.pick == Some(p) { None } else { Some(p) };
                    self.click = Click::Look;
                }
                // (picked in the picture: show where it is in the list)
                if self.pick == Some(p) && self.reveal {
                    r.scroll_to_me(Some(Align::Center));
                    self.reveal = false;
                }
            }
        });
        if self.pick.is_none() && !all.is_empty() {
            ui.add_space(6.0);
            hint(ui, "Click a light to set it, double-click to rename it.");
            if !self.reel.on && self.setup() != self.came && button(ui, None, "Put everything back", false, Some(WIDE)).on_hover_text("The lights, the time of day and the haze, as they were when you first opened this model").clicked() {
                self.put(self.came.clone());
                self.touch(false);
            }
        }
        if before.is_some() && self.pick.is_some() {
            ui.add_space(6.0);
            ui.separator();
            self.settings(ui);
        }
    }

    /// At the foot of the controls: saving, and how it went.
    fn finish(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        match &self.note {
            Some(Note::Saved(to)) => {
                ui.horizontal(|ui| {
                    ui.add(egui::Image::new((self.art.done.id(), egui::Vec2::splat(18.0))).tint(c.good));
                    ui.add(egui::Label::new(RichText::new(format!("Saved {}", to.file_name().unwrap_or_default().to_string_lossy())).color(c.good)).truncate());
                });
                if button(ui, None, "Show it in its folder", false, Some(WIDE)).clicked() {
                    show_file(to);
                }
            }
            Some(Note::Trouble(what)) if self.name.is_some() => {
                trouble(ui, &self.art, what);
            }
            _ => {}
        }
        if let Some((n, of, since)) = self.progress {
            ui.horizontal(|ui| {
                ui.add(egui::Image::new((self.art.raccoon.id(), egui::Vec2::splat(64.0))));
                ui.vertical(|ui| {
                    ui.add_space(12.0);
                    ui.label(RichText::new(if self.stopping { "Stopping…".into() } else { time_left(n, of, since.elapsed().as_secs_f32()) }).font(strong(15.0)));
                    let (bar, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
                    ui.painter().rect_filled(bar, 3.0, c.border);
                    let part = ui.ctx().animate_value_with_time(egui::Id::unique("saved so far"), n as f32 / of.max(1) as f32, 0.3);
                    ui.painter().rect_filled(bar.with_max_x(egui::lerp(bar.x_range(), part)), 3.0, style::SUN);
                });
            });
            if ui.add_enabled_ui(!self.stopping, |ui| button(ui, None, "Stop", false, Some(WIDE))).inner.clicked() {
                self.stopping = true;
                let _ = self.ask.send(Ask::Stop);
            }
        } else if ui.add_enabled_ui(!self.waiting && (!self.reel.on || self.reel.gif || self.encoder), |ui| button(ui, Some(&self.art.save), if self.reel.on { "Save video" } else { "Save picture" }, true, Some(WIDE))).inner.clicked() {
            if self.reel.on { self.save_film() } else { self.save() }
        }
    }

    /// Before there's a model.
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let space = ui.available_rect_before_wrap();
        let dropping = ui.input(|i| !i.raw.hovered_files.is_empty());
        if dropping {
            ui.painter().rect_stroke(space.shrink(16.0), 8.0, Stroke::new(3.0, c.brand), egui::StrokeKind::Inside);
        }
        // he stands on the bottom edge
        let tall = (space.height() * 0.52).min(380.0);
        if space.width() > 700.0 {
            let him = egui::Rect::from_min_size(egui::pos2(space.right() - tall - space.width() * 0.06, space.bottom() - tall), egui::Vec2::splat(tall));
            // in a beam of light, slanting as it does in the logo
            let (from, wide, down) = (him.center().x - space.height() * 0.62, tall * 1.15, space.height());
            let beam = [[from - wide * 0.5, 0.0], [from + wide * 0.5, 0.0], [from + wide * 0.5 + down, down], [from - wide * 0.5 + down, down]].map(|[x, y]| egui::pos2(x, space.top() + y));
            ui.painter().with_clip_rect(space).add(egui::Shape::convex_polygon(beam.to_vec(), if ui.visuals().dark_mode { Color32::from_rgb(33, 62, 116) } else { c.surface }, Stroke::NONE));
            ui.painter().image(self.art.raccoon.id(), him, style::WHOLE, Color32::WHITE);
        }
        let left = space.left() + (space.width() * 0.08).clamp(24.0, 110.0);
        let body = egui::Rect::from_min_max(egui::pos2(left, space.top() + (space.height() * 0.5 - 190.0).max(24.0)), egui::pos2((left + 560.0).min(space.right() - 24.0), space.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            let title = if self.opening { "Opening your model…" } else if dropping { "Drop it here." } else { "Your model,\nin good light." };
            ui.label(RichText::new(title).font(strong(60.0)).color(c.text).line_height(Some(60.0)).extra_letter_spacing(-2.4));
            ui.add_space(12.0);
            if self.opening {
                ui.label(RichText::new("A big one can take a minute.").size(18.0).color(c.muted));
                return;
            }
            ui.label(RichText::new("Open a model from SketchCraft or SketchUp, and see it the way it would really look.").size(18.0).color(c.muted));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if button(ui, Some(&self.art.open), "Open a model", true, None).clicked() {
                    self.pick();
                }
                ui.add_space(4.0);
                if ui.scope_builder(egui::UiBuilder::new(), |ui| tall_button(ui, "Try the example room")).inner.clicked() {
                    self.example();
                }
            });
            ui.add_space(8.0);
            hint(ui, "Or drop a file here: .sketchcraft, .skp, .fbx or .obj");
            if let Some(Note::Trouble(what)) = &self.note {
                ui.add_space(10.0);
                trouble(ui, &self.art, what);
            }
        });
    }

    fn seen(&self) -> Option<&Scene> {
        self.model.as_ref().map(|m| m.seen(&self.camera, self.ceiling))
    }

    /// The light at a point of the picture: one added by hand, or else what's there if it is part of a lamp.
    fn light_at(&self, lens: &Lens, p: egui::Pos2) -> Option<Pick> {
        let d = lens.ray(p);
        let wall = self.seen().and_then(|s| s.bvh.hit(lens.eye, d)).map_or(f32::MAX, |h| h.0);
        let sheet = self.dials.own.iter().enumerate().filter_map(|(i, o)| Some((i, on_panel(o, lens.eye, d)?))).filter(|s| s.1 < wall + 0.05);
        if let Some((i, _)) = sheet.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(Pick::Own(i));
        }
        let own = self.dials.own.iter().enumerate().filter(|(_, o)| o.shade.is_none() && o.panel.is_none()).filter_map(|(i, o)| Some((i, lens.shows(o.at)?.distance(p)))).filter(|o| o.1 < 14.0);
        if let Some((i, _)) = own.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(Pick::Own(i));
        }
        let s = self.seen()?;
        // in something: that is what's clicked
        let (eye, to) = (self.camera.eye, lens.ray(p));
        if let Some((t, _)) = s.bvh.hit(eye, to) {
            let (on, a_bit) = (eye + to * t, Vec3::splat(2e-3));
            let within = |o: &Own| o.shade.as_ref().is_some_and(|w| on.cmpge(w.lo - a_bit).all() && on.cmple(w.hi + a_bit).all());
            if let Some(i) = self.dials.own.iter().position(within) {
                return Some(Pick::Own(i));
            }
        }
        // (a pole is thin: near it will do)
        [[0.0, 0.0], [5.0, 0.0], [-5.0, 0.0], [0.0, 5.0], [0.0, -5.0]].into_iter().find_map(|[x, y]| Some(Pick::Found(fixture_at(s, self.camera.eye, lens.ray(p + egui::vec2(x, y)))?.key)))
    }

    /// What a light is called, and the corners of where it is.
    fn about(&self, p: Pick) -> Option<(String, [Vec3; 2])> {
        match p {
            Pick::Found(key) => self.seen()?.fixtures.iter().find(|f| f.key == key).map(|f| (self.names.get(&key).unwrap_or(&f.name).clone(), [f.lo, f.hi])),
            Pick::Own(i) => self.dials.own.get(i).map(|o| {
                let mut place = o.shade.as_ref().map_or([o.at; 2], |w| [w.lo, w.hi]);
                if let Some(c) = o.corners() {
                    place = [c.into_iter().fold(Vec3::INFINITY, Vec3::min), c.into_iter().fold(Vec3::NEG_INFINITY, Vec3::max)];
                }
                if !o.name.is_empty() {
                    return (o.name.clone(), place);
                }
                let name = |o: &Own| if o.panel.is_some() { "Panel" } else if o.shade.is_some() { "Lamp" } else if o.dial.beam.is_some() { "Spotlight" } else { "Bulb" };
                let before = self.dials.own[..i].iter().filter(|b| name(b) == name(o)).count();
                (if before == 0 { name(o).into() } else { format!("{} {}", name(o), before + 1) }, place)
            }),
        }
    }

    /// Is it a bulb in a shade?
    fn shaded(&self, p: Pick) -> bool {
        match p {
            Pick::Own(i) => self.dials.own.get(i).is_some_and(|o| o.shade.is_some()),
            Pick::Found(key) => self.seen().is_some_and(|s| s.lamps.iter().zip(&s.lamp_of).any(|(l, of)| matches!(l, Lamp::Ball { .. }) && s.fixtures.get(*of as usize).is_some_and(|f| f.key == key))),
        }
    }

    fn lights(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) {
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let over = r.hover_pos().filter(|_| !r.dragged());
        if self.naming.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.click == Click::Look { self.pick = None } else { self.click = Click::Look }
        }
        // the ones added by hand can't be seen otherwise
        for (i, Own { at, dial: d, .. }) in self.dials.own.iter().enumerate().filter(|(_, o)| o.shade.is_none() && o.panel.is_none()) {
            if let Some(p) = lens.shows(*at) {
                let c = if d.on && self.lamps { gel(d) } else { Color32::GRAY };
                ui.painter().circle(p, if self.pick == Some(Pick::Own(i)) { 8.0 } else { 6.0 }, c, Stroke::new(2.0, Color32::WHITE));
            }
        }
        // a panel that's off isn't in the picture
        for c in self.dials.own.iter().filter(|o| !(o.dial.on && self.lamps)).filter_map(Own::corners) {
            outline(ui, &lens, &c, Stroke::new(1.0, Color32::GRAY));
        }
        let under = over.filter(|_| self.click == Click::Look).and_then(|p| self.light_at(&lens, p));
        self.under = under;
        for (p, strong_) in [(self.pick, true), (under.or(self.pointed).filter(|u| Some(*u) != self.pick), false)] {
            let Some((name, [lo, hi])) = p.and_then(|p| self.about(p)) else { continue };
            let line = Stroke::new(if strong_ { 2.5 } else { 1.5 }, style::SUN);
            let own = p.and_then(|p| if let Pick::Own(i) = p { self.dials.own.get(i) } else { None }).filter(|o| o.shade.is_none());
            let Some(mut b) = lens.covers(lo, hi) else { continue };
            b = b.expand(8.0);
            if let Some(c) = own.and_then(Own::corners) {
                outline(ui, &lens, &c, line);
            } else {
                if let Some(o) = own {
                    b = bulb_box(&lens, o).unwrap_or(b);
                }
                ui.painter().rect_stroke(b, if own.is_some() { 0.0 } else { 6.0 }, line, egui::StrokeKind::Middle);
            }
            if let Some(o) = own.filter(|_| strong_) {
                for h in handles(&lens, o) {
                    ui.painter().rect(egui::Rect::from_center_size(h, egui::Vec2::splat(9.0)), 1.0, Color32::WHITE, Stroke::new(1.5, style::NIGHT), egui::StrokeKind::Middle);
                }
            }
            if !strong_ {
                let words = ui.painter().layout_no_wrap(name, strong(13.0), Color32::WHITE);
                let at = egui::Rect::from_center_size(egui::pos2(b.center().x, b.top() - 18.0), words.size() + egui::vec2(16.0, 8.0));
                ui.painter().rect_filled(at, 4.0, style::NIGHT);
                ui.painter().galley(at.min + egui::vec2(8.0, 4.0), words, Color32::WHITE);
            }
        }
        if self.grab.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if self.click != Click::Look {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if under.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) else { return };
        if self.click == Click::Look {
            self.pick = self.light_at(&lens, p);
            self.show_picked();
            return;
        }
        let (eye, to) = (self.camera.eye, lens.ray(p));
        if self.click == Click::Lamp {
            // a lamp that has one is only switched on
            if let Some(there) = self.light_at(&lens, p) {
                (self.pick, self.click) = (Some(there), Click::Look);
                if let Some(d) = self.dial(there) {
                    self.turn_dial(Dial { on: true, ..d });
                }
                self.show_picked();
                self.touch(false);
                return;
            }
            let found = self.seen().and_then(|s| {
                let (t, _) = s.bvh.hit(eye, to)?;
                shade(s, [eye + to * (t - 0.02).max(0.0), to])
            });
            if let Some((_, within)) = found {
                self.dials.own.push(Own { shade: Some(within.clone()), ..Own::new((within.lo + within.hi) * 0.5, Dial::default()) });
                (self.pick, self.click) = (Some(Pick::Own(self.dials.own.len() - 1)), Click::Look);
                self.show_picked();
                self.touch(false);
                return;
            }
        }
        if self.click == Click::Panel {
            // not dragged: one of an ordinary size
            if let Some((on, faces)) = self.seen().and_then(|s| surface(s, eye, to)) {
                let [u, v] = along(faces);
                self.add_own(Own { panel: Some([u * 0.4, v * 0.3]), ..Own::new(on + faces * OFF_WALL, Dial::default()) });
            }
            return;
        }
        let Some((on, from)) = self.seen().and_then(|s| {
            let on = match s.bvh.hit(eye, to) {
                Some((t, _)) if self.click == Click::Aim => eye + to * t,
                hit => beside(s, eye + to * hit?.0),
            };
            Some((on, hang(s, on, to)))
        }) else { return };
        if self.click == Click::Aim {
            if let Some(d) = self.pick.and_then(|p| self.dial(p)) {
                self.turn_dial(Dial { aim: Some(on), ..d });
            }
        } else {
            let spot = self.click == Click::Add;
            let dial = if spot { Dial { beam: Some(35.0), aim: Some(on), stops: 1.0, ..Default::default() } } else { Dial::default() };
            self.dials.own.push(Own::new(from, dial));
            self.pick = Some(Pick::Own(self.dials.own.len() - 1));
            self.show_picked();
            if spot && self.haze == 0.0 {
                self.haze = 35.0;
            }
        }
        self.click = Click::Look;
        self.touch(false);
    }

    fn add_own(&mut self, o: Own) {
        self.dials.own.push(o);
        (self.pick, self.click) = (Some(Pick::Own(self.dials.own.len() - 1)), Click::Look);
        self.show_picked();
        self.touch(false);
    }

    /// Dragging a light, or the corners of its box; true while that goes on, when the view stays still.
    fn pull(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) -> bool {
        let lens = Lens::of(&self.camera, space, self.taller(space));
        if r.drag_started_by(egui::PointerButton::Primary) {
            self.grab = ui.input(|i| i.pointer.press_origin()).and_then(|p| self.take(&lens, p));
        }
        let Some(grab) = self.grab else { return false };
        let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged_by(egui::PointerButton::Primary)) else {
            self.grab = None;
            self.touch(false);
            return false;
        };
        let d = lens.ray(p);
        match grab {
            Grab::New(from, faces) => {
                let Some(to) = on_plane(lens.eye, d, from, faces) else { return true };
                let made = between(from, to, along(faces));
                if self.pick.is_none() {
                    self.dials.own.push(Own { panel: Some(made.1), ..Own::new(made.0, Dial::default()) });
                    (self.pick, self.click) = (Some(Pick::Own(self.dials.own.len() - 1)), Click::Look);
                    self.show_picked();
                } else if let (Some(Pick::Own(i)), o) = (self.pick, made) {
                    if let Some(own) = self.dials.own.get_mut(i) {
                        (own.at, own.panel) = (o.0, Some(o.1));
                    }
                }
            }
            Grab::Corner(i, stays) => {
                let Some(o) = self.dials.own.get_mut(i) else { return true };
                if let Some([u, v]) = o.panel {
                    if let Some(to) = on_plane(lens.eye, d, stays, u.cross(v).normalize_or(Vec3::Z)) {
                        let (at, sides) = between(stays, to, [u.normalize_or(Vec3::X), v.normalize_or(Vec3::Z)]);
                        (o.at, o.panel) = (at, Some(sides));
                    }
                }
            }
            Grab::Size(i, was, far) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    if let Some(m) = lens.shows(o.at) {
                        o.radius = (was * m.distance(p) / far.max(1.0)).clamp(0.01, 0.5);
                    }
                }
            }
            Grab::Move(i, held) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    // a panel stays on its wall, anything else as far away as it is
                    let faces = o.panel.map_or(lens.fwd, |[u, v]| u.cross(v).normalize_or(lens.fwd));
                    if let Some(to) = on_plane(lens.eye, d, o.at, faces).filter(|to| to.distance(lens.eye) < 200.0) {
                        o.at = to + held;
                    }
                }
            }
        }
        self.touch(true);
        true
    }

    /// What there is to drag at a point of the picture.
    fn take(&mut self, lens: &Lens, p: egui::Pos2) -> Option<Grab> {
        let d = lens.ray(p);
        if self.click == Click::Panel {
            let (on, faces) = surface(self.seen()?, lens.eye, d)?;
            self.pick = None;
            return Some(Grab::New(on + faces * OFF_WALL, faces));
        }
        let Some(Pick::Own(i)) = self.pick.filter(|_| self.click == Click::Look) else { return None };
        let o = self.dials.own.get(i).filter(|o| o.shade.is_none())?;
        if let Some(h) = handles(lens, o).into_iter().position(|h| h.distance(p) < 11.0) {
            return Some(match o.corners() {
                Some(c) => Grab::Corner(i, c[(h + 2) % 4]),
                None => Grab::Size(i, o.radius, lens.shows(o.at)?.distance(p)),
            });
        }
        let faces = o.panel.map_or(lens.fwd, |[u, v]| u.cross(v).normalize_or(lens.fwd));
        let over = if o.panel.is_some() { on_panel(o, lens.eye, d).is_some() } else { bulb_box(lens, o)?.expand(4.0).contains(p) };
        over.then(|| on_plane(lens.eye, d, o.at, faces).map(|on| Grab::Move(i, o.at - on))).flatten()
    }

    fn dial(&self, p: Pick) -> Option<Dial> {
        match p {
            Pick::Found(key) => Some(self.dials.set.get(&key).copied().unwrap_or_default()),
            Pick::Own(i) => self.dials.own.get(i).map(|o| o.dial),
        }
    }

    /// After picking one in the picture: its settings are on the page of lights.
    fn show_picked(&mut self) {
        if self.pick.is_some() {
            (self.tab, self.reveal) = (1, true);
            self.find.clear();
        }
    }

    /// Sets the light that's picked.
    fn turn_dial(&mut self, to: Dial) {
        if let Some(p) = self.pick {
            self.set_dial(p, to);
        }
    }

    /// Gives a light the name that was typed; nothing typed gives it its own back.
    fn rename(&mut self) {
        let Some((p, name)) = self.naming.take() else { return };
        let name = name.trim().to_string();
        match p {
            Pick::Own(i) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    o.name = name.clone();
                    let id = o.id;
                    let others = self.reel.film.light.iter_mut().map(|l| &mut l.1).chain(self.reel.still.as_mut().map(|s| &mut s.1));
                    others.flat_map(|s| &mut s.dials.own).filter(|o| id != 0 && o.id == id).for_each(|o| o.name = name.clone());
                }
            }
            Pick::Found(key) => {
                let same = self.seen().is_some_and(|s| s.fixtures.iter().any(|f| f.key == key && f.name == name));
                if name.is_empty() || same {
                    self.names.remove(&key);
                } else {
                    self.names.insert(key, name);
                }
            }
        }
        self.keep_setup();
    }

    /// Where a name is typed, in place of the name.
    fn name_box(&mut self, ui: &mut egui::Ui) {
        let Some((_, name)) = &mut self.naming else { return };
        let id = egui::Id::unique("a light's name");
        let first = ui.ctx().memory(|m| !m.has_focus(id)) && !ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        let out = egui::TextEdit::singleline(name).id(id).char_limit(60).desired_width(WIDE - 12.0).margin(egui::Margin::symmetric(8, 7)).show(ui);
        if first {
            // all of it, to type over
            out.response.response.request_focus();
            let mut state = out.state;
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
            state.store(ui.ctx(), id);
            ui.ctx().data_mut(|d| d.insert_temp(id, true));
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.naming = None;
        } else if out.response.response.lost_focus() {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.rename();
        }
    }

    fn set_dial(&mut self, of: Pick, to: Dial) {
        match Some(of) {
            // (as it came is as if it was never touched)
            Some(Pick::Found(key)) if to == Dial::default() => drop(self.dials.set.remove(&key)),
            Some(Pick::Found(key)) => drop(self.dials.set.insert(key, to)),
            Some(Pick::Own(i)) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    o.dial = to;
                }
            }
            None => {}
        }
    }

    /// How the light that's picked is set.
    fn settings(&mut self, ui: &mut egui::Ui) {
        let Some((pick, (name, _), mut d)) = self.pick.and_then(|p| Some((p, self.about(p)?, self.dial(p)?))) else {
            self.pick = None;
            return;
        };
        let was = d;
        let (mut moving, mut sized) = (false, false);
        ui.add(egui::Label::new(RichText::new(name).font(strong(15.0))).truncate());
        ui.add_enabled_ui(d.on && self.lamps, |ui| {
            if slider(ui, "Brightness", &mut d.stops, -4.0..=4.0, 0.1, signed) {
                moving = true;
            }
            // (cooler to the right, as people say it)
            if slider(ui, "Warm, cool", &mut d.kelvin, 1800.0..=6500.0, 100.0, |v| format!("{v:.0} K")) {
                (moving, d.colour) = (true, None);
            }
            let gel = d.colour.and_then(|c| style::GELS.iter().position(|g| linear(g.1) == c)).unwrap_or(0);
            if let Some(i) = style::gels(ui, gel) {
                d.colour = (i > 0).then(|| linear(style::GELS[i].1));
            }
            if let Pick::Own(i) = pick {
                let o = &mut self.dials.own[i];
                if let Some([u, v]) = &mut o.panel {
                    for (name, side) in [("Width", u), ("Height", v)] {
                        let mut long = side.length() * 2.0;
                        if slider(ui, name, &mut long, 0.1..=5.0, 0.05, |v| format!("{v:.2} m")) {
                            *side = side.normalize_or(Vec3::X) * long * 0.5;
                            sized = true;
                        }
                    }
                    return;
                }
                if o.shade.is_none() {
                    let mut wide = o.radius * 200.0;
                    if slider(ui, "Size", &mut wide, 2.0..=100.0, 1.0, |v| format!("{v:.0} cm")) {
                        (o.radius, sized) = (wide / 200.0, true);
                    }
                }
            }
            ui.add_space(4.0);
            let mut spot = usize::from(d.beam.is_some());
            if style::choose(ui, &mut spot, &[if self.shaded(pick) { "Fill the shade" } else { "All round" }, "Spotlight"]) {
                d.beam = (spot == 1).then_some(40.0);
            }
            if let Some(b) = &mut d.beam {
                if slider(ui, "Beam", b, 8.0..=120.0, 1.0, |v| format!("{v:.0}°")) {
                    moving = true;
                }
                let aiming = self.click == Click::Aim;
                if button(ui, None, if aiming { "Now click what to light up" } else { "Aim it" }, false, Some(WIDE)).clicked() {
                    self.click = if aiming { Click::Look } else { Click::Aim };
                }
            }
        });
        if sized {
            self.touch(true);
        }
        if d != was {
            self.turn_dial(d);
            self.touch(moving);
        }
        ui.add_space(2.0);
        match pick {
            Pick::Found(_) if button(ui, None, "Set all lamps like this", false, Some(WIDE)).clicked() => {
                // (but each still points its own way)
                let keys: Vec<u64> = self.seen().map(|s| s.fixtures.iter().filter(|f| !is_flame(&f.name)).map(|f| f.key).collect()).unwrap_or_default();
                for p in keys.into_iter().map(Pick::Found).filter(|p| *p != pick) {
                    let aim = self.dial(p).and_then(|d| d.aim);
                    self.set_dial(p, Dial { aim, ..d });
                }
                self.touch(false);
            }
            Pick::Own(i) if button(ui, None, "Remove", false, Some(WIDE)).clicked() => {
                let gone = self.dials.own.remove(i).id;
                if gone != 0 {
                    self.reel.film.forget(gone);
                    if let Some((_, s)) = &mut self.reel.still {
                        s.dials.own.retain(|o| o.id != gone);
                    }
                }
                (self.pick, self.click) = (None, Click::Look);
                self.touch(false);
            }
            _ => {}
        }
        ui.add_space(12.0);
    }

    /// The camera as the picture on the screen is drawn: it shows a little more than will be saved.
    fn screen_camera(&self, space: egui::Rect) -> Camera {
        let mut camera = self.camera.clone();
        camera.fov = (((camera.fov.to_radians() * 0.5).tan() * self.taller(space)).atan() * 2.0).to_degrees();
        camera
    }

    /// Is the sketch what's shown now? When it's wanted, and while there's no real picture of what one looks at.
    fn sketched(&self, space: egui::Rect) -> bool {
        if !self.pen.works() || self.seen().is_none() {
            return false;
        }
        if self.saving() {
            return self.picture.is_none();
        }
        self.sketch || self.reel.playing.is_some() || self.picture.is_none() || self.shown.as_ref() != Some(&self.screen_camera(space))
    }

    fn draw_sketch(&self, ui: &egui::Ui, space: egui::Rect) {
        let Some(s) = self.seen() else { return };
        let lens = Lens::of(&self.camera, space, self.taller(space));
        // how light it is outside, near enough
        let up = ((self.sun[1] + 12.0) / 22.0).clamp(0.0, 1.0);
        let day = Vec3::new(0.2, 0.25, 0.4).lerp(Vec3::ONE, up * up * (3.0 - 2.0 * up)) * (self.brighter * 0.5).exp2();
        let dial = |key: u64| self.dials.set.get(&key).copied().unwrap_or_default();
        let shines = |d: &Dial| self.lamps && d.on;
        let lit = s.fixtures.iter().map(|f| {
            let d = dial(f.key);
            let c = trace_colour(&d);
            [c.x, c.y, c.z, f32::from(shines(&d))]
        });
        let found = s.fixtures.iter().filter(|f| !is_flame(&f.name)).map(|f| ((f.lo + f.hi) * 0.5, dial(f.key)));
        let own = self.dials.own.iter().map(|o| (o.at, o.dial));
        let lamps = own.chain(found).filter(|l| shines(&l.1)).map(|(at, d)| lamp_toward(at, &d)).take(sketch::LAMPS).collect();
        let look = Look { eye: lens.eye, fwd: lens.fwd, right: lens.right, up: lens.up, day, lamps, lit: lit.take(sketch::LIT).collect() };
        let (pen, mesh, thick) = (self.pen.clone(), s.sketch.clone(), ui.ctx().pixels_per_point() * 1.3);
        let draw = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            use eframe::glow::HasContext;
            let v = info.viewport_in_pixels();
            let gl = painter.gl();
            // SAFETY: only asks what's being drawn into, on the window's own thread.
            let into = unsafe { gl.get_parameter_framebuffer(eframe::glow::DRAW_FRAMEBUFFER_BINDING) };
            pen.draw(gl, into, [v.left_px, v.from_bottom_px, v.width_px, v.height_px], &mesh, &look, thick);
        });
        ui.painter().add(egui::PaintCallback { rect: space, callback: Arc::new(draw) });
        // the panels that shine aren't in the model
        for o in self.dials.own.iter().filter(|o| shines(&o.dial)) {
            let corners = o.corners().and_then(|c| c.iter().map(|c| lens.shows(*c)).collect::<Option<Vec<_>>>());
            if let Some(p) = corners {
                ui.painter().add(egui::Shape::convex_polygon(p, gel(&o.dial).gamma_multiply(0.85), Stroke::new(1.5, style::NIGHT)));
            }
        }
    }

    /// Over the picture: what one looks at.
    fn look_switch(&mut self, ui: &mut egui::Ui, space: egui::Rect) {
        if !self.pen.works() || self.saving() {
            return;
        }
        let at = egui::Rect::from_min_size(space.min + egui::vec2(14.0, 14.0), egui::vec2(170.0, 34.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
            let mut which = usize::from(self.sketch);
            if style::choose_in(ui, &mut which, &["Realistic", "Sketch"], 170.0) {
                self.sketch = which == 1;
                if self.sketch {
                    let _ = self.ask.send(Ask::Stop);
                    self.asked = None;
                }
                self.touch(false);
            }
        });
    }

    /// How many times taller than what will be saved the picture on the screen is.
    fn taller(&self, space: egui::Rect) -> f32 {
        let [w, h] = self.out();
        framed(space.size(), w as f32 / h as f32).1
    }

    fn look_around(&mut self, ui: &egui::Ui, r: &egui::Response, frame: egui::Rect) {
        let drag = r.drag_delta() / frame.height().max(1.0);
        let drag = [drag.x, drag.y];
        let scroll = if r.hovered() { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
        if drag != [0.0; 2] && r.dragged_by(egui::PointerButton::Primary) {
            turn(&mut self.camera, drag);
        } else if drag != [0.0; 2] && r.dragged_by(egui::PointerButton::Secondary) {
            step(&mut self.camera, drag);
        } else if scroll != 0.0 {
            walk(&mut self.camera, scroll * 0.002);
        } else {
            return;
        }
        (self.view, self.knows) = (None, true);
        self.touch(true);
    }

    fn stage(&mut self, ui: &mut egui::Ui) {
        let space = ui.available_rect_before_wrap();
        let r = ui.allocate_rect(space, Sense::click_and_drag());
        let sketched = self.pen.works() && self.seen().is_some();
        // the picture, if it's of what one looks at now; until then, the sketch
        let real = !self.sketched(space);
        let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("the real picture"), real, if real { 0.3 } else { 0.0 });
        if sketched && shown < 1.0 {
            self.draw_sketch(ui, space);
        }
        let t = self.picture.clone();
        if t.is_none() && !sketched {
            ui.painter().text(space.center(), egui::Align2::CENTER_CENTER, "Letting the light in…", strong(20.0), Color32::from_rgb(185, 196, 208));
            return;
        }
        let size = t.as_ref().map_or(space.size(), TextureHandle::resolution_vec2);
        let fit = size * (space.width() / size.x).min(space.height() / size.y);
        if let Some(t) = t.filter(|_| real) {
            ui.painter().image(t.id(), egui::Rect::from_center_size(space.center(), fit), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(if sketched { shown } else { 1.0 }));
        }
        // what will be saved, when there's more than that to see
        let [w, h] = self.out();
        let frame = framed(space.size(), w as f32 / h as f32).0;
        let frame = egui::Rect::from_center_size(space.center(), frame);
        if !self.saving() && (fit - frame.size()).abs().max_elem() > 2.0 {
            let dim = Color32::from_black_alpha(110);
            let (a, b) = (frame.min, frame.max);
            for r in [egui::Rect::from_min_max(space.min, egui::pos2(space.max.x, a.y)), egui::Rect::from_min_max(egui::pos2(space.min.x, b.y), space.max), egui::Rect::from_min_max(egui::pos2(space.min.x, a.y), egui::pos2(a.x, b.y)), egui::Rect::from_min_max(egui::pos2(b.x, a.y), egui::pos2(space.max.x, b.y))] {
                ui.painter().rect_filled(r, 0.0, dim);
            }
        }
        if !self.saving() && self.reel.playing.is_none() {
            if !self.pull(ui, &r, space) {
                self.look_around(ui, &r, frame);
            }
            self.lights(ui, &r, space);
            let say = match self.click {
                Click::Look if self.seen().is_some_and(|s| !s.fixtures.is_empty()) => "Drag to look around, scroll to walk, click a lamp to change it",
                Click::Look => "Drag to look around, scroll to walk, right-drag to step sideways",
                Click::Lamp => "Click the lampshade to light up",
                Click::Bulb => "Click what the bulb should hang over",
                Click::Aim => "Click what it should shine on",
                Click::Panel => "Drag out a rectangle on a wall, a ceiling or the floor",
                Click::Add => "Click what the new spotlight should shine on",
            };
            let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("how to look round"), !self.knows || self.click != Click::Look, 0.4);
            if shown > 0.0 {
                let words = ui.painter().layout_no_wrap(say.into(), egui::FontId::proportional(14.0), Color32::WHITE.gamma_multiply(shown));
                let at = egui::Rect::from_center_size(egui::pos2(space.center().x, space.bottom() - 34.0), words.size() + egui::vec2(28.0, 16.0));
                ui.painter().rect_filled(at, 4.0, style::NIGHT.gamma_multiply(0.92 * shown));
                ui.painter().galley(at.min + egui::vec2(14.0, 8.0), words, Color32::WHITE);
            }
        }
    }

    /// Asks for a new picture when something changed: quick ones while it changes, then one that is left to get better.
    fn keep_drawing(&mut self, ctx: &egui::Context, space: egui::Rect) {
        if self.name.is_none() || self.waiting || self.saving() {
            return;
        }
        // (as sharp as the screen, up to what keeps up)
        let [w, h] = self.out();
        let scale = ctx.pixels_per_point().min(1280.0 / framed(space.size(), w as f32 / h as f32).0.x.max(1.0));
        let full = [space.width(), space.height()].map(|s| ((s * scale) as u32).max(64));
        let camera = self.screen_camera(space);
        if (full != self.asked_for || !self.sketch && self.asked.as_ref() != Some(&camera)) && self.changed.is_none() {
            self.touch(false);
        }
        let Some(since) = self.changed else { return };
        let playing = self.reel.playing.is_some();
        // while the camera goes about there's the sketch, and nothing to wait for
        let about = self.pen.works() && (self.sketch || playing || self.moving && self.asked.as_ref() != Some(&camera));
        let settled = !playing && (!self.moving || since.elapsed() > Duration::from_millis(180));
        if about && self.asked.take().is_some() {
            let _ = self.ask.send(Ask::Stop);
        }
        if !(about && (!settled || self.sketch)) {
            let size = if settled { full } else { full.map(|s| s.div_ceil(3)) };
            let plain = if self.reel.on { self.reel.film.plain_at(self.reel.at, &self.fixtures()).map(|s| s.dials) } else { None }.unwrap_or_default();
            let w = Wish { camera: camera.clone(), light: self.light(), lamps: self.dials.clone(), plain, ceiling: self.ceiling, gain: self.brighter.exp2(), size, samples: if settled { 192 } else { 2 }, moving: !settled, save: None };
            let _ = self.ask.send(Ask::Draw(Box::new(w)));
            self.asked = Some(camera);
        }
        self.asked_for = full;
        if playing {
            return;
        }
        if settled {
            (self.changed, self.moving) = (None, false);
            self.settle();
            self.keep_setup();
            self.keep_desk();
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

fn time_left(done: u32, of: u32, secs: f32) -> String {
    if done == 0 {
        return "Starting…".into();
    }
    if done >= of {
        return "Finishing…".into();
    }
    match secs / done as f32 * (of - done) as f32 {
        s if s < 55.0 => format!("About {:.0} s left", (s / 5.0).ceil() * 5.0),
        s => format!("About {:.0} min left", (s / 60.0).ceil()),
    }
}

fn icon() -> egui::IconData {
    let i = image::load_from_memory(include_bytes!("../packaging/icon.png")).map(|i| i.to_rgba8()).unwrap_or_default();
    egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
}

/// Where things are in the picture on the screen.
struct Lens {
    eye: Vec3,
    fwd: Vec3,
    /// across and up, as far as half the picture's height is
    right: Vec3,
    up: Vec3,
    middle: egui::Pos2,
    half: f32,
}

impl Lens {
    fn of(c: &Camera, space: egui::Rect, taller: f32) -> Lens {
        let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
        let right = fwd.cross(if fwd.cross(Vec3::Z).length() < 1e-3 { Vec3::Y } else { Vec3::Z }).normalize();
        let tan = (c.fov.to_radians() * 0.5).tan() * taller;
        Lens { eye: c.eye, fwd, right: right * tan, up: right.cross(fwd) * tan, middle: space.center(), half: (space.height() * 0.5).max(1.0) }
    }

    fn ray(&self, p: egui::Pos2) -> Vec3 {
        let d = (p - self.middle) / self.half;
        (self.fwd + self.right * d.x - self.up * d.y).normalize()
    }

    /// None behind the camera.
    fn shows(&self, p: Vec3) -> Option<egui::Pos2> {
        let v = p - self.eye;
        let far = v.dot(self.fwd);
        let part = |a: Vec3| v.dot(a) / a.length_squared() / far;
        (far > 0.05).then(|| self.middle + egui::vec2(part(self.right), -part(self.up)) * self.half)
    }

    fn covers(&self, lo: Vec3, hi: Vec3) -> Option<egui::Rect> {
        let mut r = egui::Rect::NOTHING;
        for i in 0..8 {
            r.extend_with(self.shows(Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))?);
        }
        Some(r)
    }
}

/// The light a ray from the camera meets first, if it's one; through glass, as one sees.
fn fixture_at(s: &Scene, mut o: Vec3, d: Vec3) -> Option<&Fixture> {
    for _ in 0..8 {
        let (t, i) = s.bvh.hit(o, d)?;
        let tri = &s.bvh.tris[i];
        if let Some(f) = s.fixtures.get(s.part_of[tri.id as usize] as usize) {
            return Some(f);
        }
        if s.mats[tri.mat as usize].kind != crate::trace::Kind::Glass {
            return None;
        }
        o += d * (t + 1e-3);
    }
    None
}

/// The same place, if it's at the model or near it; otherwise as near to that as there is. The ground goes on for ever, and a
/// light that far off does nothing for what the picture is of.
fn beside(s: &Scene, p: Vec3) -> Vec3 {
    let of = s.bvh.tris.iter().filter(|t| s.things[t.id as usize] != crate::trace::GROUND).flat_map(|t| [t.a, t.a + t.e1, t.a + t.e2]);
    let (lo, hi) = of.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
    if !lo.is_finite() {
        return p;
    }
    let near = Vec3::splat(((hi - lo).max_element() * 0.25).clamp(0.5, 5.0));
    p.clamp(lo - near, hi + near).with_z(p.z)
}

/// How far a panel is from what it's on.
const OFF_WALL: f32 = 0.03;

/// What a ray meets, and which way that faces (this way).
fn surface(s: &Scene, o: Vec3, d: Vec3) -> Option<(Vec3, Vec3)> {
    let (t, i) = s.bvh.hit(o, d)?;
    let n = s.bvh.tris[i].e1.cross(s.bvh.tris[i].e2).normalize_or(-d);
    Some((o + d * t, if n.dot(d) > 0.0 { -n } else { n }))
}

/// Across and up on something that faces so: their cross product is the way it faces.
pub fn along(faces: Vec3) -> [Vec3; 2] {
    let u = Vec3::Z.cross(faces).try_normalize().unwrap_or(Vec3::X);
    [u, faces.cross(u)]
}

fn on_plane(o: Vec3, d: Vec3, at: Vec3, faces: Vec3) -> Option<Vec3> {
    let t = (at - o).dot(faces) / d.dot(faces);
    (t.is_finite() && t > 0.01).then(|| o + d * t)
}

/// The panel with two corners across from each other: its middle, and half its edges.
fn between(a: Vec3, b: Vec3, [u, v]: [Vec3; 2]) -> (Vec3, [Vec3; 2]) {
    let side = |w: Vec3| {
        let long = (b - a).dot(w);
        // (never so thin that it can't be taken hold of)
        long.abs().clamp(0.05, 20.0) * if long < 0.0 { -1.0 } else { 1.0 }
    };
    let (x, y) = (side(u), side(v));
    (a + u * (x * 0.5) + v * (y * 0.5), [u * (x.abs() * 0.5), v * (y.abs() * 0.5)])
}

/// How far along a ray a panel is, if it's on it.
fn on_panel(o: &Own, from: Vec3, d: Vec3) -> Option<f32> {
    let [u, v] = o.panel?;
    let p = on_plane(from, d, o.at, u.cross(v).normalize_or(Vec3::Z))?;
    let part = |w: Vec3| (p - o.at).dot(w).abs() / w.length_squared().max(1e-9);
    (part(u) <= 1.0 && part(v) <= 1.0).then(|| p.distance(from))
}

/// The box of a bulb, or of a spotlight's: round it, and never too small to hold.
fn bulb_box(lens: &Lens, o: &Own) -> Option<egui::Rect> {
    let m = lens.shows(o.at)?;
    let beside = lens.shows(o.at + lens.right.normalize() * o.radius)?;
    Some(egui::Rect::from_center_size(m, egui::Vec2::splat(2.0 * m.distance(beside).max(15.0))))
}

/// What to pull to change its size, in the order of `Own::corners`.
fn handles(lens: &Lens, o: &Own) -> Vec<egui::Pos2> {
    match o.corners() {
        Some(c) => c.into_iter().map(|c| lens.shows(c)).collect::<Option<_>>().unwrap_or_default(),
        None => bulb_box(lens, o).map_or(vec![], |b| vec![b.left_bottom(), b.right_bottom(), b.right_top(), b.left_top()]),
    }
}

fn outline(ui: &egui::Ui, lens: &Lens, corners: &[Vec3; 4], line: Stroke) {
    if let Some(p) = corners.iter().map(|c| lens.shows(*c)).collect::<Option<Vec<_>>>() {
        ui.painter().add(egui::Shape::closed_line(p, line));
    }
}

/// Where to hang a light that shines on `on`, seen along `to`: over it, or leaning as little as it must for nothing to be in
/// the way.
fn hang(s: &Scene, on: Vec3, to: Vec3) -> Vec3 {
    let back = -to.with_z(0.0).normalize_or(Vec3::Y);
    let side = back.cross(Vec3::Z);
    let from = on - to * 0.02;
    let ways = [Vec3::ZERO, back * 0.5, side * 0.5, side * -0.5, back, side, -side, back * 1.5].map(|lean| (Vec3::Z + lean).normalize());
    let room = |way: Vec3| s.bvh.hit(from, way).map_or(f32::MAX, |h| h.0) - 0.15;
    // (high enough to light more than a dot)
    let good = ways.into_iter().map(|w| (w, room(w))).find(|(w, far)| far * w.z > 1.5);
    let (way, far) = good.or_else(|| ways.into_iter().map(|w| (w, room(w))).max_by(|a, b| a.1.total_cmp(&b.1))).unwrap_or((Vec3::Z, 1.0));
    from + way * far.clamp(0.1, 2.2 / way.z)
}

pub fn linear(c: [u8; 3]) -> Vec3 {
    crate::build::linear(c.map(|c| f32::from(c) / 255.0))
}

/// The colour of a light, for the screen.
fn gel(d: &Dial) -> Color32 {
    if d.colour.is_none() {
        return style::SUN;
    }
    let [r, g, b] = d.colour.and_then(|c| style::GELS.iter().find(|g| linear(g.1) == c)).unwrap_or(&style::GELS[0]).1;
    Color32::from_rgb(r, g, b)
}

/// What a lamp that's on looks like, as bright as a screen is.
fn trace_colour(d: &Dial) -> Vec3 {
    let [r, g, b, _] = gel(d).to_normalized_gamma_f32();
    Vec3::new(r, g, b).lerp(Vec3::ONE, 0.45)
}

/// A candle doesn't turn blue with the lamps.
fn is_flame(name: &str) -> bool {
    let n = name.to_lowercase();
    ["candle", "flame", "fire"].iter().any(|w| n.contains(w))
}

/// The largest picture of shape `aspect` in a space, and how many times taller than it the space is.
fn framed(space: egui::Vec2, aspect: f32) -> (egui::Vec2, f32) {
    let w = space.x.min(space.y * aspect).max(1.0);
    (egui::vec2(w, w / aspect), (space.y * aspect / w).max(1.0))
}

/// Closer than this to what it looks at, the camera is a person in a room, who turns their head; further off, it goes round.
const IN_A_ROOM: f32 = 6.0;

/// `drag`: across and down, in heights of the picture. What's under the pointer follows it.
fn turn(c: &mut Camera, drag: [f32; 2]) {
    let away = c.eye.distance(c.target);
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    let right = fwd.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let head = away < IN_A_ROOM;
    let (across, up) = if head { (drag[0], drag[1]) } else { (-drag[0] * 4.0, -drag[1] * 4.0) };
    let by = c.fov.to_radians();
    // (not past straight up or down)
    let now = fwd.z.clamp(-1.0, 1.0).asin();
    let pitch = (now + up * by).clamp(-1.5, 1.5) - now;
    let to = Quat::from_rotation_z(across * by) * (Quat::from_axis_angle(right, pitch) * fwd);
    if head {
        c.target = c.eye + to * away;
    } else {
        c.eye = c.target - to * away;
    }
}

fn step(c: &mut Camera, drag: [f32; 2]) {
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    let right = fwd.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let tall = c.eye.distance(c.target) * 2.0 * (c.fov.to_radians() * 0.5).tan();
    let by = (right * -drag[0] + right.cross(fwd) * drag[1]) * tall;
    (c.eye, c.target) = (c.eye + by, c.target + by);
}

/// Toward what it looks at, by a part of the way there.
fn walk(c: &mut Camera, part: f32) {
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    c.eye += fwd * c.eye.distance(c.target).max(1.0) * part;
    if (c.target - c.eye).dot(fwd) < 0.5 {
        c.target = c.eye + fwd * 0.5;
    }
}

fn pixels(p: &image::RgbImage) -> egui::ColorImage {
    egui::ColorImage::from_rgb([p.width() as usize, p.height() as usize], p.as_raw())
}

/// A name, a slider, and the number.
fn slider(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64, shown: impl Fn(f32) -> String) -> bool {
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 26.0), Layout::left_to_right(Align::Center), |ui| {
        ui.allocate_ui_with_layout(egui::vec2(78.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(78.0);
            ui.label(name);
        });
        ui.spacing_mut().slider_width = WIDE - 78.0 - 48.0 - 16.0;
        ui.spacing_mut().interact_size.y = 20.0;
        let r = ui.add(egui::Slider::new(value, range).show_value(false).step_by(step));
        r.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*value), name));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| hint(ui, &shown(*value)));
        r.changed()
    })
    .inner
}

fn signed(v: f32) -> String {
    if v.abs() < 0.05 { "0".into() } else { format!("{v:+.1}") }
}

/// Beside the main one.
fn tall_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font = strong(15.0);
    ui.add(egui::Button::new(RichText::new(text).font(font)).min_size(egui::vec2(0.0, 44.0)))
}

fn trouble(ui: &mut egui::Ui, art: &Art, what: &str) {
    let c = colours(ui);
    ui.horizontal_top(|ui| {
        ui.add(egui::Image::new((art.warning.id(), egui::Vec2::splat(18.0))).tint(c.bad));
        ui.add(egui::Label::new(RichText::new(what).color(c.bad)).wrap());
    });
}

/// In Finder, Explorer or whatever there is.
fn show_file(at: &Path) {
    use std::process::Command;
    let _ = if cfg!(target_os = "macos") {
        Command::new("open").arg("-R").arg(at).spawn()
    } else if cfg!(windows) {
        Command::new("explorer").arg("/select,").arg(at).spawn()
    } else {
        Command::new("xdg-open").arg(at.parent().unwrap_or(at)).spawn()
    };
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.keep_desk();
        self.keep_setup();
    }

    /// (also when the window is behind another: the model may have changed there)
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.listen(ctx);
        self.take_in(ctx);
        for e in ctx.input(|i| i.events.clone()) {
            match e {
                egui::Event::Text(t) | egui::Event::Paste(t) | egui::Event::Ime(egui::ImeEvent::Commit(t)) => style::can_write(ctx, &t),
                _ => {}
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.listen(&ctx);
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())).filter(|_| !self.saving()) {
            self.load(p);
        }
        let c = colours(ui);
        let pad = |x: f32, y: f32| egui::Margin::symmetric(x as i8, y as i8);
        egui::Panel::top("top").exact_size(52.0).frame(egui::Frame::NONE.fill(c.surface).inner_margin(pad(EDGE, 0.0))).show(ui, |ui| self.top(ui));
        if self.name.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.bg)).show(ui, |ui| self.welcome(ui));
            return;
        }
        self.panel(ui, CONTROLS);
        if self.reel.on {
            self.panel(ui, TIMELINE);
        }
        let frame = egui::Frame::NONE.fill(style::NIGHT);
        let space = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let space = ui.available_rect_before_wrap();
            self.stage(ui);
            self.look_switch(ui, space);
            space
        });
        if self.reel.playing.is_some() && !self.saving() {
            self.play_on();
            ctx.request_repaint();
        }
        self.keep_drawing(&ctx, space.inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(away: f32) -> Camera {
        Camera { eye: Vec3::new(0.0, -away, 1.5), target: Vec3::new(0.0, 0.0, 1.5), fov: 45.0, lens: 0.0, focus: None }
    }

    #[test]
    fn dragging_turns_the_head_in_a_room_and_goes_round_a_house() {
        // to the right: what's on the left comes into view
        let mut c = camera(3.0);
        turn(&mut c, [0.5, 0.0]);
        assert!(c.eye == camera(3.0).eye && c.target.x < -0.5 && (c.eye.distance(c.target) - 3.0).abs() < 1e-4);
        let mut c = camera(20.0);
        turn(&mut c, [0.1, 0.0]);
        assert!(c.target == camera(20.0).target && c.eye.x < -1.0 && (c.eye.distance(c.target) - 20.0).abs() < 1e-3);
        for _ in 0..50 {
            turn(&mut c, [0.0, 0.3]);
        }
        assert!(c.eye.is_finite() && (c.eye.distance(c.target) - 20.0).abs() < 1e-2);
    }

    #[test]
    fn the_frame_is_the_picture_that_is_saved() {
        let (f, taller) = framed(egui::vec2(800.0, 900.0), 16.0 / 9.0);
        assert_eq!((f, taller), (egui::vec2(800.0, 450.0), 2.0));
        let (f, taller) = framed(egui::vec2(3200.0, 900.0), 16.0 / 9.0);
        assert_eq!((f, taller), (egui::vec2(1600.0, 900.0), 1.0));
    }

    #[test]
    fn night_is_dark_and_day_is_as_it_was() {
        let by = |h| sun::light(250.0, h);
        let (day, dusk, night) = (by(35.0), by(TIMES[1].1), by(TIMES[2].1));
        assert!(day.sky == Light::default().sky && day.sun_strength == Light::default().sun_strength && day.dark == 0.0);
        assert!(dusk.sky < day.sky * 0.05 && dusk.sun_strength == Vec3::ZERO && night.sky < dusk.sky && night.dark == 1.0);
        // it only ever gets darker on the way down
        let all: Vec<f32> = (-14..=85).map(|h| by(h as f32).sky).collect();
        assert!(all.windows(2).all(|w| w[0] <= w[1]));
        // the moon is up
        assert!(night.sun.z > 0.5);
    }

    #[test]
    fn a_lamp_is_found_where_it_is_seen() {
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        let c: Camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        let s = crate::build::scene(&crate::model::read(&m, c.eye.as_dvec3()));
        let space = egui::Rect::from_min_size(egui::pos2(40.0, 60.0), egui::vec2(900.0, 700.0));
        let lens = Lens::of(&c, space, 1.3);
        for name in ["Floor lamp", "Table lamp"] {
            let f = s.fixtures.iter().find(|f| f.name == name).unwrap();
            let p = lens.shows((f.lo + f.hi) * 0.5).unwrap();
            assert!(space.contains(p));
            assert_eq!(fixture_at(&s, c.eye, lens.ray(p)).map(|f| f.key), Some(f.key));
            // its pole or foot too
            let below = lens.shows(((f.lo + f.hi) * 0.5).with_z(f.lo.z - 0.15)).unwrap();
            assert_eq!(fixture_at(&s, c.eye, lens.ray(below)).map(|f| f.key), Some(f.key), "{name}");
        }
        assert!(fixture_at(&s, c.eye, lens.ray(space.center())).is_none());
        assert!(lens.shows(c.eye - lens.fwd).is_none());
    }

    /// A model that changes in another program: it's looked at and lit as before, unless it's sent from another view.
    #[test]
    fn a_model_that_changes_is_taken_in_and_the_rest_stays() {
        if crate::trace::Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("room.sketchcraft");
        let mut model: serde_json::Value = serde_json::from_slice(&std::fs::read("scene/room.sketchcraft").unwrap()).unwrap();
        let write = |m: &serde_json::Value| {
            std::fs::write(dir.join("part"), serde_json::to_vec(m).unwrap()).unwrap();
            std::fs::rename(dir.join("part"), &file).unwrap();
        };
        write(&model);
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (tx, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, studio::start(move |t| tx.send(t).is_ok()), told);
        app.load(file.clone());
        app.follow(file.clone(), &ctx);
        let ready = |app: &mut App, what: &dyn Fn(&App) -> bool| {
            let since = Instant::now();
            while !what(app) {
                assert!(since.elapsed() < Duration::from_secs(400), "it never came");
                app.listen(&ctx);
                app.take_in(&ctx);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        ready(&mut app, &|a| a.name.is_some() && !a.waiting);
        let faces = app.seen().unwrap().bvh.tris.len();
        app.sun = [200.0, 12.0];
        app.camera.eye.z += 0.3;
        app.view = None;
        let camera = app.camera.clone();
        app.reel.film.put_camera(1.0, camera.clone());
        app.turn_film(true);
        app.reel.at = 1.0;

        // the sofa's gone
        let gone = model["faces"].as_object().unwrap().keys().next().unwrap().clone();
        model["faces"].as_object_mut().unwrap().remove(&gone);
        write(&model);
        ready(&mut app, &|a| !a.opening && !a.waiting && a.seen().is_some_and(|s| s.bvh.tris.len() < faces));
        assert!(app.camera.eye.distance(camera.eye) < 1e-4 && app.camera.target.distance(camera.target) < 1e-4 && app.sun == [200.0, 12.0], "{:?} {:?}", app.camera, app.sun);
        assert!(app.reel.on && app.reel.at == 1.0 && app.reel.film.camera.len() == 1);

        // sent again from somewhere else: that's where it's seen from
        app.turn_film(false);
        model["views"][0]["eye"] = serde_json::json!([4.0, 0.5, 1.7]);
        write(&model);
        ready(&mut app, &|a| !a.opening && !a.waiting && a.views[0].1.eye.distance(Vec3::new(4.0, 0.5, 1.7)) < 1e-3);
        assert!(app.camera.eye.distance(Vec3::new(4.0, 0.5, 1.7)) < 1e-3 && app.sun == [200.0, 12.0] && app.view == Some(0));
        let keep = app.keep.clone().unwrap();
        let _ = (std::fs::remove_file(&keep), std::fs::remove_file(keep.with_extension("film.json")), std::fs::remove_dir_all(dir));
    }

    /// What a person does: click a lamp, then put in a spotlight, aim it, and take it out.
    #[test]
    fn lamps_are_clicked_and_spotlights_added() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        app.picture = Some(ctx.load_texture("t", egui::ColorImage::filled([160, 90], Color32::GRAY), TextureOptions::LINEAR));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 700.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.stage(ui));
        };
        let click = |app: &mut App, p: egui::Pos2| {
            let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(app, vec![egui::Event::PointerMoved(p)]);
            frame(app, vec![press(true)]);
            frame(app, vec![press(false)]);
            frame(app, vec![]);
        };
        frame(&mut app, vec![]);
        let lens = Lens::of(&app.camera, screen, app.taller(screen));
        let lamp = app.seen().unwrap().fixtures.iter().find(|f| f.name == "Floor lamp").unwrap().clone();
        click(&mut app, lens.shows((lamp.lo + lamp.hi) * 0.5).unwrap());
        assert!(app.pick == Some(Pick::Found(lamp.key)));
        app.turn_dial(Dial { stops: 1.0, ..Default::default() });
        assert_eq!(app.dials.set.len(), 1);
        app.turn_dial(Dial::default());
        assert!(app.dials == Dials::default());

        (app.click, app.pick) = (Click::Add, None);
        // on the rug
        let rug = egui::pos2(screen.center().x, screen.bottom() - 150.0);
        click(&mut app, rug);
        assert!(app.pick == Some(Pick::Own(0)) && app.click == Click::Look && app.haze > 0.0);
        let Own { at, dial: d, .. } = app.dials.own[0].clone();
        let on = d.aim.unwrap();
        assert!(on.z < 0.7 && at.z > on.z + 1.5 && lens.shows(on).unwrap().distance(rug) < 1.0, "{at} {on}");
        app.click = Click::Aim;
        click(&mut app, egui::pos2(screen.left() + 420.0, screen.center().y + 60.0));
        assert!(app.dials.own[0].dial.aim.unwrap().distance(on) > 0.3 && app.dials.own[0].at == at && app.click == Click::Look);
        // a bulb goes into what is clicked, which is then the lamp; and one that has a bulb gets no second
        let s = app.seen().unwrap();
        let thing = (0..200).map(|i| egui::pos2(380.0 + (i % 20) as f32 * 10.0, 380.0 + (i / 20) as f32 * 12.0)).find(|p| {
            let (o, d) = (app.camera.eye, lens.ray(*p));
            fixture_at(s, o, d).is_none() && shade(s, [o, d]).is_some()
        }).expect("something small on the table");
        app.click = Click::Lamp;
        click(&mut app, thing);
        assert!(app.pick == Some(Pick::Own(1)) && app.shaded(Pick::Own(1)) && app.about(Pick::Own(1)).unwrap().0 == "Lamp");
        app.pick = None;
        click(&mut app, thing);
        assert!(app.pick == Some(Pick::Own(1)));
        app.click = Click::Lamp;
        click(&mut app, lens.shows((lamp.lo + lamp.hi) * 0.5).unwrap());
        assert!(app.pick == Some(Pick::Found(lamp.key)) && app.dials.own.len() == 2);
        // what's picked in the picture is shown in the list, which has every light in it
        assert!(app.tab == 1);
        let names: Vec<String> = app.all_lights().into_iter().map(|p| app.about(p).unwrap().0).collect();
        assert_eq!(names.len(), app.seen().unwrap().fixtures.len() + 2);
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "{names:?}");
        for n in ["Floor lamp", "Table lamp", "Candle 1", "Candle 3", "Spotlight", "Lamp"] {
            assert!(names.iter().any(|m| m == n), "{n} in {names:?}");
        }
        // a click far out on the ground is for the model all the same
        let s = app.seen().unwrap();
        let far = beside(s, Vec3::new(400.0, -300.0, 0.0));
        assert!(far.length() < 20.0 && beside(s, on) == on, "{far}");
        // and by its own dot, after looking elsewhere
        app.pick = None;
        if let Some(p) = lens.shows(at).filter(|p| screen.contains(*p)) {
            click(&mut app, p);
            assert!(app.pick == Some(Pick::Own(0)));
        }
    }

    /// One button, and a list to choose a kind from.
    #[test]
    fn a_light_is_added_from_the_list() {
        for (i, (_, _, click)) in KINDS.iter().enumerate() {
            let ctx = egui::Context::default();
            style::dress(&ctx);
            let (ask, _asked) = std::sync::mpsc::channel();
            let (_tell, told) = std::sync::mpsc::channel();
            let mut app = App::new(&ctx, ask, told);
            app.lamps = false;
            let frame = |app: &mut App, events: Vec<egui::Event>| {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 900.0))), events, ..Default::default() };
                let out = ctx.run_ui(input, |ui| app.lights_page(ui));
                // where some words are
                move |words: &str| out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                })
            };
            let click_on = |app: &mut App, p: egui::Pos2| {
                for pressed in [true, false] {
                    let _ = frame(app, vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
                }
                let _ = (frame(app, vec![]), frame(app, vec![]));
            };
            let _ = frame(&mut app, vec![]);
            let button = frame(&mut app, vec![])("Add a light").expect("the button");
            assert!(frame(&mut app, vec![])(KINDS[i].1).is_none());
            click_on(&mut app, button);
            let item = frame(&mut app, vec![])(KINDS[i].1).expect("the list");
            click_on(&mut app, item);
            assert!(app.click == *click && app.lamps);
            assert!(frame(&mut app, vec![])(KINDS[i].1).is_none(), "the list closes");
        }
    }

    /// Lights are moved and sized by their boxes, panels are dragged out, and the view stays where it was.
    #[test]
    fn boxes_are_dragged() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        app.picture = Some(ctx.load_texture("t", egui::ColorImage::filled([160, 90], Color32::GRAY), TextureOptions::LINEAR));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 700.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.stage(ui));
        };
        let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2| {
            let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(app, vec![egui::Event::PointerMoved(from)]);
            frame(app, vec![press(from, true)]);
            for i in 1..=8 {
                frame(app, vec![egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0))]);
            }
            frame(app, vec![press(to, false)]);
            frame(app, vec![]);
        };
        frame(&mut app, vec![]);
        let (lens, eye, target) = (Lens::of(&app.camera, screen, app.taller(screen)), app.camera.eye, app.camera.target);
        // out on the wall over the sofa
        app.click = Click::Panel;
        let (a, b) = (egui::pos2(520.0, 180.0), egui::pos2(640.0, 250.0));
        drag(&mut app, a, b);
        assert_eq!(app.dials.own.len(), 1);
        let c = app.dials.own[0].corners().unwrap().map(|c| lens.shows(c).unwrap());
        assert!(c.iter().any(|c| c.distance(a) < 3.0) && c.iter().any(|c| c.distance(b) < 3.0), "{c:?}");
        let [u, v] = app.dials.own[0].panel.unwrap();
        assert!(u.cross(v).dot(eye - app.dials.own[0].at) > 0.0, "it shines this way");
        // bigger, by the corner; then along the wall
        let (h, far) = c.iter().enumerate().max_by(|a, b| (a.1.x + a.1.y).total_cmp(&(b.1.x + b.1.y))).unwrap();
        let stays = app.dials.own[0].corners().unwrap()[(h + 2) % 4];
        drag(&mut app, *far, *far + egui::vec2(60.0, 30.0));
        let bigger = app.dials.own[0].clone();
        assert!(bigger.panel.unwrap()[0].length() > u.length() * 1.2 && bigger.corners().unwrap().iter().any(|c| c.distance(stays) < 1e-3));
        let middle = lens.shows(bigger.at).unwrap();
        drag(&mut app, middle, middle + egui::vec2(-40.0, 20.0));
        let moved = &app.dials.own[0];
        assert!(lens.shows(moved.at).unwrap().distance(middle + egui::vec2(-40.0, 20.0)) < 2.0 && moved.panel == bigger.panel);
        assert!((moved.at - bigger.at).dot(u.cross(v).normalize()).abs() < 1e-3, "still on the wall");
        // a bulb: by its middle, and by its corner
        app.add_own(Own::new(Vec3::new(2.6, 2.4, 1.6), Dial::default()));
        let at = lens.shows(app.dials.own[1].at).unwrap();
        drag(&mut app, at, at + egui::vec2(50.0, 0.0));
        let at = lens.shows(app.dials.own[1].at).unwrap() - egui::vec2(50.0, 0.0) - at.to_vec2();
        assert!(at.to_vec2().length() < 2.0);
        let corner = bulb_box(&lens, &app.dials.own[1]).unwrap().right_bottom();
        drag(&mut app, corner, corner + egui::vec2(40.0, 40.0));
        assert!(app.dials.own[1].radius > 0.06, "{}", app.dials.own[1].radius);
        assert!(app.camera.eye == eye && app.camera.target == target);
        // anywhere else it's the view that turns
        drag(&mut app, egui::pos2(300.0, 600.0), egui::pos2(360.0, 600.0));
        assert!(app.camera.target != target && app.dials.own.len() == 2);
    }

    /// A film is made with clicks on its timeline, and the picture is as it was afterwards.
    #[test]
    fn a_film_is_made_on_the_timeline() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 122.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.timeline(ui));
        };
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2| {
            frame(app, vec![egui::Event::PointerMoved(from)]);
            frame(app, vec![press(from, true)]);
            for i in 1..=6 {
                frame(app, vec![egui::Event::PointerMoved(from + (to - from) * (i as f32 / 6.0))]);
            }
            frame(app, vec![press(to, false)]);
            frame(app, vec![]);
            app.settle();
        };
        let (camera, setup) = (app.camera.clone(), app.setup());
        app.turn_film(true);
        frame(&mut app, vec![]);
        // (as it's laid out: names, then five seconds to the edge)
        let (left, right, top) = (106.0, 890.0, 34.0 + 8.0 + 2.0 + 8.0);
        let x = |t: f32| left + (right - left) * t / 5.0;
        let (cam, lit) = (top + 18.0 + 17.0, top + 18.0 + 51.0);
        let click = |app: &mut App, p| drag(app, p, p);
        // here at the start, somewhere else at four seconds
        click(&mut app, egui::pos2(40.0, cam));
        assert_eq!(app.reel.film.camera.len(), 1);
        click(&mut app, egui::pos2(x(4.0), top + 5.0));
        assert!((app.reel.at - 4.0).abs() < 0.02, "{}", app.reel.at);
        turn(&mut app.camera, [0.3, 0.0]);
        assert!(app.loose(Track::Camera) && !app.loose(Track::Light));
        click(&mut app, egui::pos2(40.0, cam));
        assert!(app.reel.film.camera.len() == 2 && !app.loose(Track::Camera));
        // lit by day, and by night with a light more
        click(&mut app, egui::pos2(40.0, lit));
        click(&mut app, egui::pos2(x(0.0), top + 5.0));
        assert!(app.camera == camera);
        app.sun = [200.0, 40.0];
        click(&mut app, egui::pos2(40.0, lit));
        click(&mut app, egui::pos2(x(4.0), lit));
        app.sun[1] = sun::NIGHT;
        app.add_own(Own::new(Vec3::new(2.0, 2.0, 1.5), Dial::default()));
        app.settle();
        assert!(app.reel.film.light.len() == 2 && app.reel.film.light.iter().all(|l| l.1.dials.own.len() == 1));
        assert!(app.reel.film.light[0].1.sun[1] == 40.0 && app.reel.film.light[1].1.sun[1] == sun::NIGHT);
        // in between, it's in between; just looking changes nothing
        let before = app.reel.film.clone();
        drag(&mut app, egui::pos2(x(4.0), top + 5.0), egui::pos2(x(2.0), top + 5.0));
        assert!(app.sun[1] < 35.0 && app.sun[1] > -10.0 && app.camera != camera && app.reel.film == before);
        // a point is taken along
        drag(&mut app, egui::pos2(x(4.0), cam), egui::pos2(x(3.0), cam));
        assert!((app.reel.film.camera[1].0 - 3.0).abs() < 0.03 && app.reel.film.light == before.light, "{:?}", app.reel.film.camera[1].0);
        app.remove_points();
        assert_eq!(app.reel.film.camera.len(), 1);
        // a move keeps to where it was, however often another is tried
        app.go_to(0.0, false);
        app.give_move(film::Move::PanLeft);
        let pan = app.reel.film.camera.clone();
        app.play(false);
        app.go_to(5.0, false);
        app.settle();
        app.give_move(film::Move::TiltUp);
        app.play(false);
        app.give_move(film::Move::PanLeft);
        app.play(false);
        assert!(pan.iter().zip(&app.reel.film.camera).all(|(a, b)| a.1.target.distance(b.1.target) < 1e-3));
        assert!(app.take_of("a.mp4".into()).frames() == 120);
        // and back to the picture
        app.turn_film(false);
        assert!(app.camera == camera && app.sun == setup.sun && app.dials.own.len() == 1);
    }

    /// In the list: a click picks, the switch at the end of the row turns off only that one.
    #[test]
    fn the_list_picks_and_switches() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, glam::DVec3::ZERO))));
        let frame = |app: &mut App, events: Vec<egui::Event>, words: &str| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 900.0))), events, ..Default::default() };
            let out = ctx.run_ui(input, |ui| app.lights_page(ui));
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(egui::pos2(t.pos.x + 5.0, t.pos.y + t.galley.size().y * 0.5)),
                _ => None,
            })
        };
        let click_on = |app: &mut App, p: egui::Pos2| {
            for pressed in [true, false] {
                frame(app, vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], "");
            }
            frame(app, vec![], "");
        };
        frame(&mut app, vec![], "");
        let row = frame(&mut app, vec![], "Table lamp").expect("the lamp's row");
        let key = app.seen().unwrap().fixtures.iter().find(|f| f.name == "Table lamp").unwrap().key;
        click_on(&mut app, row);
        assert!(app.pick == Some(Pick::Found(key)) && app.pointed == app.pick);
        assert!(frame(&mut app, vec![], "Fill the shade").is_some(), "its settings");
        click_on(&mut app, egui::pos2(WIDE - 22.0, row.y));
        assert!(app.pick == Some(Pick::Found(key)) && app.dials.set.len() == 1 && !app.dials.set[&key].on);
        click_on(&mut app, egui::pos2(WIDE - 22.0, row.y));
        assert!(app.dials == Dials::default());
        // twice on the name, and type
        app.pick = None;
        let twice = |app: &mut App| {
            for _ in 0..60 {
                frame(app, vec![], "");
            }
            let row = frame(app, vec![], &app.about(Pick::Found(key)).unwrap().0.clone()).unwrap();
            click_on(app, row);
            click_on(app, row);
            assert!(app.naming.is_some() && app.pick == Some(Pick::Found(key)));
            frame(app, vec![], "");
        };
        let enter = |app: &mut App| {
            frame(app, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], "");
            frame(app, vec![], "");
            frame(app, vec![], "");
        };
        twice(&mut app);
        frame(&mut app, vec![egui::Event::Text("Reading lamp".into())], "");
        enter(&mut app);
        assert!(app.naming.is_none());
        assert_eq!(app.about(Pick::Found(key)).unwrap().0, "Reading lamp");
        // and its own name back
        app.naming = Some((Pick::Found(key), "  ".into()));
        app.rename();
        assert_eq!(app.about(Pick::Found(key)).unwrap().0, "Table lamp");
    }

    #[test]
    fn it_says_how_long_is_left() {
        assert_eq!(time_left(0, 32, 1.0), "Starting…");
        assert_eq!(time_left(16, 32, 18.0), "About 20 s left");
        assert_eq!(time_left(8, 32, 30.0), "About 2 min left");
        assert_eq!(time_left(32, 32, 60.0), "Finishing…");
    }

    #[test]
    fn walking_in_never_turns_the_camera_round() {
        let mut c = camera(3.0);
        for _ in 0..200 {
            walk(&mut c, 0.1);
        }
        assert!((c.target - c.eye).normalize().y > 0.999 && c.eye.y > 3.0);
        let mut c = camera(3.0);
        step(&mut c, [0.5, 0.0]);
        assert!(c.eye.x < 0.0 && c.eye.x == c.target.x);
    }

    #[test]
    fn a_file_is_taken_in_when_it_has_settled() {
        let start = Instant::now();
        let mut f = Settled::new(Some(1));
        let mut look = |now, seconds| f.changed(now, start + Duration::from_secs(seconds));
        assert!(!look(Some(1), 0));
        // changed, and done with it; away for a moment
        assert!(!look(Some(2), 1) && look(Some(2), 1) && !look(Some(2), 1));
        assert!(!look(None, 2) && !look(Some(2), 2));
        // never done: now and then all the same
        let taken = (0..20).filter(|i| look(Some(10 + i), 3 + *i as u64)).count();
        assert!((2..=4).contains(&taken), "{taken}");
    }
}
