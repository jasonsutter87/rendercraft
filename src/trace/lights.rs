//! The lights one can change: the lamps of a model, and those put there by hand.

use super::{Kind, Lamp, Mat, Scene};
use glam::Vec3;
use serde::{Deserialize, Serialize};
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
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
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
    /// a real fitting's shape of light (from an IES file, or one built in), pointing where `aim` says; in place of a beam
    pub profile: Option<super::Profile>,
    /// which of the groups it's in, counting from 1; 0 for none
    pub group: u8,
}

impl Default for Dial {
    fn default() -> Dial {
        Dial { on: true, kelvin: USUAL, colour: None, stops: 0.0, beam: None, aim: None, profile: None, group: 0 }
    }
}

/// How every light is set. What isn't here is as the model has it.
#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Dials {
    pub set: HashMap<u64, Dial>,
    pub own: Vec<Own>,
    /// lights set together, as each light in one is set and then as the group is
    #[serde(default)]
    pub groups: Vec<LightGroup>,
}

/// Some lights, dialled up, down or to another colour together.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct LightGroup {
    pub name: String,
    pub on: bool,
    /// on top of each light's own
    pub stops: f32,
    /// all of them this warm or cool, instead of as each is set
    pub kelvin: f32,
    /// all of them this colour (linear), instead of as each is set
    pub colour: Option<Vec3>,
}

impl Default for LightGroup {
    fn default() -> LightGroup {
        LightGroup { name: String::new(), on: true, stops: 0.0, kelvin: USUAL, colour: None }
    }
}

/// A light added by hand.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Own {
    pub at: Vec3,
    pub dial: Dial,
    /// what it's inside of, and lights up from there
    pub shade: Option<Within>,
    /// given by hand; empty: by what it is
    #[serde(default)]
    pub name: String,
    /// how big the bulb is, from its middle (metres); a bigger one has softer shadows
    #[serde(default = "small")]
    pub radius: f32,
    /// a glowing sheet instead, round `at`: half its edges. It shines to the side their cross product points to
    #[serde(default)]
    pub panel: Option<[Vec3; 2]>,
    /// which one it is, wherever it goes in a film
    #[serde(default)]
    pub id: u64,
}

fn small() -> f32 {
    0.03
}

impl Own {
    pub fn new(at: Vec3, dial: Dial) -> Own {
        Own { at, dial, shade: None, name: String::new(), radius: small(), panel: None, id: 0 }
    }

    /// The corners of a panel, in order round it.
    pub fn corners(&self) -> Option<[Vec3; 4]> {
        self.panel.map(|[u, v]| [self.at - u - v, self.at + u - v, self.at + u + v, self.at - u + v])
    }
}

/// How bright a panel is all over: one of a square metre gives about as much as a bulb.
const PANEL: f32 = 0.16;

/// Something a bulb was put in: how to find it again (a place just off it, and the way in), and its corners.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Within {
    pub ray: [Vec3; 2],
    pub lo: Vec3,
    pub hi: Vec3,
    /// the middle of its open end and which way that faces, when no light comes through the rest
    pub mouth: Option<[Vec3; 2]>,
}

/// Does light come through a shade of this? Not through metal, nor through anything nearly black.
pub fn opaque(color: Vec3, metal: f32) -> bool {
    metal > 0.5 || crate::look::luminance(color) < 0.04
}

/// Is a flat part of something, so big and facing so, the end a lamp shines from? It's under it, and most of it.
/// `size`: of the whole thing.
pub fn is_mouth(area: f32, faces: Vec3, size: Vec3) -> bool {
    faces.z < -0.25 && area > 0.25 * size.x * size.y
}

/// How brightly the open end of a lamp shines: well over what it lights up.
pub const MOUTH: f32 = 5.0;

/// Bigger than this it's furniture, or a wall.
const BIGGEST_SHADE: f32 = 1.5;

