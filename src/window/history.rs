//! Undo and redo (#92): how the scene was before each thing that was done to it.
//!
//! Nothing that changes the scene has to know about this. Once a change is over (the button is let go, the picture has settled)
//! the scene is compared with how it last was, and what's different is a step. Where the camera is isn't part of it.

use crate::film::Film;
use crate::setup::Setup;
use crate::trace::Camera;
use eframe::egui;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use super::App;

/// As many steps as can be taken back.
const MOST_STEPS: usize = 200;
/// While something is being typed, or changed with the arrow keys, it's one step until it's been left alone this long.
const TYPED: Duration = Duration::from_millis(700);

/// The scene as it was. Parts that didn't change are shared with the step before, so a step costs what was changed.
#[derive(Clone, PartialEq)]
struct Was {
    setup: Arc<Setup>,
    film: Arc<Film>,
    mine: Arc<Vec<(String, Camera)>>,
    /// making a film: where in it, and the picture that's put aside for it
    making: Option<(f32, Arc<(Camera, Setup)>)>,
}

#[derive(Default)]
pub(super) struct History {
    /// how it was before each step, and what the step did
    back: VecDeque<(Was, String)>,
    /// how it was after each step that was taken back, the last one at the end
    forth: Vec<(Was, String)>,
    now: Option<Was>,
    /// the model these are about; and that it's being read (again), so what changes isn't anybody's doing
    of: Option<PathBuf>,
    away: bool,
    /// something changed while typing: to what, and when
    typing: Option<(Was, Instant)>,
}

/// The parts of a setup that a film changes as time goes by.
pub(super) fn lit_as(s: &mut Setup, by: &Setup) {
    (s.sun, s.brighter, s.haze, s.lamps, s.dials) = (by.sun, by.brighter, by.haze, by.lamps, by.dials.clone());
}

/// Is it the same film? (Each moment of light has a whole setup in it, but only what `lit_as` takes over is ever looked at.)
fn same_film(a: &Film, b: &Film) -> bool {
    let light = |s: &Setup| {
        let mut l = Setup::default();
        lit_as(&mut l, s);
        l
    };
    a.length == b.length && a.ease == b.ease && a.fps == b.fps && a.camera == b.camera && a.light.len() == b.light.len() && a.light.iter().zip(&b.light).all(|(a, b)| a.0 == b.0 && light(&a.1) == light(&b.1))
}

/// What was done, as it's said after "Undo".
fn said(a: &Was, b: &Was) -> String {
    let mut all: Vec<String> = vec![];
    let mut list = |what: &str, a: usize, b: usize, same: bool| {
        if !same {
            all.push(format!("{} {what}", match a.cmp(&b) {
                std::cmp::Ordering::Less => "add",
                std::cmp::Ordering::Equal => "change",
                std::cmp::Ordering::Greater => "remove",
            }));
        }
    };
    let (s, t) = (&*a.setup, &*b.setup);
    let (p, q) = (&s.coats.props, &t.coats.props);
    list("prop", p.set.len(), q.set.len(), p.set == q.set);
    list("row of plants", p.rows.len(), q.rows.len(), p.rows == q.rows);
    list("planting", p.covers.len(), q.covers.len(), p.covers == q.covers);
    list("woods", p.woods.len(), q.woods.len(), p.woods == q.woods);
    list("grass", p.lawns.len(), q.lawns.len(), p.lawns == q.lawns);
    list("terrain", p.lands.len(), q.lands.len(), p.lands == q.lands);
    list("decal", s.coats.decals.len(), t.coats.decals.len(), s.coats.decals == t.coats.decals);
    list("light", s.dials.own.len(), t.dials.own.len(), s.dials == t.dials && s.names == t.names);
    list("saved view", a.mine.len(), b.mine.len(), a.mine == b.mine);
    let mut one = |what: &str, same: bool| {
        if !same {
            all.push(format!("change {what}"));
        }
    };
    one("breeze", p.breeze == q.breeze);
    one("material", s.coats.set == t.coats.set);
    one("sky", s.sky == t.sky && s.drawn_sky == t.drawn_sky);
    one("weather", s.weather == t.weather);
    // (the sun goes along with the place and the hour)
    one("sun", s.sun == t.sun && s.place == t.place);
    one("brightness", s.brighter == t.brighter);
    one("haze", s.haze == t.haze);
    one("lamps", s.lamps == t.lamps);
    one("look", s.post == t.post);
    match &all[..] {
        // (what's changed at a moment of a film is in the film too: then it's called what it is)
        [] => "change film".into(),
        [one] => one.clone(),
        _ => "changes".into(),
    }
}

