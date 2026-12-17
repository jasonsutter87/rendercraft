//! The window: the picture, drawn as you look around in it, and the few things worth changing beside it.

use crate::studio::{self, Ask, Tell, Wish};
use crate::style::{self, button, colours, heading, hint, strong, Art, WIDE};
use crate::sun;
use crate::trace::{Camera, Light};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, Stroke, TextureHandle, TextureOptions};
use glam::{Quat, Vec3};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const SIZES: [(&str, [u32; 2]); 4] = [("1280 × 720", [1280, 720]), ("1920 × 1080", [1920, 1080]), ("2560 × 1440", [2560, 1440]), ("3840 × 2160", [3840, 2160])];
/// Round the controls.
const EDGE: f32 = 20.0;
/// To try it out with.
const EXAMPLE: &[u8] = include_bytes!("../scene/room.sketchcraft");
/// Times to see it at, and how high the sun is then; by day, wherever is good.
const TIMES: [(&str, f32); 3] = [("Day", 0.0), ("Dusk", -5.0), ("Night", sun::NIGHT)];
const QUALITIES: [(&str, u32, &str); 3] = [("Draft", 8, "Quick, with a little grain"), ("Good", 32, "Right for most pictures"), ("Best", 128, "The cleanest, and the slowest")];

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
}

pub fn open(model: Option<PathBuf>) -> anyhow::Result<()> {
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
        let mut app = App {
            art: Art::load(&cc.egui_ctx), ask, told, name: None, opening: false, waiting: false, views: vec![], small: vec![], view: None,
            camera: Camera { eye: Vec3::ZERO, target: Vec3::Y, fov: 45.0, lens: 0.0, focus: None },
            sun: [135.0, 35.0], brighter: 0.0, lamps: true, roofless: false, ceiling: true, size: 1, quality: 1,
            picture: None, progress: None, stopping: false, note: None, knows: false, changed: None, moving: false, asked_for: [0, 0],
        };
        if let Some(m) = model {
            app.load(m);
        }
        Ok(Box::new(app))
    }))
    .map_err(|e| anyhow::anyhow!("the window wouldn't open: {e}"))
}

impl App {
    fn load(&mut self, path: PathBuf) {
        (self.opening, self.note, self.picture, self.name, self.brighter) = (true, None, None, None, 0.0);
        let _ = self.ask.send(Ask::Open(path));
    }

