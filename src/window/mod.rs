//! The window: the picture, drawn as you look around in it, and the few things worth changing beside it.
//!
//! `App` is here, with what every part needs. The rest of it is in files by what they are for: `session` (a model coming in,
//! how it was lit, what the drawing thread says), `follow` and `updates` (the file changing, a newer version), `history` (undo),
//! `desk` (where the panels are), `controls`, `lights_panel` and `save` (what's in them), `stage` (the picture), `lights` and `placing`
//! (lights in the picture, and where they can go), `lens` (where things are on the screen), `reel` and `timeline` (films).

use crate::video;
use crate::setup::{self, Setup};
use crate::sketch::Pen;
use crate::studio::{self, Ask, Plain, Tell};
use crate::style::{self, colours, Art};
use crate::trace::{self, Camera, Coats, Dials, Scene};
use desk::Desk;
use eframe::egui::{self, TextureHandle};
use follow::Again;
use glam::Vec3;
use lights::{Click, Grab, Pick};
use reel::Filming;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;
use updates::Update;
use widgets::pad;

mod about;
mod assistant;
mod back;
#[cfg(test)]
mod access;
mod controls;
mod desk;
mod follow;
mod handles;
mod history;
mod lens;
mod library;
#[cfg(test)]
mod paint;
mod lights;
mod lights_panel;
mod materials;
mod menu;
mod mine;
mod placing;
mod props;
mod reel;
mod scene_list;
mod own;
mod queue;
mod save;
mod scene;
mod shape;
mod sky;
mod session;
mod stage;
mod timeline;
mod told;
mod updates;
mod welcome;
mod widgets;

pub use lights::linear;
pub use placing::along;

use crate::output::{Print, SHAPES as SIZES};
/// Round the controls.
const EDGE: f32 = 20.0;
/// To try it out with.
const ROOM: (&str, &[u8]) = ("Living room.sketchcraft", include_bytes!("../../scene/room.sketchcraft"));
/// (a whole scene, with its garden and its light: `scene/house` makes it)
const HOUSE: (&str, &[u8]) = ("Fabulous Forties house.rendercraft", include_bytes!("../../scene/house.rendercraft"));
enum Note {
    Saved(PathBuf),
    /// the pictures of a batch
    SavedMany(Vec<PathBuf>),
    /// something worth knowing
    Said(String),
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
    /// which of the views (the model's, then the saved ones) are ticked to be saved together
    ticked: Vec<bool>,
    /// the views a person saved, as they were last kept, the name being typed for a new one, the one being renamed, and what's wrong
    mine: Vec<(String, Camera)>,
    mine_kept: Vec<(String, Camera)>,
    mine_name: String,
    mine_renaming: Option<(usize, String)>,
    mine_trouble: Option<String>,
    camera: Camera,
    /// degrees from north, and above the horizon
    sun: [f32; 2],
    /// in stops
    brighter: f32,
    /// the finishing touches: warmth, contrast, bloom
    post: crate::look::Post,
    /// the sky's mood: clouds and overcast
    weather: crate::weather::Weather,
    /// the model brought its own picture of the sky (an HDRI), and whether it's set aside for the one drawn here
    has_sky: bool,
    drawn_sky: bool,
    /// a photographed sky that was picked, and one that's being fetched (it's for the model that was open then)
    sky: Option<crate::skies::Sky>,
    sky_coming: Option<sky::Coming>,
    sky_trouble: Option<String>,
    lamps: bool,
    /// where the model is on Earth, if it says (#841), and how that's used here: the real sun, and when
    located: Option<crate::place::Spot>,
    place: crate::place::Place,
    /// the boxes for setting a place by hand: latitude, longitude, and which way north is; and what's wrong with them
    loc: (String, String, f32),
    loc_error: Option<String>,
    /// the Location part is to be opened
    loc_open: Option<bool>,
    /// how each is set, the one being changed, and what a click does
    dials: Dials,
    pick: Option<Pick>,
    /// the one under the pointer in the picture, and the one in the list
    under: Option<Pick>,
    pointed: Option<Pick>,
    /// the model's lights that were given a name, and the one being given one now
    names: HashMap<u64, String>,
    naming: Option<(Pick, String)>,
    /// the materials a person has changed, the one that's picked (by its name in the scene), and the one being renamed
    coats: Coats,
    paint: Option<String>,
    mat_naming: Option<(String, String)>,
    /// what the materials list is narrowed to, and that it should show the one that's picked
    mat_find: String,
    mat_reveal: bool,
    /// a ready-made material that goes on the surface that's clicked
    mat_put: Option<&'static crate::trace::Ready>,
    /// what a click in the picture does with a decal, if it does
    decal_click: Option<materials::DecalClick>,
    /// the prop that's picked, what a click does with one, and what stands in for them in the sketch (and which they were)
    prop: Option<scene_list::Held>,
    /// what the list of the scene is narrowed to
    scene_find: String,
    /// why a surface that was clicked can't be covered
    cover_trouble: Option<&'static str>,
    /// why a height map can't be used
    land_trouble: Option<String>,
    prop_click: props::PropClick,
    stand_ins: std::cell::RefCell<(crate::props::Props, Arc<Vec<u8>>)>,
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
    /// which of the shapes (or the custom size, or the print size), and how clean, a picture is made; a film has its own in `reel`
    size: usize,
    quality: usize,
    /// a size of your own, a sheet to print on, and samples of your own: for a picture, and for a film
    custom: [u32; 2],
    print: Print,
    own: [u32; 2],
    /// what's waiting to be saved (the one being saved is the one `progress` is of), and what is known of how it's gone
    queue: queue::Queue,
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
    /// the file that's followed, and word that it changed
    followed: Option<(PathBuf, Receiver<()>, Arc<()>)>,
    /// the model that's open, and where the window draws and listens from
    from: Option<PathBuf>,
    /// which file of the person's that is a copy of, when SketchCraft made it (`told`)
    whose: Option<String>,
    ctx: egui::Context,
    changed_there: bool,
    /// how it was looked at before the model was taken in again
    again: Option<Again>,
    /// draws the sketch, and whether that's all that's wanted
    pen: Arc<Pen>,
    sketch: bool,
    /// where the picture on the screen is seen from, and the one that's being drawn
    shown: Option<Camera>,
    asked: Option<Camera>,
    /// how far the picture to look at has come, while it's still getting better
    refining: Option<f32>,
    /// where the "Rendering" sign was last drawn, to tell when the pointer is on it
    rendering_at: Option<egui::Rect>,
    desk: Desk,
    /// as it was last kept, and where the windows were when they opened
    desk_kept: Desk,
    opened: [Option<[f32; 4]>; 2],
    /// what nothing floats over, of the picture
    free: Option<egui::Rect>,
    /// something from the library is over the picture there, or was let go there
    carried: Option<egui::Pos2>,
    dropped: Option<egui::Pos2>,
    menu: menu::Bar,
    /// what can be taken back
    history: history::History,
    /// a scene's file being read or written
    scenes: scene::Scenes,
    /// models of a person's own, being added to the library
    own_things: own::Own,
    /// one that works here too, if it's let in
    assistant: assistant::Assistant,
    /// everything that can be put in a scene, to pick from
    shelf: library::Shelf,
    /// Help › About is open
    about_open: bool,
}

