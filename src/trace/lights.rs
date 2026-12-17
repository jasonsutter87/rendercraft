//! The lights one can change: the lamps of a model, and those put there by hand.

use super::{Kind, Lamp, Mat, Scene};
use glam::Vec3;
use std::collections::HashMap;

/// What a household bulb sends each way. (The sun gives 6, so in life this would be a tenth of it; but a lamp that is on in
/// a photograph is there to be seen.)
pub const BULB: f32 = 0.04;
pub const WARM: Vec3 = Vec3::new(1.0, 0.78, 0.54);
/// How warm lamps are when nobody says, in kelvin.
pub const USUAL: f32 = 2700.0;
/// As many as may be added by hand.
pub const MOST_OWN: usize = 32;

/// Something in the model that gives light, as a whole: a lamp with its shade, a downlight, a candle.
#[derive(Clone, Debug)]
pub struct Fixture {
    /// the same each time the model is opened, with or without its ceiling
    pub key: u64,
    pub name: String,
    pub lo: Vec3,
    pub hi: Vec3,
}

/// How a light is set.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dial {
    pub on: bool,
    pub kelvin: f32,
    /// instead of white (linear)
    pub colour: Option<Vec3>,
    /// in stops: 1 is twice as bright
    pub stops: f32,
    /// a beam so many degrees wide, instead of light all round
    pub beam: Option<f32>,
    /// what the beam points at; straight down without
    pub aim: Option<Vec3>,
}

impl Default for Dial {
    fn default() -> Dial {
        Dial { on: true, kelvin: USUAL, colour: None, stops: 0.0, beam: None, aim: None }
    }
}

/// How every light is set. What isn't here is as the model has it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Dials {
    pub set: HashMap<u64, Dial>,
    /// added by hand, and where
    pub own: Vec<(Vec3, Dial)>,
}

impl Dials {
    /// How many times brighter than it came the brightest is, if it is.
    pub fn loudest(&self) -> f32 {
        self.set.values().chain(self.own.iter().map(|o| &o.1)).filter(|d| d.on).map(|d| d.stops.exp2()).fold(1.0, f32::max)
    }
}

/// The colour of a lamp so warm, as bright as any other.
pub fn white(kelvin: f32) -> Vec3 {
    const AT: [(f32, Vec3); 4] = [(1800.0, Vec3::new(1.0, 0.56, 0.22)), (USUAL, WARM), (4000.0, Vec3::new(1.0, 0.92, 0.84)), (6500.0, Vec3::new(0.72, 0.88, 1.15))];
    // (the eye counts in steps of one over the temperature)
    let t = |k: f32| 1.0 / k;
    let k = kelvin.clamp(AT[0].0, AT[3].0);
    let i = AT.windows(2).position(|w| k <= w[1].0).unwrap_or(2);
    let (a, b) = (AT[i], AT[i + 1]);
    let c = a.1.lerp(b.1, (t(k) - t(a.0)) / (t(b.0) - t(a.0)));
    c * (crate::look::luminance(WARM) / crate::look::luminance(c))
}

impl Dial {
    /// What to multiply a light's own colour by.
    fn by(&self) -> Vec3 {
        if !self.on {
            return Vec3::ZERO;
        }
        self.stops.exp2() * if self.kelvin == USUAL { Vec3::ONE } else { white(self.kelvin) / WARM }
    }

    /// Light of this colour, as set.
    pub fn on(&self, light: Vec3) -> Vec3 {
        match self.colour {
            // (as bright as it was, as far as a deep colour can be)
            Some(c) if self.on => c / c.max_element().max(1e-3) * light.max_element() * self.stops.exp2(),
            _ => light * self.by(),
        }
    }
}

