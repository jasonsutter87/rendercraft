//! The window: the picture, drawn as you look around in it, and the few things worth changing beside it.
//!
//! `App` is here, with what every part needs. The rest of it is in files by what they are for: `session` (a model coming in,
//! how it was lit, what the drawing thread says), `follow` and `updates` (the file changing, a newer version), `desk` (where
//! the panels are), `controls`, `lights_panel` and `save` (what's in them), `stage` (the picture), `lights` and `placing`
//! (lights in the picture, and where they can go), `lens` (where things are on the screen), `reel` and `timeline` (films).

use crate::video;
use crate::setup::{self, Setup};
use crate::sketch::Pen;
use crate::studio::{self, Ask, Plain, Tell};
use crate::style::{self, colours, Art};
use crate::trace::{Camera, Coats, Dials, Scene};
use desk::{Desk, CONTROLS, TIMELINE};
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
#[cfg(test)]
mod access;
mod controls;
mod desk;
mod follow;
mod lens;
mod lights;
mod lights_panel;
mod materials;
mod menu;
mod mine;
mod placing;
mod reel;
mod save;
mod session;
mod stage;
mod timeline;
mod updates;
mod welcome;
mod widgets;

pub use lights::linear;
pub use placing::along;

const SIZES: [(&str, [u32; 2]); 4] = [("1280 × 720", [1280, 720]), ("1920 × 1080", [1920, 1080]), ("2560 × 1440", [2560, 1440]), ("3840 × 2160", [3840, 2160])];
/// Round the controls.
const EDGE: f32 = 20.0;
/// To try it out with.
const EXAMPLE: &[u8] = include_bytes!("../../scene/room.sketchcraft");
const EXAMPLE_NAME: &str = "Living room";
const QUALITIES: [(&str, u32, &str); 3] = [("Draft", 8, "Quick, with a little grain"), ("Good", 32, "Right for most pictures"), ("Best", 128, "The cleanest, and the slowest")];

/// Of a film every picture is cleaned up too, and there are many.
const FILM_QUALITIES: [(&str, u32, &str); 3] = [("Draft", 8, "To see how it moves"), ("Good", 32, "Right for most films"), ("Best", 128, "The cleanest. It can take hours")];

enum Note {
    Saved(PathBuf),
    /// the pictures of a batch
    SavedMany(Vec<PathBuf>),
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
    /// what a click in the picture does with a decal, if it does
    decal_click: Option<materials::DecalClick>,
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
    /// the file that's followed, and word that it changed
    followed: Option<(PathBuf, Receiver<()>, Arc<()>)>,
    /// the model that's open, and where the window draws and listens from
    from: Option<PathBuf>,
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
    menu: menu::Bar,
    /// Help › About is open
    about_open: bool,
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
        app.menu = menu::Bar::new(cc);
        app.look_for_newer(&cc.egui_ctx);
        if let Some(d) = setup::layout().and_then(|l| setup::read::<Desk>(&l)) {
            (app.desk, app.desk_kept, app.opened) = (d, d, d.panels.map(|p| p.at));
            cc.egui_ctx.set_zoom_factor(d.zoom);
        }
        if let Some(m) = model {
            let watch = follow || app.desk.follow;
            app.load_with(m, watch);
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
            sun: [135.0, 35.0], located: None, place: Default::default(), loc: Default::default(), loc_error: None, loc_open: None, brighter: 0.0, post: Default::default(), weather: Default::default(), has_sky: false, drawn_sky: false, lamps: true, dials: Dials::default(), pick: None, under: None, pointed: None, names: HashMap::new(), naming: None, coats: Coats::default(), paint: None, mat_naming: None, mat_find: String::new(), mat_reveal: false, decal_click: None, keep: None, kept: Setup::default(), came: Setup::default(), find: String::new(), click: Click::Look, reveal: false, grab: None, update: Update::None, news, tell_news, tab: 0, haze: 0.0, model: None, roofless: false, ceiling: true, size: 1, quality: 1,
            picture: None, progress: None, stopping: false, note: None, knows: false, changed: None, moving: false, asked_for: [0, 0], reel: Filming { quality: 1, ..Default::default() }, followed: None, from: None, ctx: ctx.clone(), changed_there: false, again: None, pen: Arc::default(), sketch: false, shown: None, asked: None, refining: None, rendering_at: None, desk: Desk::default(), desk_kept: Desk::default(), opened: [None; 2], menu: menu::Bar::default(), about_open: false,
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
            f if f.on => SIZES[f.size].1,
            _ => SIZES[self.size].1,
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
        egui::Panel::top("top").exact_size(52.0).frame(egui::Frame::NONE.fill(c.surface).inner_margin(pad(EDGE, 0.0))).show(ui, |ui| self.top(ui));
        if self.name.is_none() {
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.bg)).show(ui, |ui| self.welcome(ui));
            self.about_window(&ctx);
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
        self.about_window(&ctx);
    }
}
