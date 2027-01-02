//! From a model's surfaces to what the tracer draws: triangles and materials.

use crate::soften::{soften, Edge, Face};
use crate::{materials, model, surfaces, trace};
use crate::trace::{Bvh, Corners, Fixture, Kind, Lamp, Mat, Picture, Scene, Tri, BULB, WARM};
use glam::{DVec3, Vec2, Vec3};
use sketchcraft::deadline;
use sketchcraft::model::{Id, Material};
use sketchcraft::texmap::{decode_capped, FaceMap};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

pub fn linear(c: [f32; 3]) -> Vec3 {
    Vec3::from(c.map(|c| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }))
}

/// The corners of the box round some points. (Infinite and empty if there are none.)
pub fn span<'a>(points: impl IntoIterator<Item = &'a DVec3>) -> (DVec3, DVec3) {
    points.into_iter().fold((DVec3::INFINITY, DVec3::NEG_INFINITY), |(lo, hi), p| (lo.min(*p), hi.max(*p)))
}

#[derive(Default)]
struct Pictures {
    list: Vec<Picture>,
    by_name: HashMap<String, Option<u32>>,
    /// the same picture is often in many materials
    by_data: HashMap<(u64, usize, bool), Option<u32>>,
    #[cfg(test)]
    other: usize,
}

/// How many pixels a model's pictures have between them before the rest are made smaller, and then left out. A picture
/// that's all one color takes no room in a file, and 50 MB here.
const PLENTY: usize = 200 << 20;
const MOST_PIXELS: usize = 260 << 20;
const SMALLER: u32 = 512;

impl Pictures {
    /// The picture in a data: URL, kept once under `name`. `color`: its numbers are sRGB, not plain measures.
    fn add(&mut self, name: String, data: &str, color: bool) -> Option<u32> {
        if let Some(i) = self.by_name.get(&name) {
            return *i;
        }
        let mut h = std::hash::DefaultHasher::new();
        data.hash(&mut h);
        let same = (h.finish(), data.len(), color);
        if let Some(i) = self.by_data.get(&same) {
            self.by_name.insert(name, *i);
            return *i;
        }
        let used = self.pixels();
        let i = match if used < MOST_PIXELS { decode_capped(data) } else { Err(anyhow::anyhow!("this model has too many pictures")) } {
            Ok(img) => {
                let img = if used > PLENTY && img.width().max(img.height()) > SMALLER { image::DynamicImage::from(img).thumbnail(SMALLER, SMALLER).to_rgb8() } else { img };
                let px = img.pixels().map(|p| p.0.map(|v| v as f32 / 255.0)).map(|p| if color { linear(p) } else { p.into() }).collect();
                self.list.push(Picture { w: img.width(), h: img.height(), px });
                Some(self.list.len() as u32 - 1)
            }
            Err(e) => {
                eprintln!("the picture of {name} was left out: {e}");
                None
            }
        };
        self.by_name.insert(name, i);
        self.by_data.insert(same, i);
        i
    }

    fn pixels(&self) -> usize {
        let all = self.list.iter().map(|p| p.px.len()).sum::<usize>();
        #[cfg(test)]
        let all = all + self.other;
        all
    }

    /// A picture of our own making, kept once under `name`.
    fn make(&mut self, name: String, how: impl FnOnce(&[Picture]) -> Option<Picture>) -> Option<u32> {
        if let Some(i) = self.by_name.get(&name) {
            return *i;
        }
        let i = Some(()).filter(|_| self.pixels() < MOST_PIXELS).and_then(|_| how(&self.list)).map(|p| {
            self.list.push(p);
            self.list.len() as u32 - 1
        });
        self.by_name.insert(name, i);
        i
    }
}

/// How the picture of a surface lies, when it's one of ours.
#[derive(Clone, Copy)]
struct Lay {
    size: [f32; 2],
    upright: bool,
    /// along the longest side, as boards are cut
    lengthwise: bool,
}

/// The glow of a lamp's material, beside the light the sky gives.
pub(crate) const GLOW: f32 = 20.0;
/// The glow of what is only called a light: a downlight, a strip of LEDs.
const FITTING: f32 = 5.0;