/// `follow`: the model is another program's, and is taken in again whenever its file changes.
pub fn open(model: Option<PathBuf>, follow: bool) -> anyhow::Result<()> {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 840.0]).with_min_inner_size([760.0, 480.0]).with_drag_and_drop(true).with_icon(icon()), ..Default::default() };
    eframe::run_native("RenderCraft", options, Box::new(|cc| {
        style::dress(&cc.egui_ctx);
        let desk = setup::layout().and_then(|l| setup::read::<Desk>(&l));
        // (before the drawing starts, which opens the card)
        trace::prefer(desk.as_ref().and_then(|d| d.gpu.clone()));
        let (tx, told) = std::sync::mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        let ask = studio::start(move |t| {
            let heard = tx.send(t).is_ok();
            ctx.request_repaint();
            heard
        });
        let mut app = App::new(&cc.egui_ctx, ask, told);
        app.menu = menu::Bar::new(cc);
        app.look_for_newer(&cc.egui_ctx);
        if let Some(d) = desk {
            cc.egui_ctx.set_zoom_factor(d.zoom);
            (app.opened, app.desk_kept) = (d.panels.map(|p| p.at), d.clone());
            app.desk = d.renewed();
        }
        if let Some(m) = model {
            let watch = follow || app.desk.follow;
            if crate::scene_file::is_scene(&m) {
                app.open_scene(m);
            } else {
                app.load_with(m, watch);
            }
        }
        Ok(Box::new(app))
    }))
    .map_err(|e| anyhow::anyhow!("the window wouldn't open: {e}"))
}

