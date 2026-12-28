//! The page of controls: view, time of day, size and quality.

use crate::{codec, film, look, place, sun};
use crate::look::{Backdrop, Post};
use crate::trace::{self, Cut, Shape};
use glam::Vec3;
use crate::studio::Ask;
use crate::style::{self, button, colours, heading, hint, strong, WIDE};
use eframe::egui::{self, Align, Layout, RichText};
use super::{App, EDGE};
use super::desk::{CONTROLS, MOST_SECONDS};
use super::stage::SAMPLES_AT_REST;
use super::widgets::{line_edit, pad, signed, slider, trouble};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// What the live picture can be stopped at, to pick from.
const LIVE_SAMPLES: [u32; 7] = [8, 15, 32, 64, 128, SAMPLES_AT_REST, 512];

/// A name, and what goes at the other end.
fn shape_name(s: Shape) -> &'static str {
    match s {
        Shape::Usual => "As the eye sees",
        Shape::Upright => "Walls upright",
        Shape::Flat => "Flat (no perspective)",
    }
}

pub(super) fn plain_row<R>(ui: &mut egui::Ui, name: &str, end: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 34.0), Layout::left_to_right(Align::Center), |ui| {
        ui.label(name);
        ui.with_layout(Layout::right_to_left(Align::Center), end).inner
    })
    .inner
}

/// Times to see it at, and how high the sun is then; by day, wherever is good.
const TIMES: [(&str, f32); 3] = [("Day", 0.0), ("Dusk", sun::DUSK), ("Night", sun::NIGHT)];

