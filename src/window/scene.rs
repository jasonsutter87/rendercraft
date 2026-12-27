//! Saving everything that was added to a model as one file, and opening such a file (#93). What's in it is in `scene_file`.

use crate::scene_file::{self, Opened, Saved, Scene, KIND};
use crate::setup::Setup;
use crate::style::{self, button, hint, strong};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use super::{App, Note};

const WIDTH: f32 = 380.0;

enum Work {
    Opening(Receiver<Result<Opened, String>>),
    Saving(PathBuf, Option<PathBuf>, Receiver<Result<Saved, String>>),
}

#[derive(Default)]
pub(super) struct Scenes {
    work: Option<Work>,
    /// one that's read, whose model has to be found first
    asking: Option<Opened>,
    /// one whose model is being opened
    pub(super) coming: Option<Opened>,
    /// how to save one is being asked; and whether without the model, as was chosen last
    saving: bool,
    without: bool,
}

impl App {
    /// Reads a scene, out of the way: there may be a big model in it.
    pub(super) fn open_scene(&mut self, at: PathBuf) {
        let (tell, told) = std::sync::mpsc::channel();
        self.scenes.work = Some(Work::Opening(told));
        (self.opening, self.note) = (true, None);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tell.send(scene_file::open(&at).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// Is what was being read or written done?
    pub(super) fn scene_come(&mut self) {
        let lost = || "The scene couldn't be read or written.".to_string();
        match &self.scenes.work {
            None => return,
            Some(Work::Opening(told)) => match told.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.scene_read(Err(lost())),
                Ok(r) => self.scene_read(r),
            },
            Some(Work::Saving(to, keep, told)) => {
                let done = match told.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => Err(lost()),
                    Ok(r) => r,
                };
                self.note = Some(match done {
                    Ok(s) => {
                        if let Some(k) = keep {
                            scene_file::set_mark(k, &s.mark);
                        }
                        scene_file::lacks(&s.missing).map_or_else(|| Note::Saved(to.clone()), Note::Trouble)
                    }
                    Err(e) => Note::Trouble(e),
                });
            }
        }
        self.scenes.work = None;
    }

    fn scene_read(&mut self, r: Result<Opened, String>) {
        self.opening = false;
        match r {
            Ok(mut o) => match o.model.take() {
                Some(m) => self.scene_on(o, m),
                None => self.scenes.asking = Some(o),
            },
            Err(e) => self.note = Some(Note::Trouble(e)),
        }
    }

    /// Opens a scene's model; the rest is put on it once that's in.
    fn scene_on(&mut self, o: Opened, model: PathBuf) {
        self.load_with(model, self.desk.follow);
        self.scenes.coming = Some(o);
    }

    /// The scene as it's kept: in a film with light of its own, that of the picture is what's put aside.
    pub(super) fn setup_to_keep(&self) -> Setup {
        match &self.reel.still {
            Some((_, s)) if !self.reel.film.light.is_empty() => {
                let mut now = self.setup();
                super::history::lit_as(&mut now, s);
                now
            }
            _ => self.setup(),
        }
    }

    pub(super) fn scene_now(&self) -> Scene {
        Scene { setup: self.setup_to_keep(), film: self.reel.film.clone(), mine: self.mine.clone(), camera: Some(self.camera.clone()), ceiling: self.ceiling }
    }

    fn put_scene(&mut self, s: Scene) {
        s.setup.names.values().chain(s.mine.iter().map(|m| &m.0)).for_each(|n| style::can_write(&self.ctx, n));
        self.put(s.setup);
        self.sky_there();
        (self.reel.film, self.mine) = (s.film, s.mine);
        self.ticked = vec![true; self.views.len() + self.mine.len()];
    }

