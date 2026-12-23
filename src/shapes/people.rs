//! Scale figures like the ones architects use: one smooth body made of rounded limbs, softly simplified, with plain colours.
//! They're a blend of rounded parts (see `sdf`) turned into a mesh; walking is another pose of the same.

use super::mesh::{cluster, Builder};
use super::sdf::{self, Blend, Part};
use super::{Shape, MOST_ROUGH};
use crate::trace::Mat;
use glam::{Mat3, Vec2, Vec3};

/// How far a walking figure goes in one whole loop (two steps), in metres. A planted foot goes back this much, in its body's
/// frame, as the phase goes from 0 to 1: so a figure moved along -Y by STRIDE for each loop doesn't slide.
pub const STRIDE: f32 = 1.2;

/// What of a walk is spent with a foot on the ground.
const STANCE: f32 = 0.6;

const SKIN: u32 = 0;
const HAIR: u32 = 1;
const TOP: u32 = 2;
const BOTTOM: u32 = 3;
const SHOES: u32 = 4;

#[derive(Clone, Copy, PartialEq)]
enum Hair {
    Short,
    Long,
    None,
}

#[derive(Clone, Copy, PartialEq)]
enum Dress {
    Trousers,
    Skirt,
}

/// A person's make, for an adult of 1.75 m (everything is scaled to `height` after).
#[derive(Clone, Copy)]
struct Build {
    height: f32,
    /// legs and head against an adult's
    leg: f32,
    head: f32,
    /// how thick limbs are
    limb: f32,
    /// shoulder reach, and the chest, belly and hips: (half width, half depth)
    shoulder: f32,
    chest: (f32, f32),
    belly: (f32, f32),
    hips: (f32, f32),
    hair: Hair,
    dress: Dress,
    short_sleeves: bool,
    /// linear colours: skin, hair, top, bottom, shoes
    colours: [Vec3; 5],
}