impl App {
    /// The settings.
    pub(super) fn side(&mut self, ui: &mut egui::Ui) {
        let was = self.tab;
        egui::Frame::NONE.inner_margin(egui::Margin { left: EDGE as i8, right: EDGE as i8, top: 6, bottom: 0 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                style::tabs(ui, &mut self.tab, &[if self.reel.on { "Video" } else { "Picture" }, "Lights", "Materials", "Props"], WIDE - 26.0 - 10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.panel_menu(ui, CONTROLS));
            });
        });
        ui.add(egui::Separator::default().spacing(0.0));
        if self.tab != was && self.armed_for_click() {
            // (gone to another page: never mind what was to be put down)
            self.put_away();
            self.decal_click = None;
        }
        let tab = self.tab;
        egui::ScrollArea::vertical().id_salt(("page", tab)).auto_shrink(false).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(pad(EDGE, 4.0)).show(ui, |ui| match tab {
                1 => self.lights_page(ui),
                2 => self.materials_page(ui),
                3 => self.props_page(ui),
                _ => self.controls(ui),
            });
        });
    }

    /// A part of the settings that folds, and stays as it was left.
    fn part(&mut self, ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut App, &mut egui::Ui)) {
        let folded = self.desk.folded.iter().position(|f| f == name);
        if style::fold(ui, name, folded.is_none()) {
            match folded {
                Some(i) => _ = self.desk.folded.remove(i),
                None => self.desk.folded.push(name.into()),
            }
        }
        if folded.is_none() {
            ui.push_id(name, |ui| add(self, ui));
            ui.add_space(8.0);
        }
        ui.add(egui::Separator::default().spacing(2.0));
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
        if self.reel.on {
            self.part(ui, "Camera move", App::moves);
            self.part(ui, "Timing", App::timing);
            self.part(ui, "Through the video", App::through_the_film);
            self.part(ui, "File", App::output);
        }
        self.part(ui, "Camera", |app, ui| {
            app.views_and_lens(ui);
            app.section_controls(ui);
        });
        self.part(ui, "Daylight", |app, ui| {
            app.time_of_day(ui);
            app.weather_controls(ui);
        });
        self.part(ui, "Look", |app, ui| {
            app.look_controls(ui);
            app.backdrop_controls(ui);
        });
        if !self.reel.on {
            self.part(ui, "File", |app, ui| {
                app.output(ui);
                app.passes_switch(ui);
                app.other_saves(ui);
            });
        }
        self.part(ui, "Live picture", |app, ui| {
            app.live_controls(ui);
            app.gpu_choice(ui);
        });
        ui.add_space(12.0);
    }

    /// A cut through the model, to see inside: from above (a plan) or from the front (what's between the camera and the plane
    /// goes), and how far in.
    fn section_controls(&mut self, ui: &mut egui::Ui) {
        let Some((lo, hi)) = self.seen().map(|s| s.extent()).filter(|(lo, hi)| lo.x <= hi.x) else { return };
        let mut on = self.camera.cut.is_some();
        plain_row(ui, "Cut through the model", |ui| {
            style::says(style::switch(ui, &mut on, "Cut through the model"), "A section: part of the model is cut away so you can see inside. Walls and floors that are cut are filled in. The model itself isn't changed.");
        });
        let level = |c: &trace::Camera| (c.eye - c.target).with_z(0.0).try_normalize().unwrap_or(Vec3::NEG_Y);
        // how far along `toward` the model reaches, either way
        let span = |toward: Vec3| (0..8).map(|i| toward.dot(Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        let mut cut = match (on, self.camera.cut) {
            (false, _) => None,
            (true, Some(c)) => Some(c),
            // (to begin with, from above at a person's height, or the middle of a low model)
            (true, None) => Some(Cut { toward: Vec3::Z, at: (lo.z + 1.5).min((lo.z + hi.z) * 0.5) }),
        };
        if let Some(c) = &mut cut {
            let mut above = c.toward == Vec3::Z;
            plain_row(ui, "Cut", |ui| {
                ui.selectable_value(&mut above, true, "From above");
                ui.selectable_value(&mut above, false, "From the front");
            });
            let toward = if above { Vec3::Z } else { level(&self.camera) };
            if toward != c.toward {
                let (a, b) = span(toward);
                *c = Cut { toward, at: (a + b) * 0.5 };
            }
            let (a, b) = span(toward);
            let mut part = ((c.at - a) / (b - a).max(1e-3)).clamp(0.0, 1.0);
            if slider(ui, if above { "Height" } else { "How far in" }, &mut part, 0.0..=1.0, 0.005, |v| format!("{:.0}%", v * 100.0)) {
                c.at = a + part * (b - a);
            }
        }
        if cut != self.camera.cut {
            self.camera.cut = cut;
            self.touch(false);
        }
    }

    /// Whether a saved picture has its passes beside it, for finishing in another program.
    fn passes_switch(&mut self, ui: &mut egui::Ui) {
        if self.reel.on {
            return;
        }
        let mut on = self.post.passes;
        plain_row(ui, "Save the passes too", |ui| {
            style::says(style::switch(ui, &mut on, "Save the passes too"), "Beside the picture: an OpenEXR of its light (high range, before the film look) with depth, normals, color and material and object ids; and pictures of the depth, the normals and the ids. For finishing in another program.");
        });
        if on != self.post.passes {
            self.post.passes = on;
        }
        ui.add_space(8.0);
    }

    /// The sky to pick: clear, a few clouds, cloudy or overcast. Both the sky and the light change to match. A model that
    /// came with its own picture of the sky is lit by that instead, unless it's set aside here (#50).
    fn weather_controls(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Sky and weather");
        ui.add_space(2.0);
        if self.sky_controls(ui) {
            return;
        }
        if self.has_sky {
            let mut own = !self.drawn_sky;
            const SAYS: &str = "The model came with a picture of the sky (an HDRI). It lights the scene: the sky, the sun and the reflections. Turn it off to set the weather here instead.";
            if style::row(ui, &self.art.sun, "The model's own sky", |ui| style::says(style::switch(ui, &mut own, "The model's own sky"), SAYS)).changed() {
                self.drawn_sky = !own;
                self.touch(true);
            }
            if own {
                style::hint(ui, "The weather here is set aside while it lights the scene.");
                ui.add_space(4.0);
            }
        }
        let now = self.weather.nearest();
        ui.add_enabled_ui(!self.has_sky || self.drawn_sky, |ui| ui.horizontal_wrapped(|ui| {
            for (i, (name, w)) in crate::weather::SKIES.iter().enumerate() {
                if style::says(button(ui, None, name, i == now, None), "The sky and the light in the scene change to match.").clicked() {
                    // (how hazy it is far off is set by itself)
                    self.weather = crate::weather::Weather { clear: self.weather.clear, ..*w };
                    self.touch(true);
                }
            }
        }));
    }

    /// Finishing touches over the picture, changing nothing in the scene: warmth, contrast, a gentle bloom.
    fn look_controls(&mut self, ui: &mut egui::Ui) {
        let mut moved = false;
        moved |= slider(ui, "Warmth", &mut self.post.warmth, -1.0..=1.0, 0.02, |v| if v.abs() < 0.03 { "Neutral".into() } else if v > 0.0 { format!("Warm {:.0}%", v * 100.0) } else { format!("Cool {:.0}%", -v * 100.0) });
        moved |= slider(ui, "Contrast", &mut self.post.contrast, -1.0..=1.0, 0.02, signed);
        moved |= slider(ui, "Bloom", &mut self.post.bloom, 0.0..=1.0, 0.01, |v| if v < 0.005 { "Off".into() } else { format!("{:.0}%", v * 100.0) });
        if moved {
            self.touch(true);
        }
        if !self.post.neutral() && style::says(button(ui, None, "Reset the look", false, Some(WIDE)), "Warmth, contrast and bloom back to the middle").clicked() {
            // (what's behind the model isn't part of the look)
            self.post = Post { backdrop: self.post.backdrop.clone(), passes: self.post.passes, watercolor: self.post.watercolor, paint: self.post.paint, ..Default::default() };
            self.touch(false);
        }
        if self.post.watercolor {
            self.paint_controls(ui);
        }
    }

    /// How the watercolor is painted.
    fn paint_controls(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        heading(ui, "Watercolor");
        let p = &mut self.post.paint;
        let mut moved = false;
        for (name, v, none, says) in [
            ("Lines", &mut p.lines, "None", "How dark the lines round things are"),
            ("Wash", &mut p.wash, "None", "How far the paint runs: more is looser, with less detail"),
            ("Color", &mut p.color, "Ink", "How strong the colors are, from ink and gray wash to vivid"),
            ("Texture", &mut p.texture, "Smooth", "The grain of the paper, and darker paint at the edge of a wash"),
        ] {
            let r = ui.scope(|ui| slider(ui, name, v, 0.0..=crate::watercolor::MOST, 0.01, |v| if v < 0.005 { none.into() } else { format!("{:.0}%", v * 100.0) }));
            moved |= r.inner;
            style::says(r.response, says);
        }
        if moved {
            self.touch(true);
        }
        if self.post.paint != Default::default() && style::says(button(ui, None, "Reset the watercolor", false, Some(WIDE)), "Lines, wash, color and texture back to 100%").clicked() {
            self.post.paint = Default::default();
            self.touch(false);
        }
    }

    /// What's behind the model where the camera sees open sky: the sky, nothing (for a see-through .png), a colour, or a photo.
    fn backdrop_controls(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Behind the model");
        ui.add_space(2.0);
        let was = self.post.backdrop.clone();
        let mut back = was.clone();
        let kind = |b: &Backdrop| match b {
            Backdrop::Sky => "The sky",
            Backdrop::Clear => "Nothing (see-through)",
            Backdrop::Colour(_) => "A color",
            Backdrop::Photo(_) => "A picture",
        };
        plain_row(ui, "Behind", |ui| {
            let r = egui::ComboBox::from_id_salt("backdrop").width(170.0).selected_text(kind(&back)).show_ui(ui, |ui| {
                for b in [Backdrop::Sky, Backdrop::Clear, Backdrop::Colour([255; 3])] {
                    let on = std::mem::discriminant(&b) == std::mem::discriminant(&back);
                    if ui.selectable_label(on, kind(&b)).clicked() && !on {
                        back = b;
                    }
                }
                if ui.selectable_label(matches!(back, Backdrop::Photo(_)), "A picture…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_file() {
                        match look::photo(&p) {
                            Ok(_) => back = Backdrop::Photo(p),
                            Err(e) => self.note = Some(super::Note::Trouble(e)),
                        }
                    }
                }
            });
            style::says(r.response, "What shows where the sky would be. The sky still lights the scene, and is still seen in reflections and through windows.");
        });
        match &mut back {
            Backdrop::Colour(c) => {
                plain_row(ui, "Color", |ui| {
                    ui.color_edit_button_srgb(c);
                });
            }
            Backdrop::Photo(p) => hint(ui, &format!("{} fills the picture.", p.file_name().unwrap_or_default().to_string_lossy())),
            Backdrop::Clear => hint(ui, "Save the picture as a .png to keep it see-through."),
            Backdrop::Sky => {}
        }
        if !back.is_sky() {
            hint(ui, "Films and 360° panoramas keep the sky.");
        }
        if back != was {
            self.post.backdrop = back;
            self.touch(false);
        }
    }

    /// How long the picture on the screen is left to get better, and whether it follows the model's file. Not for saved pictures.
    fn live_controls(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        let mut samples = self.desk.live_samples;
        plain_row(ui, "Stop at", |ui| {
            let mut all: Vec<u32> = LIVE_SAMPLES.to_vec();
            if !all.contains(&samples) {
                all.push(samples);
                all.sort_unstable();
            }
            let name = |n: u32| if n == SAMPLES_AT_REST { format!("{n} samples (usual)") } else { format!("{n} samples") };
            let r = egui::ComboBox::from_id_salt("live samples").width(150.0).selected_text(name(samples)).show_ui(ui, |ui| {
                for n in all {
                    ui.selectable_value(&mut samples, n, name(n));
                }
            });
            style::says(r.response, "The picture on the screen stops getting cleaner here. Fewer is quicker, more is cleaner.");
        });
        let mut seconds = self.desk.live_seconds as f32;
        if slider(ui, "Time limit", &mut seconds, 0.0..=60.0, 1.0, |v| if v < 0.5 { "None".into() } else { format!("{v:.0} s") }) {
            changed = true;
        }
        let mut follow = self.desk.follow;
        plain_row(ui, "Redraw when the model is saved", |ui| {
            style::says(style::switch(ui, &mut follow, "Redraw when the model is saved"), "Save in SketchUp, and the picture is drawn again. Changes you made here are kept.");
        });
        if samples != self.desk.live_samples {
            (self.desk.live_samples, changed) = (samples, true);
        }
        if changed {
            self.desk.live_seconds = (seconds.round() as u32).min(MOST_SECONDS);
        }
        if follow != self.desk.follow {
            self.desk.follow = follow;
            self.follow_as_set();
        }
        hint(ui, "Only for the picture on the screen. Saved pictures use Draft, Good or Best.");
        if changed {
            self.touch(false);
        }
    }

    /// The views the model came with, and how wide the lens is.
    fn views_and_lens(&mut self, ui: &mut egui::Ui) {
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
        self.save_several(ui);
        if let Some(i) = to {
            // (a view is a place to stand; the lens's shape is kept)
            let shape = self.camera.shape;
            (self.camera, self.view) = (self.views[i].1.clone(), Some(i));
            self.camera.shape = shape;
            // (it stays the time of day it is)
            if self.time() == 0 && !self.place.real {
                self.find_sun();
            } else {
                self.touch(false);
            }
        }
        if slider(ui, "Width", &mut self.camera.fov, 15.0..=90.0, 1.0, |v| format!("{v:.0}°")) {
            self.touch(true);
        }
        self.lens_shape(ui);
        let on = plain_row(ui, "Thirds", |ui| style::says(style::switch(ui, &mut self.desk.thirds, "Thirds"), "Lines over the picture at a third and two thirds of it, to compose by. They're never in what's saved."));
        if on.changed() {
            self.keep_desk();
        }
        self.focus_controls(ui);
        self.my_views(ui);
    }

    /// As the eye sees, with walls kept upright, or flat for plans and elevations.
    fn lens_shape(&mut self, ui: &mut egui::Ui) {
        let mut shape = self.camera.shape;
        plain_row(ui, "Shape", |ui| {
            let r = egui::ComboBox::from_id_salt("lens shape").width(150.0).selected_text(shape_name(shape)).show_ui(ui, |ui| {
                for s in [Shape::Usual, Shape::Upright, Shape::Flat] {
                    ui.selectable_value(&mut shape, s, shape_name(s));
                }
            });
            style::says(r.response, "Walls upright: tall things don't lean, however you tip the camera. Flat: no perspective, for plans and elevations. It starts where the camera stands, so stand outside the building for an elevation, or above it for a plan.");
        });
        if shape != self.camera.shape {
            self.camera.shape = shape;
            self.touch(false);
        }
    }

    /// Tick some of the views and save them all at once, in whatever light it is now.
    fn save_several(&mut self, ui: &mut egui::Ui) {
        let all = self.views.len() + self.mine.len();
        if all < 2 || self.reel.on {
            return;
        }
        self.ticked.resize(all, true);
        egui::CollapsingHeader::new("Save several views").show_unindented(ui, |ui| {
            // (the model's, then the ones saved here)
            for (i, (name, _)) in self.views.iter().chain(&self.mine).enumerate() {
                ui.checkbox(&mut self.ticked[i], name.as_str());
            }
            let n = self.ticked.iter().filter(|t| **t).count();
            let said = match n {
                0 => "Tick the views to save".to_string(),
                1 => "Save 1 picture…".to_string(),
                n => format!("Save {n} pictures…"),
            };
            let r = ui.add_enabled_ui(n > 0 && !self.waiting, |ui| style::says(button(ui, Some(&self.art.save), &said, false, Some(ui.available_width())), "One picture of each, in a folder you choose, named after the view. It is lit as it is now, so set the time of day first."));
            if r.inner.clicked() {
                self.save_views();
            }
        });
    }

    /// Day, dusk or night, where the sun is, and how bright and hazy. For a model that's somewhere on Earth, the sun is the
    /// real one there, at a date and a time of day (SketchCraft #841); Day, Dusk and Night are then times of that day.
    fn time_of_day(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        let spot = self.place.spot();
        let real = spot.is_some() && self.place.real;
        ui.horizontal(|ui| {
            // (as tall without the button, so nothing moves under the pointer)
            ui.set_min_height(34.0);
            ui.label(RichText::new("Time of day").font(strong(15.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if (real || self.time() == 0) && style::says(button(ui, Some(&self.art.sun), "Find a good spot", false, None), if real { "Leaves the real sun: the sun goes where it looks good in this view. \"Use the real sun\" brings it back." } else { "Finds a place for the sun that looks good in this view." }).clicked() {
                    self.place.real = false;
                    self.find_sun();
                }
            });
        });
        let mut time = self.time();
        if style::choose(ui, &mut time, &TIMES.map(|t| t.0)) {
            self.brighter = 0.0;
            if let Some(spot) = spot.filter(|_| real) {
                let day = self.place.date();
                self.place.hours = place::times(&spot, day, place::zone(spot.lon, place::local_offset()))[time];
                self.follow_real();
                if time > 0 {
                    self.lamps = true;
                }
                self.touch(false);
            } else if time == 0 {
                self.find_sun();
            } else {
                (self.sun[1], self.lamps) = (TIMES[time].1, true);
                self.touch(false);
            }
        }
        self.real_sun(ui, spot, real);
        if style::sky(ui, &mut self.sun) {
            // (moving the sun by hand is leaving the real one)
            self.place.real = false;
            self.touch(true);
        }
        if slider(ui, "Brightness", &mut self.brighter, -3.0..=3.0, 0.1, signed) {
            self.touch(true);
        }
        let haze = ui.scope(|ui| slider(ui, "Haze", &mut self.haze, 0.0..=100.0, 1.0, |v| format!("{v:.0}%")));
        style::says(haze.response, "Dust in the air, which shows light passing through it: shafts of sun through a window, and the beams of lamps and spotlights. They're brightest looking toward the light.");
        if haze.inner {
            self.touch(true);
        }
        let mut far = (1.0 - self.weather.clear) * 100.0;
        let moved = ui.scope(|ui| slider(ui, "Far haze", &mut far, 0.0..=100.0, 1.0, |v| if v < 0.5 { "None".into() } else { format!("{v:.0}%") }));
        style::says(moved.response, "How much things far off fade into the air: trees, hills and the houses down the street. Less keeps their colors rich.");
        if moved.inner {
            self.weather.clear = (1.0 - far / 100.0).clamp(0.0, 1.0);
            self.touch(true);
        }
        if self.roofless && style::row(ui, &self.art.ceiling, "Ceiling", |ui| style::says(style::switch(ui, &mut self.ceiling, "Ceiling"), "This room was drawn without one. From above, you always see in.")).changed() {
            self.touch(false);
        }
        self.location_controls(ui);
    }

    /// Where the sun comes from: the model's place and a date and time, or where it was put by hand.
    fn real_sun(&mut self, ui: &mut egui::Ui, spot: Option<place::Spot>, real: bool) {
        let Some(spot) = spot else {
            ui.horizontal_wrapped(|ui| {
                hint(ui, "No location set.");
                if style::says(button(ui, None, "Set location…", false, None), "Say where the model is, and the sun is the real one there, at the time you choose.").clicked() {
                    self.loc_open = Some(true);
                }
            });
            return;
        };
        if !real {
            ui.horizontal_wrapped(|ui| {
                hint(ui, "The sun is where it was put.");
                if style::says(button(ui, None, "Use the real sun", false, None), format!("The sun for {}, at the date and time below.", spot.said())).clicked() {
                    self.place.real = true;
                    self.follow_real();
                    self.touch(false);
                }
            });
            return;
        }
        let from = if self.place.own.is_some() { "set here" } else { "from the model" };
        let r = ui.add(egui::Label::new(RichText::new(format!("Sun for {} ({from})", spot.said())).color(colours(ui).muted)).wrap());
        style::aloud(ui, &r);
        let (mut day, mut moved) = (self.place.date(), false);
        ui.horizontal(|ui| {
            ui.label("Date");
            moved |= ui.add(egui::DragValue::new(&mut day.day).range(1..=place::days_in(day.year, day.month))).changed();
            let mut month = day.month as usize - 1;
            moved |= egui::ComboBox::from_id_salt("month").width(64.0).selected_text(MONTHS[month]).show_index(ui, &mut month, 12, |i| MONTHS[i]).changed();
            day.month = month as u32 + 1;
            moved |= ui.add(egui::DragValue::new(&mut day.year).range(1900..=2100)).changed();
            if self.place.date.is_some() && style::says(button(ui, None, "Today", false, None), "Back to today's date.").clicked() {
                (self.place.date, moved) = (None, true);
                day = self.place.date();
            }
        });
        if moved {
            day.day = day.day.min(place::days_in(day.year, day.month));
            self.place.date = Some(day);
        }
        moved |= slider(ui, "Time", &mut self.place.hours, 0.0..=23.99, 1.0 / 12.0, place::clock);
        if moved {
            self.follow_real();
            self.touch(true);
        }
    }

    /// Setting where the model is, here: the file it came from is never written to.
    fn location_controls(&mut self, ui: &mut egui::Ui) {
        let open = self.loc_open.take();
        egui::CollapsingHeader::new("Location").id_salt("location").open(open).show_unindented(ui, |ui| {
            let said = match (self.place.own, self.place.file) {
                (Some(_), Some(_)) => "Set here, in place of the one the model has. The model's file isn't changed.",
                (Some(_), None) => "Set here. The model's file isn't changed.",
                (None, Some(_)) => "This is the model's own location. Set another here if you like.",
                (None, None) => "The model doesn't say where it is. Say where, and the sun is the real one there.",
            };
            hint(ui, said);
            ui.add_space(2.0);
            let mut enter = false;
            for (text, name, what) in [(&mut self.loc.0, "Latitude", "Latitude, like -23.5614 (or paste \"latitude, longitude\" here)"), (&mut self.loc.1, "Longitude", "Longitude, like -46.6559")] {
                let r = ui.add(line_edit(text).hint_text(what));
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
                enter |= r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            }
            let turned = slider(ui, "North", &mut self.loc.2, 0.0..=359.0, 1.0, |v| format!("{v:.0}°"));
            hint(ui, "North: how far true north is turned clockwise from the model's Y (green) axis, seen from above. 0 means Y points north.");
            ui.horizontal_wrapped(|ui| {
                let set = style::says(button(ui, None, "Set location", false, None), "The sun is the real one for this place. Latitude and longitude are in degrees; west and south are minus.").clicked();
                if set || enter || (turned && place::parse(&self.loc.0, &self.loc.1).is_ok()) {
                    self.apply_location();
                }
                if self.place.own.is_some() {
                    let (name, says) = if self.place.file.is_some() { ("Use the model's location", "Goes back to where the model says it is.") } else { ("Clear the location", "The model is then without a location, as it came.") };
                    if style::says(button(ui, None, name, false, None), says).clicked() {
                        self.place.clear();
                        self.sync_place();
                        self.touch(false);
                    }
                }
            });
            if let Some(e) = self.loc_error.clone() {
                trouble(ui, &self.art, &e);
            }
            hint(ui, "There's no map here: type or paste the numbers. SketchCraft can show them for a place.");
        });
    }

    /// The boxes say where the model is.
    fn apply_location(&mut self) {
        match place::parse(&self.loc.0, &self.loc.1) {
            Err(e) => self.loc_error = Some(e),
            Ok((lat, lon)) => {
                let spot = place::Spot { lat, lon, north: sketchcraft::geo::norm_north(f64::from(self.loc.2)) };
                if self.place.spot() == Some(spot) {
                    self.place.real = true;
                } else {
                    self.place.set(spot);
                }
                self.sync_place();
                self.touch(false);
            }
        }
    }

    /// What is made: for a film, MP4 or GIF; then how big, and how well.
    fn output(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        let film = self.reel.on;
        if film {
            let mut kind = usize::from(self.reel.gif);
            style::choose(ui, &mut kind, &["MP4 video", "GIF"]);
            self.reel.gif = kind == 1;
            if !self.reel.gif {
                self.codec_choice(ui);
                self.rate_choice(ui);
            }
        }
        if film && self.reel.gif {
            style::row(ui, &self.art.size, "Video size", |ui| hint(ui, "640 × 360"));
        } else {
            self.size_choice(ui);
        }
        self.quality_choice(ui);
        ui.add_space(12.0);
    }

    /// How many pictures a second.
    fn rate_choice(&mut self, ui: &mut egui::Ui) {
        let mut which = film::FRAME_RATES.iter().position(|r| *r == self.reel.film.fps).unwrap_or(0);
        let names = film::FRAME_RATES.map(|r| format!("{r:.0} fps"));
        ui.scope(|ui| style::choose(ui, &mut which, &names.each_ref().map(String::as_str)))
            .response
            .on_hover_text("Pictures a second: 24 looks like the cinema, 30 like TV, 60 is the smoothest. More takes longer to make.");
        self.reel.film.fps = film::FRAME_RATES[which];
    }

    /// Which encoder packs the MP4: H.264 to play everywhere, or AV1 for patent-free, smaller files.
    fn codec_choice(&mut self, ui: &mut egui::Ui) {
        let mut which = usize::from(self.reel.codec == codec::Codec::Av1);
        ui.scope(|ui| style::choose(ui, &mut which, &["H.264", "AV1"]))
            .response
            .on_hover_text("H.264 plays on every phone, computer and app. AV1 is patent-free and makes smaller files, but some older devices can't play it.");
        self.reel.codec = if which == 1 { codec::Codec::Av1 } else { codec::Codec::H264 };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::Light;
    use glam::Vec3;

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

    /// Setting a place by hand: the boxes are read, the sun goes to the real one, and what's wrong is said.
    #[test]
    fn a_place_set_by_hand_is_the_real_sun_and_a_mistake_is_said() {
        if crate::trace::Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let ctx = egui::Context::default();
        let (tx, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, crate::studio::start(move |t| tx.send(t).is_ok()), told);
        let free = app.sun;
        app.loc = ("91".into(), "0".into(), 0.0);
        app.apply_location();
        assert!(app.loc_error.as_deref().is_some_and(|e| e.contains("Latitude")) && app.place.spot().is_none() && app.sun == free);
        // a pasted pair in either box, and north turned by 15
        app.loc = ("-23.5614, -46.6559".into(), String::new(), 15.0);
        app.place.date = Some(place::Date { year: 2026, month: 6, day: 21 });
        app.apply_location();
        assert!(app.loc_error.is_none() && app.place.real && app.loc.0 == "-23.5614" && app.loc.1 == "-46.6559");
        let spot = place::Spot { lat: -23.5614, lon: -46.6559, north: 15.0 };
        assert_eq!(app.place.own, Some(spot));
        assert_eq!(app.sun, place::sun_at(&spot, app.place.date(), 13.0, place::zone(spot.lon, place::local_offset())));
        // a later time of day moves it; clearing it goes back to a model that doesn't say
        app.place.hours = 17.0;
        app.follow_real();
        assert_ne!(app.sun, place::sun_at(&spot, app.place.date(), 13.0, place::zone(spot.lon, place::local_offset())));
        app.place.clear();
        app.sync_place();
        assert!(app.place.spot().is_none() && app.loc.0.is_empty());
    }
}