impl App {
    fn new(ctx: &egui::Context, ask: Sender<Ask>, told: Receiver<Tell>) -> App {
        let (tell_news, news) = std::sync::mpsc::channel();
        App {
            art: Art::load(ctx), ask, told, name: None, opening: false, waiting: false, views: vec![], small: vec![], view: None, ticked: vec![], mine: vec![], mine_kept: vec![], mine_name: String::new(), mine_renaming: None, mine_trouble: None,
            camera: Camera { eye: Vec3::ZERO, target: Vec3::Y, fov: 45.0, lens: 0.0, focus: None, shape: Default::default(), cut: None },
            sun: [135.0, 35.0], located: None, place: Default::default(), loc: Default::default(), loc_error: None, loc_open: None, brighter: 0.0, post: Default::default(), weather: Default::default(), has_sky: false, drawn_sky: false, sky: None, sky_coming: None, sky_trouble: None, lamps: true, dials: Dials::default(), pick: None, under: None, pointed: None, names: HashMap::new(), naming: None, coats: Coats::default(), paint: None, mat_naming: None, mat_find: String::new(), mat_reveal: false, decal_click: None, mat_put: None, shelf: Default::default(), prop: None, scene_find: String::new(), prop_click: Default::default(), cover_trouble: None, land_trouble: None, stand_ins: Default::default(), keep: None, kept: Setup::default(), came: Setup::default(), find: String::new(), click: Click::Look, reveal: false, grab: None, update: Update::None, news, tell_news, tab: 0, haze: 0.0, model: None, roofless: false, ceiling: true, size: 1, quality: 1, custom: [1600, 900], print: Print::default(), own: [48, 48], queue: Default::default(),
            picture: None, progress: None, stopping: false, note: None, knows: false, changed: None, moving: false, asked_for: [0, 0], reel: Filming { quality: 1, ..Default::default() }, followed: None, from: None, whose: None, ctx: ctx.clone(), changed_there: false, again: None, pen: Arc::default(), sketch: false, shown: None, asked: None, refining: None, rendering_at: None, desk: Desk::default(), desk_kept: Desk::default(), opened: [None; 2], free: None, carried: None, dropped: None, menu: menu::Bar::default(), history: Default::default(), scenes: Default::default(), own_things: Default::default(), assistant: Default::default(), about_open: false,
        }
    }

    fn touch(&mut self, moving: bool) {
        self.changed = Some(Instant::now());
        self.moving = moving;
    }

    fn saving(&self) -> bool {
        self.progress.is_some()
    }

    /// What's being made: how big it is.
    fn out(&self) -> [u32; 2] {
        match &self.reel {
            f if f.on && f.gif => video::GIF_SIZE,
            // (a film's sides are even, and a long way short of what a picture can be)
            f if f.on => self.shape(f.size, true).size.map(|s| s & !1),
            _ => self.shape(self.size, false).size,
        }
    }

    fn seen(&self) -> Option<&Scene> {
        self.model.as_ref().map(|m| m.seen(&self.camera, self.ceiling))
    }
}

fn icon() -> egui::IconData {
    let i = image::load_from_memory(include_bytes!("../../packaging/icon.png")).map(|i| i.to_rgba8()).unwrap_or_default();
    egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
}

impl eframe::App for App {
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.stop_assistant();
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
        self.desk.zoom = ctx.zoom_factor();
        self.listen(&ctx);
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())).filter(|_| !self.saving()) {
            self.load(p);
        }
        self.menu_bar(ui);
        let c = colours(ui);
        if self.name.is_none() {
            egui::Panel::top("top").exact_size(52.0).frame(egui::Frame::NONE.fill(c.surface).inner_margin(pad(EDGE, 0.0))).show(ui, |ui| self.plain_top(ui));
            self.remember(&ctx);
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.bg)).show(ui, |ui| self.welcome(ui));
            self.about_window(&ctx);
            self.scene_windows(&ctx);
            self.assistant_window(&ctx);
            return;
        }
        self.panel_keys(&ctx);
        let space = self.whole(ui);
        if self.reel.playing.is_some() && !self.saving() {
            self.play_on();
            ctx.request_repaint();
        }
        self.keep_drawing(&ctx, space);
        self.remember(&ctx);
        self.own_window(&ctx);
        self.assistant_window(&ctx);
        self.about_window(&ctx);
        self.scene_windows(&ctx);
    }
}

impl App {
    /// The picture, and all that floats over it. Gives where the picture is.
    fn whole(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        // (the picture is under all of it; it comes last, so that the keyboard gets to the panels first)
        let spots = self.spots(ui.available_rect_before_wrap());
        self.free = Some(spots.free);
        self.floats(&ui.ctx().clone(), spots);
        let frame = egui::Frame::NONE.fill(style::NIGHT);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let space = ui.available_rect_before_wrap();
            self.stage(ui);
            self.look_switch(ui, space);
            space
        }).inner
    }
}