    fn pick(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Models", &["sketchcraft", "skp", "fbx", "obj"]).pick_file() {
            self.load(p);
        }
    }

    fn example(&mut self) {
        let to = std::env::temp_dir().join("Living room.sketchcraft");
        match std::fs::write(&to, EXAMPLE) {
            Ok(()) => self.load(to),
            Err(e) => self.note = Some(Note::Trouble(format!("The example couldn't be opened: {e}"))),
        }
    }

    fn light(&self) -> Light {
        Light { lamps: self.lamps, ..sun::light(self.sun[0], self.sun[1]) }
    }

    fn touch(&mut self, moving: bool) {
        self.changed = Some(Instant::now());
        self.moving = moving;
    }

    fn listen(&mut self, ctx: &egui::Context) {
        while let Ok(t) = self.told.try_recv() {
            match t {
                Tell::Opened { name, views, roofless } => {
                    self.roofless = roofless;
                    self.camera = views[0].1.clone();
                    self.small = vec![None; views.len()];
                    (self.name, self.views, self.view, self.opening) = (Some(name), views, Some(0), false);
                    self.waiting = true;
                }
                Tell::Sun(to) => {
                    self.waiting = false;
                    self.sun = sun::where_is(to).map(f32::round);
                    self.touch(false);
                }
                Tell::Small(i, p) => {
                    if let Some(s) = self.small.get_mut(i) {
                        *s = Some(ctx.load_texture(format!("view {i}"), pixels(&p), TextureOptions::LINEAR));
                    }
                }
                Tell::Drawn(picture) => {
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
                Tell::Saved(to) => (self.note, self.progress, self.stopping) = (Some(Note::Saved(to)), None, false),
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

    fn save(&mut self) {
        let name = self.name.clone().unwrap_or_default();
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.png")).add_filter("PNG picture", &["png"]).save_file() {
            let samples = QUALITIES[self.quality].1;
            let w = Wish { camera: self.camera.clone(), light: self.light(), ceiling: self.ceiling, gain: self.brighter.exp2(), size: SIZES[self.size].1, samples, moving: false, save: Some(to) };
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
        if slider(ui, "How much you see", &mut self.camera.fov, 15.0..=90.0, "°", 0) {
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
        if slider(ui, "Brightness", &mut self.brighter, -3.0..=3.0, "", 1) {
            self.touch(true);
        }
        if style::row(ui, &self.art.lamp, "Lamps", |ui| style::switch(ui, &mut self.lamps, "Lamps")).changed() {
            self.touch(false);
        }
        if self.roofless && style::row(ui, &self.art.ceiling, "Ceiling", |ui| style::switch(ui, &mut self.ceiling, "Ceiling").on_hover_text("This room was drawn without one. From above, you always see in.")).changed() {
            self.touch(false);
        }

        ui.add_space(4.0);
        style::row(ui, &self.art.size, "Picture size", |ui| egui::ComboBox::from_id_salt("size").width(124.0).selected_text(SIZES[self.size].0).show_index(ui, &mut self.size, SIZES.len(), |i| SIZES[i].0));
        style::choose(ui, &mut self.quality, &QUALITIES.map(|q| q.0));
        hint(ui, QUALITIES[self.quality].2);
        ui.add_space(12.0);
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
        } else if ui.add_enabled_ui(self.picture.is_some(), |ui| button(ui, Some(&self.art.save), "Save picture", true, Some(WIDE))).inner.clicked() {
            self.save();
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
        let Some(t) = self.picture.clone() else {
            ui.painter().text(space.center(), egui::Align2::CENTER_CENTER, "Letting the light in…", strong(20.0), Color32::from_rgb(185, 196, 208));
            return;
        };
        let size = t.resolution_vec2();
        let fit = size * (space.width() / size.x).min(space.height() / size.y);
        ui.painter().image(t.id(), egui::Rect::from_center_size(space.center(), fit), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        // what will be saved, when there's more than that to see
        let [w, h] = SIZES[self.size].1;
        let frame = framed(space.size(), w as f32 / h as f32).0;
        let frame = egui::Rect::from_center_size(space.center(), frame);
        if !self.saving() && (fit - frame.size()).abs().max_elem() > 2.0 {
            let dim = Color32::from_black_alpha(110);
            let (a, b) = (frame.min, frame.max);
            for r in [egui::Rect::from_min_max(space.min, egui::pos2(space.max.x, a.y)), egui::Rect::from_min_max(egui::pos2(space.min.x, b.y), space.max), egui::Rect::from_min_max(egui::pos2(space.min.x, a.y), egui::pos2(a.x, b.y)), egui::Rect::from_min_max(egui::pos2(b.x, a.y), egui::pos2(space.max.x, b.y))] {
                ui.painter().rect_filled(r, 0.0, dim);
            }
        }
        if !self.saving() {
            self.look_around(ui, &r, frame);
            let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("how to look round"), !self.knows, 0.4);
            if shown > 0.0 {
                let words = ui.painter().layout_no_wrap("Drag to look around, scroll to walk, right-drag to step sideways".into(), egui::FontId::proportional(14.0), Color32::WHITE.gamma_multiply(shown));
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
        let [w, h] = SIZES[self.size].1;
        let (frame, taller) = framed(space.size(), w as f32 / h as f32);
        // (as sharp as the screen, up to what keeps up)
        let scale = ctx.pixels_per_point().min(1280.0 / frame.x.max(1.0));
        let full = [space.width(), space.height()].map(|s| ((s * scale) as u32).max(64));
        if full != self.asked_for && self.changed.is_none() {
            self.touch(false);
        }
        let Some(since) = self.changed else { return };
        let settled = !self.moving || since.elapsed() > Duration::from_millis(180);
        let size = if settled { full } else { full.map(|s| s.div_ceil(3)) };
        let mut camera = self.camera.clone();
        camera.fov = (((camera.fov.to_radians() * 0.5).tan() * taller).atan() * 2.0).to_degrees();
        let w = Wish { camera, light: self.light(), ceiling: self.ceiling, gain: self.brighter.exp2(), size, samples: if settled { 192 } else { 2 }, moving: !settled, save: None };
        let _ = self.ask.send(Ask::Draw(Box::new(w)));
        self.asked_for = full;
        if settled {
            (self.changed, self.moving) = (None, false);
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

/// A name with the number at the other end, and the slider under them.
fn slider(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, unit: &str, decimals: usize) -> bool {
    ui.add_space(4.0);
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 18.0), Layout::left_to_right(Align::Center), |ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| hint(ui, &format!("{:.*}{unit}", decimals, *value)));
    });
    ui.spacing_mut().slider_width = WIDE;
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.add(egui::Slider::new(value, range).show_value(false).step_by(0.1_f64.powi(decimals as i32)))
    })
    .inner
    .changed()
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
        egui::Panel::right("controls").resizable(false).exact_size(WIDE + 2.0 * EDGE).frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
            egui::Panel::bottom("finish").resizable(false).frame(egui::Frame::NONE.fill(c.panel).inner_margin(pad(EDGE, 16.0))).show(ui, |ui| self.finish(ui));
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(pad(EDGE, 4.0)).show(ui, |ui| ui.add_enabled_ui(!self.saving(), |ui| self.controls(ui)));
                });
            });
        });
        let frame = egui::Frame::NONE.fill(style::NIGHT);
        let space = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            let space = ui.available_rect_before_wrap();
            self.stage(ui);
            space
        });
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
}