/// The model's own picture for a material, and what came with it: how rough and metal it is by the point, and its bumps.
/// `depth`: how deep the bumps are made when the model gave none.
fn own_picture(out: &mut Mat, name: &str, m: &Material, depth: f32, pics: &mut Pictures) {
    let Some(t) = m.texture.as_ref() else { return };
    out.picture = pics.add(name.to_string(), &t.data, true);
    if out.picture.is_some() {
        out.color = Vec3::ONE;
    }
    let maps = m.maps.as_ref().filter(|_| out.picture.is_some());
    let mut map = |what: &str, data: Option<&String>| data.and_then(|d| pics.add(format!("{name} ({what})"), d, false));
    out.rough_map = map("roughness", maps.and_then(|k| k.roughness.as_ref()));
    out.metal_map = map("metalness", maps.and_then(|k| k.metalness.as_ref()));
    out.normal_map = map("normal", maps.and_then(|k| k.normal.as_ref()));
    out.bumps = maps.map_or(1.0, |k| k.normal_strength);
    if out.rough_map.is_some() {
        out.rough = 1.0;
    }
    if out.metal_map.is_some() {
        out.metal = 1.0;
    }
    if let (None, Some(p), true) = (out.normal_map, out.picture, depth > 0.0) {
        let size = [t.width as f32, t.height as f32];
        out.normal_map = pics.make(format!("{name} (bumps)"), |all| Some(materials::bumps(&all[p as usize], size, depth)));
    }
}

/// How many candelas a square metre a brightness of 1 is, when a lamp of 800 lumens is as bright as `BULB`.
const NITS: f64 = 1970.0;

fn area(s: &model::Surface) -> f64 {
    let one = |l: &[DVec3]| (1..l.len().max(2) - 1).map(|i| (l[i] - l[0]).cross(l[i + 1] - l[0])).sum::<DVec3>().length() * 0.5;
    (one(&s.outer) - s.holes.iter().map(|h| one(h)).sum::<f64>()).max(0.0)
}

/// How rough glass is that one sees clearly through, and frosted glass at the least.
const CLEAR: f32 = 0.1;
const FROSTED: f32 = 0.45;

fn mat(s: &model::Surface, kind: surfaces::Kind, thin: bool, floor: bool, from: &model::Scene, areas: &HashMap<&str, f64>, pics: &mut Pictures) -> (Mat, Option<Lay>) {
    let name = s.material.as_deref().unwrap_or_default();
    let m = from.materials.get(name);
    // nothing real is whiter than this
    let color = linear(s.color).min(Vec3::splat(0.86));
    let mut look = materials::finish(kind, color, floor);
    if thin {
        look = look.sheer();
    }
    let own = m.and_then(|m| m.texture.as_ref());
    let mut out = Mat {
        kind: match kind {
            surfaces::Kind::Glass => Kind::Glass,
            surfaces::Kind::Glow => Kind::Light,
            _ => Kind::Solid,
        },
        color,
        rough: look.rough,
        metal: look.metal,
        sheen: look.sheen,
        through: if thin { 0.5 } else { 0.0 },
        glow: m.and_then(|m| m.emission).filter(|e| *e > 0.0).map_or(FITTING, |e| GLOW * e),
        ..Default::default()
    };
    if kind == surfaces::Kind::Glow && m.and_then(|m| m.emission).is_none() {
        out.color = WARM;
    }
    if let Some(m) = m.filter(|m| m.texture.is_some()) {
        own_picture(&mut out, name, m, look.depth, pics);
    }
    // what the file says of it wins
    if let Some(l) = m.and_then(|m| m.lamp).filter(|l| l.lumens > 0.0) {
        // its light, shared by all that's painted with it
        let area = areas.get(name).copied().unwrap_or_default();
        let white = trace::white(f32::from(l.kelvin));
        out.color = white / white.max_element();
        out.glow = ((f64::from(l.lumens) / (std::f64::consts::PI * area.max(1e-6) * NITS)) as f32 / crate::look::luminance(out.color)).min(1e4);
    }
    out.rough = m.and_then(|m| m.roughness).unwrap_or(out.rough);
    out.metal = m.and_then(|m| m.metalness).unwrap_or(out.metal);
    if out.kind == Kind::Glass {
        // (many files call every material rough, clear glass too: only its name says that it's frosted)
        out.rough = if surfaces::words(name).iter().any(|w| ["frosted", "etched", "sandblasted", "satin", "opal"].contains(&w.as_str())) { out.rough.clamp(FROSTED, 1.0) } else { out.rough.min(CLEAR) };
    }
    let Some(g) = look.grain.filter(|_| own.is_none()) else { return (out, None) };
    out.picture = pics.make(format!("grain {}", g.name), |_| g.load());
    if out.picture.is_some() {
        out.color *= materials::GRAIN_TOP;
    }
    if let (Some(p), true) = (out.picture, look.depth > 0.0) {
        out.normal_map = pics.make(format!("grain {} {}", g.name, look.depth), |all| Some(materials::bumps(&all[p as usize], g.size, look.depth)));
    }
    (out, Some(Lay { size: g.size, upright: g.upright, lengthwise: kind == surfaces::Kind::Wood }))
}