/// The triangles of the thing a ray meets, if it could be a lampshade: those that hang together with the one it meets.
pub fn shade(s: &Scene, ray: [Vec3; 2]) -> Option<(Vec<usize>, Within)> {
    let (_, hit) = s.bvh.hit(ray[0], ray[1])?;
    let of = |i: usize| s.things[s.bvh.tris[i].id as usize];
    let thing = of(hit);
    if thing == super::GROUND {
        return None;
    }
    let all: Vec<usize> = (0..s.bvh.tris.len()).filter(|i| of(*i) == thing).collect();
    let corners = |i: usize| {
        let t = &s.bvh.tris[i];
        [t.a, t.a + t.e1, t.a + t.e2]
    };
    let spot = |p: Vec3| (p * 2000.0).round().as_ivec3();
    let mut at: HashMap<_, Vec<usize>> = HashMap::new();
    for i in &all {
        for p in corners(*i) {
            at.entry(spot(p)).or_default().push(*i);
        }
    }
    let (mut tris, mut todo) = (std::collections::HashSet::from([hit]), vec![hit]);
    while let Some(i) = todo.pop() {
        for p in corners(i) {
            for n in at.remove(&spot(p)).unwrap_or_default() {
                if tris.insert(n) {
                    todo.push(n);
                }
            }
        }
    }
    let span = |of: &[usize]| of.iter().flat_map(|i| corners(*i)).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| (lo.min(p), hi.max(p)));
    let mut tris: Vec<usize> = tris.into_iter().collect();
    let (mut lo, mut hi) = span(&tris);
    // (one side of something whose sides don't quite meet)
    if (hi - lo).min_element() < 0.02 {
        tris = all;
        (lo, hi) = span(&tris);
    }
    let size = hi - lo;
    if size.max_element() > BIGGEST_SHADE || size.min_element() < 0.02 {
        return None;
    }
    let m = &s.mats[s.bvh.tris[hit].mat as usize];
    // (a picture's colours aren't known here: it's taken for paper or cloth)
    let mouth = if m.picture.is_none() && opaque(m.color, m.metal) { mouth(s, &tris, lo, hi) } else { None };
    if let Some((only, at)) = mouth {
        return Some((only, Within { ray, lo, hi, mouth: Some(at) }));
    }
    Some((tris, Within { ray, lo, hi, mouth: None }))
}

/// The flat end of something closed, as triangles, its middle and which way it faces.
fn mouth(s: &Scene, tris: &[usize], lo: Vec3, hi: Vec3) -> Option<(Vec<usize>, [Vec3; 2])> {
    let middle = (lo + hi) * 0.5;
    // by the plane they lie in: triangles, area, and the middle times that
    let mut flat: HashMap<_, (Vec<usize>, f32, Vec3, Vec3)> = HashMap::new();
    for i in tris {
        let t = &s.bvh.tris[*i];
        let (n, at) = (t.e1.cross(t.e2), t.a + (t.e1 + t.e2) / 3.0);
        let area = n.length() * 0.5;
        let n = n.normalize_or_zero();
        let n = if n.dot(at - middle) < 0.0 { -n } else { n };
        let f = flat.entry(((n * 50.0).round().as_ivec3(), (n.dot(t.a) * 200.0).round() as i32)).or_insert((vec![], 0.0, Vec3::ZERO, n));
        f.0.push(*i);
        f.1 += area;
        f.2 += at * area;
    }
    let best = flat.into_values().filter(|f| is_mouth(f.1, f.3, hi - lo)).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some((best.0, [best.2 / best.1, best.3]))
}

/// What a shade with a bulb in it is made of: as it was, but light comes through. Or its open end, which shines.
pub fn lit(m: &Mat, own: &Own) -> Mat {
    if own.shade.as_ref().is_some_and(|w| w.mouth.is_some()) {
        return Mat { kind: Kind::Light, color: own.dial.on(WARM), glow: MOUTH, ..Default::default() };
    }
    Mat { kind: Kind::Solid, metal: 0.0, metal_map: None, rough: m.rough.max(0.6), through: 0.5, ..m.clone() }
}

impl Dials {
    /// A light as it shines: as it's set, and then as its group is.
    pub fn in_group(&self, d: &Dial) -> Dial {
        let Some(g) = (d.group as usize).checked_sub(1).and_then(|i| self.groups.get(i)) else { return Dial { group: 0, ..*d } };
        let (kelvin, colour) = match (g.colour, g.kelvin) {
            (Some(c), _) => (d.kelvin, Some(c)),
            (None, k) if k != USUAL => (k, None),
            _ => (d.kelvin, d.colour),
        };
        Dial { on: d.on && g.on, stops: d.stops + g.stops, kelvin, colour, group: 0, ..*d }
    }

