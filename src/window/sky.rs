//! Picking a photographed sky (#84): a ready-made one, which is fetched the first time, or a `.hdr` file of one's own.

use crate::skies::{From, Sky, READY, STRENGTHS};
use crate::style::{self, hint};
use eframe::egui;
use std::sync::mpsc::{Receiver, TryRecvError};
use super::App;
use super::controls::plain_row;
use super::widgets::{slider, trouble};

/// A sky on its way: which, and where it says that it's here, or what went wrong.
pub(super) struct Coming(From, Receiver<Result<(), String>>);

impl App {
    /// Which sky, and how it's used. True when one was picked: then there's no weather to set.
    pub(super) fn sky_controls(&mut self, ui: &mut egui::Ui) -> bool {
        let now = self.sky_coming.as_ref().map(|c| &c.0).or(self.sky.as_ref().map(|s| &s.from));
        let said = now.map_or_else(|| "Sun and weather".to_string(), From::name);
        let own = matches!(now, Some(From::File(_)));
        let now = now.and_then(From::ready).map(|r| r.id);
        let (mut none, mut to) = (false, None);
        plain_row(ui, "Sky", |ui| {
            let r = egui::ComboBox::from_id_salt("sky").width(170.0).truncate().selected_text(&said).show_ui(ui, |ui| {
                none = ui.selectable_label(now.is_none() && !own, "Sun and weather").clicked();
                for r in &READY {
                    if ui.selectable_label(now == Some(r.id), r.name).clicked() {
                        to = Some(From::Ready(r.id.into()));
                    }
                }
                if ui.selectable_label(own, "Your own .hdr…").clicked() {
                    to = rfd::FileDialog::new().add_filter("Skies", &["hdr"]).pick_file().map(From::File);
                }
            });
            ui.ctx().accesskit_node_builder(r.response.id, |n| n.set_label("Sky"));
            style::says(r.response, "A photographed sky lights the scene in place of the sun. The ready-made ones are by Poly Haven, and come from polyhaven.com the first time you pick one.");
        });
        if none {
            (self.sky, self.sky_coming, self.sky_trouble) = (None, None, None);
            self.touch(false);
        }
        if let Some(from) = to {
            self.get_sky(from, ui.ctx());
        }
        if self.sky_coming.is_some() {
            hint(ui, "Getting the sky…");
        }
        if let Some(t) = &self.sky_trouble {
            trouble(ui, &self.art, t);
        }
        let Some(s) = &mut self.sky else { return false };
        let percent = |v: f32| format!("{:.0}%", v * 100.0);
        let mut moved = slider(ui, "Turn", &mut s.turn, 0.0..=360.0, 1.0, |v| format!("{v:.0}°"));
        moved |= slider(ui, "Light", &mut s.light, STRENGTHS, 0.05, percent);
        moved |= slider(ui, "Behind", &mut s.behind, STRENGTHS, 0.05, percent);
        hint(ui, if s.from.ready().is_some() { "Sky by Poly Haven (CC0). It stands in for the sun and the weather." } else { "It stands in for the sun and the weather." });
        ui.add_space(4.0);
        if moved {
            self.touch(true);
        }
        true
    }

    /// Gets a sky ready, out of the way: it may have to be fetched, or be a big file to look through.
    pub(super) fn get_sky(&mut self, from: From, ctx: &egui::Context) {
        let (tell, told) = std::sync::mpsc::channel();
        (self.sky_coming, self.sky_trouble) = (Some(Coming(from.clone(), told)), None);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tell.send(from.get().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// Is the sky that was on its way here? How the last one was turned and lit stays.
    pub(super) fn sky_come(&mut self) {
        let Some(Coming(from, told)) = &self.sky_coming else { return };
        let done = match told.try_recv() {
            Ok(d) => d,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The sky couldn't be read.".into()),
        };
        match done {
            Ok(()) => {
                self.sky = Some(Sky { from: from.clone(), ..self.sky.take().unwrap_or_else(|| Sky::new(from.clone())) });
                self.touch(false);
            }
            Err(e) => self.sky_trouble = Some(e),
        }
        self.sky_coming = None;
    }

    /// A model that was lit by a sky whose file has gone is shown all the same, by the sun, and it's said why.
    pub(super) fn sky_there(&mut self) {
        let Some(e) = self.sky.as_ref().and_then(|s| s.from.is_here().err()) else { return };
        (self.sky, self.sky_trouble) = (None, Some(format!("{e:#}")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skies;

    #[test]
    fn a_picked_sky_comes_and_one_that_cannot_be_used_is_said() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let mut app = App::new(&ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
        let wait = |app: &mut App| {
            for _ in 0..500 {
                app.sky_come();
                if app.sky_coming.is_none() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("it never came");
        };
        let at = std::env::temp_dir().join(format!("rendercraft-pick-{}.hdr", crate::safe::fresh()));
        std::fs::write(&at, [b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 1 +X 2\n".to_vec(), vec![128; 8]].concat()).unwrap();
        app.get_sky(skies::said(&at.to_string_lossy()), &ctx);
        wait(&mut app);
        assert!(app.sky.is_some() && app.sky_trouble.is_none());
        if let Some(s) = &mut app.sky {
            s.turn = 30.0;
        }
        // (what was there stays when another can't be used)
        app.get_sky(From::File("no/such.hdr".into()), &ctx);
        wait(&mut app);
        assert!(app.sky.as_ref().is_some_and(|s| s.turn == 30.0) && app.sky_trouble.is_some());
        std::fs::remove_file(&at).unwrap();
        app.sky_there();
        assert!(app.sky.is_none() && app.sky_trouble.is_some());
    }
}