impl App {
    /// The scene as it is.
    fn as_is(&self) -> Was {
        let last = self.history.now.as_ref();
        fn part<T: PartialEq>(last: Option<&Arc<T>>, now: T) -> Arc<T> {
            last.filter(|l| ***l == now).cloned().unwrap_or_else(|| Arc::new(now))
        }
        Was {
            setup: part(last.map(|l| &l.setup), self.setup()),
            film: last.map(|l| &l.film).filter(|f| ***f == self.reel.film).cloned().unwrap_or_else(|| Arc::new(self.reel.film.clone())),
            mine: last.map(|l| &l.mine).filter(|m| ***m == self.mine).cloned().unwrap_or_else(|| Arc::new(self.mine.clone())),
            making: self.reel.still.as_ref().filter(|_| self.reel.on).map(|s| (self.reel.at, last.and_then(|l| l.making.as_ref()).map(|m| &m.1).filter(|m| ***m == *s).cloned().unwrap_or_else(|| Arc::new(s.clone())))),
        }
    }

    /// Every frame, after everything else: was something done?
    pub(super) fn remember(&mut self, ctx: &egui::Context) {
        if self.name.is_none() || self.opening || self.waiting {
            self.history.away = true;
            return;
        }
        // (one step until the button is let go, and the picture isn't still changing)
        if self.reel.playing.is_some() || self.grab.is_some() || self.changed.is_some() || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        if let Some(wait) = self.look_back(typing) {
            ctx.request_repaint_after(wait);
        }
    }

    /// Takes down what's different as a step. While something is typed it waits for the rest: this long.
    fn look_back(&mut self, typing: bool) -> Option<Duration> {
        let mut now = self.as_is();
        if std::mem::take(&mut self.history.away) || self.history.now.is_none() {
            if self.history.of != self.from {
                self.history = History { of: self.from.clone(), ..Default::default() };
            }
            self.history.now = Some(now);
            return None;
        }
        let mut last = self.history.now.clone()?;
        // going between a picture and a film, or to another moment of one, isn't a change, and nor is what it does to the light
        if last.making.is_some() != now.making.is_some() {
            self.history.now = Some(now);
            return None;
        }
        if let (Some(a), Some(b)) = (&last.making, &now.making) {
            if a.0 != b.0 {
                let mut s = (*last.setup).clone();
                lit_as(&mut s, &now.setup);
                last.setup = Arc::new(s);
            }
        }
        last.making = now.making.clone();
        if last.film != now.film && same_film(&last.film, &now.film) {
            last.film = now.film.clone();
        }
        if last == now {
            (self.history.now, self.history.typing) = (Some(now), None);
            return None;
        }
        if typing {
            let since = match self.history.typing.take() {
                Some((w, t)) if w == now => t,
                _ => Instant::now(),
            };
            if since.elapsed() < TYPED {
                self.history.typing = Some((now, since));
                return Some(TYPED - since.elapsed().min(TYPED));
            }
        }
        let what = said(&last, &now);
        // (where they were in the film when they did it, not where they have gone since)
        if let (Some(m), Some(was)) = (&mut last.making, self.history.now.as_ref().and_then(|w| w.making.as_ref())) {
            m.1 = was.1.clone();
        }
        // what's the same is kept once
        if *last.setup == *now.setup {
            now.setup = last.setup.clone();
        }
        let h = &mut self.history;
        h.back.push_back((last, what));
        if h.back.len() > MOST_STEPS {
            h.back.pop_front();
        }
        h.forth.clear();
        (h.now, h.typing) = (Some(now), None);
        None
    }

    /// What would be taken back, and what would be done again.
    pub(super) fn undoes(&self) -> Option<&str> {
        self.history.back.back().map(|s| &*s.1)
    }

    pub(super) fn redoes(&self) -> Option<&str> {
        self.history.forth.last().map(|s| &*s.1)
    }

