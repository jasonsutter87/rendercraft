//! Making a film: the moments in it, and where we are.

use crate::film::{self, Film};
use crate::setup::Setup;
use crate::trace::Camera;
use std::collections::HashMap;
use std::time::Instant;
use super::App;
use super::lights::{Click, Pick};

/// What there are moments of in a film.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Track {
    Camera,
    Light,
}

/// Making a film, and where in it we are.
#[derive(Default)]
pub(super) struct Filming {
    pub(super) on: bool,
    pub(super) film: Film,
    /// as it was last kept
    pub(super) kept: Film,
    pub(super) at: f32,
    /// since when it plays, and from where
    pub(super) playing: Option<(Instant, f32)>,
    /// a point being dragged along
    pub(super) hold: Option<(Track, usize)>,
    /// how the picture was, to go back to
    pub(super) still: Option<(Camera, Setup)>,
    /// where the camera was before it was given a move
    pub(super) home: Option<Camera>,
    pub(super) gif: bool,
    /// which encoder packs the MP4
    pub(super) codec: crate::codec::Codec,
    pub(super) size: usize,
    pub(super) quality: usize,
}

impl App {
    /// Between making a picture and making a film.
    pub(super) fn turn_film(&mut self, on: bool) {
        if on == self.reel.on {
            return;
        }
        (self.pick, self.naming, self.click, self.note) = (None, None, Click::Look, None);
        if on {
            self.number_lights();
            self.reel.still = Some((self.camera.clone(), self.setup()));
            self.reel.on = true;
            self.go_to(self.reel.at, false);
        } else {
            self.settle();
            (self.reel.on, self.reel.playing) = (false, None);
            if let Some((camera, s)) = self.reel.still.take() {
                if !self.reel.film.camera.is_empty() {
                    (self.camera, self.view) = (camera, None);
                }
                if !self.reel.film.light.is_empty() {
                    // (only the light goes back: a prop that was put down meanwhile stays)
                    let mut now = self.setup();
                    super::history::lit_as(&mut now, &s);
                    self.put(now);
                }
            }
        }
        self.touch(false);
    }

    /// Each light that was added gets a number, to know it by at every moment of a film.
    fn number_lights(&mut self) {
        let mut most = self.dials.own.iter().chain(self.reel.film.light.iter().flat_map(|l| &l.1.dials.own)).map(|o| o.id).max().unwrap_or(0);
        for o in self.dials.own.iter_mut().filter(|o| o.id == 0) {
            most += 1;
            o.id = most;
        }
    }

    /// The point of a track that we're at.
    pub(super) fn on_point(&self, track: Track) -> Option<usize> {
        let at = |t: f32| (t - self.reel.at).abs() < 1e-4;
        match track {
            Track::Camera => self.reel.film.camera.iter().position(|k| at(k.0)),
            Track::Light => self.reel.film.light.iter().position(|k| at(k.0)),
        }
    }

    /// What was changed at a point is part of the film.
    pub(super) fn settle(&mut self) {
        if !self.reel.on || self.reel.playing.is_some() || self.grab.is_some() {
            return;
        }
        self.number_lights();
        for o in &self.dials.own {
            self.reel.film.know(o);
            if let Some((_, s)) = self.reel.still.as_mut().filter(|s| s.1.dials.own.iter().all(|x| x.id != o.id)) {
                s.dials.own.push(o.clone());
            }
        }
        if let Some(i) = self.on_point(Track::Camera) {
            self.reel.film.camera[i].1 = self.camera.clone();
        }
        if let Some(i) = self.on_point(Track::Light) {
            self.reel.film.light[i].1 = self.setup();
        }
    }

    pub(super) fn fixtures(&self) -> Vec<u64> {
        self.seen().map(|s| s.fixtures.iter().map(|f| f.key).collect()).unwrap_or_default()
    }

    /// Shows the film at a moment.
    pub(super) fn go_to(&mut self, t: f32, moving: bool) {
        self.reel.at = t.clamp(0.0, self.reel.film.length);
        if let Some(c) = self.reel.film.camera_at(self.reel.at) {
            (self.camera, self.view) = (c, None);
        }
        if let Some(s) = self.reel.film.light_at(self.reel.at, &self.fixtures()) {
            (self.sun, self.brighter, self.haze, self.lamps, self.dials) = (s.sun, s.brighter, s.haze, s.lamps, s.dials);
            if matches!(self.pick, Some(Pick::Own(i)) if i >= self.dials.own.len()) {
                self.pick = None;
            }
        }
        self.touch(moving);
    }