/// Where the corners of a surface fall in a picture of ours: flat on it, and not the same part of it on every thing.
fn lay_on(l: &Lay, s: &model::Surface) -> impl Fn(DVec3) -> Vec2 {
    let n = s.normal.normalize_or(DVec3::Z);
    let (mut u, mut v) = sketchcraft::geom::basis(n);
    if l.lengthwise {
        let sides = s.outer.iter().zip(s.outer.iter().cycle().skip(1)).map(|(a, b)| *b - *a);
        let long = sides.max_by(|a, b| a.length_squared().total_cmp(&b.length_squared())).unwrap_or(u);
        // (either way along is the same; take one, so that neighbours agree)
        let long = if long.dot(DVec3::new(1.0, 0.9, 0.8)) < 0.0 { -long } else { long };
        if let Some(along) = (long - n * long.dot(n)).try_normalize() {
            (u, v) = (along, n.cross(along));
        }
    }
    if l.upright {
        (u, v) = (-v, u);
    }
    let mut h = std::hash::DefaultHasher::new();
    (&s.names, &s.material).hash(&mut h);
    let h = h.finish();
    let shift = Vec2::new((h % 997) as f32 / 997.0, (h / 997 % 991) as f32 / 991.0);
    let size = l.size;
    move |p| Vec2::new((p.dot(u) / size[0] as f64) as f32, (p.dot(v) / size[1] as f64) as f32) + shift
}

/// More glowing triangles than this, and the rest are found only by chance.
const MOST_LAMPS: usize = 20_000;
/// Is it what a lamp's bulb is in?
fn holds_bulb(s: &model::Surface) -> bool {
    matches!(surfaces::lamp(&s.names), Some(surfaces::Fitting::Shade | surfaces::Fitting::Head))
}

/// The open ends of lamps that light can't get out of otherwise: the shade is a solid thing, of metal or nearly black.
fn mouths(from: &model::Scene) -> HashSet<usize> {
    let mut shades: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, s) in from.surfaces.iter().enumerate().filter(|(_, s)| holds_bulb(s)) {
        shades.entry(piece(s)).or_default().push(i);
    }
    let ends = shades.into_values().filter_map(|list| {
        let (lo, hi) = span(list.iter().flat_map(|i| &from.surfaces[*i].outer));
        let area = |s: &model::Surface| {
            let around = s.outer.iter().zip(s.outer.iter().cycle().skip(1)).map(|(a, b)| (*a - lo).cross(*b - lo)).sum::<DVec3>();
            around.length() as f32 * 0.5
        };
        let end = |i: &usize| {
            let s = &from.surfaces[*i];
            let n = s.normal.normalize_or_zero();
            let n = if n.dot(s.outer.first().copied().unwrap_or(lo) - (lo + hi) * 0.5) < 0.0 { -n } else { n };
            let m = s.material.as_ref().and_then(|m| from.materials.get(m));
            let metal = m.and_then(|m| m.metalness).unwrap_or(0.0);
            (m.is_none_or(|m| m.texture.is_none()) && trace::opaque(linear(s.color), metal) && trace::is_mouth(area(s), n.as_vec3(), (hi - lo).as_vec3())).then_some((*i, area(s)))
        };
        list.iter().filter_map(end).max_by(|a, b| a.1.total_cmp(&b.1)).map(|e| e.0)
    });
    ends.collect()
}

