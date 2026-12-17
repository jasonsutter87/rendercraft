//! Looking for a newer version of RenderCraft, and getting it.

use eframe::egui;
use crate::update;
use crate::style::{button, hint};
use crate::update::Newer;
use std::path::PathBuf;
use std::time::Duration;
use super::App;

/// How far a newer version has come.
#[derive(Clone)]
pub(super) enum Update {
    None,
    Ready(Newer),
    Coming,
    /// in place, and to be started
    Done(PathBuf),
    Failed(String),
}

impl App {
    /// Asks, out of the way, whether there is a newer version. Nothing is fetched until they say so.
    pub(super) fn look_for_newer(&self, ctx: &egui::Context) {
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

    pub(super) fn update(&mut self, ctx: &egui::Context, new: Newer) {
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
    pub(super) fn newer(&mut self, ui: &mut egui::Ui) {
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
}