fn linear(r: u8, g: u8, b: u8) -> Vec3 {
    crate::build::linear([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}

fn build_of(id: &str) -> Option<Build> {
    let man = Build {
        height: 1.80, leg: 1.0, head: 1.0, limb: 1.0, shoulder: 0.2, chest: (0.185, 0.115), belly: (0.15, 0.105), hips: (0.165, 0.11), hair: Hair::Short, dress: Dress::Trousers, short_sleeves: false,
        colours: [linear(190, 140, 110), linear(55, 38, 28), linear(88, 112, 140), linear(52, 54, 62), linear(46, 36, 30)],
    };
    let woman = Build {
        height: 1.68, leg: 1.0, head: 0.97, limb: 0.9, shoulder: 0.172, chest: (0.165, 0.1), belly: (0.125, 0.09), hips: (0.175, 0.11), hair: Hair::Long, dress: Dress::Skirt, short_sleeves: true,
        colours: [linear(228, 178, 148), linear(112, 78, 48), linear(176, 92, 66), linear(176, 92, 66), linear(60, 44, 38)],
    };
    let id = id.strip_suffix("-sitting").unwrap_or(id);
    Some(match id {
        "person-man" => man,
        "person-woman" => woman,
        "person-man-broad" => Build {
            height: 1.82, limb: 1.18, shoulder: 0.215, chest: (0.215, 0.14), belly: (0.2, 0.17), hips: (0.19, 0.13), hair: Hair::None, short_sleeves: true,
            colours: [linear(120, 80, 60), linear(30, 25, 22), linear(196, 168, 92), linear(60, 78, 110), linear(220, 220, 215)], ..man
        },
        "person-woman-slim" => Build {
            height: 1.74, leg: 1.05, limb: 0.86, shoulder: 0.16, chest: (0.15, 0.09), belly: (0.11, 0.08), hips: (0.16, 0.1), hair: Hair::Short, dress: Dress::Trousers, short_sleeves: false,
            colours: [linear(205, 150, 118), linear(190, 165, 110), linear(222, 214, 196), linear(98, 106, 78), linear(70, 58, 50)], ..woman
        },
        "person-child" => Build {
            height: 1.15, leg: 0.9, head: 1.3, limb: 1.05, shoulder: 0.19, chest: (0.17, 0.115), belly: (0.15, 0.115), hips: (0.16, 0.115), hair: Hair::Short, dress: Dress::Trousers, short_sleeves: true,
            colours: [linear(220, 165, 135), linear(72, 48, 30), linear(70, 150, 150), linear(120, 110, 96), linear(200, 80, 70)], ..man
        },
        _ => return None,
    })
}

/// Where the joints are.
struct Pose {
    pelvis: Vec3,
    hip: [Vec3; 2],
    knee: [Vec3; 2],
    ankle: [Vec3; 2],
    /// the way each foot points, and how its toes tip (radians, up is positive)
    toe: [Vec3; 2],
    pitch: [f32; 2],
    shoulder: [Vec3; 2],
    elbow: [Vec3; 2],
    wrist: [Vec3; 2],
    /// lean of the top half, and how the shoulders are turned (radians)
    lean: f32,
    turn: f32,
    /// how much shorter the trunk is than standing (sat down it folds a little)
    squash: f32,
    sitting: bool,
}

/// The sizes of a build once it's scaled to its height.
struct Frame {
    k: f32,
    ankle: f32,
    hip_z: f32,
    thigh: f32,
    shin: f32,
}

impl Frame {
    fn of(b: &Build) -> Frame {
        let ankle = 0.085;
        let hip_z = ankle + 0.845 * b.leg;
        let top = hip_z + 0.6 + 0.145 * b.head + 0.118 * b.head;
        let k = b.height / top;
        let leg = hip_z - ankle;
        Frame { k, ankle: ankle * k, hip_z: hip_z * k, thigh: leg * 0.515 * k, shin: leg * 0.485 * k }
    }
}

fn standing(b: &Build, f: &Frame) -> Pose {
    let k = f.k;
    let arm = |s: f32| {
        let shoulder = Vec3::new(s * b.shoulder * 0.85 * k, 0.0, f.hip_z + 0.44 * k);
        // (the elbow a little bent, the hand coming forward in front of the thigh)
        let elbow = shoulder + Vec3::new(s * 0.025 * k, 0.02 * k, -0.285 * k);
        let wrist = elbow + Vec3::new(s * 0.0 * k, -0.1 * k, -0.235 * k);
        (shoulder, elbow, wrist)
    };
    let (l, r) = (arm(1.0), arm(-1.0));
    let hx = b.hips.0 * 0.5 * k;
    let leg = |s: f32| (Vec3::new(s * hx, 0.0, f.hip_z), Vec3::new(s * hx * 1.04, -0.01 * k, f.ankle + f.shin), Vec3::new(s * hx * 1.08, 0.0, f.ankle));
    let (hl, mut hr) = (leg(1.0), leg(-1.0));
    // a little weight on the left leg: the right knee eases forward and its foot steps out
    hr.0.z -= 0.008 * k;
    hr.1.y -= 0.03 * k;
    hr.2 += Vec3::new(-0.03 * k, -0.025 * k, 0.0);
    let out = |s: f32| Vec3::new(s * 0.14, -1.0, 0.0).normalize();
    Pose { pelvis: Vec3::new(0.0, 0.0, f.hip_z), hip: [hl.0, hr.0], knee: [hl.1, hr.1], ankle: [hl.2, hr.2], toe: [out(1.0), out(-1.0)], pitch: [0.0; 2], shoulder: [l.0, r.0], elbow: [l.1, r.1], wrist: [l.2, r.2], lean: 0.0, turn: 0.0, squash: 1.0, sitting: false }
}

/// On a seat 0.45 m high, the middle of the hips over the origin.
fn sitting(b: &Build, f: &Frame) -> Pose {
    let k = f.k;
    let seat = 0.45;
    let hip_z = seat + 0.085 * k * b.limb;
    let mut p = standing(b, f);
    let drop = f.hip_z - hip_z;
    let hx = b.hips.0 * 0.5 * k;
    for i in 0..2 {
        let s = if i == 0 { 1.0 } else { -1.0 };
        p.hip[i] = Vec3::new(s * hx, 0.0, hip_z);
        p.knee[i] = Vec3::new(s * hx * 1.12, -f.thigh, seat + 0.05 * k * b.limb);
        // (the shin comes down from the knee to a foot flat on the floor)
        let down = p.knee[i].z - f.ankle;
        let fwd = (f.shin * f.shin - down * down).max(0.0).sqrt();
        p.ankle[i] = Vec3::new(s * hx * 1.16, p.knee[i].y - fwd * 0.6, f.ankle);
        p.toe[i] = Vec3::new(s * 0.1, -1.0, 0.0).normalize();
        p.shoulder[i] -= Vec3::Z * (drop + 0.03 * k);
        p.elbow[i] = p.shoulder[i] + Vec3::new(s * 0.03 * k, -0.04 * k, -0.25 * k);
        // hands rest on the thighs
        p.wrist[i] = Vec3::new(s * hx * 1.5, -0.24 * k, p.knee[i].z + 0.1 * k);
    }
    p.pelvis.z = hip_z;
    p.squash = 0.94;
    p.sitting = true;
    p
}

/// Where a leg's foot is and how high, at a point `u` of the way round (0 to 1): the part of the step on the ground, then the
/// swing. How far in front of the hip (positive), how high, and how its toes tip.
fn foot_at(u: f32, reach: f32, lift: f32) -> (f32, f32, f32) {
    if u < STANCE {
        (reach - 2.0 * reach * u / STANCE, 0.0, 0.0)
    } else {
        let s = (u - STANCE) / (1.0 - STANCE);
        let ease = s * s * (3.0 - 2.0 * s);
        let up = (std::f32::consts::PI * s).sin();
        // (toes down as it leaves, up as it lands)
        (-reach + 2.0 * reach * ease, lift * up.powf(1.2), 0.5 * up * (2.0 * s - 1.0))
    }
}

/// A leg of two bones from a hip to an ankle, its knee bending forward.
fn knee_for(hip: Vec3, ankle: Vec3, a: f32, b: f32, side: f32) -> Vec3 {
    let to = ankle - hip;
    let d = to.length().clamp(0.05, (a + b) * 0.999);
    let dir = to / to.length().max(1e-6);
    let along = (a * a - b * b + d * d) / (2.0 * d);
    let height = (a * a - along * along).max(0.0).sqrt();
    let pole = Vec3::new(side * 0.1, -1.0, 0.0).normalize();
    let across = (pole - dir * pole.dot(dir)).normalize_or(-Vec3::Y);
    hip + dir * along + across * height
}

fn walk_pose(b: &Build, f: &Frame, phase: f32) -> Pose {
    let k = f.k;
    let mut p = standing(b, f);
    let reach = STRIDE * STANCE * 0.5;
    let (mut feet, mut ahead) = ([Vec3::ZERO; 2], [0.0f32; 2]);
    let hx = b.hips.0 * 0.5 * k;
    for i in 0..2 {
        let s = if i == 0 { 1.0 } else { -1.0 };
        let (fwd, up, pitch) = foot_at((phase + 0.5 * i as f32).rem_euclid(1.0), reach, 0.1 * k);
        feet[i] = Vec3::new(s * hx * 1.08, -fwd, f.ankle + up);
        ahead[i] = fwd / reach;
        p.pitch[i] = pitch;
    }
    // the pelvis is as high as the legs let it be
    let long = (f.thigh + f.shin) * 0.995;
    let mut z = f.hip_z - 0.012 * k;
    for i in 0..2 {
        let across = Vec2::new(feet[i].x - p.hip[i].x, feet[i].y).length();
        z = z.min(feet[i].z + (long * long - across * across).max(0.0).sqrt());
    }
    let turn = 0.08 * (std::f32::consts::TAU * phase).cos();
    p.turn = turn;
    p.lean = 0.05;
    let drop = f.hip_z - z;
    p.pelvis.z = z;
    for i in 0..2 {
        let s = if i == 0 { 1.0 } else { -1.0 };
        p.hip[i].z = z;
        p.ankle[i] = feet[i];
        p.knee[i] = knee_for(p.hip[i], feet[i], f.thigh, f.shin, s);
        p.toe[i] = Vec3::new(s * 0.14, -1.0, 0.0).normalize();
        // the arms swing against the legs
        let swing = -0.55 * ahead[i];
        let bend = 0.25 + 0.5 * swing.max(0.0);
        let sh = p.shoulder[i] - Vec3::Z * drop;
        p.shoulder[i] = sh;
        let (upper, fore) = (0.30 * k, 0.26 * k);
        p.elbow[i] = sh + Vec3::new(s * 0.03 * k, -swing.sin() * upper, -swing.cos() * upper);
        p.wrist[i] = p.elbow[i] + Vec3::new(s * 0.005 * k, -(swing + bend).sin() * fore, -(swing + bend).cos() * fore);
    }
    p
}

/// A frame with its z along `dir`.
fn axes_along(dir: Vec3) -> Mat3 {
    let z = dir.normalize_or(Vec3::Z);
    let x = z.cross(if z.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }).normalize();
    Mat3::from_cols(x, z.cross(x), z)
}

fn parts_of(b: &Build, f: &Frame, p: &Pose) -> Vec<Blend> {
    let k = f.k;
    let mut v: Vec<Blend> = vec![];
    let mut add = |part: Part, group: u32, soft: f32| v.push(Blend { part, group, soft: soft * k.max(0.55) });
    let rod = |a: Vec3, b: Vec3, ra: f32, rb: f32| Part::Rod { a, b, ra, rb };
    let egg = |c: Vec3, axes: Mat3, r: Vec3| Part::Egg { c, axes, r };
    let limb = b.limb;
    let lean = Mat3::from_rotation_x(-p.lean);
    let twist = Mat3::from_rotation_z(p.turn);
    let up = |h: f32| p.pelvis + lean * Vec3::new(0.0, 0.0, h * k * p.squash);
    // the trunk
    add(egg(p.pelvis + Vec3::Z * 0.02 * k, Mat3::IDENTITY, Vec3::new(b.hips.0, b.hips.1, 0.1) * k), BOTTOM, 0.05);
    add(egg(up(0.15), lean, Vec3::new(b.belly.0, b.belly.1, 0.17) * k), TOP, 0.06);
    add(egg(up(0.33), lean * twist, Vec3::new(b.chest.0 * 0.95, b.chest.1, 0.17) * k), TOP, 0.07);
    let shoulders = up(0.52);
    for i in 0..2 {
        let side = if i == 0 { 1.0 } else { -1.0 };
        let (sh, el, wr) = (p.shoulder[i], p.elbow[i], p.wrist[i]);
        // (the shoulder slopes down from the neck)
        add(rod(shoulders + Vec3::new(side * 0.03 * k, 0.0, 0.0), sh, 0.034 * k, 0.045 * k * limb), TOP, 0.04);
        // (blended only a little where they meet, or the shoulder swells)
        add(rod(sh, el, 0.046 * k * limb, 0.04 * k * limb), TOP, 0.012);
        add(rod(el, wr, 0.04 * k * limb, 0.027 * k * limb), if b.short_sleeves { SKIN } else { TOP }, 0.03);
        // the hand: a flat mitten, with a thumb
        let along = (wr - el).normalize();
        let m = axes_along(along);
        add(egg(wr + along * 0.06 * k, m, Vec3::new(0.026, 0.015, 0.07) * k), SKIN, 0.02);
        add(rod(wr + along * 0.03 * k, wr + along * 0.07 * k + m.x_axis * side * 0.03 * k, 0.011 * k, 0.008 * k), SKIN, 0.02);
        // the leg
        let (hp, kn, an) = (p.hip[i], p.knee[i], p.ankle[i]);
        let dress = b.dress == Dress::Skirt;
        let thick = if p.sitting { 1.12 } else { 1.0 };
        let (top, knee) = (0.09 * k * limb.max(0.95) * thick, 0.057 * k * limb * thick);
        if dress && !p.sitting {
            // (a stride pushes the skirt out in front: down to its hem the leg is under cloth)
            let hem = hp.lerp(kn, 0.86);
            add(rod(hp, hem, top, knee * 1.12), TOP, 0.05);
            add(rod(hem, kn, knee, knee), SKIN, 0.02);
        } else {
            add(rod(hp, kn, top, knee), if dress { SKIN } else { BOTTOM }, 0.05);
        }
        add(rod(kn, an, 0.055 * k * limb, 0.034 * k * limb), if dress { SKIN } else { BOTTOM }, 0.04);
        // the shoe: heel, ball and toe, in the foot's own frame
        let fwd = (p.toe[i] * p.pitch[i].cos() + Vec3::Z * p.pitch[i].sin()).normalize();
        let upv = Vec3::Z * p.pitch[i].cos() - p.toe[i] * p.pitch[i].sin();
        let sole = f.ankle;
        let heel = an - fwd * 0.045 * k - upv * (sole - 0.03 * k);
        let ball = an + fwd * 0.1 * k - upv * (sole - 0.026 * k);
        let toe = an + fwd * 0.185 * k - upv * (sole - 0.02 * k);
        add(rod(an, heel, 0.04 * k, 0.031 * k), SHOES, 0.03);
        add(rod(heel, ball, 0.031 * k, 0.027 * k), SHOES, 0.03);
        add(rod(ball, toe, 0.027 * k, 0.02 * k), SHOES, 0.02);
    }
    if b.dress == Dress::Skirt && !p.sitting {
        let top = p.pelvis.z + 0.1 * k;
        let hem = p.knee[0].z.min(p.knee[1].z) + 0.04 * k;
        add(Part::Skirt { c: Vec3::new(0.0, 0.0, (top + hem) * 0.5), half: (top - hem) * 0.5, top: b.hips.0 * 0.95 * k, bottom: b.hips.0 * 1.55 * k }, TOP, 0.06);
    }
    // the neck and head, the face without features, and hair
    let hs = b.head;
    let head_c = up(0.6 + 0.145 * hs) + Vec3::new(0.0, -0.012 * k, 0.0);
    let hz = 0.118 * hs * k;
    add(rod(up(0.49), head_c - Vec3::Z * hz * 0.5, 0.054 * k * limb.max(0.9), 0.046 * k * limb.max(0.9)), SKIN, 0.03);
    add(egg(head_c, lean, Vec3::new(0.078 * hs, 0.095 * hs, 0.118 * hs) * k), SKIN, 0.03);
    add(egg(head_c + lean * Vec3::new(0.0, -0.032, -0.062) * k * hs, Mat3::IDENTITY, Vec3::new(0.052, 0.06, 0.06) * k * hs), SKIN, 0.03);
    match b.hair {
        Hair::Short => add(egg(head_c + lean * Vec3::new(0.0, 0.012, 0.014) * k * hs, lean, Vec3::new(0.084, 0.1, 0.116) * k * hs), HAIR, 0.01),
        Hair::Long => {
            add(egg(head_c + lean * Vec3::new(0.0, 0.016, 0.014) * k * hs, lean, Vec3::new(0.084, 0.102, 0.116) * k * hs), HAIR, 0.01);
            add(egg(head_c + lean * Vec3::new(0.0, 0.066, -0.1) * k * hs, lean, Vec3::new(0.07, 0.04, 0.15) * k * hs), HAIR, 0.03);
        }
        Hair::None => {}
    }
    v
}

fn colour_mats(b: &Build) -> Vec<Mat> {
    let c = &b.colours;
    vec![
        Mat { color: c[0], rough: 0.7, ..Default::default() },
        Mat { color: c[1], rough: 0.5, sheen: 0.2, ..Default::default() },
        Mat { color: c[2], rough: 0.85, sheen: 0.25, through: 0.05, ..Default::default() },
        Mat { color: c[3], rough: 0.85, sheen: 0.2, through: 0.05, ..Default::default() },
        Mat { color: c[4], rough: 0.5, ..Default::default() },
    ]
}

fn mesh_of(b: &Build, pose: &Pose, f: &Frame) -> Shape {
    let parts = parts_of(b, f, pose);
    let h = (0.0172 * f.k).max(0.0098);
    let wide = f.k.max(0.8);
    let m = sdf::surface(&parts, Vec3::new(-0.55 * wide, -0.6 * wide, 0.0), Vec3::new(0.55 * wide, 0.45 * wide, b.height + 0.1), h);
    let mut out = Builder::default();
    for t in &m.tris {
        let ps = t.map(|i| m.points[i as usize]);
        let c = (ps[0] + ps[1] + ps[2]) / 3.0;
        out.tri(ps, t.map(|i| m.normals[i as usize]), [Vec2::ZERO; 3], sdf::nearest(&parts, c));
    }
    let mats = colour_mats(b);
    let colours: Vec<Vec3> = out.mat.iter().map(|m| mats[*m as usize].color).collect();
    let rough = cluster(&out.tris, &colours, MOST_ROUGH);
    out.into_shape(mats, vec![], rough)
}

pub fn person(id: &str) -> Option<Shape> {
    let b = build_of(id)?;
    let f = Frame::of(&b);
    let pose = if id.ends_with("-sitting") { sitting(&b, &f) } else { standing(&b, &f) };
    Some(mesh_of(&b, &pose, &f))
}

/// A figure partway through a loop of walking (`phase` 0 to 1; 1 is the same as 0), facing -Y and in place: move it
/// `STRIDE` metres along -Y for each loop. Only the adults walk.
pub fn walking(person: &str, phase: f32) -> Option<Shape> {
    if person.ends_with("-sitting") || person.ends_with("-child") {
        return None;
    }
    let b = build_of(person)?;
    let f = Frame::of(&b);
    Some(mesh_of(&b, &walk_pose(&b, &f, phase.rem_euclid(1.0)), &f))
}

/// Where each ankle is for a walking figure, left then right (to see that a planted foot stays put).
pub fn walking_ankles(person: &str, phase: f32) -> Option<[Vec3; 2]> {
    let b = build_of(person)?;
    let f = Frame::of(&b);
    Some(walk_pose(&b, &f, phase.rem_euclid(1.0)).ankle)
}
