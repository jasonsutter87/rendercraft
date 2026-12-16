//! The window: the picture, drawn as you look around in it, and the few things worth changing beside it.

use crate::studio::{self, Ask, Tell, Wish};
use crate::sun;
use crate::trace::{Camera, Light};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, TextureHandle, TextureOptions};
use glam::{Quat, Vec3};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

const SIZES: [(&str, [u32; 2]); 4] = [("1280 × 720", [1280, 720]), ("1920 × 1080", [1920, 1080]), ("2560 × 1440", [2560, 1440]), ("3840 × 2160", [3840, 2160])];
/// Of the controls.
const WIDE: f32 = 224.0;
const QUALITIES: [(&str, u32); 3] = [("Draft", 8), ("Good", 32), ("Best", 128)];

struct App {
    ask: Sender<Ask>,
    told: Receiver<Tell>,
    name: Option<String>,
    opening: bool,
    views: Vec<(String, Camera)>,
    view: usize,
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
    note: Option<(String, bool)>,
    /// something changed: when, and whether it still is changing
    changed: Option<Instant>,
    moving: bool,
    asked_for: [u32; 2],
}

pub fn open(model: Option<PathBuf>) -> anyhow::Result<()> {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 760.0]).with_min_inner_size([760.0, 480.0]).with_drag_and_drop(true).with_icon(icon()), ..Default::default() };
    eframe::run_native("RenderCraft", options, Box::new(|cc| {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let (tx, told) = std::sync::mpsc::channel();
        let ctx = cc.egui_ctx.clone();
        let ask = studio::start(move |t| {
            let heard = tx.send(t).is_ok();
            ctx.request_repaint();
            heard
        });
        let mut app = App {
            ask, told, name: None, opening: false, views: vec![], view: 0,
            camera: Camera { eye: Vec3::ZERO, target: Vec3::Y, fov: 45.0, lens: 0.0, focus: None },
            sun: [135.0, 35.0], brighter: 0.0, lamps: true, roofless: false, ceiling: true, size: 1, quality: 1,
            picture: None, progress: None, note: None, changed: None, moving: false, asked_for: [0, 0],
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
        (self.opening, self.note, self.picture, self.name) = (true, None, None, None);
        let _ = self.ask.send(Ask::Open(path));
    }

    fn pick(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Models", &["sketchcraft", "skp", "fbx", "obj"]).pick_file() {
            self.load(p);
        }
    }

    fn light(&self) -> Light {
        Light { sun: sun::toward(self.sun[0], self.sun[1]), lamps: self.lamps, ..Default::default() }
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
                    (self.name, self.views, self.view, self.opening) = (Some(name), views, 0, false);
                }
                Tell::Sun(to) => {
                    self.sun = [to.x.atan2(to.y).to_degrees().rem_euclid(360.0).round(), to.z.asin().to_degrees().round()];
                    self.touch(false);
                }
                Tell::Drawn(picture) => {
                    let size = [picture.width() as usize, picture.height() as usize];
                    let img = egui::ColorImage::from_rgb(size, picture.as_raw());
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
                Tell::Saved(to) => (self.note, self.progress) = (Some((format!("Saved {}", to.file_name().unwrap_or_default().to_string_lossy()), false)), None),
                Tell::Trouble(what) => (self.note, self.opening, self.progress) = (Some((what, true)), false, None),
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

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.spacing_mut().slider_width = 160.0;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(self.name.as_deref().unwrap_or("RenderCraft")).size(17.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!self.saving(), egui::Button::new("Open…")).clicked() {
                    self.pick();
                }
            });
        });
        if self.name.is_none() {
            return;
        }
        ui.add_space(6.0);
        ui.add_enabled_ui(!self.saving(), |ui| {
            heading(ui, "View");
            let before = self.view;
            egui::ComboBox::from_id_salt("view").width(WIDE).selected_text(self.views.get(self.view).map_or("", |v| &v.0)).show_ui(ui, |ui| {
                for (i, v) in self.views.iter().enumerate() {
                    ui.selectable_value(&mut self.view, i, &v.0);
                }
            });
            let back = ui.small_button("Back to this view").clicked();
            if before != self.view || back {
                self.camera = self.views[self.view].1.clone();
                let _ = self.ask.send(Ask::Sun { from: self.camera.clone(), ceiling: self.ceiling });
            }
            if slider(ui, "How wide", &mut self.camera.fov, 15.0..=90.0, "°", 0) {
                self.touch(true);
            }

            heading(ui, "Light");
            let mut moved = slider(ui, "Sun comes from (0 is north)", &mut self.sun[0], 0.0..=360.0, "°", 0);
            moved |= slider(ui, "Sun height", &mut self.sun[1], 3.0..=85.0, "°", 0);
            if moved {
                self.touch(true);
            }
            if ui.button("Find a good sun").clicked() {
                let _ = self.ask.send(Ask::Sun { from: self.camera.clone(), ceiling: self.ceiling });
            }
            if ui.checkbox(&mut self.lamps, "Lamps on").changed() {
                self.touch(false);
            }
            if self.roofless && ui.checkbox(&mut self.ceiling, "Ceiling on").on_hover_text("This room was drawn without one. From above, you always see in.").changed() {
                self.touch(false);
            }
            if slider(ui, "Brightness", &mut self.brighter, -3.0..=3.0, "", 1) {
                self.touch(true);
            }

            heading(ui, "Picture");
            egui::ComboBox::from_id_salt("size").width(WIDE).selected_text(SIZES[self.size].0).show_index(ui, &mut self.size, SIZES.len(), |i| SIZES[i].0);
            ui.horizontal(|ui| {
                for (i, q) in QUALITIES.iter().enumerate() {
                    ui.selectable_value(&mut self.quality, i, q.0);
                }
            });
            ui.add_space(4.0);
            let button = egui::Button::new(RichText::new("Save picture…").size(15.0).strong().color(Color32::WHITE)).fill(Color32::from_rgb(38, 110, 200));
            if ui.add_sized([WIDE, 36.0], button).clicked() {
                self.save();
            }
        });
        if let Some((n, of, since)) = self.progress {
            ui.add(egui::ProgressBar::new(n as f32 / of as f32).desired_width(WIDE).text(time_left(n, of, since.elapsed().as_secs_f32())));
        }
        if let Some((note, bad)) = &self.note {
            ui.label(RichText::new(note).color(if *bad { Color32::from_rgb(255, 140, 120) } else { Color32::from_rgb(140, 210, 150) }));
        }
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            ui.add_space(10.0);
            ui.label(RichText::new("Drag to look around.\nScroll to walk in and out.\nRight-drag to step sideways.").small().weak());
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
        self.touch(true);
    }

    fn stage(&mut self, ui: &mut egui::Ui) {
        let space = ui.available_rect_before_wrap();
        let r = ui.allocate_rect(space, Sense::click_and_drag());
        let Some(t) = self.picture.clone() else {
            let text = if self.opening { "Opening…" } else if self.name.is_some() { "Drawing…" } else { "Open a model, or drop one here" };
            ui.painter().text(space.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(20.0), Color32::from_gray(150));
            if !self.opening && self.name.is_none() && r.clicked() {
                self.pick();
            }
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
        }
    }

    /// Asks for a new picture when something changed: quick ones while it changes, then one that is left to get better.
    fn keep_drawing(&mut self, ctx: &egui::Context, space: egui::Rect) {
        if self.name.is_none() || self.saving() {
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

fn slider<N: egui::emath::Numeric>(ui: &mut egui::Ui, name: &str, value: &mut N, range: std::ops::RangeInclusive<N>, unit: &str, decimals: usize) -> bool {
    ui.label(RichText::new(name).small().weak());
    ui.add(egui::Slider::new(value, range).suffix(unit).fixed_decimals(decimals)).changed()
}

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).strong());
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.listen(&ctx);
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf())).filter(|_| !self.saving()) {
            self.load(p);
        }
        egui::Panel::right("controls").resizable(false).exact_size(WIDE + 32.0).frame(egui::Frame::side_top_panel(&ctx.global_style()).inner_margin(egui::Margin::symmetric(16, 4))).show(ui, |ui| self.controls(ui));
        let frame = egui::Frame::NONE.fill(Color32::from_gray(18));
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