    /// Every light as it shines, with no groups left to apply.
    pub fn mixed(&self) -> Dials {
        if self.groups.is_empty() {
            return self.clone();
        }
        Dials {
            set: self.set.iter().map(|(k, d)| (*k, self.in_group(d))).collect(),
            own: self.own.iter().map(|o| Own { dial: self.in_group(&o.dial), ..o.clone() }).collect(),
            groups: vec![],
        }
    }

    /// Takes a group away: its lights are in none, and those in later ones keep theirs.
    pub fn ungroup(&mut self, gone: usize) {
        if gone >= self.groups.len() {
            return;
        }
        self.groups.remove(gone);
        let n = gone as u8 + 1;
        for d in self.set.values_mut().chain(self.own.iter_mut().map(|o| &mut o.dial)) {
            d.group = match d.group {
                g if g == n => 0,
                g if g > n => g - 1,
                g => g,
            };
        }
    }

    /// How many times brighter than it came the brightest is, if it is.
    pub fn loudest(&self) -> f32 {
        self.set.values().chain(self.own.iter().map(|o| &o.dial)).map(|d| self.in_group(d)).filter(|d| d.on).map(|d| d.stops.exp2()).fold(1.0, f32::max)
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
fn beam(middle: Vec3, half: Vec3, radius: f32, d: &Dial, degrees: f32, all_round: Vec3) -> Lamp {
    let to = d.aim.map_or(-Vec3::Z, |a| (a - middle).normalize_or(-Vec3::Z));
    let cos = (degrees.clamp(4.0, 170.0).to_radians() * 0.5).cos();
    let out = half.dot(to.abs()) + radius + 0.02;
    // (all of it in a narrow beam would be blinding; a part is gained, as by the mirror in a spotlight)
    Lamp::Beam { at: middle + to * out, radius, to, cos, light: all_round * (2.0 / (1.0 - cos)).sqrt() }
}

/// A fitting with a profile, from just outside it. As much light goes out as from a bulb, and like a beam it gains some
/// as it's gathered into a narrower shape.
fn shaped(middle: Vec3, half: Vec3, radius: f32, d: &Dial, profile: super::Profile, all_round: Vec3) -> Lamp {
    let aim = d.aim.map_or(-Vec3::Z, |a| (a - middle).normalize_or(-Vec3::Z));
    let out = half.dot(aim.abs()) + radius + 0.02;
    Lamp::Shaped { at: middle + aim * out, radius, aim, profile, light: all_round / profile.spread().sqrt() }
}

/// How much of a lamp's light stays in its shade when the rest is made a beam.
const STAYS: f32 = 0.4;

/// The lights of a scene, as they're set.
pub fn lamps(s: &Scene, d: &Dials) -> Vec<Lamp> {
    let d = &d.mixed();
    let mut out = Vec::with_capacity(s.lamps.len() + d.own.len());
    added_seen(d, &mut out);
    let beams = model_lamps(s, d, &mut out);
    for (of, light) in beams {
        let f = &s.fixtures[of];
        let dial = &d.set[&f.key];
        let (middle, half) = ((f.lo + f.hi) * 0.5, (f.hi - f.lo) * 0.5);
        out.push(match dial.profile {
            Some(p) => shaped(middle, half, 0.02, dial, p, dial.on(light)),
            None => beam(middle, half, 0.02, dial, dial.beam.unwrap_or(40.0), dial.on(light)),
        });
    }
    added_unseen(d, &mut out);
    out
}

/// The lights that were added to be seen themselves: panels, and bulbs that give light all round.
fn added_seen(d: &Dials, out: &mut Vec<Lamp>) {
    for o in d.own.iter().take(MOST_OWN).filter(|o| o.dial.on && o.shade.is_none()) {
        match o.panel {
            Some([u, v]) => out.push(Lamp::Panel { a: o.at - u - v, e1: u * 2.0, e2: v * 2.0, light: o.dial.on(WARM) * PANEL }),
            None if o.dial.beam.is_none() && o.dial.profile.is_none() => out.push(Lamp::Globe { at: o.at, radius: o.radius, light: o.dial.on(WARM * BULB) }),
            None => {}
        }
    }
}

/// The model's lamps, as they're set. Those that are turned into a beam give some light to their shade, and the rest of
/// theirs is gathered, by the light each is part of, in what's given back.
fn model_lamps(s: &Scene, d: &Dials, out: &mut Vec<Lamp>) -> Vec<(usize, Vec3)> {
    let mut beams: Vec<(usize, Vec3)> = vec![];
    for (i, l) in s.lamps.iter().enumerate() {
        let of = s.lamp_of.get(i).copied().unwrap_or(u32::MAX) as usize;
        let Some(dial) = s.fixtures.get(of).and_then(|f| d.set.get(&f.key)) else {
            out.push(l.clone());
            continue;
        };
        if dial.beam.is_some() || dial.profile.is_some() {
            // (some stays in the shade, which would look broken without)
            if let Lamp::Ball { at, radius, light } = l {
                out.push(Lamp::Ball { at: *at, radius: *radius, light: dial.on(*light) * STAYS });
            }
            let (light, gives) = match l {
                Lamp::Ball { light, .. } | Lamp::Globe { light, .. } | Lamp::Beam { light, .. } | Lamp::Shaped { light, .. } => (*light, 1.0),
                Lamp::Panel { e1, e2, light, .. } | Lamp::Face { e1, e2, light, .. } => (*light, e1.cross(*e2).length() * 0.25),
            };
            match beams.iter_mut().find(|b| b.0 == of) {
                Some(b) => b.1 += light * gives,
                None => beams.push((of, light * gives)),
            }
            continue;
        }
        let mut l = l.clone();
        match &mut l {
            Lamp::Ball { light, .. } | Lamp::Globe { light, .. } | Lamp::Beam { light, .. } | Lamp::Panel { light, .. } | Lamp::Face { light, .. } | Lamp::Shaped { light, .. } => *light = dial.on(*light),
        }
        out.push(l);
    }
    beams
}

/// The lights that were added in a shade, or as a spotlight: seen only by what they light.
fn added_unseen(d: &Dials, out: &mut Vec<Lamp>) {
    for Own { at, dial, shade, radius, .. } in d.own.iter().take(MOST_OWN).filter(|o| o.shade.is_some() || (o.panel.is_none() && (o.dial.beam.is_some() || o.dial.profile.is_some()))) {
        let light = dial.on(WARM * BULB);
        let half = shade.as_ref().map_or(Vec3::ZERO, |w| (w.hi - w.lo) * 0.5);
        let radius = if shade.is_some() { (half.max_element() * 0.24).clamp(0.01, 0.05) } else { *radius };
        if let Some([from, way]) = shade.as_ref().and_then(|w| w.mouth) {
            // all of it comes out there
            let d = Dial { aim: Some(dial.aim.unwrap_or(from + way)), ..*dial };
            out.push(beam(from, Vec3::ZERO, 0.02, &d, dial.beam.unwrap_or(150.0), light));
            continue;
        }
        let shaped_ = dial.beam.is_some() || dial.profile.is_some();
        match (dial.profile, dial.beam) {
            (Some(p), _) => out.push(shaped(*at, half, radius, dial, p, light)),
            (None, Some(b)) => out.push(beam(*at, half, radius, dial, b, light)),
            _ => {}
        }
        if !shaped_ || shade.is_some() {
            out.push(Lamp::Ball { at: *at, radius, light: light * if shaped_ { STAYS } else { 1.0 } });
        }
    }
}

/// A glowing material of a light that has been changed.
pub fn glowing(m: &Mat, s: &Scene, d: &Dials) -> Option<Mat> {
    let dial = &d.in_group(d.set.get(&s.fixtures.get(m.fixture? as usize)?.key)?);
    if dial.on {
        return Some(Mat { color: dial.on(m.color), ..m.clone() });
    }
    // what's left is white glass
    Some(Mat { kind: Kind::Solid, color: Vec3::splat(0.6), rough: 0.3, ..m.clone() })
}

/// For a drawing: what a light at `at` gives there, beside an ordinary bulb, and which way: all round, or in a beam.
pub fn lamp_toward(at: Vec3, d: &Dial) -> [[f32; 4]; 3] {
    let c = d.on(Vec3::new(1.0, 0.86, 0.68)).min(Vec3::splat(6.0)) * 0.55;
    let way = d.aim.map_or(-Vec3::Z, |to| (to - at).normalize_or(-Vec3::Z));
    [at.extend(1.0).to_array(), c.extend(1.0).to_array(), way.extend(d.beam.map_or(-1.0, |b| (b.to_radians() * 0.5).cos())).to_array()]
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

    /// A bulb in a paper box lights all of it; in a black one, only its underside can shine.
    #[test]
    fn a_black_shade_shines_from_under_it() {
        use crate::trace::{Bvh, Corners, Tri};
        let boxed = |color: Vec3| {
            let (mut tris, mut corners) = (vec![], vec![]);
            for axis in 0..3 {
                for side in [0.0, 0.2] {
                    let (u, v) = (Vec3::AXES[(axis + 1) % 3] * 0.2, Vec3::AXES[(axis + 2) % 3] * 0.2);
                    let a = Vec3::AXES[axis] * side + Vec3::Z;
                    for (e1, e2) in [(u, u + v), (u + v, v)] {
                        tris.push(Tri { a, e1, e2, mat: 0, id: corners.len() as u32 });
                        corners.push(Corners { normals: [Vec3::Z; 3], uv: Default::default() });
                    }
                }
            }
            Scene { bvh: Bvh::build(tris), lamps: vec![], things: vec![0; 12], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![u32::MAX; 12], corners, mats: vec![Mat { color, ..Default::default() }], paint: vec![None], pictures: vec![] }
        };
        let ray = [Vec3::new(0.11, -1.0, 1.09), Vec3::Y];
        let (tris, paper) = shade(&boxed(Vec3::splat(0.8)), ray).unwrap();
        assert!(tris.len() == 12 && paper.mouth.is_none());
        let black = boxed(Vec3::splat(0.01));
        let (tris, shut) = shade(&black, ray).unwrap();
        let [from, way] = shut.mouth.unwrap();
        assert!(tris.len() == 2 && from.distance(Vec3::new(0.1, 0.1, 1.0)) < 1e-3 && way.z < -0.99);
        let own = Own { shade: Some(shut.clone()), ..Own::new((shut.lo + shut.hi) * 0.5, Dial::default()) };
        let all = lamps(&black, &Dials { own: vec![own], ..Default::default() });
        assert!(matches!(all[..], [Lamp::Beam { at, to, .. }] if at.z < 1.0 && to.z < -0.99));
        assert!(shade(&black, [Vec3::new(5.0, 5.0, 5.0), Vec3::Z]).is_none());
    }

    #[test]
    fn a_group_sets_its_lights_together() {
        let mut d = Dials { groups: vec![LightGroup { name: "Ceiling".into(), stops: 1.0, ..Default::default() }, LightGroup { name: "Desk".into(), on: false, ..Default::default() }], ..Default::default() };
        let lamp = Dial { stops: 0.5, group: 1, ..Dial::default() };
        let desk = Dial { group: 2, ..Dial::default() };
        d.set.insert(1, lamp);
        d.set.insert(2, desk);
        let seen = d.in_group(&lamp);
        assert!(seen.stops == 1.5 && seen.on && seen.group == 0);
        assert!(!d.in_group(&desk).on);
        d.groups[0].colour = Some(Vec3::X);
        assert_eq!(d.in_group(&lamp).colour, Some(Vec3::X));
        assert!(d.mixed().groups.is_empty() && d.mixed().set[&1].stops == 1.5);
        // taking one away leaves its lights in none, and the others in theirs
        d.ungroup(0);
        assert!(d.set[&1].group == 0 && d.set[&2].group == 1 && d.groups.len() == 1);
    }

    #[test]
    fn a_fitting_points_its_shape_where_it_is_aimed() {
        let empty = Scene { bvh: crate::trace::Bvh::build(vec![]), lamps: vec![], things: vec![], lamp_of: vec![], sketch: Default::default(), fixtures: vec![], part_of: vec![], corners: vec![], mats: vec![], paint: vec![], pictures: vec![] };
        let at = Vec3::new(1.0, 1.0, 2.5);
        let dial = Dial { profile: Some(crate::trace::Profile::WallWash), aim: Some(Vec3::new(2.0, 1.0, 2.5)), ..Dial::default() };
        let all = lamps(&empty, &Dials { own: vec![Own::new(at, dial)], ..Default::default() });
        assert!(matches!(all[..], [Lamp::Shaped { aim, at: from, .. }] if aim.x > 0.99 && from.x > at.x), "{all:?}");
        // as much light comes out as from a bulb, gathered into its shape
        let bulb = lamps(&empty, &Dials { own: vec![Own::new(at, Dial::default())], ..Default::default() });
        let ratio = all[0].power() / bulb[0].power();
        assert!((ratio - crate::trace::Profile::WallWash.spread().sqrt()).abs() < 1e-3, "{ratio}");
    }
}