    /// Takes back the last step (`forth`: does the last one that was taken back again).
    pub(super) fn step_back(&mut self, forth: bool) {
        if self.name.is_none() || self.opening || self.waiting || self.saving() || self.grab.is_some() {
            return;
        }
        if self.reel.playing.is_some() {
            self.play(false);
        }
        // (what was only just done counts too)
        self.settle();
        self.look_back(false);
        let Some((to, what)) = (if forth { self.history.forth.pop() } else { self.history.back.pop_back() }) else { return };
        let Some(now) = self.history.now.clone() else { return };
        self.put_back(&to);
        if forth {
            self.history.back.push_back((now, what));
        } else {
            self.history.forth.push((now, what));
        }
        self.history.now = Some(to);
        self.history.now = Some(self.as_is());
    }

    /// What's different by now is a step, without waiting for more of it.
    pub(super) fn step_now(&mut self) {
        self.settle();
        self.look_back(false);
    }

    /// What the scene is now is where the steps start from.
    pub(super) fn start_history(&mut self) {
        self.history = History { of: self.from.clone(), now: Some(self.as_is()), ..Default::default() };
    }

    /// Takes down what's different now as a step called `what`. False if nothing is.
    pub(super) fn add_step(&mut self, what: &str) -> bool {
        let n = self.history.back.len();
        self.look_back(false);
        let more = self.history.back.len() > n;
        if let Some(s) = self.history.back.back_mut().filter(|_| more) {
            s.1 = what.into();
        }
        more
    }