/// Everything that gives light: lampshades, and what glows by itself (`glows`). And which each surface is part of, if any.
fn fixtures(from: &model::Scene, glows: impl Fn(usize) -> bool) -> (Vec<Fixture>, Vec<u32>) {
    let mut found: HashMap<(Id, &[String]), (DVec3, DVec3)> = HashMap::new();
    for (i, s) in from.surfaces.iter().enumerate() {
        if glows(i) || holds_bulb(s) {
            let b = found.entry(piece(s)).or_insert((DVec3::INFINITY, DVec3::NEG_INFINITY));
            for p in &s.outer {
                (b.0, b.1) = (b.0.min(*p), b.1.max(*p));
            }
        }
    }
    let mut all: Vec<_> = found.into_iter().map(|(of, (lo, hi))| {
        // (kept in files, so it mustn't change from one version to the next)
        let key = crate::setup::number(format!("{}/{:?}", of.1.join("/"), spot(lo)).as_bytes());
        (of, Fixture { key, name: String::new(), lo: lo.as_vec3(), hi: hi.as_vec3() })
    }).collect();
    // (a map has no order of its own, and the same model should make the same picture)
    all.sort_by(|a, b| a.1.lo.to_array().partial_cmp(&b.1.lo.to_array()).unwrap_or(std::cmp::Ordering::Equal).then(a.1.key.cmp(&b.1.key)));
    // each by the thing it's in; several in one thing by their own names, or else numbered
    let says = |names: &[String], last: bool| {
        let mut l = names.iter().filter(|n| surfaces::says_light(n));
        (if last { l.clone().rfind(|n| !n.to_lowercase().starts_with("flame")).or(l.next()) } else { l.next() }).or(names.first()).cloned().unwrap_or_else(|| "Light".into())
    };
    let count = |all: &[String]| all.iter().fold(HashMap::new(), |mut c: HashMap<String, usize>, n| { *c.entry(n.clone()).or_default() += 1; c });
    let mut names: Vec<String> = all.iter().map(|f| says(f.0 .1, false)).collect();
    let many = count(&names);
    for (n, f) in names.iter_mut().zip(&all).filter(|(n, _)| many[*n] > 1) {
        *n = says(f.0 .1, true);
    }
    let (many, mut so_far) = (count(&names), HashMap::new());
    for (n, f) in names.into_iter().zip(&mut all) {
        let i: &mut usize = so_far.entry(n.clone()).or_default();
        *i += 1;
        f.1.name = if many[&n] > 1 { format!("{n} {i}") } else { n };
    }
    let at: HashMap<_, u32> = all.iter().enumerate().map(|(i, f)| (f.0, i as u32)).collect();
    // the rest of a lamp goes with its shade, so that it can be clicked anywhere: it's beside it, in the same group
    let above = |names: &[String]| names[..names.len().saturating_sub(1)].to_vec();
    let mut shades: HashMap<Vec<String>, Vec<(Vec3, u32)>> = HashMap::new();
    for (i, ((_, names), f)) in all.iter().enumerate().filter(|(_, l)| surfaces::lamp(l.0 .1).is_some()) {
        shades.entry(above(names)).or_default().push(((f.lo + f.hi) * 0.5, i as u32));
    }
    let parts = from.surfaces.iter().map(|s| {
        deadline::poll();
        if let Some(i) = at.get(&piece(s)) {
            return *i;
        }
        let (Some(near), Some(p), false) = (shades.get(&above(&s.names)), s.outer.first(), s.names.len() < 2) else { return u32::MAX };
        let p = p.as_vec3();
        near.iter().map(|(m, i)| (m.distance(p), *i)).filter(|d| d.0 < 2.5).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(u32::MAX, |d| d.1)
    }).collect();
    (all.into_iter().map(|f| f.1).collect(), parts)
}

/// A bulb in every lampshade, and the light it's part of. SketchCraft's lamps have none.
fn bulbs(from: &model::Scene, parts: &[u32], mouths: &HashSet<usize>) -> Vec<(Lamp, u32)> {
    let shut: HashSet<_> = mouths.iter().map(|i| piece(&from.surfaces[*i])).collect();
    let mut shades: HashMap<_, (DVec3, DVec3, u32)> = HashMap::new();
    for (s, part) in from.surfaces.iter().zip(parts) {
        if !holds_bulb(s) || shut.contains(&piece(s)) {
            continue;
        }
        let which = (s.face.group.unwrap_or(s.face.owner), &s.names);
        let b = shades.entry(which).or_insert((DVec3::INFINITY, DVec3::NEG_INFINITY, *part));
        for p in &s.outer {
            (b.0, b.1) = (b.0.min(*p), b.1.max(*p));
        }
    }
    let mut out: Vec<(DVec3, Lamp, u32)> = shades.into_values().map(|(lo, hi, part)| {
        let (middle, size) = ((lo + hi) * 0.5, hi - lo);
        (middle, Lamp::Ball { at: middle.as_vec3(), radius: (size.max_element() * 0.12).clamp(0.01, 0.05) as f32, light: WARM * BULB }, part)
    }).collect();
    out.sort_by(|a, b| a.0.to_array().partial_cmp(&b.0.to_array()).unwrap_or(std::cmp::Ordering::Equal));
    out.into_iter().map(|(_, l, part)| (l, part)).collect()
}

/// Called a floor, or wide and level enough to be one.
pub fn is_floor(s: &model::Surface) -> bool {
    let said = surfaces::says_floor(&s.names) || surfaces::says_floor(s.material.as_slice());
    let (lo, hi) = span(&s.outer);
    said && s.normal.z.abs() > 0.9 && (hi - lo).truncate().min_element() > 1.0
}

/// Which piece a surface belongs to: the faces of one group, or of one part of a component.
fn piece(s: &model::Surface) -> (Id, &[String]) {
    (if s.face.face.is_some() { s.face.group.unwrap_or(0) } else { s.face.owner }, &s.names)
}

