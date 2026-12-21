//! A film: where the camera is and how it's lit at some moments, and from those at any other.

use crate::setup::{usual, Sane, Setup, MOST_LISTED};
use crate::sun;
use crate::trace::{white, Camera, Dial, Own};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const SHORTEST: f32 = 1.0;
pub const LONGEST: f32 = 60.0;
/// Two moments closer than this are one (seconds).
const SAME: f32 = 0.04;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Film {
    pub length: f32,
    /// by time
    pub camera: Vec<(f32, Camera)>,
    pub light: Vec<(f32, Setup)>,
    /// how gently it starts and stops (0 is at an even speed, 1 from and to a standstill)
    #[serde(default = "smooth")]
    pub ease: f32,
    /// pictures a second in an .mp4
    #[serde(default = "usually")]
    pub fps: f32,
}

fn smooth() -> f32 {
    1.0
}

fn usually() -> f32 {
    FRAME_RATES[0]
}

impl Default for Film {
    fn default() -> Film {
        Film { length: 5.0, camera: vec![], light: vec![], ease: smooth(), fps: usually() }
    }
}

/// Pictures a second to choose from.
pub const FRAME_RATES: [f32; 3] = [24.0, 30.0, 60.0];

/// How a film starts and stops, with what they're called.
pub const EASES: [(f32, &str, &str); 3] = [
    (0.0, "Even", "The same speed all the way, from the first picture to the last"),
    (0.6, "Soft", "Eases in and out a little"),
    (1.0, "Smooth", "Starts and stops gently"),
];

/// As it's typed: "soft".
pub fn eased(name: &str) -> Option<f32> {
    EASES.iter().find(|e| called(e.1) == name).map(|e| e.0)
}

/// A smooth way through some numbers at some times: it stands still at both ends, and never goes past what it's between.
fn curve(keys: &[(f32, f32)], t: f32, ease: f32) -> f32 {
    through(keys, t, false, ease)
}

/// `round`: the end goes on where it began, so it doesn't slow down there. `ease`: how much of its speed it gives up at the ends.
fn through(keys: &[(f32, f32)], t: f32, round: bool, ease: f32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else { return 0.0 };
    if t <= first.0 {
        return first.1;
    }
    if t >= last.0 {
        return last.1;
    }
    let i = keys.partition_point(|k| k.0 <= t) - 1;
    let slope = |i: usize| (keys[i + 1].1 - keys[i].1) / (keys[i + 1].0 - keys[i].0).max(1e-6);
    // (Fritsch and Carlson's: the harmonic mean of the slopes on both sides, or level where it turns)
    let at = |i: usize| {
        let end = i == 0 || i + 1 == keys.len();
        if end && !round {
            return slope(i.min(keys.len() - 2)) * (1.0 - ease.clamp(0.0, 1.0));
        }
        let (a, b) = if end { (slope(keys.len() - 2), slope(0)) } else { (slope(i - 1), slope(i)) };
        if a * b <= 0.0 { 0.0 } else { 2.0 * a * b / (a + b) }
    };
    let (a, b) = (keys[i], keys[i + 1]);
    let w = b.0 - a.0;
    let u = (t - a.0) / w;
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * a.1 + (u3 - 2.0 * u2 + u) * w * at(i) + (3.0 * u2 - 2.0 * u3) * b.1 + (u3 - u2) * w * at(i + 1)
}

/// Degrees, each the short way round from the one before.
fn unwound(of: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = vec![];
    for (t, a) in of {
        let a = out.last().map_or(a, |l| l.1 + (a - l.1 + 180.0).rem_euclid(360.0) - 180.0);
        out.push((t, a));
    }
    out
}

fn curve3(keys: &[(f32, Vec3)], t: f32, ease: f32) -> Vec3 {
    Vec3::from(std::array::from_fn(|i| curve(&keys.iter().map(|k| (k.0, k.1[i])).collect::<Vec<_>>(), t, ease)))
}