    fn put_back(&mut self, to: &Was) {
        self.turn_film(to.making.is_some());
        let paint = self.paint.take();
        self.put((*to.setup).clone());
        self.paint = paint;
        (self.prop, self.prop_click, self.decal_click, self.mat_put) = (None, Default::default(), None, None);
        (self.sky_coming, self.sky_trouble, self.cover_trouble, self.land_trouble) = (None, None, None, None);
        (self.mine_renaming, self.mine_trouble) = (None, None);
        self.sky_there();
        let sun = self.sun;
        self.sync_place();
        self.sun = sun;
        self.reel.film = (*to.film).clone();
        self.reel.home = None;
        if let Some((at, still)) = &to.making {
            (self.reel.at, self.reel.still) = (*at, Some((**still).clone()));
            // (a moment of the film has the camera it has, or what's on the screen would be written over it)
            if let Some(c) = self.reel.film.camera_at(*at) {
                (self.camera, self.view) = (c, None);
            }
        }
        if self.mine != *to.mine {
            self.mine = (*to.mine).clone();
            self.ticked = vec![true; self.views.len() + self.mine.len()];
            self.keep_views();
        }
        self.touch(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::Prop;
    use crate::window::reel::Track;
    use glam::Vec3;

    /// A window with a model in it, and nobody drawing.
    fn app() -> App {
        let ctx = egui::Context::default();
        crate::style::dress(&ctx);
        let mut app = App::new(&ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
        (app.name, app.from) = (Some("Room".into()), Some("room.sketchcraft".into()));
        app.look_back(false);
        app
    }

    fn done(app: &mut App) {
        app.settle();
        app.look_back(false);
    }

    #[test]
    fn what_was_done_is_taken_back_and_done_again_by_name() {
        let mut app = app();
        assert!(app.undoes().is_none() && app.redoes().is_none());
        app.coats.props.set.push(Prop::new("person-man", Vec3::ONE));
        done(&mut app);
        assert_eq!(app.undoes(), Some("add prop"));
        app.haze = 40.0;
        done(&mut app);
        app.mine.push(("Door".into(), app.camera.clone()));
        done(&mut app);
        assert_eq!(app.undoes(), Some("add saved view"));
        // the camera is nobody's step
        app.camera.eye = Vec3::splat(9.0);
        done(&mut app);
        assert_eq!(app.history.back.len(), 3);
        app.step_back(false);
        assert!(app.mine.is_empty() && app.haze == 40.0 && app.camera.eye == Vec3::splat(9.0));
        app.step_back(false);
        app.step_back(false);
        assert!(app.haze == 0.0 && app.coats.props.set.is_empty() && app.undoes().is_none() && app.redoes() == Some("add prop"));
        app.step_back(false);
        app.step_back(true);
        app.step_back(true);
        assert!(app.haze == 40.0 && app.coats.props.set.len() == 1 && app.redoes() == Some("add saved view"));
        // something else is done: there's nothing to do again
        app.lamps = !app.lamps;
        done(&mut app);
        assert!(app.redoes().is_none() && app.undoes() == Some("change lamps"));
    }

    #[test]
    fn what_was_only_just_done_is_taken_back_too() {
        let mut app = app();
        app.sun = [90.0, 10.0];
        app.step_back(false);
        assert_eq!((app.sun, app.redoes()), ([135.0, 35.0], Some("change sun")));
    }

    #[test]
    fn typing_is_one_step_and_a_step_costs_what_changed() {
        let mut app = app();
        for h in [1.0, 12.0, 12.5] {
            app.haze = h;
            assert!(app.look_back(true).is_some() && app.undoes().is_none());
        }
        std::thread::sleep(TYPED);
        assert!(app.look_back(true).is_none());
        assert_eq!((app.undoes(), app.history.back.len()), (Some("change haze"), 1));
        // (the film wasn't touched: there's one of it)
        assert!(Arc::ptr_eq(&app.history.back[0].0.film, &app.history.now.as_ref().unwrap().film));
        for i in 0..MOST_STEPS + 20 {
            app.haze = i as f32;
            done(&mut app);
        }
        assert_eq!(app.history.back.len(), MOST_STEPS);
    }

    #[test]
    fn a_film_can_be_looked_through_without_a_step_and_its_moments_are_taken_back() {
        let mut app = app();
        app.turn_film(true);
        done(&mut app);
        app.add_point(Track::Light);
        done(&mut app);
        app.go_to(4.0, false);
        done(&mut app);
        assert_eq!(app.history.back.len(), 1);
        app.sun = [200.0, 5.0];
        app.add_point(Track::Light);
        done(&mut app);
        assert_eq!((app.history.back.len(), app.reel.film.light.len()), (2, 2));
        // looked through, onto and between its moments
        for t in [0.0, 1.0, 2.0, 4.0, 3.0] {
            app.go_to(t, false);
            done(&mut app);
        }
        assert_eq!(app.history.back.len(), 2);
        // a prop is put there between two moments, and it's still one step after going to one
        app.coats.props.set.push(Prop::new("person-man", Vec3::ONE));
        done(&mut app);
        app.go_to(0.0, false);
        done(&mut app);
        assert_eq!((app.history.back.len(), app.undoes()), (3, Some("add prop")));
        // back in the picture, a step that was done in the film is taken back in the film
        app.turn_film(false);
        done(&mut app);
        assert_eq!((app.history.back.len(), app.coats.props.set.len(), app.sun), (3, 1, [135.0, 35.0]), "only the light goes back");
        app.step_back(false);
        assert!(app.reel.on && app.coats.props.set.is_empty() && app.reel.film.light.len() == 2);
        app.step_back(false);
        assert_eq!(app.reel.film.light.len(), 1);
        done(&mut app);
        assert_eq!((app.history.back.len(), app.redoes().is_some()), (1, true));
        app.step_back(false);
        assert!(app.reel.film.light.is_empty());
        app.step_back(true);
        app.step_back(true);
        assert_eq!((app.reel.film.light.len(), app.reel.film.light[1].1.sun), (2, [200.0, 5.0]));
    }

    #[test]
    fn a_moment_of_the_camera_is_not_written_over_by_what_is_on_the_screen() {
        let mut app = app();
        app.turn_film(true);
        app.add_point(Track::Camera);
        done(&mut app);
        let was = app.camera.clone();
        app.camera.eye = Vec3::splat(5.0);
        done(&mut app);
        assert_eq!(app.undoes(), Some("change film"));
        app.step_back(false);
        done(&mut app);
        assert!(app.camera == was && app.reel.film.camera[0].1 == was && app.redoes().is_some());
    }

    #[test]
    fn a_model_taken_in_again_keeps_its_steps_and_another_one_starts_afresh() {
        let mut app = app();
        let ctx = app.ctx.clone();
        app.haze = 5.0;
        done(&mut app);
        app.waiting = true;
        app.remember(&ctx);
        app.waiting = false;
        // (what the model came with now isn't something they did)
        app.has_sky = true;
        app.sun = [10.0, 10.0];
        app.look_back(false);
        assert_eq!((app.history.back.len(), app.undoes()), (1, Some("change haze")));
        app.opening = true;
        app.remember(&ctx);
        app.step_back(false);
        assert_eq!(app.haze, 5.0);
        (app.opening, app.from) = (false, Some("other.sketchcraft".into()));
        app.look_back(false);
        assert!(app.undoes().is_none());
    }
}