/// How the edges of a box of this are: None to leave them sharp.
fn edge_of(kind: surfaces::Kind, thin: bool, floor: bool) -> Option<Edge> {
    use surfaces::Kind::*;
    match kind {
        _ if thin || floor => None,
        Cloth | Leather => Some(Edge::Plump),
        Wood | Paint | Metal | Chrome | Brass | Iron => Some(Edge::Round(0.0025)),
        Stone | Ceramic => Some(Edge::Round(0.004)),
        // (walls and floors meet without a gap, and must go on doing so)
        _ => None,
    }
}

/// Boxes longer than this are parts of a building more often than things in it.
const LONGEST_THING: f64 = 3.2;
/// A thing of more faces than this isn't a box.
const MOST_FACES_IN_A_BOX: usize = 14;
/// Past this many boxes there is too much to see any one edge.
const MOST_BOXES: usize = 4000;

/// Corners closer than this are one.
fn spot(p: DVec3) -> [i64; 3] {
    (p * 2e4).round().as_i64vec3().to_array()
}

/// What a corner of a curved surface faces: the average of the faces that meet there, leaving out those past a real edge.
struct Curves<'a> {
    meet: HashMap<((Id, &'a [String]), [i64; 3]), Vec<DVec3>>,
    /// corners on an edge the model says is inside a curve
    soft: HashSet<[i64; 3]>,
}

impl<'a> Curves<'a> {
    fn of(from: &'a model::Scene) -> Curves<'a> {
        let mut meet: HashMap<_, Vec<DVec3>> = HashMap::new();
        for s in &from.surfaces {
            let n = s.normal.normalize_or_zero();
            for p in &s.outer {
                meet.entry((piece(s), spot(*p))).or_default().push(n);
            }
        }
        Curves { meet, soft: from.soft.iter().map(|p| spot(*p)).collect() }
    }

    fn normal(&self, s: &'a model::Surface, p: DVec3) -> Vec3 {
        // (as many faces can meet in one corner as there are)
        deadline::poll();
        let n = s.normal.normalize_or_zero();
        let at = spot(p);
        let within: f64 = if self.soft.contains(&at) { 0.5 } else { 0.85 };
        let sum: DVec3 = self.meet.get(&(piece(s), at)).into_iter().flatten().filter(|m| m.dot(n) > within).sum();
        sum.normalize_or(n).as_vec3()
    }
}

/// How far the ground goes (metres): past where the haze hides it.
const GROUND: f64 = 6000.0;

/// What kind of thing each surface is, whether it's thin, and whether it's a wooden floor.
fn sorts(from: &model::Scene, mouths: &HashSet<usize>) -> Vec<(surfaces::Kind, bool, bool)> {
    let mut known = surfaces::Kinds::of(from);
    from.surfaces.iter().enumerate().map(|(i, s)| {
        let kind = known.kind(s);
        // a light let into the ceiling shines, whatever it's painted
        let kind = if mouths.contains(&i) || surfaces::lamp(&s.names) == Some(surfaces::Fitting::Ceiling) { surfaces::Kind::Glow } else { kind };
        (kind, surfaces::thin(kind, &s.names), kind == surfaces::Kind::Wood && is_floor(s))
    }).collect()
}

/// The triangles of each surface that is a soft box, if it is: boxes are drawn softer than they are.
type Softened = Vec<Option<Vec<([DVec3; 3], [Vec3; 3])>>>;

/// The surfaces of each piece, and the soft triangles of those that are boxes.
fn soft_boxes<'a>(from: &'a model::Scene, kinds: &[(surfaces::Kind, bool, bool)]) -> (HashMap<(Id, &'a [String]), Vec<usize>>, Softened) {
    let mut pieces: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, s) in from.surfaces.iter().enumerate() {
        pieces.entry(piece(s)).or_default().push(i);
    }
    let mut drawn: Softened = from.surfaces.iter().map(|_| None).collect();
    let mut softened = 0;
    for (key, list) in &pieces {
        let (kind, thin, floor) = kinds[list[0]];
        let Some(edge) = edge_of(kind, thin, floor).filter(|_| list.len() <= MOST_FACES_IN_A_BOX) else { continue };
        let faces: Vec<Face> = list.iter().map(|i| &from.surfaces[*i]).map(|s| (&s.outer[..], &s.holes[..], s.normal)).collect();
        let (lo, hi) = span(faces.iter().flat_map(|f| f.0));
        let odd = list.iter().any(|i| kinds[*i].0 != kind);
        if odd || (hi - lo).length() > LONGEST_THING || softened >= MOST_BOXES {
            continue;
        }
        let mut h = std::hash::DefaultHasher::new();
        (key, spot(lo)).hash(&mut h);
        if let Some(patches) = soften(&faces, edge, h.finish()) {
            softened += 1;
            for i in list {
                drawn[*i] = Some(vec![]);
            }
            for p in patches {
                drawn[list[p.of]].get_or_insert_default().extend(p.triangles);
            }
        }
    }
    (pieces, drawn)
}

/// What the scene is made of, as the surfaces are taken in one by one.
#[derive(Default)]
pub struct Triangles {
    pub tris: Vec<Tri>,
    corners: Vec<Corners>,
    /// which piece each is part of
    things: Vec<u32>,
    /// which light each is part of, if any
    part_of: Vec<u32>,
}

impl Triangles {
    pub fn push(&mut self, [a, b, c]: [Vec3; 3], mat: u32, corners: Corners, thing: u32, part: u32) {
        self.tris.push(Tri { a, e1: b - a, e2: c - a, mat, id: self.corners.len() as u32 });
        self.corners.push(corners);
        self.things.push(thing);
        self.part_of.push(part);
    }
}

/// The name a person would know a material by, to put a coat on it: its own name, or the colour it is when it has none
/// ("#bfd1d4"). The same surface always gives the same name, so a coat stays with it from one opening to the next.
pub fn coat_id(material: &str, color: [f32; 3]) -> String {
    if material.trim().is_empty() {
        let v = |c: f32| (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        format!("#{:02x}{:02x}{:02x}", v(color[0]), v(color[1]), v(color[2]))
    } else {
        material.to_string()
    }
}

/// Something to stand on: grass round a building, a plain floor under anything smaller. `lo` and `hi`: what it's all in.
fn add_ground(lo: DVec3, hi: DVec3, land: Option<&sketchcraft::scenery::Landscape>, pics: &mut Pictures, mats: &mut Vec<Mat>, paint: &mut Vec<Option<String>>, out: &mut Triangles) {
    let grass = land.is_some() || (hi - lo).truncate().max_element() > 6.0;
    let g = materials::ground(grass);
    let picture = pics.make("ground".into(), |_| g.grain.as_ref().and_then(|g| g.load()));
    let size = g.grain.as_ref().map_or([1.0; 2], |g| g.size);
    let normal_map = picture.filter(|_| g.depth > 0.0).and_then(|p| pics.make("ground (bumps)".into(), |all| Some(materials::bumps(&all[p as usize], size, g.depth))));
    mats.push(Mat { color: materials::ground_color(grass) * if picture.is_some() { materials::GRAIN_TOP } else { 1.0 }, rough: g.rough, picture, normal_map, ..Default::default() });
    paint.push(None);
    if let Some(land) = land {
        return crate::scenery::lay(land, (mats.len() as u32 - 1, size), mats, paint, out);
    }
    // (just under the model, whose own floor may be as low)
    let m = ((lo + hi) * 0.5).with_z(lo.z - 0.002);
    let at = |x: f64, y: f64| m + DVec3::new(x, y, 0.0) * GROUND;
    for t in [[at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0)], [at(-1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)]] {
        let uv = t.map(|p| Vec2::new(((p.x - m.x) / size[0] as f64) as f32, ((p.y - m.y) / size[1] as f64) as f32));
        out.push(t.map(|p| p.as_vec3()), mats.len() as u32 - 1, Corners { normals: [Vec3::Z; 3], uv }, trace::GROUND, u32::MAX);
    }
}

pub fn scene(from: &model::Scene) -> Scene {
    scene_with(from, true, 1.0)
}

/// The same, without the ground under it: for a prop that is put into other scenes (see `shapes`).
/// `scale`: how many metres one of its numbers is.
pub fn scene_without_ground(from: &model::Scene, scale: f32) -> Scene {
    scene_with(from, false, scale)
}

fn scene_with(from: &model::Scene, ground: bool, scale: f32) -> Scene {
    let mut pics = Pictures::default();
    let mut mats = Vec::new();
    let mut paint: Vec<Option<String>> = Vec::new();
    let mut by_look = HashMap::new();
    // how much there is of each lamp's material: added up once, since a file can give every face a color of its own
    let mut areas: HashMap<&str, f64> = HashMap::new();
    for s in &from.surfaces {
        if let Some(n) = s.material.as_deref().filter(|n| from.materials.get(*n).is_some_and(|m| m.lamp.is_some())) {
            *areas.entry(n).or_default() += area(s);
        }
    }
    let mut out = Triangles::default();

    let mouths = mouths(from);
    let kinds = sorts(from, &mouths);
    let (fixtures, parts) = fixtures(from, |i| kinds[i].0 == surfaces::Kind::Glow);
    let (pieces, drawn) = soft_boxes(from, &kinds);

    let mut which = vec![0; from.surfaces.len()];
    for (n, list) in pieces.values().enumerate() {
        for i in list {
            which[*i] = n as u32;
        }
    }

    let curves = Curves::of(from);
    let sketch = std::sync::Arc::new(crate::sketch::Mesh::of(from, |i| if kinds[i].0 == surfaces::Kind::Glow || from.surfaces[i].names.last().is_some_and(|n| surfaces::says_light(n) || surfaces::words(n).iter().any(|w| w == "shade")) { parts[i] } else { u32::MAX }, &which, |i| kinds[i].0 == surfaces::Kind::Glass, |s, p| curves.normal(s, p)));
    for ((((s, (kind, thin, floor)), drawn), thing), part) in from.surfaces.iter().zip(&kinds).zip(drawn).zip(which.iter().copied()).zip(&parts) {
        let (kind, thin, floor) = (*kind, *thin, *floor);
        let name = s.material.as_deref().unwrap_or_default();
        // (each light has a glow of its own, to be changed by itself)
        let shines = (kind == surfaces::Kind::Glow && *part != u32::MAX).then_some(*part);
        let (i, ours) = *by_look.entry((name, s.color.map(f32::to_bits), kind, thin, floor, shines)).or_insert_with(|| {
            let (m, lay) = mat(s, kind, thin, floor, from, &areas, &mut pics);
            mats.push(Mat { fixture: shines, ..m });
            // a light is changed in the lights, not here; everything else a person can paint
            paint.push(shines.is_none().then(|| coat_id(name, s.color)));
            (mats.len() as u32 - 1, lay)
        });
        let ours = ours.map(|l| lay_on(&l, s));
        let lay = s.material.as_ref().and_then(|n| from.materials.get(n)).and_then(|m| m.texture.as_ref()).map(|t| FaceMap::of(t, &s.face));
        let soft = drawn.is_some();
        let list = drawn.unwrap_or_else(|| sketchcraft::geom::triangulate(&s.outer, &s.holes, s.normal).into_iter().map(|t| (t, t.map(|p| curves.normal(s, p)))).collect());
        for (t, normals) in list {
            let corners = t.map(|p: DVec3| p.as_vec3());
            let [a, b, c] = corners;
            if (b - a).cross(c - a).try_normalize().is_none() {
                continue;
            }
            let uv = t.map(|p| match (&ours, &lay) {
                (Some(ours), _) => ours(p),
                (None, Some(l)) if soft => Vec2::from(l.uv(p).map(|v| v as f32)),
                (None, Some(l)) => Vec2::from(l.uv_in(t, p).map(|v| v as f32)),
                _ => Vec2::ZERO,
            });
            out.push(corners, i, Corners { normals, uv }, thing, *part);
        }
    }
    crate::scenery::grow(&from.scenery.plants, pieces.len() as u32, &mut mats, &mut paint, &mut out);
    let (lo, hi) = span(from.surfaces.iter().flat_map(|s| &s.outer));
    if lo.is_finite() && ground {
        add_ground(lo, hi, from.scenery.land.as_ref(), &mut pics, &mut mats, &mut paint, &mut out);
    }
    let glass: Vec<usize> = (0..out.tris.len()).filter(|i| mats[out.tris[*i].mat as usize].kind == Kind::Glass).collect();
    let mut thick: HashMap<u32, u32> = HashMap::new();
    for i in crate::solid::find(&mut out.tris, &mut out.corners, &glass, 1.0 / scale.max(1e-9)) {
        // (the same material may be on a window too, which stays as it is)
        let m = out.tris[i].mat;
        out.tris[i].mat = *thick.entry(m).or_insert_with(|| {
            mats.push(Mat { solid: true, ..mats[m as usize].clone() });
            paint.push(paint[m as usize].clone());
            mats.len() as u32 - 1
        });
    }
    let (mut lamps, mut lamp_of): (Vec<Lamp>, Vec<u32>) = bulbs(from, &parts, &mouths).into_iter().unzip();
    for t in &out.tris {
        let m: &Mat = &mats[t.mat as usize];
        if m.kind == Kind::Light && lamps.len() < MOST_LAMPS {
            lamps.push(Lamp::Face { a: t.a, e1: t.e1, e2: t.e2, light: m.color * m.glow });
            lamp_of.push(m.fixture.unwrap_or(u32::MAX));
        }
    }
    let Triangles { tris, corners, things, part_of } = out;
    Scene { lamps, lamp_of, fixtures, part_of, bvh: Bvh::build(tris), things, corners, mats, paint, pictures: pics.list, sketch }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_same_picture_is_kept_once_and_no_more_than_fit() {
        let of = |v: u8| {
            let mut png = std::io::Cursor::new(vec![]);
            image::RgbImage::from_pixel(2048, 2048, image::Rgb([v; 3])).write_to(&mut png, image::ImageFormat::Png).unwrap();
            format!("data:image/png;base64,{}", crate::commands::base64(png.get_ref()))
        };
        let mut p = Pictures::default();
        assert_eq!((p.add("a".into(), &of(1), true), p.add("b".into(), &of(1), true), p.add("c".into(), &of(1), false)), (Some(0), Some(0), Some(1)));
        // (as if there were many)
        p.list.push(Picture { w: 0, h: 0, px: vec![] });
        p.other = PLENTY;
        let i = p.add("d".into(), &of(2), true).unwrap() as usize;
        assert_eq!(p.list[i].w, SMALLER);
        p.other = MOST_PIXELS;
        assert!(p.add("e".into(), &of(3), true).is_none() && p.make("f".into(), |_| None).is_none());
        // what's here already is still found
        assert_eq!(p.add("g".into(), &of(2), true), Some(i as u32));
    }

    #[test]
    fn a_colour_with_no_name_is_known_by_its_colour() {
        assert_eq!(coat_id("walnut", [0.1, 0.2, 0.3]), "walnut");
        assert_eq!(coat_id("", [1.0, 0.0, 0.0]), "#ff0000");
        assert_eq!(coat_id("   ", [0.0, 0.5, 0.0]), "#008000");
    }

    /// (A small graphics card takes 128 MB in one piece, at 8 bytes a pixel here, and it has to open there.)
    #[test]
    fn the_example_room_has_room_to_spare_on_a_small_card() {
        let s = scene(&model::read(&model::open(Path::new("scene/room.sketchcraft")).unwrap(), DVec3::ZERO));
        let px: usize = s.pictures.iter().map(|p| p.px.len()).sum();
        println!("{} pictures, {} MB", s.pictures.len(), (px * 8) >> 20);
        assert!(px * 8 < 126 << 20, "{} MB", (px * 8) >> 20);
    }

    /// (All the faces were gone through again for each of them once: a file made for it could keep the window busy for good.)
    #[test]
    fn a_lamp_with_a_color_for_every_face_opens_in_time() {
        let m = model::open(Path::new("scene/room.sketchcraft")).unwrap();
        let mut from = model::read(&m, DVec3::ZERO);
        let name = from.surfaces.iter().find_map(|s| s.material.clone()).unwrap();
        from.materials.get_mut(&name).unwrap().lamp = Some(sketchcraft::model::Lamp { lumens: 800.0, kelvin: 2700 });
        while from.surfaces.len() < MANY {
            from.surfaces.extend(model::read(&m, DVec3::ZERO).surfaces);
        }
        for (i, s) in from.surfaces.iter_mut().enumerate() {
            (s.material, s.color) = (Some(name.clone()), [i as f32 / MANY as f32 * 0.5, 0.5, 0.5]);
        }
        let since = std::time::Instant::now();
        let s = scene(&from);
        println!("{MANY} faces took {:?}", since.elapsed());
        assert!(s.mats.len() >= MANY && since.elapsed().as_secs() < 30);
    }
    const MANY: usize = 40_000;

    #[test]
    fn a_person_can_paint_what_the_model_is_made_of() {
        let s = scene(&model::read(&model::open(Path::new("scene/room.sketchcraft")).unwrap(), DVec3::ZERO));
        let paints = s.paints();
        let names: Vec<&str> = paints.iter().map(|(id, _)| *id).collect();
        assert!(!paints.is_empty());
        // the window glass is there to change
        assert!(names.contains(&"glass"), "{names:?}");
        // each material is listed once, none is a light (those are changed in the lights), and none is nameless
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len(), "{names:?}");
        assert!(paints.iter().all(|(id, m)| !id.is_empty() && m.kind != Kind::Light));
        // the ground isn't a material anyone painted
        assert_eq!(s.paint.len(), s.mats.len());
        assert!(s.paint.iter().filter(|p| p.is_none()).count() >= 1);
        // a ray onto a surface finds the material it's made of
        let found = s.bvh.tris.iter().filter(|t| s.paint[t.mat as usize].is_some()).take(80).any(|t| {
            let mid = t.a + (t.e1 + t.e2) / 3.0;
            let n = t.e1.cross(t.e2).normalize();
            s.material_at(mid + n * 0.02, -n).is_some()
        });
        assert!(found, "a ray at a painted surface should find its material");
        // a coat changes what the tracer draws, and only what it names
        let base = paints[0].1.clone();
        let mut m = base.clone();
        crate::trace::Coat { metal: Some(1.0), rough: Some(0.0), ..Default::default() }.apply(&mut m);
        assert_eq!((m.metal, m.rough, m.color), (1.0, 0.0, base.color));
    }
}
