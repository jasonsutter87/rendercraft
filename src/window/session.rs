//! A model being opened, how it was lit, and what the picture-making thread tells the window.

use crate::{style, sun};
use crate::film::Film;
use crate::setup::{self, Setup};
use crate::studio::{Ask, Plain, Tell};
use crate::trace::{Camera, Dials, Light};
use eframe::egui::{self, TextureOptions};
use glam::Vec3;
use std::path::PathBuf;
use super::{App, Note, EXAMPLE, EXAMPLE_NAME};
use super::lights::Click;
use super::reel::Filming;
use super::widgets::pixels;

impl App {
    pub(super) fn load(&mut self, path: PathBuf) {
        self.load_with(path, self.desk.follow);
    }

    /// Opens a model; and `watch`: it's taken in again whenever its file is saved.
    pub(super) fn load_with(&mut self, path: PathBuf, watch: bool) {
        (self.followed, self.changed_there, self.again) = (None, false, None);
        self.from = Some(path.clone());
        if watch {
            self.follow(path.clone(), &self.ctx.clone());
        }
        self.keep_setup();
        self.keep = setup::file(&path);
        (self.mine, self.mine_name, self.mine_renaming, self.mine_trouble) = (vec![], String::new(), None, None);
        self.names.clear();
        self.naming = None;
        (self.coats, self.paint, self.mat_naming, self.mat_find) = (Default::default(), None, None, String::new());
        (self.prop, self.prop_click) = (None, Default::default());
        (self.opening, self.note, self.picture, self.name, self.brighter) = (true, None, None, None, 0.0);
        (self.post, self.weather, self.place) = Default::default();
        self.located = None;
        (self.dials, self.pick, self.click, self.haze) = (Dials::default(), None, Click::Look, 0.0);
        self.find.clear();
        self.lamps = true;
        (self.shown, self.asked, self.model) = (None, None, None);
        (self.baked, self.baked_for, self.baking) = (None, None, None);
        self.reel = Filming { gif: self.reel.gif, size: self.reel.size, quality: self.reel.quality, ..Default::default() };
        let _ = self.ask.send(Ask::Open(path));
    }

    pub(super) fn setup(&self) -> Setup {
        Setup { sun: self.sun, brighter: self.brighter, haze: self.haze, lamps: self.lamps, dials: self.dials.clone(), names: self.names.clone(), coats: self.coats.clone(), post: self.post.clone(), weather: self.weather, drawn_sky: self.drawn_sky, place: self.place.clone() }
    }

    pub(super) fn put(&mut self, s: Setup) {
        (self.sun, self.brighter, self.haze, self.lamps, self.dials, self.names, self.coats, self.post, self.weather, self.drawn_sky, self.place) = (s.sun, s.brighter, s.haze, s.lamps, s.dials, s.names, s.coats, s.post, s.weather, s.drawn_sky, s.place);
        (self.pick, self.naming, self.click, self.paint, self.mat_naming) = (None, None, Click::Look, None, None);
    }

    /// Keeps how it's lit for next time, if that changed.
    pub(super) fn keep_setup(&mut self) {
        if let Some(at) = self.keep.as_ref().filter(|_| self.name.is_some() && !self.waiting && self.reel.film != self.reel.kept) {
            if let Err(e) = setup::write(&at.with_extension("film.json"), &self.reel.film) {
                eprintln!("the film couldn't be kept in {}: {e}", at.display());
            }
            self.reel.kept = self.reel.film.clone();
        }
        // (in a film with light of its own, that of the picture is put aside)
        let now = match &self.reel.still {
            Some((_, s)) if !self.reel.film.light.is_empty() => Setup { names: self.names.clone(), ..s.clone() },
            _ => self.setup(),
        };
        self.keep_views();
        let Some(at) = self.keep.as_ref().filter(|_| self.name.is_some() && !self.waiting && now != self.kept) else { return };
        // (it can't be helped, and there's a picture to make: said once, where it can be read)
        if let Err(e) = setup::write(at, &now) {
            eprintln!("the lights couldn't be kept in {}: {e}", at.display());
        }
        self.kept = now;
    }