fn camera(keys: &[(f32, Camera)], t: f32, ease: f32) -> Option<Camera> {
    if let Some(k) = keys.iter().find(|k| k.0 == t) {
        return Some(k.1.clone());
    }
    keys.first()?;
    let part = |f: &dyn Fn(&Camera) -> f32| keys.iter().map(|(t, c)| (*t, f(c))).collect::<Vec<_>>();
    let way = |c: &Camera| (c.target - c.eye).normalize_or(Vec3::Y);
    let turns = unwound(keys.iter().map(|(t, c)| (*t, way(c).x.atan2(way(c).y).to_degrees())));
    let round = keys.len() > 2 && keys[0].1.eye.distance(keys[keys.len() - 1].1.eye) < 1e-2 && (turns[0].1 - turns[turns.len() - 1].1).abs() > 359.0;
    let turn = through(&turns, t, round, ease).to_radians();
    let tilt = curve(&part(&|c| way(c).z.clamp(-1.0, 1.0).asin()), t, ease);
    let far = curve(&part(&|c| c.eye.distance(c.target).max(0.01).ln()), t, ease).exp();
    let way = Vec3::new(turn.sin() * tilt.cos(), turn.cos() * tilt.cos(), tilt.sin());
    let moved = |f: &dyn Fn(&Camera) -> Vec3| keys.windows(2).map(|w| f(&w[0].1).distance(f(&w[1].1))).sum::<f32>();
    let (eye, target) = if moved(&|c| c.target) < moved(&|c| c.eye) * 0.5 {
        // it goes round something, or toward it: that stays where it is in the picture
        let target = curve3(&keys.iter().map(|(t, c)| (*t, c.target)).collect::<Vec<_>>(), t, ease);
        (target - way * far, target)
    } else {
        let eye = curve3(&keys.iter().map(|(t, c)| (*t, c.eye)).collect::<Vec<_>>(), t, ease);
        (eye, eye + way * far)
    };
    // (what's sharp moves like the distance does: by the same part each time; and one that never was set follows the target)
    let focus = keys.iter().any(|k| k.1.focus.is_some()).then(|| curve(&part(&|c| c.sharp_at().ln()), t, ease).exp());
    Some(Camera { eye, target, fov: curve(&part(&|c| c.fov), t, ease), lens: curve(&part(&|c| c.lens), t, ease), focus, shape: keys[0].1.shape, cut: keys[0].1.cut })
}

/// Between two ways a light is set. Off is as dark as can be, so that lights fade.
fn between(a: &Dial, b: &Dial, t: f32) -> Dial {
    if t <= 0.0 || a == b {
        return *a;
    }
    if t >= 1.0 {
        return *b;
    }
    let mix = |a: f32, b: f32| a + (b - a) * t;
    let gives = |d: &Dial| if d.on { d.stops.exp2() } else { 0.0 };
    // (what is off has no colour of its own)
    let (a, b) = match (a.on, b.on) {
        (false, true) => (Dial { on: false, ..*b }, *b),
        (true, false) => (*a, Dial { on: false, ..*a }),
        _ => (*a, *b),
    };
    let stops = if a.on && b.on { mix(a.stops, b.stops) } else { mix(gives(&a), gives(&b)).max(1e-4).log2() };
    let shown = |d: &Dial| d.colour.map_or_else(|| white(d.kelvin), |c| c / c.max_element().max(1e-3));
    Dial {
        on: a.on || b.on,
        stops,
        kelvin: 1.0 / mix(1.0 / a.kelvin, 1.0 / b.kelvin),
        colour: if a.colour == b.colour { a.colour } else { Some(shown(&a).lerp(shown(&b), t)) },
        beam: match (a.beam, b.beam) {
            (None, None) => None,
            (a, b) => Some(mix(a.unwrap_or(170.0), b.unwrap_or(170.0))),
        },
        aim: match (a.aim, b.aim) {
            (Some(a), Some(b)) => Some(a.lerp(b, t)),
            (a, b) => a.or(b),
        },
        // (a shape can't be partly one and partly another: it changes half way)
        profile: if t < 0.5 { a.profile } else { b.profile },
        // (each comes as its group has it)
        group: 0,
    }
}