    pub(super) fn play(&mut self, on: bool) {
        // (the picture is busy with what's being saved)
        if on && self.saving() {
            return;
        }
        self.settle();
        if on {
            let from = if self.reel.at >= self.reel.film.length - 0.02 { 0.0 } else { self.reel.at };
            self.reel.playing = Some((Instant::now(), from));
            self.go_to(from, true);
        } else {
            self.reel.playing = None;
            self.touch(false);
        }
    }

    /// The next picture: as many as the screen shows.
    pub(super) fn play_on(&mut self) {
        let Some((since, from)) = self.reel.playing else { return };
        let t = from + since.elapsed().as_secs_f32();
        let done = t >= self.reel.film.length;
        if done {
            self.reel.playing = None;
        }
        self.go_to(t, !done);
    }

    /// Is what's shown not what the film has here?
    pub(super) fn loose(&self, track: Track) -> bool {
        let f = &self.reel.film;
        self.reel.playing.is_none() && self.on_point(track).is_none() && match track {
            Track::Camera => f.camera_at(self.reel.at).is_some_and(|c| c != self.camera),
            Track::Light => f.light_at(self.reel.at, &self.fixtures()).is_some_and(|s| Setup { names: HashMap::new(), place: Default::default(), ..s } != Setup { names: HashMap::new(), place: Default::default(), ..self.setup() }),
        }
    }

    pub(super) fn add_point(&mut self, track: Track) {
        self.number_lights();
        let t = self.reel.at;
        match track {
            Track::Camera => {
                self.reel.home = None;
                self.reel.film.put_camera(t, self.camera.clone());
            }
            Track::Light => self.reel.film.put_light(t, self.setup()),
        }
        self.snap();
        self.touch(false);
    }

    /// Onto the point that's here, if one nearly is.
    pub(super) fn snap(&mut self) {
        let f = &self.reel.film;
        let near = f.camera.iter().map(|k| k.0).chain(f.light.iter().map(|k| k.0)).min_by(|a, b| (a - self.reel.at).abs().total_cmp(&(b - self.reel.at).abs()));
        if let Some(t) = near.filter(|t| (t - self.reel.at).abs() < 0.05) {
            self.reel.at = t;
        }
    }

    pub(super) fn remove_points(&mut self) {
        if let Some(i) = self.on_point(Track::Camera) {
            self.reel.film.camera.remove(i);
        }
        if let Some(i) = self.on_point(Track::Light) {
            self.reel.film.light.remove(i);
        }
        self.reel.home = None;
        self.go_to(self.reel.at, false);
    }

    pub(super) fn give_move(&mut self, how: film::Move) {
        self.settle();
        let moved = self.reel.film.camera_at(self.reel.at).is_some_and(|c| c != self.camera);
        let from = self.reel.home.take().filter(|_| !moved).unwrap_or_else(|| self.camera.clone());
        let scene = self.model.as_ref().map(|m| m.seen(&from, self.ceiling));
        self.reel.film.go(from.clone(), how, |p, d| scene.and_then(|s| s.bvh.hit(p, d)).map_or(f32::MAX, |h| h.0));
        self.reel.home = Some(from);
        self.go_to(0.0, true);
        self.play(true);
    }

    /// Stands still for a moment here, and what comes after waits.
    pub(super) fn give_hold(&mut self, by: f32) {
        self.settle();
        self.number_lights();
        let at = self.reel.at;
        if self.reel.film.hold(at, by, &self.fixtures()) {
            self.reel.home = None;
            self.go_to(at, false);
        } else {
            self.note = Some(super::Note::Trouble(format!("A film can't be longer than {:.0} seconds.", film::LONGEST)));
        }
    }

    pub(super) fn give_ease(&mut self, ease: f32) {
        self.reel.film.ease = ease;
        self.go_to(self.reel.at, false);
    }

    pub(super) fn give_day(&mut self) {
        self.settle();
        self.number_lights();
        let now = self.setup();
        self.reel.film.day(&now);
        self.go_to(0.0, true);
        self.play(true);
    }
}