    pub(super) fn pick(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Models", &["sketchcraft", "skp", "fbx", "obj"]).pick_file() {
            self.load(p);
        }
    }

    pub(super) fn example(&mut self) {
        // (with what else is kept here, and not where everyone's temporary files are; always the same place, so that its
        // lights are remembered too)
        let Some(to) = setup::place().map(|p| p.join(format!("{EXAMPLE_NAME}.sketchcraft"))) else { return };
        match crate::safe::write(&to, EXAMPLE) {
            Ok(()) => {
                self.load(to);
                // (nobody else writes to it)
                self.followed = None;
            }
            Err(e) => self.note = Some(Note::Trouble(format!("The example couldn't be opened: {e}"))),
        }
    }

    pub(super) fn light(&self) -> Light {
        self.setup().light()
    }

    /// Takes in what the thread that makes the pictures has to say, and what the update thread has.
    pub(super) fn listen(&mut self, ctx: &egui::Context) {
        while let Ok(u) = self.news.try_recv() {
            self.update = u;
        }
        while let Ok(t) = self.told.try_recv() {
            match t {
                Tell::Opened { name, views, roofless, plain, sky, location } => {
                    self.located = location;
                    self.opened(ctx, name, views, roofless, plain, sky);
                }
                Tell::Sun(to) => self.sun_found(ctx, to),
                Tell::Small(i, p) => {
                    if let Some(s) = self.small.get_mut(i) {
                        *s = Some(ctx.load_texture(format!("view {i}"), pixels(&p), TextureOptions::LINEAR));
                    }
                }
                Tell::Drawn(picture, from, done) => {
                    if self.asked.as_ref() == Some(&from) {
                        self.refining = self.refining.and((done < 1.0).then_some(done));
                    }
                    self.shown = Some(from);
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
                Tell::Saved(to) => self.job_over([to], None),
                Tell::SavedMany(all) => self.job_over(all, None),
                Tell::Device(name) => {
                    self.active_gpu = Some(name);
                    (self.baked, self.baked_for, self.baking) = (None, None, None);
                }
                Tell::Baking { done, of } => self.baking = Some(done as f32 / of.max(1) as f32),
                Tell::Baked(cached) => {
                    self.baking = None;
                    self.baked = Some(super::BakedState {
                        size: cached.size,
                        channels: cached.channels.into_iter().map(|c| (c.group, std::sync::Arc::new(c.rgbm))).collect(),
                        probes: cached.probes,
                        probe_size: cached.probe_size,
                        probe_atlas: std::sync::Arc::new(cached.probe_atlas),
                        base_gain: glam::Vec3::from_array(cached.gain),
                    });
                }
                Tell::Stopped => {
                    self.baking = None;
                    self.job_over([], None);
                }
                Tell::Trouble(what) if self.saving() => {
                    self.baking = None;
                    self.job_over([], Some(what));
                }
                Tell::Trouble(what) => (self.note, self.opening, self.stopping, self.refining, self.baking) = (Some(Note::Trouble(what)), false, false, None, None),
            }
        }
    }

    /// The model is in: its first view is looked at, until the sun has been placed for it.
    fn opened(&mut self, ctx: &egui::Context, name: String, views: Vec<(String, Camera)>, roofless: bool, plain: Plain, sky: bool) {
        style::can_write(ctx, &name);
        views.iter().for_each(|v| style::can_write(ctx, &v.0));
        plain.seen(&views[0].1, true).fixtures.iter().for_each(|f| style::can_write(ctx, &f.name));
        self.model = Some(plain);
        // (what was saved was in the same file the model came from, and is there as it was)
        self.mine = self.keep.as_deref().map(|k| crate::views::read(&crate::views::beside(k))).unwrap_or_default();
        self.mine_kept = self.mine.clone();
        (self.roofless, self.has_sky) = (roofless, sky);
        self.camera = views[0].1.clone();
        self.small = vec![None; views.len()];
        self.ticked = vec![true; views.len() + self.mine.len()];
        (self.name, self.views, self.view, self.opening) = (Some(name), views, Some(0), false);
        if let Some(a) = &self.again {
            // (another program writes the same place down a little differently)
            let near = |a: &Camera, b: &Camera| a.eye.distance(b.eye) < 1e-3 && a.target.distance(b.target) < 1e-3 && (a.fov - b.fov).abs() < 1e-2;
            if a.first.as_ref().is_some_and(|f| near(f, &self.views[0].1)) {
                self.view = a.view.as_ref().and_then(|n| self.views.iter().position(|v| v.0 == *n));
                self.camera = a.camera.clone();
            }
            (self.shown, self.asked) = (None, None);
        }
        self.waiting = true;
    }

    /// Where the sun goes is known. For a model just opened that's the moment to bring back how it was lit.
    fn sun_found(&mut self, ctx: &egui::Context, to: Vec3) {
        let good = sun::where_is(to).map(f32::round);
        if std::mem::take(&mut self.waiting) {
            self.sun = good;
            self.came = self.setup();
            self.kept = self.came.clone();
            if let Some(s) = self.keep.as_deref().and_then(setup::read::<Setup>) {
                s.names.values().for_each(|n| style::can_write(ctx, n));
                self.kept = s.clone();
                self.put(s);
            }
            // (where the model says it is wins over what was kept, if it's said something new)
            self.place.meets(self.located);
            self.sync_place();
            if let Some(f) = self.keep.as_deref().and_then(|k| setup::read::<Film>(&k.with_extension("film.json"))) {
                (self.reel.kept, self.reel.film) = (f.clone(), f);
            }
            if let Some(at) = self.again.take().and_then(|a| a.film) {
                self.reel.at = at;
                self.turn_film(true);
            }
        } else if !self.place.real {
            self.sun = good;
        }
        self.touch(false);
    }

    /// The sun is put where the real one is, if that's what's wanted.
    pub(super) fn follow_real(&mut self) {
        if let Some(s) = self.place.sun(crate::place::local_offset()) {
            self.sun = s;
        }
    }

    /// The real sun, and the boxes for setting a place say what the place is.
    pub(super) fn sync_place(&mut self) {
        self.follow_real();
        let spot = self.place.spot();
        self.loc = spot.map_or_else(Default::default, |s| (s.lat.to_string(), s.lon.to_string(), s.north.round() as f32));
        self.loc_error = None;
    }
}
