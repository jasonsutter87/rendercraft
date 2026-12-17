//! The page of controls: view, time of day, size and quality.

use crate::{codec, sun};
use crate::studio::Ask;
use crate::style::{self, button, colours, heading, hint, strong, WIDE};
use eframe::egui::{self, Align, Layout, RichText};
use super::{App, Note, EDGE, FILM_QUALITIES, QUALITIES, SIZES};
use super::desk::CONTROLS;
use super::widgets::{pad, signed, slider};

/// Times to see it at, and how high the sun is then; by day, wherever is good.
const TIMES: [(&str, f32); 3] = [("Day", 0.0), ("Dusk", sun::DUSK), ("Night", sun::NIGHT)];

impl App {
    /// Everything beside the picture.
    pub(super) fn side(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        egui::Panel::bottom("finish").resizable(false).frame(egui::Frame::NONE.fill(c.panel).inner_margin(pad(EDGE, 16.0))).show(ui, |ui| self.finish(ui));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(c.panel)).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin { left: EDGE as i8, right: EDGE as i8, top: 14, bottom: 0 }).show(ui, |ui| {
                let mut film = usize::from(self.reel.on);
                if self.when_idle(ui, |ui| style::choose(ui, &mut film, &["Picture", "Video"])).inner {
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

    /// Which of `TIMES` it is.
    fn time(&self) -> usize {
        if self.sun[1] >= 0.0 { 0 } else if self.sun[1] > -9.0 { 1 } else { 2 }
    }

    fn find_sun(&self) {
        let _ = self.ask.send(Ask::Sun { from: self.camera.clone(), ceiling: self.ceiling });
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        self.views_and_lens(ui);
        self.time_of_day(ui);
        self.output(ui);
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
    }

    /// Day, dusk or night, where the sun is, and how bright and hazy.
    fn time_of_day(&mut self, ui: &mut egui::Ui) {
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
        if self.roofless && style::row(ui, &self.art.ceiling, "Ceiling", |ui| style::says(style::switch(ui, &mut self.ceiling, "Ceiling"), "This room was drawn without one. From above, you always see in.")).changed() {
            self.touch(false);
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
                self.encoder_switch(ui);
            }
        }
        let size = if film { &mut self.reel.size } else { &mut self.size };
        if film && self.reel.gif {
            style::row(ui, &self.art.size, "Video size", |ui| hint(ui, "640 × 360"));
        } else {
            let name = if film { "Video size" } else { "Picture size" };
            let r = style::row(ui, &self.art.size, name, |ui| egui::ComboBox::from_id_salt("size").width(124.0).selected_text(SIZES[*size].0).show_index(ui, size, SIZES.len(), |i| SIZES[i].0));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
            style::focus(ui, &r);
        }
        let (quality, all) = if film { (&mut self.reel.quality, FILM_QUALITIES) } else { (&mut self.quality, QUALITIES) };
        ui.scope(|ui| style::choose(ui, quality, &all.map(|q| q.0))).response.on_hover_text(all[*quality].2);
        ui.add_space(12.0);
    }

    /// Whether the MP4 encoder may be used.
    fn encoder_switch(&mut self, ui: &mut egui::Ui) {
        // (Cisco asks for the switch, and for these words beside it: see codec.rs)
        let says = "It writes the MP4. It's fetched from Cisco the first time you save one, and turning this off takes it away. Its licence is in NOTICES.txt, which came with RenderCraft.";
        let r = ui.allocate_ui_with_layout(egui::vec2(WIDE, 34.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label("Cisco's encoder");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| style::switch(ui, &mut self.encoder, "Cisco's encoder")).inner
        }).inner;
        let r = style::says(r, says);
        if r.changed() {
            if let Err(e) = codec::allow(self.encoder) {
                (self.encoder, self.note) = (codec::allowed(), Some(Note::Trouble(format!("{e:#}"))));
            }
        }
        ui.label(RichText::new(codec::CREDIT).size(12.0).color(colours(ui).muted));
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
}