fn light(keys: &[(f32, Setup)], t: f32, all: &[u64], ease: f32) -> Option<Setup> {
    let i = keys.partition_point(|k| k.0 <= t).max(1) - 1;
    let (a, b) = (keys.get(i)?, keys.get(i + 1).unwrap_or(&keys[i]));
    if t <= a.0 || a.0 == b.0 {
        return Some(a.1.clone());
    }
    let part = |f: &dyn Fn(&Setup) -> f32| curve(&keys.iter().map(|(t, s)| (*t, f(s))).collect::<Vec<_>>(), t, ease);
    let sun = [curve(&unwound(keys.iter().map(|(t, s)| (*t, s.sun[0]))), t, ease).rem_euclid(360.0), part(&|s| s.sun[1])];
    let u = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
    let u = u * u * (3.0 - 2.0 * u);
    let mut out = Setup { sun, brighter: part(&|s| s.brighter), haze: part(&|s| s.haze).max(0.0), ..a.1.clone() };
    out.lamps = a.1.lamps || b.1.lamps;
    // with all of them off, each one is; and each as its group is, as groups can't be mixed
    let of = |s: &Setup, d: Dial| {
        let d = s.dials.in_group(&d);
        Dial { on: d.on && s.lamps, ..d }
    };
    out.dials.groups.clear();
    let keys: HashSet<u64> = a.1.dials.set.keys().chain(b.1.dials.set.keys()).copied().chain(all.iter().copied().filter(|_| a.1.lamps != b.1.lamps)).collect();
    for k in keys {
        let get = |s: &Setup| of(s, s.dials.set.get(&k).copied().unwrap_or_default());
        out.dials.set.insert(k, between(&get(&a.1), &get(&b.1), u));
    }
    // those added by hand, by what they were given when they were; one that isn't there yet is off
    let there = |s: &Setup, id: u64| s.dials.own.iter().find(|o| o.id == id).map(|o| Own { dial: of(s, o.dial), ..o.clone() });
    let ids: Vec<u64> = a.1.dials.own.iter().map(|o| o.id).chain(b.1.dials.own.iter().map(|o| o.id).filter(|i| a.1.dials.own.iter().all(|o| o.id != *i))).collect();
    out.dials.own = ids.into_iter().filter_map(|id| {
        let (x, y) = match (there(&a.1, id), there(&b.1, id)) {
            (Some(x), Some(y)) => (x, y),
            (Some(x), None) => (x.clone(), Own { dial: Dial { on: false, ..x.dial }, ..x }),
            (None, Some(y)) => (Own { dial: Dial { on: false, ..y.dial }, ..y.clone() }, y),
            (None, None) => return None,
        };
        Some(Own {
            at: x.at.lerp(y.at, u),
            dial: between(&x.dial, &y.dial, u),
            radius: x.radius + (y.radius - x.radius) * u,
            panel: match (x.panel, y.panel) {
                (Some(p), Some(q)) => Some([p[0].lerp(q[0], u), p[1].lerp(q[1], u)]),
                (p, _) => p,
            },
            ..x
        })
    }).collect();
    Some(out)
}

/// Puts something at a moment, in place of what was there.
fn put<T>(keys: &mut Vec<(f32, T)>, at: f32, what: T) {
    match keys.iter_mut().find(|k| (k.0 - at).abs() < SAME) {
        Some(k) => k.1 = what,
        None => {
            let i = keys.partition_point(|k| k.0 < at);
            keys.insert(i, (at, what));
        }
    }
}

impl Sane for Film {
    fn sane(&self) -> bool {
        let at = |t: f32| (0.0..=LONGEST).contains(&t);
        let camera = |c: &Camera| c.eye.to_array().into_iter().chain(c.target.to_array()).chain([c.fov, c.lens]).chain(c.focus).all(usual);
        (SHORTEST..=LONGEST).contains(&self.length)
            && (0.0..=1.0).contains(&self.ease)
            && (1.0..=120.0).contains(&self.fps)
            && self.camera.len().max(self.light.len()) <= MOST_LISTED
            && self.camera.iter().all(|(t, c)| at(*t) && camera(c))
            && self.light.iter().all(|(t, s)| at(*t) && s.sane())
    }
}

impl Film {
    pub fn camera_at(&self, t: f32) -> Option<Camera> {
        camera(&self.camera, t, self.ease)
    }

