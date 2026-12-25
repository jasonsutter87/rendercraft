//! Looking for a newer version of RenderCraft, and getting it.

use crate::style::{button, hint, says};
use crate::update::{self, Newer, Package};
use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use super::App;

/// How far a newer version has come.
#[derive(Clone)]
pub(super) enum Update {
    None,
    Ready(Newer),
    /// there is one, but this copy is the system's to update: which version, and how it was installed
    Packaged(String, Package),
    Coming,
    /// in place, and to be started
    Done(PathBuf),
    Failed(String),
    /// they asked, and this is the newest (said for a little while)
    Newest(Instant),
}

/// How long it says so.
const SAYS_NEWEST: Duration = Duration::from_secs(6);

fn ready(new: Newer) -> Update {
    match Package::this() {
        Some(p) => Update::Packaged(new.version, p),
        None => Update::Ready(new),
    }
}

impl App {
    /// Asks, out of the way, whether there is a newer version. Nothing is fetched until they say so.
    pub(super) fn look_for_newer(&self, ctx: &egui::Context) {
        let (tell, ctx) = (self.tell_news.clone(), ctx.clone());
        std::thread::spawn(move || {
            if let Some(n) = update::look() {
                let _ = tell.send(ready(n));
                ctx.request_repaint();
            }
            // (by then it has shown that it starts)
            std::thread::sleep(Duration::from_secs(10));
            update::tidy();
        });
    }

    /// Asks now, because they did: says so too when there's nothing newer.
    pub(super) fn look_now(&mut self, ctx: &egui::Context) {
        if !matches!(self.update, Update::None | Update::Newest(_) | Update::Failed(_)) {
            return;
        }
        let (tell, ctx) = (self.tell_news.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tell.send(update::look().map_or(Update::Newest(Instant::now()), ready));
            ctx.request_repaint();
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
    pub(super) fn newer(&mut self, ui: &mut egui::Ui) {
        match self.update.clone() {
            Update::None => {}
            Update::Newest(at) if at.elapsed() < SAYS_NEWEST => {
                hint(ui, "This is the newest version");
                ui.ctx().request_repaint_after(SAYS_NEWEST - at.elapsed());
            }
            Update::Newest(_) => self.update = Update::None,
            Update::Packaged(version, package) => {
                if says(button(ui, None, "Get the new version", false, None), format!("Version {version} is out. {}. This opens the page to download it from.", package.how(&version))).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(update::page(&version)));
                }
            }
            Update::Ready(n) => {
                if says(button(ui, None, "Update RenderCraft", false, None), format!("Version {} is out. It takes a moment, and your lights are kept.", n.version)).clicked() {
                    self.update(ui.ctx(), n);
                }
            }
            Update::Coming => hint(ui, "Getting the new version…"),
            Update::Done(app) => {
                if self.when_idle(ui, |ui| button(ui, None, "Restart to finish", false, None)).inner.clicked() {
                    self.keep_setup();
                    match update::open(&app) {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.update = Update::Failed(format!("{e:#}")),
                    }
                }
            }
            Update::Failed(why) => {
                if says(button(ui, None, "Get the new version", false, None), format!("It couldn't be put in by itself: {why}. This opens the page to download it from.")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab("https://tryrendercraft.com/"));
                }
            }
        }
    }
}