    /// The model of a scene is in, with how it was last left here, if it was here before. The scene goes on it as something
    /// that can be undone. If this very file was opened or saved here before, what was done since is newer than what's in it:
    /// then that stays, and undo goes back to the file.
    pub(super) fn scene_in(&mut self, kept: bool) {
        let Some(o) = self.scenes.coming.take() else { return };
        let missing = scene_file::lacks(&o.missing);
        let (camera, ceiling) = (o.scene.camera.clone(), o.scene.ceiling);
        let since = kept && self.keep.as_deref().and_then(scene_file::mark).as_deref() == Some(&o.mark);
        let left = self.scene_now();
        if since {
            self.put_scene(o.scene);
            self.start_history();
            self.put_scene(left);
            if self.add_step("changes since it was saved") {
                self.note = Some(Note::Said("This is how you left it. Edit › Undo goes back to the scene as it was saved.".into()));
            }
        } else {
            self.start_history();
            self.put_scene(o.scene);
            if kept {
                self.add_step("open scene");
            } else {
                self.start_history();
            }
        }
        if let Some(k) = &self.keep {
            scene_file::set_mark(k, &o.mark);
        }
        if let Some(c) = camera {
            (self.camera, self.view) = (c, None);
        }
        self.ceiling = ceiling;
        if let Some(m) = missing {
            self.note = Some(Note::Trouble(m));
        }
    }

    pub(super) fn pick_scene(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("RenderCraft scenes", &[KIND]).pick_file() {
            self.load(p);
        }
    }

    pub(super) fn ask_to_save_scene(&mut self) {
        self.scenes.saving = true;
    }

    pub(super) fn scene_busy(&self) -> bool {
        self.scenes.work.is_some()
    }

    fn save_scene(&mut self) {
        let Some(model) = self.from.clone() else { return };
        let name = self.name.clone().unwrap_or_default();
        let Some(to) = rfd::FileDialog::new().set_file_name(format!("{name}.{KIND}")).add_filter("RenderCraft scene", &[KIND]).save_file() else { return };
        let to = if scene_file::is_scene(&to) { to } else { PathBuf::from(format!("{}.{KIND}", to.display())) };
        self.settle();
        self.write_scene(model, to);
    }