    /// The same, with every light as it came: what a film is exposed for, so that a lamp turned down gets darker and dusk
    /// doesn't.
    pub fn plain_at(&self, t: f32, all: &[u64]) -> Option<Setup> {
        let plain: Vec<_> = self.light.iter().map(|(t, s)| (*t, Setup { dials: Default::default(), haze: 0.0, ..s.clone() })).collect();
        light(&plain, t, all, self.ease)
    }

    /// `all`: the model's own lights.
    pub fn light_at(&self, t: f32, all: &[u64]) -> Option<Setup> {
        light(&self.light, t, all, self.ease)
    }

    pub fn put_camera(&mut self, t: f32, c: Camera) {
        put(&mut self.camera, t, c);
    }

    pub fn put_light(&mut self, t: f32, s: Setup) {
        put(&mut self.light, t, s);
    }

    /// A light belongs to the whole film: one that's new is there all along, and can be off for a while.
    pub fn know(&mut self, o: &Own) {
        for (_, s) in &mut self.light {
            if s.dials.own.iter().all(|x| x.id != o.id) {
                s.dials.own.push(o.clone());
            }
        }
    }

    pub fn forget(&mut self, id: u64) {
        self.light.iter_mut().for_each(|(_, s)| s.dials.own.retain(|o| o.id != id));
    }

    /// Longer or shorter, everything in it at the same part of the way.
    pub fn stretch(&mut self, to: f32) {
        let to = to.clamp(SHORTEST, LONGEST);
        let by = to / self.length.max(0.1);
        self.camera.iter_mut().for_each(|k| k.0 *= by);
        self.light.iter_mut().for_each(|k| k.0 *= by);
        self.length = to;
    }

    /// Everything stands still for a while from a moment, and what comes after waits that much longer. Not if it would
    /// make the film too long.
    pub fn hold(&mut self, at: f32, by: f32, all: &[u64]) -> bool {
        let at = at.clamp(0.0, self.length);
        if by <= 0.0 || self.length + by > LONGEST {
            return false;
        }
        let (camera, light) = (self.camera_at(at), self.light_at(at, all));
        // (a point that's here already is the start of the hold)
        let later = |t: &f32| *t > at + SAME;
        self.camera.iter_mut().filter(|k| later(&k.0)).for_each(|k| k.0 += by);
        self.light.iter_mut().filter(|k| later(&k.0)).for_each(|k| k.0 += by);
        self.length += by;
        if let Some(c) = camera {
            self.put_camera(at, c.clone());
            self.put_camera(at + by, c);
        }
        if let Some(s) = light {
            self.put_light(at, s.clone());
            self.put_light(at + by, s);
        }
        true
    }

    /// From one camera through a move, over the whole film. `open`: how far one can go from a place in a direction, so that
    /// it doesn't end up in a wall.
    pub fn go(&mut self, from: Camera, how: Move, open: impl Fn(Vec3, Vec3) -> f32) {
        self.camera = how.keys(&from, self.length, open);
    }

    /// A day passing, over the whole film: the sun comes up in the east, crosses the south and sets, and the lamps come on.
    pub fn day(&mut self, from: &Setup) {
        let at = |part: f32, sun: [f32; 2], lamps: bool| (part * self.length, Setup { sun, lamps, ..from.clone() });
        self.light = vec![at(0.0, [85.0, 1.0], false), at(0.26, [165.0, 50.0], false), at(0.5, [255.0, 12.0], false), at(0.65, [272.0, 0.0], true), at(0.82, [281.0, -5.0], true), at(1.0, [290.0, sun::NIGHT], true)];
    }
}

/// Ways for a camera to go, by the names they have in films.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Move {
    PanLeft,
    PanRight,
    TiltUp,
    TiltDown,
    TrackLeft,
    TrackRight,
    PushIn,
    PullBack,
    GoRound,
}

