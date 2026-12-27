//! Saving a picture or a film, and saying how it went.

use crate::studio::{Pan, Take, Wish};
use crate::walkthrough::Walk;
use crate::trace::Camera;
use crate::style::{self, button, colours, strong, WIDE};
use crate::trace::Dials;
use eframe::egui::{self, RichText, Sense};
use std::path::{Path, PathBuf};
use super::queue::{Job, Work};
use super::{App, Note};
use super::widgets::{image_of, trouble};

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

fn file_name(of: &Path) -> String {
    of.file_name().unwrap_or_default().to_string_lossy().into_owned()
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

impl App {
    pub(super) fn save_film(&mut self) {
        self.settle();
        self.reel.playing = None;
        let name = self.name.clone().unwrap_or_default();
        let (kind, says) = if self.reel.gif { ("gif", "GIF") } else { ("mp4", "MP4 video") };
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.{kind}")).add_filter(says, &[kind]).save_file() {
            // (what it's called says what it is)
            let to = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind)) { to } else { PathBuf::from(format!("{}.{kind}", to.display())) };
            let take = self.take_of(to);
            self.enqueue(Job { name: file_name(&take.to), of: take.frames() * take.samples, work: Work::Film(Box::new(take)) });
        }
    }

    pub(super) fn take_of(&self, to: PathBuf) -> Take {
        Take { film: self.reel.film.clone(), camera: self.camera.clone(), setup: self.setup(), ceiling: self.ceiling, size: self.out(), samples: self.samples(true), to, replace: true, codec: self.reel.codec }
    }

    pub(super) fn save(&mut self) {
        let name = self.name.clone().unwrap_or_default();
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.png")).add_filter("PNG picture", &["png"]).add_filter("JPEG picture", &["jpg", "jpeg"]).save_file() {
            // (what it's called says what it is)
            let to = if crate::studio::is_kind(&to, &["png", "jpg", "jpeg"]) { to } else { PathBuf::from(format!("{}.png", to.display())) };
            let name = file_name(&to);
            let w = self.wish_of(self.camera.clone(), to);
            self.enqueue(Job { name, of: w.samples, work: Work::Picture(Box::new(w)) });
        }
    }

    /// A picture to keep, as the window has it set, from here.
    fn wish_of(&self, camera: Camera, to: PathBuf) -> Wish {
        Wish { camera, light: self.light(), lamps: self.dials.clone(), plain: Dials::default(), coats: self.coats.clone(), post: self.post.clone(), ceiling: self.ceiling, gain: self.brighter.exp2(), size: self.shape(self.size, false).size, dpi: self.dpi(), samples: self.samples(false), seconds: None, moving: false, save: Some(to) }
    }

    /// The ticked views, each as a picture in one folder, named after the view and never over another file; as it is lit now.
    pub(super) fn save_views(&mut self) {
        // (the model's views, then the ones saved here)
        let all: Vec<&(String, Camera)> = self.views.iter().chain(&self.mine).collect();
        let chosen: Vec<usize> = (0..all.len()).filter(|i| self.ticked.get(*i) == Some(&true)).collect();
        if chosen.is_empty() {
            return;
        }
        let Some(folder) = rfd::FileDialog::new().set_title("Where to put the pictures").pick_folder() else { return };
        let files = crate::safe::view_files(&chosen.iter().map(|i| all[*i].0.as_str()).collect::<Vec<_>>(), "png");
        let wishes: Vec<Wish> = chosen.iter().zip(files).map(|(i, f)| self.wish_of(all[*i].1.clone(), crate::safe::unused(&folder, &f))).collect();
        let of = wishes.iter().map(|w| w.samples).sum();
        self.enqueue(Job { name: format!("{} pictures", wishes.len()), of, work: Work::Batch(wishes) });
    }

    /// The height of a saved panorama; it is twice as wide, so it wraps the whole way round.
    const PANO_HEIGHT: u32 = 2048;

    pub(super) fn save_pano(&mut self) {
        let name = self.name.clone().unwrap_or_default();
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}-360.html")).add_filter("Web page", &["html"]).save_file() {
            let to = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) { to } else { PathBuf::from(format!("{}.html", to.display())) };
            let samples = self.samples(false);
            let pan = Pan { camera: self.camera.clone(), setup: self.setup(), ceiling: self.ceiling, height: Self::PANO_HEIGHT, samples, to };
            self.enqueue(Job { name: file_name(&pan.to), of: samples, work: Work::Pano(Box::new(pan)) });
        }
    }

    /// The ticked views (the model's, then the ones saved here) as a walkthrough: linked panoramas in one web page.
    pub(super) fn save_walk(&mut self) {
        let all: Vec<&(String, Camera)> = self.views.iter().chain(&self.mine).collect();
        let places: Vec<(String, Camera)> = all.iter().enumerate().filter(|(i, _)| self.ticked.get(*i) == Some(&true)).map(|(_, v)| (*v).clone()).collect();
        if places.len() < 2 || places.len() > crate::walk::MOST_PLACES {
            self.note = Some(Note::Trouble(format!("Tick from 2 to {} views under Save several views: a walkthrough goes between them.", crate::walk::MOST_PLACES)));
            return;
        }
        let name = self.name.clone().unwrap_or_default();
        if let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}-walkthrough.html")).add_filter("Web page", &["html"]).save_file() {
            let to = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case("html")) { to } else { PathBuf::from(format!("{}.html", to.display())) };
            let walk = Walk { name, places, setup: self.setup(), ceiling: self.ceiling, height: crate::walk::USUAL_HEIGHT, samples: self.samples(false), to, replace: true };
            self.enqueue(Job { name: file_name(&walk.to), of: walk.work(), work: Work::Walk(Box::new(walk)) });
        }
    }

    /// In a corner of the picture: what's being saved, or how it went. Nothing otherwise.
    pub(super) fn saving_card(&mut self, ctx: &egui::Context, free: egui::Rect, c: style::Colours) {
        if self.progress.is_none() && self.note.is_none() {
            return;
        }
        egui::Area::new(egui::Id::unique("how saving goes")).order(egui::Order::Middle).pivot(egui::Align2::RIGHT_BOTTOM).fixed_pos(free.max).fade_in(false).show(ctx, |ui| {
            egui::Frame::NONE.fill(c.panel).stroke(egui::Stroke::new(1.0, c.border)).corner_radius(10.0).inner_margin(16.0).show(ui, |ui| {
                ui.set_width(WIDE);
                self.finish(ui);
            });
        });
    }

    /// Saving, and how it went.
    pub(super) fn finish(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        match &self.note {
            Some(Note::Saved(to)) => {
                ui.horizontal(|ui| {
                    ui.add(image_of(&self.art.done, 18.0, "Done").tint(c.good));
                    let r = ui.add(egui::Label::new(RichText::new(format!("Saved {}", to.file_name().unwrap_or_default().to_string_lossy())).color(c.good)).truncate());
                    style::aloud(ui, &r);
                });
                if button(ui, None, "Show it in its folder", false, Some(WIDE)).clicked() {
                    show_file(to);
                }
            }
            Some(Note::SavedMany(all)) if !all.is_empty() => {
                ui.horizontal(|ui| {
                    ui.add(image_of(&self.art.done, 18.0, "Done").tint(c.good));
                    ui.add(egui::Label::new(RichText::new(if all.len() == 1 { "Saved 1 picture".to_string() } else { format!("Saved {} pictures", all.len()) }).color(c.good)).truncate());
                });
                if button(ui, None, "Show them in their folder", false, Some(WIDE)).clicked() {
                    show_file(&all[0]);
                }
            }
            Some(Note::Said(what)) => {
                let r = ui.label(what.as_str());
                style::aloud(ui, &r);
            }
            Some(Note::Trouble(what)) if self.name.is_some() => {
                trouble(ui, &self.art, what);
            }
            _ => {}
        }
        let saving = self.progress;
        if let Some((n, of, since)) = saving {
            ui.horizontal(|ui| {
                ui.add(image_of(&self.art.raccoon, 64.0, "The raccoon at work"));
                ui.vertical(|ui| {
                    ui.add_space(12.0);
                    let said = if self.stopping { "Stopping…".into() } else { time_left(n, of, since.elapsed().as_secs_f32()) };
                    ui.label(RichText::new(said).font(strong(15.0)));
                    if let Some(name) = &self.queue.running {
                        let r = ui.add(egui::Label::new(RichText::new(name).small().color(c.muted)).truncate());
                        style::aloud(ui, &r);
                    }
                    let (bar, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), Sense::hover());
                    r.widget_info(|| egui::WidgetInfo { role: egui::Role::ProgressIndicator, ..egui::WidgetInfo::slider(true, f64::from(100 * n / of.max(1)), "Percent saved") });
                    ui.painter().rect_filled(bar, 3.0, c.border);
                    let part = ui.ctx().animate_value_with_time(egui::Id::unique("saved so far"), n as f32 / of.max(1) as f32, 0.3);
                    ui.painter().rect_filled(bar.with_max_x(egui::lerp(bar.x_range(), part)), 3.0, style::SUN);
                });
            });
            self.queue_list(ui);
            self.stop_buttons(ui);
        } else if self.note.is_some() && button(ui, None, "Close", false, Some(WIDE)).clicked() {
            self.note = None;
        }
    }

    /// The other ways to save what one sees.
    pub(super) fn other_saves(&mut self, ui: &mut egui::Ui) {
        // a 360 panorama from where you stand, as a web page to open or share
        if !self.reel.on {
            ui.add_space(4.0);
            if ui.add_enabled_ui(!self.waiting, |ui| style::says(button(ui, None, "Save 360° panorama", false, Some(WIDE)), "A spot to stand in and look all around — a web page to open or share, ready for a headset.")).inner.clicked() {
                self.save_pano();
            }
            // and one that goes between the views, to walk about in (or in a headset)
            let many = self.views.len() + self.mine.len() >= 2;
            ui.add_space(4.0);
            if ui.add_enabled_ui(!self.waiting && many, |ui| style::says(button(ui, None, "Save walkthrough", false, Some(WIDE)), "A web page of 360° pictures from the views ticked under Save several views, with rings to go from one to the next. It works on a computer, a phone and in a headset.")).inner.clicked() {
                self.save_walk();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_how_long_is_left() {
        assert_eq!(time_left(0, 32, 1.0), "Starting…");
        assert_eq!(time_left(16, 32, 18.0), "About 20 s left");
        assert_eq!(time_left(8, 32, 30.0), "About 2 min left");
        assert_eq!(time_left(32, 32, 60.0), "Finishing…");
    }
}