/// A beam from a thing this big: from just outside it, so that it isn't in its own way.
fn beam(middle: Vec3, half: Vec3, d: &Dial, degrees: f32, all_round: Vec3) -> Lamp {
    let to = d.aim.map_or(-Vec3::Z, |a| (a - middle).normalize_or(-Vec3::Z));
    let cos = (degrees.clamp(4.0, 170.0).to_radians() * 0.5).cos();
    let radius = 0.02;
    let out = half.dot(to.abs()) + radius + 0.02;
    // (all of it in a narrow beam would be blinding; a part is gained, as by the mirror in a spotlight)
    Lamp::Beam { at: middle + to * out, radius, to, cos, light: all_round * (2.0 / (1.0 - cos)).sqrt() }
}

/// The lights of a scene, as they're set.
pub fn lamps(s: &Scene, d: &Dials) -> Vec<Lamp> {
    let mut out = Vec::with_capacity(s.lamps.len() + d.own.len());
    // the light of those that are turned into a beam
    let mut beams: Vec<(usize, Vec3)> = vec![];
    for (i, l) in s.lamps.iter().enumerate() {
        let of = s.lamp_of.get(i).copied().unwrap_or(u32::MAX) as usize;
        let Some(dial) = s.fixtures.get(of).and_then(|f| d.set.get(&f.key)) else {
            out.push(l.clone());
            continue;
        };
        if dial.beam.is_some() {
            let (light, gives) = match l {
                Lamp::Ball { light, .. } | Lamp::Beam { light, .. } => (*light, 1.0),
                Lamp::Face { e1, e2, light, .. } => (*light, e1.cross(*e2).length() * 0.25),
            };
            match beams.iter_mut().find(|b| b.0 == of) {
                Some(b) => b.1 += light * gives,
                None => beams.push((of, light * gives)),
            }
            continue;
        }
        let mut l = l.clone();
        match &mut l {
            Lamp::Ball { light, .. } | Lamp::Beam { light, .. } | Lamp::Face { light, .. } => *light = dial.on(*light),
        }
        out.push(l);
    }
    for (of, light) in beams {
        let f = &s.fixtures[of];
        let dial = &d.set[&f.key];
        out.push(beam((f.lo + f.hi) * 0.5, (f.hi - f.lo) * 0.5, dial, dial.beam.unwrap_or(40.0), dial.on(light)));
    }
    for (at, dial) in d.own.iter().take(MOST_OWN) {
        let light = dial.on(WARM * BULB);
        out.push(match dial.beam {
            Some(b) => beam(*at, Vec3::ZERO, dial, b, light),
            None => Lamp::Ball { at: *at, radius: 0.03, light },
        });
    }
    out
}

/// A glowing material of a light that has been changed.
pub fn glowing(m: &Mat, s: &Scene, d: &Dials) -> Option<Mat> {
    let dial = d.set.get(&s.fixtures.get(m.fixture? as usize)?.key)?;
    if dial.on {
        return Some(Mat { color: dial.on(m.color), ..m.clone() });
    }
    // what's left is white glass
    Some(Mat { kind: Kind::Solid, color: Vec3::splat(0.6), rough: 0.3, ..m.clone() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::luminance;

    #[test]
    fn warm_and_cool_are_as_bright_as_each_other() {
        assert!((white(USUAL) - WARM).abs().max_element() < 1e-5);
        for k in [1800.0, 2700.0, 3500.0, 5000.0, 6500.0] {
            assert!((luminance(white(k)) - luminance(WARM)).abs() < 1e-4);
        }
        assert!(white(1800.0).x > white(1800.0).z * 4.0 && white(6500.0).z > white(6500.0).x);
    }

    #[test]
    fn a_dial_does_what_it_says() {
        let l = Vec3::new(0.4, 0.3, 0.2);
        assert_eq!(Dial::default().on(l), l);
        assert_eq!(Dial { on: false, colour: Some(Vec3::X), ..Default::default() }.on(l), Vec3::ZERO);
        assert_eq!(Dial { stops: 1.0, ..Default::default() }.on(l), l * 2.0);
        assert_eq!(Dial { colour: Some(Vec3::Z * 0.5), ..Default::default() }.on(l), Vec3::Z * 0.4);
    }
}