    fn write_scene(&mut self, model: PathBuf, to: PathBuf) {
        let (tell, told) = std::sync::mpsc::channel();
        let (scene, inside, ctx, at) = (self.scene_now(), !self.scenes.without, self.ctx.clone(), to.clone());
        (self.scenes.work, self.note) = (Some(Work::Saving(to, self.keep.clone(), told)), None);
        std::thread::spawn(move || {
            let _ = tell.send(scene_file::save(scene, &model, inside, &at, true).map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// What has to be asked about a scene, over everything else.
    pub(super) fn scene_windows(&mut self, ctx: &egui::Context) {
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.border)).inner_margin(24.0).corner_radius(14.0);
        if self.scenes.saving {
            let shown = egui::Modal::new(egui::Id::unique("save a scene")).frame(frame).show(ctx, |ui| {
                ui.set_width(WIDTH);
                ui.label(RichText::new("Save scene as…").font(strong(18.0)));
                ui.add_space(6.0);
                ui.label("One file with everything you've added in RenderCraft: lights, props, materials, sky, views and film, and the pictures they use.");
                ui.add_space(10.0);
                let mut inside = !self.scenes.without;
                ui.checkbox(&mut inside, "Put the model in it too");
                self.scenes.without = !inside;
                hint(ui, if inside { "It opens on any computer." } else { "A smaller file. To open it on another computer, put the model beside it." });
                ui.add_space(14.0);
                ui.horizontal(|ui| (button(ui, None, "Save…", true, None).clicked(), button(ui, None, "Cancel", false, None).clicked())).inner
            });
            if shown.inner.0 || shown.inner.1 || shown.should_close() {
                self.scenes.saving = false;
            }
            if shown.inner.0 {
                self.save_scene();
            }
        }
        let Some(called) = self.scenes.asking.as_ref().map(|o| o.called.clone()) else { return };
        style::can_write(ctx, &called);
        let shown = egui::Modal::new(egui::Id::unique("find a scene's model")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.label(RichText::new("Where is the model?").font(strong(18.0)));
            ui.add_space(6.0);
            ui.label(format!("This scene was made with “{called}”, which isn't in it or beside it."));
            ui.add_space(14.0);
            ui.horizontal(|ui| (button(ui, None, "Find it…", true, None).clicked(), button(ui, None, "Cancel", false, None).clicked())).inner
        });
        if shown.inner.0 {
            if let Some(p) = rfd::FileDialog::new().add_filter("Models", &crate::model::OPENS).pick_file() {
                self.model_found(p);
            }
        } else if shown.inner.1 || shown.should_close() {
            self.scenes.asking = None;
        }
    }

    fn model_found(&mut self, at: PathBuf) {
        let Some(o) = self.scenes.asking.take() else { return };
        scene_file::know(&o.id, &at);
        self.scene_on(o, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup;
    use crate::studio::{Ask, Tell};
    use std::sync::mpsc::{Receiver, Sender};

    fn app() -> (App, Receiver<Ask>, Sender<Tell>) {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let ((ask, asks), (tell, told)) = (std::sync::mpsc::channel(), std::sync::mpsc::channel());
        (App::new(&ctx, ask, told), asks, tell)
    }

    fn wait(app: &mut App) {
        for _ in 0..1000 {
            app.scene_come();
            if !app.scene_busy() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("it never came");
    }

    /// The drawing thread has the model, and knows where the sun goes.
    fn model_in(app: &mut App) {
        assert!(app.scenes.coming.is_some(), "{:?}", app.note.as_ref().map(|n| matches!(n, Note::Trouble(_))));
        (app.name, app.opening, app.waiting) = (Some("room".into()), false, true);
        app.sun_found(&app.ctx.clone(), glam::Vec3::new(0.3, 0.2, 0.9));
    }

    #[test]
    fn a_scene_is_saved_and_opened_and_later_work_is_not_lost() {
        let at = std::env::temp_dir().join(format!("rendercraft-scenes-{}", crate::safe::fresh()));
        std::fs::create_dir_all(&at).unwrap();
        let model = at.join("room.obj");
        std::fs::write(&model, "v 0 0 0").unwrap();
        let (mut a, _asks, _tell) = app();
        (a.name, a.from, a.keep) = (Some("room".into()), Some(model.clone()), Some(at.join("kept.json")));
        (a.haze, a.camera.fov) = (33.0, 61.0);
        a.mine.push(("Door".into(), a.camera.clone()));
        let to = at.join("mine.rendercraft");
        a.scenes.without = true;
        a.write_scene(model.clone(), to.clone());
        wait(&mut a);
        assert!(matches!(&a.note, Some(Note::Saved(p)) if *p == to));
        // somewhere it wasn't open before
        let (mut b, _asks, _tell) = app();
        b.load(to.clone());
        assert!(b.opening);
        wait(&mut b);
        b.keep = Some(at.join("other.json"));
        model_in(&mut b);
        assert_eq!((b.haze, b.camera.fov, b.mine.len(), b.undoes()), (33.0, 61.0, 1, None));
        b.haze = 50.0;
        b.keep_setup();
        // the same file again: what was done since is there, and undo is the scene as it was saved
        b.load(to.clone());
        wait(&mut b);
        b.keep = Some(at.join("other.json"));
        model_in(&mut b);
        assert!(b.haze == 50.0 && matches!(b.note, Some(Note::Said(_))) && b.undoes().is_some());
        b.step_back(false);
        assert_eq!((b.haze, b.mine.len()), (33.0, 1));
        // a model that was lit another way here: the scene wins, and undo is how it was
        let (mut c, _asks, _tell) = app();
        setup::write(&at.join("third.json"), &Setup { haze: 7.0, ..Default::default() }).unwrap();
        c.load(to.clone());
        wait(&mut c);
        c.keep = Some(at.join("third.json"));
        model_in(&mut c);
        assert_eq!((c.haze, c.undoes()), (33.0, Some("open scene")));
        c.step_back(false);
        assert_eq!(c.haze, 7.0);
        // one that isn't a scene
        std::fs::write(&to, "no").unwrap();
        c.load(to);
        wait(&mut c);
        assert!(matches!(c.note, Some(Note::Trouble(_))) && !c.opening);
        std::fs::remove_dir_all(&at).unwrap();
    }
}
