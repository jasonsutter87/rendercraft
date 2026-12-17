//! Taking a model in again when the file it came from changes.

use eframe::egui;
use crate::studio::Ask;
use crate::trace::Camera;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use super::lights::Click;
use super::App;

/// What stays when a model that changed is taken in again.
pub(super) struct Again {
    pub(super) camera: Camera,
    pub(super) view: Option<String>,
    /// what the model's first view was: if it's another now, that's what they want to see
    pub(super) first: Option<Camera>,
    /// where in the film, if that was open
    pub(super) film: Option<f32>,
}

/// When a file was last written, and how big it is.
fn written(at: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(at).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// How often a file that's followed is looked at.
const LOOK_AGAIN: Duration = Duration::from_millis(300);
/// One that never stops changing is taken in this often all the same.
const LONGEST_WAIT: Duration = Duration::from_secs(5);

/// Tells when a file that changed is done changing, so that it isn't read half way, or over and over.
struct Settled<T> {
    taken: T,
    last: T,
    since: Option<Instant>,
}

impl<T: PartialEq + Clone> Settled<Option<T>> {
    pub(super) fn new(now: Option<T>) -> Self {
        Settled { taken: now.clone(), last: now, since: None }
    }

    /// Is there something new to take in? (None: it isn't there, for now.)
    pub(super) fn changed(&mut self, now: Option<T>, at: Instant) -> bool {
        let still = now == self.last;
        self.last = now.clone();
        if now.is_none() || now == self.taken {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(at);
        if !still && at - since < LONGEST_WAIT {
            return false;
        }
        (self.taken, self.since) = (now, None);
        true
    }
}

impl App {
    /// Watches the file the model came from.
    pub(super) fn follow(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (tell, told) = std::sync::mpsc::channel();
        let (ctx, at) = (ctx.clone(), path.clone());
        let mut settled = Settled::new(written(&at));
        std::thread::spawn(move || loop {
            std::thread::sleep(LOOK_AGAIN);
            if settled.changed(written(&at), Instant::now()) {
                if tell.send(()).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        });
        self.followed = Some((path, told));
    }

    /// Takes the model in again if its file changed, once there's nothing else going on.
    pub(super) fn take_in(&mut self, ctx: &egui::Context) {
        let Some((path, told)) = &self.followed else { return };
        self.changed_there |= told.try_iter().count() > 0;
        if !self.changed_there || self.saving() || self.opening || self.waiting {
            return;
        }
        let path = path.clone();
        self.changed_there = false;
        // (they just asked for it in the other program)
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        if self.name.is_none() {
            let followed = self.followed.take();
            self.load(path);
            self.followed = followed;
            return;
        }
        let film = self.reel.on.then_some(self.reel.at);
        self.turn_film(false);
        self.keep_setup();
        self.again = Some(Again { camera: self.camera.clone(), view: self.view.and_then(|v| Some(self.views.get(v)?.0.clone())), first: self.views.first().map(|v| v.1.clone()), film });
        (self.pick, self.naming, self.click, self.grab, self.opening) = (None, None, Click::Look, None, true);
        self.note = None;
        let _ = self.ask.send(Ask::Open(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{studio, style};
    use glam::Vec3;

    /// A model that changes in another program: it's looked at and lit as before, unless it's sent from another view.
    #[test]
    fn a_model_that_changes_is_taken_in_and_the_rest_stays() {
        if crate::trace::Card::open().is_err() {
            return println!("no graphics card here: not tested");
        }
        let dir = std::env::temp_dir().join(format!("rendercraft-follow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("room.sketchcraft");
        let mut model: serde_json::Value = serde_json::from_slice(&std::fs::read("scene/room.sketchcraft").unwrap()).unwrap();
        let write = |m: &serde_json::Value| {
            std::fs::write(dir.join("part"), serde_json::to_vec(m).unwrap()).unwrap();
            std::fs::rename(dir.join("part"), &file).unwrap();
        };
        write(&model);
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (tx, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, studio::start(move |t| tx.send(t).is_ok()), told);
        app.load(file.clone());
        app.follow(file.clone(), &ctx);
        let ready = |app: &mut App, what: &dyn Fn(&App) -> bool| {
            let since = Instant::now();
            while !what(app) {
                assert!(since.elapsed() < Duration::from_secs(400), "it never came");
                app.listen(&ctx);
                app.take_in(&ctx);
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        ready(&mut app, &|a| a.name.is_some() && !a.waiting);
        let faces = app.seen().unwrap().bvh.tris.len();
        app.sun = [200.0, 12.0];
        app.camera.eye.z += 0.3;
        app.view = None;
        let camera = app.camera.clone();
        app.reel.film.put_camera(1.0, camera.clone());
        app.turn_film(true);
        app.reel.at = 1.0;

        // the sofa's gone
        let gone = model["faces"].as_object().unwrap().keys().next().unwrap().clone();
        model["faces"].as_object_mut().unwrap().remove(&gone);
        write(&model);
        ready(&mut app, &|a| !a.opening && !a.waiting && a.seen().is_some_and(|s| s.bvh.tris.len() < faces));
        assert!(app.camera.eye.distance(camera.eye) < 1e-4 && app.camera.target.distance(camera.target) < 1e-4 && app.sun == [200.0, 12.0], "{:?} {:?}", app.camera, app.sun);
        assert!(app.reel.on && app.reel.at == 1.0 && app.reel.film.camera.len() == 1);

        // sent again from somewhere else: that's where it's seen from
        app.turn_film(false);
        model["views"][0]["eye"] = serde_json::json!([4.0, 0.5, 1.7]);
        write(&model);
        ready(&mut app, &|a| !a.opening && !a.waiting && a.views[0].1.eye.distance(Vec3::new(4.0, 0.5, 1.7)) < 1e-3);
        assert!(app.camera.eye.distance(Vec3::new(4.0, 0.5, 1.7)) < 1e-3 && app.sun == [200.0, 12.0] && app.view == Some(0));
        let keep = app.keep.clone().unwrap();
        let _ = (std::fs::remove_file(&keep), std::fs::remove_file(keep.with_extension("film.json")), std::fs::remove_dir_all(dir));
    }

    #[test]
    fn a_file_is_taken_in_when_it_has_settled() {
        let start = Instant::now();
        let mut f = Settled::new(Some(1));
        let mut look = |now, seconds| f.changed(now, start + Duration::from_secs(seconds));
        assert!(!look(Some(1), 0));
        // changed, and done with it; away for a moment
        assert!(!look(Some(2), 1) && look(Some(2), 1) && !look(Some(2), 1));
        assert!(!look(None, 2) && !look(Some(2), 2));
        // never done: now and then all the same
        let taken = (0..20).filter(|i| look(Some(10 + i), 3 + *i as u64)).count();
        assert!((2..=4).contains(&taken), "{taken}");
    }
}