/// With what they're called.
pub const MOVES: [(Move, &str, &str); 9] = [
    (Move::PanLeft, "Pan left", "Turns the head, from right to left"),
    (Move::PanRight, "Pan right", "Turns the head, from left to right"),
    (Move::TiltUp, "Tilt up", "Looks up, from the floor"),
    (Move::TiltDown, "Tilt down", "Looks down, from the ceiling"),
    (Move::TrackLeft, "Track left", "Slides sideways to the left"),
    (Move::TrackRight, "Track right", "Slides sideways to the right"),
    (Move::PushIn, "Push in", "Goes closer, slowly"),
    (Move::PullBack, "Pull back", "Goes back, to see it all"),
    (Move::GoRound, "Go round", "All the way round, and it can loop"),
];

/// As it's typed: "pan-left".
pub fn called(name: &str) -> String {
    name.to_lowercase().replace(' ', "-")
}

pub fn named(name: &str) -> Option<Move> {
    MOVES.iter().find(|m| called(m.1) == name).map(|m| m.0)
}

/// How near the camera goes to a wall (metres).
const OFF_WALLS: f32 = 0.3;

impl Move {
    fn keys(self, c: &Camera, length: f32, open: impl Fn(Vec3, Vec3) -> f32) -> Vec<(f32, Camera)> {
        let way = c.target - c.eye;
        let far = way.length();
        let right = way.cross(Vec3::Z).normalize_or(Vec3::X);
        let wide = c.fov * 16.0 / 9.0;
        let turned = |across: f32, up: f32| {
            let way = Quat::from_rotation_z(-across.to_radians()) * (Quat::from_axis_angle(right, up.to_radians()) * way);
            Camera { target: c.eye + way, ..c.clone() }
        };
        let room = |to: Vec3| (open(c.eye, to) - OFF_WALLS).max(0.0);
        // as far one way as the other, or if there's no room there, further the other way
        let wide_track = far * 0.28;
        let (lefts, rights) = (room(-right), room(right));
        let a = lefts.min(wide_track * 0.5);
        let b = rights.min(wide_track - a);
        let a = lefts.min(wide_track - b);
        let slid = |by: f32| Camera { eye: c.eye + right * by, target: c.target + right * by, ..c.clone() };
        let near = Camera { eye: c.eye + way / far.max(1e-3) * (far * 0.35).min(room(way / far.max(1e-3))), ..c.clone() };
        // what one looks at now is in the middle of it
        let both = |a: Camera, b: Camera| vec![(0.0, a), (length, b)];
        match self {
            Move::PanRight => both(turned(wide * -0.22, 0.0), turned(wide * 0.22, 0.0)),
            Move::PanLeft => both(turned(wide * 0.22, 0.0), turned(wide * -0.22, 0.0)),
            Move::TiltUp => both(turned(0.0, c.fov * -0.3), turned(0.0, c.fov * 0.3)),
            Move::TiltDown => both(turned(0.0, c.fov * 0.3), turned(0.0, c.fov * -0.3)),
            Move::TrackRight => both(slid(-a), slid(b)),
            Move::TrackLeft => both(slid(b), slid(-a)),
            Move::PushIn => both(c.clone(), near),
            Move::PullBack => both(near, c.clone()),
            Move::GoRound => {
                const STEPS: usize = 24;
                let around = |part: f32| Quat::from_rotation_z(part * std::f32::consts::TAU) * (c.eye - c.target).with_z(0.0).normalize_or(Vec3::Y);
                let middle = c.target.with_z(c.eye.z);
                let out = (c.eye - middle).length();
                // a house seen from outside is itself what's in the way, or there's nothing about: then it's simply a circle
                if !(out..500.0).contains(&open(middle, around(0.0))) {
                    return (0..=STEPS).map(|i| {
                        let part = i as f32 / STEPS as f32;
                        (part * length, Camera { eye: c.target + around(part) * out + Vec3::Z * (c.eye.z - c.target.z), ..c.clone() })
                    }).collect();
                }
                // in a room it goes round the open middle of it, along the walls, looking in
                let far_from = |m: Vec3, part: f32| [-0.15, 0.0, 0.15].iter().map(|z| open(m + Vec3::Z * z, around(part))).fold(30.0, f32::min);
                let mut m = c.eye;
                for _ in 0..4 {
                    m = (0..96).map(|i| i as f32 / 96.0).map(|p| m + around(p) * far_from(m, p) * 0.98).sum::<Vec3>() / 96.0;
                }
                let target = m.with_z(c.target.z);
                (0..=STEPS).map(|i| {
                    let part = i as f32 / STEPS as f32;
                    // (the nearest of what's about there: a lamp is easily missed)
                    let near = (-8..=8).map(|k| far_from(m, part + k as f32 / 8.0 / STEPS as f32)).fold(f32::MAX, f32::min);
                    (part * length, Camera { eye: m + around(part) * (near - OFF_WALLS).clamp(0.1, out.max(1.0)), target, ..c.clone() })
                }).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(eye: [f32; 3], target: [f32; 3]) -> Camera {
        Camera { eye: eye.into(), target: target.into(), fov: 40.0, lens: 0.0, focus: None, shape: Default::default(), cut: None }
    }

    #[test]
    fn a_curve_goes_through_its_points_and_never_past_them() {
        let k = [(0.0, 0.0), (1.0, 1.0), (3.0, 1.2), (4.0, 5.0)];
        for p in k {
            assert!((curve(&k, p.0, 1.0) - p.1).abs() < 1e-5);
        }
        let all: Vec<f32> = (0..=400).map(|i| curve(&k, i as f32 * 0.01, 1.0)).collect();
        assert!(all.windows(2).all(|w| w[1] >= w[0] - 1e-5));
        // from a standstill, to a standstill
        assert!(curve(&[(0.0, 0.0), (1.0, 1.0)], 0.02, 1.0) < 0.002 && curve(&[(0.0, 0.0), (1.0, 1.0)], 0.98, 1.0) > 0.998);
        assert!((curve(&unwound([(0.0, 350.0), (1.0, 10.0)].into_iter()), 0.5, 1.0) - 360.0).abs() < 1e-3);
    }

    #[test]
    fn what_is_sharp_and_how_blurred_goes_through_a_film() {
        let mut a = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.5]);
        let mut b = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.5]);
        // (not set anywhere: sharp where it looks, as before)
        let mut f = Film::default();
        f.put_camera(0.0, a.clone());
        f.put_camera(4.0, b.clone());
        assert!(f.camera_at(2.0).unwrap().focus.is_none() && f.camera_at(2.0).unwrap().lens == 0.0);
        // sharp up close, then far away, and blurrier by then
        a.focus_on(2.0);
        b.focus_on(8.0);
        b.set_blur(1.0);
        let mut f = Film::default();
        f.put_camera(0.0, a.clone());
        f.put_camera(4.0, b.clone());
        let (start, middle, end) = (f.camera_at(0.0).unwrap(), f.camera_at(2.0).unwrap(), f.camera_at(4.0).unwrap());
        assert!(start == a && end == b);
        assert!((middle.focus.unwrap() - 4.0).abs() < 0.01 && middle.lens > 0.0 && middle.lens < end.lens, "{middle:?}");
        // (a camera that's never been given one is sharp at its target, and follows it)
        let mut c = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.5]);
        c.focus_on(8.0);
        let mut f = Film::default();
        f.put_camera(0.0, cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.5]));
        f.put_camera(4.0, c);
        assert!((f.camera_at(2.0).unwrap().focus.unwrap() - 5.66).abs() < 0.05);
    }

    #[test]
    fn cameras_pan_track_and_go_round() {
        let c = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.0]);
        let go = |m: Move| {
            let mut f = Film::default();
            f.go(c.clone(), m, |_, _| f32::MAX);
            (0..=20).map(|i| f.camera_at(i as f32 * 0.25).unwrap()).collect::<Vec<_>>()
        };
        let pan = go(Move::PanRight);
        assert!(pan.iter().all(|p| p.eye.distance(c.eye) < 1e-4) && pan[0].target.x < -0.5 && pan[20].target.x > 0.5);
        let tilt = go(Move::TiltUp);
        assert!(tilt[0].target.z < tilt[10].target.z && tilt[10].target.z < tilt[20].target.z && tilt.iter().all(|p| p.eye.distance(c.eye) < 1e-4));
        let track = go(Move::TrackRight);
        let way = |p: &Camera| (p.target - p.eye).normalize();
        assert!(track[20].eye.x > track[0].eye.x + 0.8 && track.iter().all(|p| way(p).distance(way(&c)) < 1e-3));
        for p in go(Move::GoRound) {
            assert!((p.eye.distance(c.target) - c.eye.distance(c.target)).abs() < 0.02 && p.target.distance(c.target) < 1e-3);
        }
        // a wall on the left, and a room to go round in
        let mut f = Film::default();
        let wall = |p: Vec3, d: Vec3| if d.x < 0.0 { (p.x + 0.5) / -d.x } else { f32::MAX };
        f.go(c.clone(), Move::TrackRight, wall);
        let (a, b) = (&f.camera[0].1.eye, &f.camera[1].1.eye);
        assert!((a.x + 0.2).abs() < 1e-4 && (b.x - a.x - c.eye.distance(c.target) * 0.28).abs() < 1e-3);
        let square = |p: Vec3, d: Vec3| [((5.0 - p.x * d.x.signum()) / d.x.abs()), ((4.5 - p.y * d.y.signum()) / d.y.abs())].into_iter().fold(f32::MAX, f32::min);
        f.go(c.clone(), Move::GoRound, |p, d| square(p + Vec3::X * 3.0, d));
        assert!((0..=100).all(|i| { let e = f.camera_at(i as f32 * 0.05).unwrap().eye; e.x < 1.9 && e.x > -7.9 && e.y.abs() < 4.4 }));
        let push = go(Move::PushIn);
        assert!(push[20].eye.distance(c.target) < push[0].eye.distance(c.target) * 0.7 && push.iter().all(|p| p.target.distance(c.target) < 1e-3));
    }

    #[test]
    fn lights_fade_and_move() {
        let dark = Setup { lamps: false, sun: [200.0, 40.0], ..Default::default() };
        let mut own = Own::new(Vec3::ZERO, Dial { colour: Some(Vec3::X), ..Default::default() });
        own.id = 7;
        let mut lit = Setup { lamps: true, sun: [260.0, -10.0], haze: 40.0, ..Default::default() };
        lit.dials.own.push(own.clone());
        let mut after = lit.clone();
        after.dials.own[0].at = Vec3::X * 2.0;
        let f = Film { length: 4.0, camera: vec![], light: vec![(0.0, dark.clone()), (2.0, lit.clone()), (4.0, after)], ..Default::default() };
        assert_eq!(f.light_at(0.0, &[5]), Some(dark));
        let half = f.light_at(1.0, &[5]).unwrap();
        let lamp = half.dials.set[&5];
        assert!(half.lamps && lamp.on && (lamp.stops + 1.0).abs() < 1e-3, "half the light");
        assert!(half.sun[1] < 40.0 && half.sun[1] > -10.0 && half.haze > 5.0 && half.haze < 40.0);
        assert!(half.dials.own.len() == 1 && half.dials.own[0].dial.colour == Some(Vec3::X));
        assert!((f.light_at(3.0, &[5]).unwrap().dials.own[0].at.x - 1.0).abs() < 1e-3);
        assert_eq!(f.light_at(9.0, &[]).unwrap().sun, [260.0, -10.0]);
        let warm_to_blue = between(&Dial { kelvin: 2700.0, ..Default::default() }, &Dial { colour: Some(Vec3::Z), ..Default::default() }, 0.5).colour.unwrap();
        assert!(warm_to_blue.x > 0.3 && warm_to_blue.z > 0.5);
    }

    #[test]
    fn a_day_goes_from_morning_to_night() {
        let mut f = Film::default();
        f.day(&Setup::default());
        let sun: Vec<f32> = (0..=50).map(|i| f.light_at(i as f32 * 0.1, &[]).unwrap().sun[1]).collect();
        assert!(sun[0] < 5.0 && sun.iter().copied().fold(0.0, f32::max) > 45.0 && sun[50] == sun::NIGHT);
        f.stretch(10.0);
        assert!(f.light.last().unwrap().0 == 10.0 && f.length == 10.0);
        f.put_light(10.01, Setup::default());
        f.put_light(4.0, Setup::default());
        assert!(f.light.len() == 7 && f.light.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn a_film_eases_in_and_out_as_much_as_it_is_told_to() {
        let k = [(0.0, 0.0), (2.0, 1.0)];
        let speed = |ease: f32, t: f32| (curve(&k, t + 0.01, ease) - curve(&k, t, ease)) / 0.01;
        // smooth: standing still at both ends, quick in the middle; even: the same all the way
        assert!(speed(1.0, 0.0) < 0.01 && speed(1.0, 1.99) < 0.01 && speed(1.0, 1.0) > 0.7);
        assert!((speed(0.0, 0.0) - 0.5).abs() < 0.01 && (speed(0.0, 1.0) - 0.5).abs() < 0.01 && (speed(0.0, 1.98) - 0.5).abs() < 0.01);
        let soft = speed(0.6, 0.0);
        assert!(soft > 0.1 && soft < 0.4);
        // it still goes from one to the other, and never past
        for e in [0.0, 0.6, 1.0] {
            assert!(curve(&k, 0.0, e).abs() < 1e-6 && (curve(&k, 2.0, e) - 1.0).abs() < 1e-6);
            assert!((0..=200).map(|i| curve(&k, i as f32 * 0.01, e)).collect::<Vec<_>>().windows(2).all(|w| w[1] >= w[0] - 1e-5));
        }
        // and for a camera: by the film's own setting
        let c = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.0]);
        let mut f = Film::default();
        f.go(c, Move::TrackRight, |_, _| f32::MAX);
        let first = |f: &Film| f.camera_at(0.05).unwrap().eye.distance(f.camera_at(0.0).unwrap().eye);
        let smooth = first(&f);
        f.ease = 0.0;
        assert!(first(&f) > smooth * 10.0);
        assert_eq!(eased("even"), Some(0.0));
        assert_eq!(eased("smooth"), Some(1.0));
        assert_eq!(eased("fast"), None);
    }

    #[test]
    fn a_hold_keeps_the_camera_still_and_the_rest_waits() {
        let c = cam([0.0, -4.0, 1.5], [0.0, 0.0, 1.0]);
        let mut f = Film::default();
        f.go(c, Move::TrackRight, |_, _| f32::MAX);
        let (start, end) = (f.camera[0].1.clone(), f.camera[1].1.clone());
        let there = f.camera_at(2.0).unwrap();
        assert!(f.hold(2.0, 1.5, &[]) && f.length == 6.5);
        // still for the beat, then on to where it was going, a beat later
        for t in [2.0, 2.4, 3.0, 3.5] {
            assert!(f.camera_at(t).unwrap().eye.distance(there.eye) < 1e-4, "{t}");
        }
        assert!(f.camera_at(2.0).unwrap().eye.distance(f.camera_at(3.5).unwrap().eye) < 1e-4);
        assert!(f.camera_at(0.0).unwrap().eye == start.eye && f.camera_at(6.5).unwrap().eye == end.eye);
        assert!(f.camera_at(5.0).unwrap().eye.x < end.eye.x && f.camera_at(1.0).unwrap().eye.x > start.eye.x);
        assert!(f.camera.windows(2).all(|w| w[0].0 < w[1].0) && f.sane());
        // not for as long as a film can be
        assert!(!f.hold(1.0, LONGEST, &[]) && f.length == 6.5);
        // lights wait too
        let mut d = Film::default();
        d.day(&Setup::default());
        let noon = d.light_at(1.3, &[]).unwrap().sun;
        assert!(d.hold(1.3, 1.0, &[]) && d.length == 6.0 && d.light_at(2.0, &[]).unwrap().sun == noon && d.light.last().unwrap().0 == 6.0);
    }

    #[test]
    fn old_films_read_as_they_were() {
        let old = r#"{"length":4.0,"camera":[],"light":[]}"#;
        let f: Film = serde_json::from_str(old).unwrap();
        assert!(f.length == 4.0 && f.ease == 1.0 && f.fps == 24.0 && f.sane());
        let back: Film = serde_json::from_str(&serde_json::to_string(&Film { fps: 30.0, ease: 0.6, ..f }).unwrap()).unwrap();
        assert!(back.fps == 30.0 && back.ease == 0.6);
    }
}
