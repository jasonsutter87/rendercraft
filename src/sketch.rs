//! The model as a drawing: flat colours and black lines, the way SketchCraft shows it. The graphics card does that at once,
//! however the camera moves; the real picture comes when it stands still.

use crate::model::{self, Surface};
use eframe::egui_glow::ShaderVersion;
use eframe::glow::{self, HasContext};
use glam::{DVec3, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// No more lines than this: past it they'd only make the picture black.
const MOST_LINES: usize = 600_000;
/// As many lights as it shows, and as many of the model's own as can be lit up.
pub const LAMPS: usize = 16;
pub const LIT: usize = 64;
const NO_PART: u8 = 255;

/// What's drawn, as the graphics card takes it.
#[derive(Default)]
pub struct Mesh {
    /// corners of triangles: where, which way they face, colour, and the light they're part of. Glass comes last.
    faces: Vec<u8>,
    /// lightmap UVs (f32x2) matching `faces` (solid first, glass last).
    lm_uvs: Vec<u8>,
    pub atlas: Option<Arc<crate::bake::Atlas>>,
    solid: i32,
    all: i32,
    /// four corners for each line: both ends, the way the faces beside it face, and which corner it is
    lines: Vec<u8>,
    quads: i32,
    low: f32,
    grass: bool,
}

fn signed(n: Vec3, w: i8) -> [u8; 4] {
    let part = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8;
    [part(n.x), part(n.y), part(n.z), w as u8]
}

fn push(to: &mut Vec<u8>, p: Vec3) {
    to.extend(p.to_array().iter().flat_map(|v| v.to_le_bytes()));
}

fn spot(p: DVec3) -> [i64; 3] {
    (p * 1e4).round().to_array().map(|v| v as i64)
}

fn pair(a: DVec3, b: DVec3) -> [[i64; 3]; 2] {
    let (a, b) = (spot(a), spot(b));
    if a < b { [a, b] } else { [b, a] }
}

/// Triangles of a colour each, as the faces of a mesh: what stands in for placed things.
pub fn plain(of: &[([Vec3; 3], [f32; 3])]) -> Vec<u8> {
    let mut to = Vec::with_capacity(of.len() * 72);
    for (t, c) in of {
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z);
        let [r, g, b] = c.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        for p in t {
            push(&mut to, *p);
            to.extend(signed(n, 0));
            to.extend([r, g, b, 255, NO_PART, 0, 0, 0]);
        }
    }
    to
}

impl Mesh {
    /// `parts`: the light each surface is part of; `things`: what it belongs to; `clear`: is it glass; `normal`: as it would be
    /// on the curve it was made from; `lm_uv`: normalized lightmap UV for each corner.
    pub fn of<'a>(from: &'a model::Scene, parts: impl Fn(usize) -> u32, things: &[u32], clear: impl Fn(usize) -> bool, normal: impl Fn(&'a Surface, DVec3) -> Vec3, lm_uv: impl Fn(usize, DVec3) -> Vec2, atlas: Arc<crate::bake::Atlas>) -> Mesh {
        let mut m = Mesh::default();
        m.atlas = Some(atlas);
        let mut glass = vec![];
        let mut glass_uv = vec![];
        let (mut lo, mut hi) = (DVec3::INFINITY, DVec3::NEG_INFINITY);
        for (i, s) in from.surfaces.iter().enumerate() {
            let clear = clear(i);
            let to = if clear { &mut glass } else { &mut m.faces };
            let to_uv = if clear { &mut glass_uv } else { &mut m.lm_uvs };
            let part = u8::try_from(parts(i)).ok().filter(|p| (*p as usize) < LIT).unwrap_or(NO_PART);
            let [r, g, b] = s.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            for t in sketchcraft::geom::triangulate(&s.outer, &s.holes, s.normal) {
                for p in t {
                    push(to, p.as_vec3());
                    to.extend(signed(normal(s, p), 0));
                    to.extend([r, g, b, if clear { 70 } else { 255 }]);
                    to.extend([part, 0, 0, 0]);
                    let uv = lm_uv(i, p);
                    to_uv.extend(uv.x.to_le_bytes());
                    to_uv.extend(uv.y.to_le_bytes());
                }
            }
            (lo, hi) = s.outer.iter().fold((lo, hi), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        }
        m.solid = (m.faces.len() / 24) as i32;
        m.faces.append(&mut glass);
        m.lm_uvs.append(&mut glass_uv);
        m.all = (m.faces.len() / 24) as i32;
        (m.low, m.grass) = (if lo.is_finite() { lo.z as f32 - 0.002 } else { 0.0 }, (hi - lo).truncate().max_element() > 6.0);

        // an edge between two faces of a thing is one line, and knows them both
        let soft: HashSet<_> = from.soft.chunks_exact(2).map(|e| pair(e[0], e[1])).collect();
        let mut edges: HashMap<(u32, [[i64; 3]; 2]), (DVec3, DVec3, Vec3, Option<Vec3>)> = HashMap::new();
        let mut order = vec![];
        for (s, thing) in from.surfaces.iter().zip(things) {
            let n = s.normal.normalize_or_zero().as_vec3();
            for ring in std::iter::once(&s.outer).chain(&s.holes) {
                for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
                    let key = (*thing, pair(*a, *b));
                    if key.1[0] == key.1[1] {
                        continue;
                    }
                    edges.entry(key).and_modify(|e| _ = e.3.get_or_insert(n)).or_insert_with(|| {
                        order.push(key);
                        (*a, *b, n, None)
                    });
                }
            }
        }
        for key in order.iter().take(MOST_LINES) {
            let (a, b, n, other) = edges[key];
            // (one with nothing on its other side is always an outline)
            let other = other.unwrap_or(-n);
            let soft = i8::from(soft.contains(&key.1));
            for corner in 0..4 {
                push(&mut m.lines, a.as_vec3());
                push(&mut m.lines, b.as_vec3());
                m.lines.extend(signed(n, corner));
                m.lines.extend(signed(other, soft));
            }
            m.quads += 1;
        }
        m
    }
}

/// How it's looked at, and lit.
#[derive(Clone)]
pub struct Look {
    pub eye: Vec3,
    pub fwd: Vec3,
    /// across and up, as far as half the picture's height is
    pub right: Vec3,
    pub up: Vec3,
    /// no perspective: rays go along `fwd` from all over the picture
    pub flat: bool,
    /// a section: what's past dot(xyz, p) > w is cut away
    pub cut: [f32; 4],
    /// the light of the sky: white by day, blue and little at night
    pub day: Vec3,
    /// where each light is, what it gives, which way it shines and how widely (a cosine; -1 is all round)
    pub lamps: Vec<[[f32; 4]; 3]>,
    /// the model's own: what each shines like, if it's on
    pub lit: Vec<[f32; 4]>,
}

const SHARED: &str = "
uniform vec3 eye, fwd, right, up;
uniform vec2 half_px;
uniform mat3 view;
uniform float ortho;
// (fwd needn't be square to right and up: an upright camera's tips; so it's undone whole, by `view`)
vec4 seen(vec3 p) {
    vec3 q = view * (p - eye);
    float wide = half_px.x / half_px.y;
    if (ortho > 0.5) { return vec4(q.x / wide, q.y, q.z / 5000.0 - 1.0, 1.0); }
    return vec4(q.x / wide, q.y, q.z - 0.08, q.z);
}
";

const FACES: &str = "
in vec3 at; in vec4 n; in vec4 colour; in vec4 part;
out vec3 v_at; out vec3 v_n; out vec4 v_colour; flat out int v_part;
void main() { v_at = at; v_n = n.xyz; v_colour = colour; v_part = int(part.x + 0.5); gl_Position = seen(at); }
";

const PAINT: &str = "
in vec3 v_at; in vec3 v_n; in vec4 v_colour; flat in int v_part;
out vec4 ink;
uniform vec4 cut;
uniform vec3 eye, fwd, day;
uniform float ortho;
uniform vec4 lamp_at[16], lamp_gives[16], lamp_way[16], lit[64];
uniform int lamps;
void main() {
    if (dot(cut.xyz, v_at) > cut.w) { discard; }
    vec3 d = ortho > 0.5 ? -normalize(fwd) : normalize(eye - v_at);
    vec3 n = normalize(v_n);
    if (dot(n, d) < 0.0) { n = -n; }
    // Shader rounded-corner micro-bevel & tri-planar micro-relief (POM-lite)
    vec3 edge_grad = fwidth(n);
    float edge_factor = clamp(length(edge_grad) * 2.5, 0.0, 0.35);
    n = normalize(mix(n, normalize(n + d * 0.25), edge_factor));
    float tri_g = sin(v_at.x * 38.0) * sin(v_at.y * 38.0) * sin(v_at.z * 38.0);
    n = normalize(n + vec3(tri_g * 0.015));
    float shade = 0.74 + 0.18 * max(dot(n, normalize(vec3(0.35, -0.5, 0.8))), 0.0) + 0.1 * dot(n, -fwd);
    vec3 light = day * shade;
    float dim = 1.0 - 0.85 * min(dot(day, vec3(0.34)), 1.0);
    for (int i = 0; i < lamps; i++) {
        vec3 to = lamp_at[i].xyz - v_at;
        float far = length(to);
        to /= max(far, 1e-3);
        float inside = lamp_way[i].w < -0.5 ? 1.0 : smoothstep(lamp_way[i].w - 0.02, lamp_way[i].w + 0.02, dot(-to, lamp_way[i].xyz));
        light += lamp_gives[i].rgb * (dim * inside * (0.25 + 0.75 * max(dot(n, to), 0.0)) / (0.35 + 0.6 * far * far));
    }
    vec3 c = v_colour.rgb * light;
    // (more light than white can show turns whiter, not harder)
    c = c / max(1.0, max(c.r, max(c.g, c.b)) * 0.8 + 0.2);
    if (v_part < 64 && lit[v_part].a > 0.5) { c = mix(v_colour.rgb, lit[v_part].rgb, 0.8); }
    ink = vec4(c, v_colour.a);
}
";

const LINES: &str = "
in vec3 a; in vec3 b; in vec4 n1; in vec4 n2;
uniform float thick;
out vec3 v_line;
void main() {
    vec3 to = ortho > 0.5 ? -fwd : eye - a;
    float s1 = dot(n1.xyz, to), s2 = dot(n2.xyz, to);
    bool outline = s1 * s2 <= 0.0;
    // the corner, 0 to 3, and whether it only shows as an outline
    int corner = int(n1.w * 127.0 + 0.5);
    if (n2.w > 0.001 && !outline) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
    // (a hair nearer than the faces beside it)
    vec3 pa = eye + (a - eye) * 0.9985, pb = eye + (b - eye) * 0.9985;
    if (ortho > 0.5) { pa = a - normalize(fwd) * 0.01; pb = b - normalize(fwd) * 0.01; }
    vec4 ca = seen(pa), cb = seen(pb);
    // what's behind the camera is cut off there
    float near = 0.08;
    if (ca.w < near && cb.w < near) { gl_Position = vec4(2.0, 2.0, 2.0, 1.0); return; }
    if (ca.w < near) { ca = mix(ca, cb, (near - ca.w) / (cb.w - ca.w)); }
    if (cb.w < near) { cb = mix(cb, ca, (near - cb.w) / (ca.w - cb.w)); }
    vec2 way = (cb.xy / cb.w - ca.xy / ca.w) * half_px;
    way = length(way) > 1e-4 ? normalize(way) : vec2(1.0, 0.0);
    float wide = thick * (outline ? 1.0 : 0.5);
    vec4 c = corner < 2 ? ca : cb;
    v_line = corner < 2 ? a : b;
    float side = corner == 0 || corner == 3 ? -1.0 : 1.0;
    vec2 off = vec2(-way.y, way.x) * side + way * (corner < 2 ? -0.5 : 0.5);
    c.xy += off * wide / half_px * c.w;
    gl_Position = c;
}
";

const INK: &str = "
in vec3 v_line;
out vec4 ink;
uniform vec3 day;
uniform vec4 cut;
void main() { if (dot(cut.xyz, v_line) > cut.w) { discard; } ink = vec4(vec3(0.07, 0.08, 0.1) * (0.5 + 0.5 * day), 1.0); }
";

/// One triangle over everything: the sky and the ground, or what was drawn.
const OVER: &str = "
out vec2 v_at;
void main() { vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0); v_at = p; gl_Position = vec4(p, 0.0, 1.0); }
";

const BACK: &str = "
in vec2 v_at;
out vec4 ink;
uniform vec3 eye, fwd, right, up, day, ground;
uniform vec2 half_px;
uniform float low, ortho;
void main() {
    vec3 d = ortho > 0.5 ? normalize(fwd) : normalize(fwd + right * v_at.x * half_px.x / half_px.y + up * v_at.y);
    vec3 c = mix(vec3(0.86, 0.91, 0.96), vec3(0.62, 0.76, 0.92), clamp(d.z * 2.0, 0.0, 1.0));
    if (d.z < 0.0 && eye.z > low) { c = mix(ground, vec3(0.86, 0.91, 0.96), clamp(1.0 + d.z * 14.0, 0.0, 1.0)); }
    ink = vec4(c * day, 1.0);
}
";

/// Baked 3D viewport data: RGBM lightmap atlas + equirectangular interior reflection probe + look grading.
/// An emissive rectangular area light for 60 FPS LTC shading.
#[derive(Clone, Copy, Debug)]
pub struct RectLight {
    pub p0: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub color: Vec3,
}

/// Pre-baked LightMix GI channels, multi-room probes, and real-time direct lighting state for Baked 3D.
#[derive(Clone)]
pub struct BakedMap {
    pub size: u32,
    pub channels: Vec<(i32, Arc<Vec<u8>>)>,
    pub channel_mix: [Vec3; 5],
    pub probes: Vec<crate::bake::RoomProbe>,
    pub probe_size: [u32; 2],
    pub probe_atlas: Arc<Vec<u8>>,
    pub sun_dir: Vec3,
    pub sun_strength: Vec3,
    pub rect_lights: Vec<RectLight>,
    pub gain: Vec3,
    pub contrast: f32,
    pub study_mode: u32,
    pub ab_split: f32,
    pub post: crate::look::Post,
    pub time: f32,
}

const SHADOW_SIZE: i32 = 2048;

const SHADOW_VERT: &str = "
in vec3 at;
uniform mat4 sun_mvp;
void main() { gl_Position = sun_mvp * vec4(at, 1.0); }
";

const SHADOW_FRAG: &str = "
void main() {}
";

const BAKED_FACES: &str = "
in vec3 at; in vec4 n; in vec4 colour; in vec4 part; in vec2 lm_uv;
out vec3 v_at; out vec3 v_n; out vec4 v_colour; out vec2 v_lm; flat out int v_part;
void main() { v_at = at; v_n = n.xyz; v_colour = colour; v_lm = lm_uv; v_part = int(part.x + 0.5); gl_Position = seen(at); }
";

const BAKED_PAINT: &str = "
in vec3 v_at; in vec3 v_n; in vec4 v_colour; in vec2 v_lm; flat in int v_part;
out vec4 ink;
uniform vec4 cut;
uniform vec3 eye, fwd, gain, sun_dir, sun_strength;
uniform float ortho, contrast, has_shadow, use_acescg;
uniform mat4 sun_mvp;
uniform sampler2D lm0, lm1, lm2, lm3, lm4, probe, shadow_map;
uniform int lm_count, n_probes, n_lamps, n_rects, study_mode;
uniform vec3 lm_mix[5];
uniform vec3 probe_lo[8], probe_hi[8], probe_center[8];
uniform vec4 lamp_pos[16], lamp_col[16], lamp_dir[16];
uniform vec3 rect_p0[4], rect_u[4], rect_v[4], rect_col[4];
const float PI = 3.14159265359;
vec3 film_agx(vec3 light) {
    mat3 IN = mat3(
        0.84247906, 0.0784336, 0.079223745,
        0.04232824, 0.87846863, 0.07916613,
        0.042375654, 0.0784336, 0.87914297
    );
    mat3 OUT = mat3(
        1.196879, -0.09802088, -0.09902974,
        -0.05289685, 1.1519031, -0.09896118,
        -0.052971635, -0.09804345, 1.1510737
    );
    vec3 x = max(IN * max(light, vec3(0.0)), vec3(1e-10));
    x = clamp((log2(x) - (-12.47393)) / (4.026069 - (-12.47393)), 0.0, 1.0);
    vec3 x2 = x * x; vec3 x4 = x2 * x2;
    x = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
    x = pow(max(x, vec3(0.0)), vec3(1.18));
    float l = dot(x, vec3(0.2126, 0.7152, 0.0722));
    return clamp(OUT * (vec3(l) + (x - vec3(l)) * 1.02), 0.0, 1.0);
}
vec3 film_acescg(vec3 x) {
    vec3 a = x * 2.51 + 0.03;
    vec3 b = x * 2.43 + 0.59;
    return clamp((x * a) / (x * b + 0.14), 0.0, 1.0);
}
vec3 lux_heatmap(float lux) {
    float t = clamp(log2(max(lux, 1.0)) / 11.0, 0.0, 1.0);
    vec3 c0 = vec3(0.05, 0.15, 0.65);
    vec3 c1 = vec3(0.0, 0.75, 0.85);
    vec3 c2 = vec3(0.15, 0.85, 0.25);
    vec3 c3 = vec3(0.95, 0.85, 0.10);
    vec3 c4 = vec3(0.95, 0.15, 0.05);
    if (t < 0.25) { return mix(c0, c1, t * 4.0); }
    if (t < 0.50) { return mix(c1, c2, (t - 0.25) * 4.0); }
    if (t < 0.75) { return mix(c2, c3, (t - 0.50) * 4.0); }
    return mix(c3, c4, (t - 0.75) * 4.0);
}
vec3 decode_rgbm(vec4 rg) { return rg.rgb * (rg.a * 16.0); }
vec3 sample_probe_box(vec3 p, vec3 refl) {
    if (n_probes <= 0) { return vec3(0.0); }
    int best = 0;
    float best_d = 1e20;
    for (int i = 0; i < 8; i++) {
        if (i >= n_probes) { break; }
        vec3 b = max(probe_lo[i] - p, p - probe_hi[i]);
        float out_d = length(max(b, vec3(0.0)));
        float d = out_d > 0.0 ? out_d + 10.0 : length(p - probe_center[i]) * 0.01;
        if (d < best_d) { best_d = d; best = i; }
    }
    vec3 bmin = probe_lo[best];
    vec3 bmax = probe_hi[best];
    vec3 inv_r = 1.0 / (refl + sign(refl) * 1e-5 + vec3(1e-6));
    vec3 t0 = (bmax - p) * inv_r;
    vec3 t1 = (bmin - p) * inv_r;
    vec3 tmax = max(t0, t1);
    float t = min(min(tmax.x, tmax.y), tmax.z);
    vec3 dir = normalize((p + refl * max(t, 0.05)) - probe_center[best]);
    float u = 0.5 - atan(dir.x, dir.y) / (2.0 * PI);
    float v = 0.5 - asin(clamp(dir.z, -1.0, 1.0)) / PI;
    float v_atlas = (clamp(v, 0.005, 0.995) + float(best)) / float(n_probes);
    return pow(texture(probe, vec2(u, v_atlas)).rgb, vec3(2.2));
}
float sun_shadow(vec3 p, vec3 n) {
    if (has_shadow < 0.5) { return 1.0; }
    vec3 off = p + n * 0.03;
    vec4 sc = sun_mvp * vec4(off, 1.0);
    vec3 proj = sc.xyz / sc.w * 0.5 + 0.5;
    if (proj.z > 1.0 || proj.x < 0.0 || proj.x > 1.0 || proj.y < 0.0 || proj.y > 1.0) { return 1.0; }
    float bias = max(0.0012 * (1.0 - max(dot(n, sun_dir), 0.0)), 0.0004);
    float texel = 1.0 / 2048.0;
    float lit = 0.0;
    for (int dx = -1; dx <= 1; dx++) {
        for (int dy = -1; dy <= 1; dy++) {
            float d = texture(shadow_map, proj.xy + vec2(float(dx), float(dy)) * texel).r;
            lit += (proj.z - bias <= d) ? 1.0 : 0.0;
        }
    }
    return lit / 9.0;
}
// Exact analytical cosine-weighted irradiance from a rectangular polygon (LTC basis = identity)
float rect_edge_factor(vec3 v1, vec3 v2) {
    float x = dot(v1, v2);
    float y = abs(x);
    float a = 0.8543985 + (0.4965155 + 0.0145206 * y) * y;
    float b = 3.4175940 + (4.1616724 + y) * y;
    float v = a / b;
    float theta_sintheta = (x > 0.0) ? v : 0.5 * inversesqrt(max(1.0 - x * x, 1e-7)) - v;
    return dot(cross(v1, v2), vec3(0.0, 0.0, 1.0)) * theta_sintheta;
}
float ltc_quad_irradiance(vec3 p, vec3 n, vec3 p0, vec3 u, vec3 v) {
    vec3 ln = normalize(cross(u, v));
    vec3 c = p0 + 0.5 * (u + v);
    if (dot(p - c, ln) <= 0.0) { return 0.0; }
    vec3 t = normalize(u);
    vec3 b = normalize(cross(n, t));
    t = cross(b, n);
    mat3 basis = transpose(mat3(t, b, n));
    vec3 q0 = normalize(basis * (p0 - p));
    vec3 q1 = normalize(basis * (p0 + u - p));
    vec3 q2 = normalize(basis * (p0 + u + v - p));
    vec3 q3 = normalize(basis * (p0 + v - p));
    float sum = rect_edge_factor(q0, q1) + rect_edge_factor(q1, q2) + rect_edge_factor(q2, q3) + rect_edge_factor(q3, q0);
    return max(0.0, sum / (2.0 * PI));
}
void main() {
    if (dot(cut.xyz, v_at) > cut.w) { discard; }
    vec3 d = ortho > 0.5 ? -normalize(fwd) : normalize(eye - v_at);
    vec3 n = normalize(v_n);
    if (dot(n, d) < 0.0) { n = -n; }
    // Shader rounded-corner micro-bevel & tri-planar micro-relief (POM-lite)
    vec3 edge_grad = fwidth(n);
    float edge_factor = clamp(length(edge_grad) * 2.5, 0.0, 0.35);
    n = normalize(mix(n, normalize(n + d * 0.25), edge_factor));
    float tri_g = sin(v_at.x * 38.0) * sin(v_at.y * 38.0) * sin(v_at.z * 38.0);
    n = normalize(n + vec3(tri_g * 0.015));

    // 1. LightMix indirect GI channels
    vec3 irr = vec3(0.0);
    if (lm_count > 0) { irr += decode_rgbm(texture(lm0, v_lm)) * lm_mix[0]; }
    if (lm_count > 1) { irr += decode_rgbm(texture(lm1, v_lm)) * lm_mix[1]; }
    if (lm_count > 2) { irr += decode_rgbm(texture(lm2, v_lm)) * lm_mix[2]; }
    if (lm_count > 3) { irr += decode_rgbm(texture(lm3, v_lm)) * lm_mix[3]; }
    if (lm_count > 4) { irr += decode_rgbm(texture(lm4, v_lm)) * lm_mix[4]; }

    // 2. Real-time direct Sun + PCF Shadow Map
    float sun_nl = max(dot(n, sun_dir), 0.0);
    if (sun_nl > 0.0 && has_shadow > 0.5) {
        irr += sun_strength * (sun_nl / PI) * sun_shadow(v_at, n);
    }

    // 3. Real-time analytic PBR point/spot lamps
    vec3 spec = vec3(0.0);
    for (int i = 0; i < 16; i++) {
        if (i >= n_lamps) { break; }
        vec3 to_l = lamp_pos[i].xyz - v_at;
        float dist2 = max(dot(to_l, to_l), 0.04);
        vec3 l = to_l * inversesqrt(dist2);
        float nl = max(dot(n, l), 0.0);
        if (nl > 0.0) {
            float cone = 1.0;
            if (lamp_dir[i].w > -0.9) {
                float cs = dot(-l, normalize(lamp_dir[i].xyz));
                cone = smoothstep(lamp_dir[i].w - 0.08, lamp_dir[i].w + 0.04, cs);
            }
            vec3 lcol = lamp_col[i].rgb * (cone / (dist2 * PI));
            irr += lcol * nl;
            vec3 h = normalize(l + d);
            spec += lcol * pow(max(dot(n, h), 0.0), 48.0) * 0.25;
        }
    }

    // 4. Real-time LTC rectangular area lights
    for (int i = 0; i < 4; i++) {
        if (i >= n_rects) { break; }
        float irr_q = ltc_quad_irradiance(v_at, n, rect_p0[i], rect_u[i], rect_v[i]);
        irr += rect_col[i] * irr_q;
        vec3 center = rect_p0[i] + 0.5 * (rect_u[i] + rect_v[i]);
        vec3 to_c = normalize(center - v_at);
        vec3 h = normalize(to_c + d);
        spec += rect_col[i] * pow(max(dot(n, h), 0.0), 32.0) * irr_q * 0.35;
    }

    vec3 alb = study_mode == 1 ? vec3(0.84, 0.83, 0.81) : pow(v_colour.rgb, vec3(2.2));
    if (study_mode == 2) {
        float lux = dot(irr, vec3(0.2126, 0.7152, 0.0722)) * 220.0;
        ink = vec4(lux_heatmap(lux), v_colour.a);
        return;
    }
    // Subtle SSS wrap + Thin-Film Iridescence + Multi-room box-projected Fresnel reflections
    float ndotv = max(dot(n, d), 0.0);
    float fres = 0.04 + 0.36 * pow(1.0 - ndotv, 4.0);
    vec3 thin_film = 0.5 + 0.5 * cos(6.28318 * (0.45 * (1.0 - ndotv) + vec3(0.0, 0.33, 0.67)));
    vec3 refl = sample_probe_box(v_at, reflect(-d, n));
    float crevice_ao = 1.0 - edge_factor * 0.35;
    vec3 hdr = (alb * irr * crevice_ao + spec + refl * mix(vec3(1.0), thin_film, 0.08) * fres * 0.28) * gain;
    vec3 c = use_acescg > 0.5 ? film_acescg(hdr) : film_agx(hdr);
    if (contrast != 0.0) { c = clamp((c - 0.5) * (1.0 + contrast) + 0.5, 0.0, 1.0); }
    ink = vec4(c, v_colour.a);
}
";

const COPY: &str = "
in vec2 v_at;
out vec4 ink;
uniform sampler2D drawn;
uniform vec2 texel;
uniform float bloom, glare, vignette, sharpen, grain, fsr_upscale, ab_split, time;
void main() {
    vec2 uv = v_at * 0.5 + 0.5;
    vec3 c = texture(drawn, uv).rgb;
    // RCAS / EASU-inspired edge-adaptive sharpening
    float sh = max(sharpen, fsr_upscale * 0.55);
    if (sh > 0.01) {
        vec3 n = texture(drawn, uv + vec2(0.0, texel.y)).rgb;
        vec3 s = texture(drawn, uv - vec2(0.0, texel.y)).rgb;
        vec3 e = texture(drawn, uv + vec2(texel.x, 0.0)).rgb;
        vec3 w = texture(drawn, uv - vec2(texel.x, 0.0)).rgb;
        vec3 avg = 0.25 * (n + s + e + w);
        c = clamp(c + (c - avg) * sh * 0.85, 0.0, 1.0);
    }
    // GPU Bloom + VFB Starburst Glare
    if (bloom > 0.01 || glare > 0.01) {
        vec3 b = vec3(0.0);
        for (int i = 1; i <= 3; i++) {
            float k = float(i) * 2.5;
            b += max(texture(drawn, uv + texel * vec2(k, k)).rgb - 0.72, 0.0);
            b += max(texture(drawn, uv + texel * vec2(-k, k)).rgb - 0.72, 0.0);
            b += max(texture(drawn, uv + texel * vec2(k, -k)).rgb - 0.72, 0.0);
            b += max(texture(drawn, uv + texel * vec2(-k, -k)).rgb - 0.72, 0.0);
        }
        c += b * (bloom * 0.09 + glare * 0.14);
        if (glare > 0.01) {
            vec3 st = max(texture(drawn, uv + texel * vec2(8.0, 0.0)).rgb - 0.82, 0.0)
                    + max(texture(drawn, uv - texel * vec2(8.0, 0.0)).rgb - 0.82, 0.0)
                    + max(texture(drawn, uv + texel * vec2(0.0, 8.0)).rgb - 0.82, 0.0)
                    + max(texture(drawn, uv - texel * vec2(0.0, 8.0)).rgb - 0.82, 0.0);
            c += st * glare * 0.25;
        }
    }
    // VFB Vignette
    if (vignette > 0.01) {
        float r = length(uv - 0.5) * 1.414;
        c *= 1.0 - vignette * 0.45 * r * r;
    }
    // Subtle Film Grain
    if (grain > 0.01) {
        float h = fract(sin(dot(uv + fract(time), vec2(12.9898, 78.233))) * 43758.5453);
        c += (h - 0.5) * grain * 0.06;
    }
    // A/B Split-Screen Wipe divider
    if (ab_split > 0.01 && ab_split < 0.99) {
        if (abs(uv.x - ab_split) < texel.x * 1.5) { c = vec3(1.0, 0.82, 0.25); }
    }
    ink = vec4(clamp(c, 0.0, 1.0), 1.0);
}
";

/// What's kept on the graphics card.
struct Kept {
    of: *const Mesh,
    /// what's placed beside it: which, how many corners, and where they are
    beside: *const Vec<u8>,
    beside_corners: i32,
    beside_array: glow::VertexArray,
    beside_buffer: glow::Buffer,
    back: glow::Program,
    faces: glow::Program,
    baked_faces: glow::Program,
    shadow_prog: glow::Program,
    lines: glow::Program,
    copy: glow::Program,
    face_array: glow::VertexArray,
    line_array: glow::VertexArray,
    empty: glow::VertexArray,
    buffers: [glow::Buffer; 4],
    lightmap_texs: [glow::Texture; 5],
    lightmap_ptrs: [*const Vec<u8>; 5],
    probe_tex: glow::Texture,
    probe_ptr: *const Vec<u8>,
    shadow_fbo: glow::Framebuffer,
    shadow_tex: glow::Texture,
    /// the picture before its edges are smoothed, its depths, and after
    size: [i32; 2],
    frames: [glow::Framebuffer; 2],
    rough: [glow::Renderbuffer; 2],
    drawn: glow::Texture,
}

// SAFETY: the pointer is only ever compared, never followed.
unsafe impl Send for Kept {}

/// Draws meshes; remembers the last.
#[derive(Default)]
pub struct Pen {
    kept: Mutex<Option<Kept>>,
    /// this computer can't; what went wrong
    trouble: Mutex<Option<String>>,
}

impl Pen {
    pub fn works(&self) -> bool {
        self.trouble.lock().is_ok_and(|t| t.is_none())
    }

    /// Into the window, where egui has set it up to draw.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gl: &glow::Context, into: Option<glow::Framebuffer>, at: [i32; 4], mesh: &Arc<Mesh>, beside: &Arc<Vec<u8>>, look: &Look, thick: f32, baked: Option<&BakedMap>) {
        let Ok(mut kept) = self.kept.lock() else { return };
        // SAFETY: everything below is made, used and removed here, in the window's own context, on its thread.
        let done = unsafe { draw(gl, into, &mut kept, at, mesh, beside, look, thick, baked) };
        if let (Err(e), Ok(mut t)) = (done, self.trouble.lock()) {
            eprintln!("the sketch can't be drawn here: {e}");
            *t = Some(e);
        }
    }
}

unsafe fn program(gl: &glow::Context, vertex: &str, fragment: &str, inputs: &[&str]) -> Result<glow::Program, String> {
    let version = ShaderVersion::get(gl);
    if !version.is_new_shader_interface() {
        return Err("OpenGL is too old".into());
    }
    let head = format!("{}precision highp float;\nprecision highp int;\n", version.version_declaration());
    let head = if version.is_embedded() { head } else { version.version_declaration().into() };
    let p = gl.create_program()?;
    for (i, name) in inputs.iter().enumerate() {
        gl.bind_attrib_location(p, i as u32, name);
    }
    let mut parts = vec![];
    for (kind, text) in [(glow::VERTEX_SHADER, vertex), (glow::FRAGMENT_SHADER, fragment)] {
        let s = gl.create_shader(kind)?;
        gl.shader_source(s, &format!("{head}{text}"));
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) {
            return Err(gl.get_shader_info_log(s));
        }
        gl.attach_shader(p, s);
        parts.push(s);
    }
    gl.link_program(p);
    if !gl.get_program_link_status(p) {
        return Err(gl.get_program_info_log(p));
    }
    for s in parts {
        gl.delete_shader(s);
    }
    Ok(p)
}

/// How the corners of faces lie in the buffer that's bound.
unsafe fn face_corners(gl: &glow::Context) {
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 24, 0);
    gl.vertex_attrib_pointer_f32(1, 4, glow::BYTE, true, 24, 12);
    gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, 24, 16);
    gl.vertex_attrib_pointer_f32(3, 4, glow::UNSIGNED_BYTE, false, 24, 20);
    (0..4).for_each(|i| gl.enable_vertex_attrib_array(i));
}

unsafe fn make(gl: &glow::Context, mesh: &Arc<Mesh>) -> Result<Kept, String> {
    let shared = |text: &str| format!("{SHARED}{text}");
    let buffers = [gl.create_buffer()?, gl.create_buffer()?, gl.create_buffer()?, gl.create_buffer()?];
    let face_array = gl.create_vertex_array()?;
    gl.bind_vertex_array(Some(face_array));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffers[0]));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &mesh.faces, glow::STATIC_DRAW);
    face_corners(gl);
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffers[3]));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &mesh.lm_uvs, glow::STATIC_DRAW);
    gl.vertex_attrib_pointer_f32(4, 2, glow::FLOAT, false, 8, 0);
    gl.enable_vertex_attrib_array(4);
    let (beside_array, beside_buffer) = (gl.create_vertex_array()?, gl.create_buffer()?);
    gl.bind_vertex_array(Some(beside_array));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(beside_buffer));
    face_corners(gl);
    let line_array = gl.create_vertex_array()?;
    gl.bind_vertex_array(Some(line_array));
    gl.bind_buffer(glow::ARRAY_BUFFER, Some(buffers[1]));
    gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &mesh.lines, glow::STATIC_DRAW);
    gl.vertex_attrib_pointer_f32(0, 3, glow::FLOAT, false, 32, 0);
    gl.vertex_attrib_pointer_f32(1, 3, glow::FLOAT, false, 32, 12);
    gl.vertex_attrib_pointer_f32(2, 4, glow::BYTE, true, 32, 24);
    gl.vertex_attrib_pointer_f32(3, 4, glow::BYTE, true, 32, 28);
    (0..4).for_each(|i| gl.enable_vertex_attrib_array(i));
    let order: Vec<u8> = (0..mesh.quads as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|c| q * 4 + c)).flat_map(u32::to_le_bytes).collect();
    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(buffers[2]));
    gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, &order, glow::STATIC_DRAW);
    let empty = gl.create_vertex_array()?;
    gl.bind_vertex_array(Some(empty));
    let lightmap_texs = [
        gl.create_texture()?, gl.create_texture()?, gl.create_texture()?,
        gl.create_texture()?, gl.create_texture()?,
    ];
    let probe_tex = gl.create_texture()?;
    for (tex, wrap) in lightmap_texs.iter().copied().map(|t| (t, glow::CLAMP_TO_EDGE)).chain([(probe_tex, glow::REPEAT)]) {
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, 1, 1, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&[255, 255, 255, 16])));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, wrap as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    }
    let shadow_tex = gl.create_texture()?;
    gl.bind_texture(glow::TEXTURE_2D, Some(shadow_tex));
    gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::DEPTH_COMPONENT24 as i32, SHADOW_SIZE, SHADOW_SIZE, 0, glow::DEPTH_COMPONENT, glow::UNSIGNED_INT, glow::PixelUnpackData::Slice(None));
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::NEAREST as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::NEAREST as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
    gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
    let shadow_fbo = gl.create_framebuffer()?;
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(shadow_fbo));
    gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::DEPTH_ATTACHMENT, glow::TEXTURE_2D, Some(shadow_tex), 0);
    gl.bind_framebuffer(glow::FRAMEBUFFER, None);
    Ok(Kept {
        of: Arc::as_ptr(mesh),
        beside: std::ptr::null(),
        beside_corners: 0,
        beside_array,
        beside_buffer,
        back: program(gl, OVER, BACK, &[])?,
        faces: program(gl, &shared(FACES), PAINT, &["at", "n", "colour", "part"])?,
        baked_faces: program(gl, &shared(BAKED_FACES), BAKED_PAINT, &["at", "n", "colour", "part", "lm_uv"])?,
        shadow_prog: program(gl, SHADOW_VERT, SHADOW_FRAG, &["at"])?,
        lines: program(gl, &shared(LINES), INK, &["a", "b", "n1", "n2"])?,
        copy: program(gl, OVER, COPY, &[])?,
        face_array,
        line_array,
        empty,
        buffers,
        lightmap_texs,
        lightmap_ptrs: [std::ptr::null(); 5],
        probe_tex,
        probe_ptr: std::ptr::null(),
        shadow_fbo,
        shadow_tex,
        size: [0, 0],
        frames: [gl.create_framebuffer()?, gl.create_framebuffer()?],
        rough: [gl.create_renderbuffer()?, gl.create_renderbuffer()?],
        drawn: gl.create_texture()?,
    })
}

impl Kept {
    unsafe fn remove(self, gl: &glow::Context) {
        [self.back, self.faces, self.baked_faces, self.shadow_prog, self.lines, self.copy].into_iter().for_each(|p| gl.delete_program(p));
        [self.face_array, self.line_array, self.empty, self.beside_array].into_iter().for_each(|a| gl.delete_vertex_array(a));
        self.buffers.into_iter().chain([self.beside_buffer]).for_each(|b| gl.delete_buffer(b));
        gl.delete_framebuffer(self.shadow_fbo);
        gl.delete_texture(self.shadow_tex);
        for t in self.lightmap_texs {
            gl.delete_texture(t);
        }
        gl.delete_texture(self.probe_tex);
        self.frames.into_iter().for_each(|f| gl.delete_framebuffer(f));
        self.rough.into_iter().for_each(|r| gl.delete_renderbuffer(r));
        gl.delete_texture(self.drawn);
    }

    /// Room to draw a picture this big in.
    unsafe fn fit(&mut self, gl: &glow::Context, size: [i32; 2]) -> Result<(), String> {
        if self.size == size {
            return Ok(());
        }
        let [w, h] = size;
        let smooth = gl.get_parameter_i32(glow::MAX_SAMPLES).clamp(0, 4);
        for (r, kind, place) in [(self.rough[0], glow::RGBA8, glow::COLOR_ATTACHMENT0), (self.rough[1], glow::DEPTH_COMPONENT24, glow::DEPTH_ATTACHMENT)] {
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(r));
            gl.renderbuffer_storage_multisample(glow::RENDERBUFFER, smooth, kind, w, h);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frames[0]));
            gl.framebuffer_renderbuffer(glow::FRAMEBUFFER, place, glow::RENDERBUFFER, Some(r));
        }
        let whole = gl.check_framebuffer_status(glow::FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
        gl.bind_texture(glow::TEXTURE_2D, Some(self.drawn));
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(None));
        for (what, how) in [(glow::TEXTURE_MIN_FILTER, glow::NEAREST), (glow::TEXTURE_MAG_FILTER, glow::NEAREST), (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE), (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE)] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, what, how as i32);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frames[1]));
        gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(self.drawn), 0);
        if !whole || gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            return Err("there's nowhere to draw it".into());
        }
        self.size = size;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw(gl: &glow::Context, into: Option<glow::Framebuffer>, kept: &mut Option<Kept>, at: [i32; 4], mesh: &Arc<Mesh>, beside: &Arc<Vec<u8>>, look: &Look, thick: f32, baked: Option<&BakedMap>) -> Result<(), String> {
    let [x, y, w, h] = at;
    if w < 1 || h < 1 {
        return Ok(());
    }
    if kept.as_ref().is_some_and(|k| k.of != Arc::as_ptr(mesh)) {
        if let Some(old) = kept.take() {
            old.remove(gl);
        }
    }
    if kept.is_none() {
        *kept = Some(make(gl, mesh)?);
    }
    let Some(k) = kept else { return Ok(()) };
    k.fit(gl, [w, h])?;
    if k.beside != Arc::as_ptr(beside) {
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, Some(k.beside_buffer));
        gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, beside, glow::DYNAMIC_DRAW);
        (k.beside, k.beside_corners) = (Arc::as_ptr(beside), (beside.len() / 24) as i32);
    }

    let v3 = |p, name: &str, v: Vec3| gl.uniform_3_f32(gl.get_uniform_location(p, name).as_ref(), v.x, v.y, v.z);
    let begin = |p| {
        gl.use_program(Some(p));
        for (name, v) in [("eye", look.eye), ("fwd", look.fwd), ("right", look.right), ("up", look.up), ("day", look.day)] {
            v3(p, name, v);
        }
        gl.uniform_2_f32(gl.get_uniform_location(p, "half_px").as_ref(), w as f32 * 0.5, h as f32 * 0.5);
        let fwd = if look.flat { look.fwd.normalize() } else { look.fwd };
        let view = glam::Mat3::from_cols(look.right, look.up, fwd).inverse();
        gl.uniform_matrix_3_f32_slice(gl.get_uniform_location(p, "view").as_ref(), false, &view.to_cols_array());
        gl.uniform_1_f32(gl.get_uniform_location(p, "ortho").as_ref(), if look.flat { 1.0 } else { 0.0 });
        gl.uniform_4_f32_slice(gl.get_uniform_location(p, "cut").as_ref(), &look.cut);
    };
    gl.bind_framebuffer(glow::FRAMEBUFFER, Some(k.frames[0]));
    gl.viewport(0, 0, w, h);
    gl.disable(glow::SCISSOR_TEST);
    gl.disable(glow::CULL_FACE);
    gl.disable(glow::BLEND);
    gl.disable(glow::DEPTH_TEST);
    gl.depth_mask(true);
    gl.color_mask(true, true, true, true);
    gl.clear_depth_f32(1.0);
    gl.clear(glow::DEPTH_BUFFER_BIT);

    begin(k.back);
    v3(k.back, "ground", if mesh.grass { Vec3::new(0.72, 0.78, 0.62) } else { Vec3::new(0.82, 0.8, 0.76) });
    gl.uniform_1_f32(gl.get_uniform_location(k.back, "low").as_ref(), mesh.low);
    gl.bind_vertex_array(Some(k.empty));
    gl.draw_arrays(glow::TRIANGLES, 0, 3);

    gl.enable(glow::DEPTH_TEST);
    gl.depth_func(glow::LEQUAL);
    if let Some(bm) = baked {
        // Upload up to 5 LightMix RGBM channels
        let lm_count = bm.channels.len().min(5);
        for (i, (_, ch_bytes)) in bm.channels.iter().take(5).enumerate() {
            if k.lightmap_ptrs[i] != Arc::as_ptr(ch_bytes) {
                gl.active_texture(glow::TEXTURE0 + i as u32);
                gl.bind_texture(glow::TEXTURE_2D, Some(k.lightmap_texs[i]));
                gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, bm.size as i32, bm.size as i32, 0, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(ch_bytes)));
                k.lightmap_ptrs[i] = Arc::as_ptr(ch_bytes);
            }
        }
        if k.probe_ptr != Arc::as_ptr(&bm.probe_atlas) {
            gl.active_texture(glow::TEXTURE5);
            gl.bind_texture(glow::TEXTURE_2D, Some(k.probe_tex));
            gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGB8 as i32, bm.probe_size[0] as i32, bm.probe_size[1] as i32, 0, glow::RGB, glow::UNSIGNED_BYTE, glow::PixelUnpackData::Slice(Some(&bm.probe_atlas)));
            k.probe_ptr = Arc::as_ptr(&bm.probe_atlas);
        }

        // Render 2048x2048 directional sun shadow map if sun is above horizon
        let has_shadow = bm.sun_strength.max_element() > 0.0 && bm.sun_dir.z > 0.02;
        let sun_mvp = if has_shadow {
            let sd = bm.sun_dir.normalize();
            let up_ref = if sd.z.abs() > 0.98 { Vec3::Y } else { Vec3::Z };
            let view_m = glam::Mat4::look_at_rh(look.eye + sd * 30.0, look.eye, up_ref);
            let proj_m = glam::Mat4::orthographic_rh_gl(-22.0, 22.0, -22.0, 22.0, 1.0, 80.0);
            let mvp = proj_m * view_m;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(k.shadow_fbo));
            gl.viewport(0, 0, SHADOW_SIZE, SHADOW_SIZE);
            gl.clear(glow::DEPTH_BUFFER_BIT);
            gl.color_mask(false, false, false, false);
            gl.use_program(Some(k.shadow_prog));
            gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(k.shadow_prog, "sun_mvp").as_ref(), false, &mvp.to_cols_array());
            gl.bind_vertex_array(Some(k.face_array));
            gl.draw_arrays(glow::TRIANGLES, 0, mesh.solid);
            gl.color_mask(true, true, true, true);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(k.frames[0]));
            gl.viewport(0, 0, w, h);
            mvp
        } else {
            glam::Mat4::IDENTITY
        };

        begin(k.baked_faces);
        v3(k.baked_faces, "gain", bm.gain);
        v3(k.baked_faces, "sun_dir", bm.sun_dir.normalize_or(Vec3::Z));
        v3(k.baked_faces, "sun_strength", bm.sun_strength);
        gl.uniform_1_f32(gl.get_uniform_location(k.baked_faces, "contrast").as_ref(), bm.contrast);
        gl.uniform_1_f32(gl.get_uniform_location(k.baked_faces, "has_shadow").as_ref(), if has_shadow { 1.0 } else { 0.0 });
        gl.uniform_1_f32(gl.get_uniform_location(k.baked_faces, "use_acescg").as_ref(), if bm.post.acescg { 1.0 } else { 0.0 });
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "study_mode").as_ref(), bm.study_mode as i32);
        gl.uniform_matrix_4_f32_slice(gl.get_uniform_location(k.baked_faces, "sun_mvp").as_ref(), false, &sun_mvp.to_cols_array());

        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "lm_count").as_ref(), lm_count as i32);
        let lm_mix_flat: Vec<f32> = bm.channel_mix.iter().flat_map(|v| [v.x, v.y, v.z]).collect();
        gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "lm_mix").as_ref(), &lm_mix_flat);
        for (i, name) in ["lm0", "lm1", "lm2", "lm3", "lm4"].iter().enumerate() {
            gl.active_texture(glow::TEXTURE0 + i as u32);
            gl.bind_texture(glow::TEXTURE_2D, Some(k.lightmap_texs[i]));
            gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, name).as_ref(), i as i32);
        }
        gl.active_texture(glow::TEXTURE5);
        gl.bind_texture(glow::TEXTURE_2D, Some(k.probe_tex));
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "probe").as_ref(), 5);
        gl.active_texture(glow::TEXTURE6);
        gl.bind_texture(glow::TEXTURE_2D, Some(k.shadow_tex));
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "shadow_map").as_ref(), 6);

        let n_probes = bm.probes.len().min(8);
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "n_probes").as_ref(), n_probes as i32);
        if n_probes > 0 {
            let mut lo_flat = Vec::with_capacity(n_probes * 3);
            let mut hi_flat = Vec::with_capacity(n_probes * 3);
            let mut c_flat = Vec::with_capacity(n_probes * 3);
            for p in bm.probes.iter().take(8) {
                lo_flat.extend_from_slice(&p.lo);
                hi_flat.extend_from_slice(&p.hi);
                c_flat.extend_from_slice(&p.center);
            }
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "probe_lo").as_ref(), &lo_flat);
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "probe_hi").as_ref(), &hi_flat);
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "probe_center").as_ref(), &c_flat);
        }

        let n_lamps = look.lamps.len().min(16);
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "n_lamps").as_ref(), n_lamps as i32);
        if n_lamps > 0 {
            let lp: Vec<f32> = look.lamps.iter().take(16).flat_map(|l| l[0]).collect();
            let lc: Vec<f32> = look.lamps.iter().take(16).flat_map(|l| l[1]).collect();
            let ld: Vec<f32> = look.lamps.iter().take(16).flat_map(|l| l[2]).collect();
            gl.uniform_4_f32_slice(gl.get_uniform_location(k.baked_faces, "lamp_pos").as_ref(), &lp);
            gl.uniform_4_f32_slice(gl.get_uniform_location(k.baked_faces, "lamp_col").as_ref(), &lc);
            gl.uniform_4_f32_slice(gl.get_uniform_location(k.baked_faces, "lamp_dir").as_ref(), &ld);
        }

        let n_rects = bm.rect_lights.len().min(4);
        gl.uniform_1_i32(gl.get_uniform_location(k.baked_faces, "n_rects").as_ref(), n_rects as i32);
        if n_rects > 0 {
            let rp0: Vec<f32> = bm.rect_lights.iter().take(4).flat_map(|r| [r.p0.x, r.p0.y, r.p0.z]).collect();
            let ru: Vec<f32> = bm.rect_lights.iter().take(4).flat_map(|r| [r.u.x, r.u.y, r.u.z]).collect();
            let rv: Vec<f32> = bm.rect_lights.iter().take(4).flat_map(|r| [r.v.x, r.v.y, r.v.z]).collect();
            let rc: Vec<f32> = bm.rect_lights.iter().take(4).flat_map(|r| [r.color.x, r.color.y, r.color.z]).collect();
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "rect_p0").as_ref(), &rp0);
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "rect_u").as_ref(), &ru);
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "rect_v").as_ref(), &rv);
            gl.uniform_3_f32_slice(gl.get_uniform_location(k.baked_faces, "rect_col").as_ref(), &rc);
        }

        gl.bind_vertex_array(Some(k.face_array));
        gl.draw_arrays(glow::TRIANGLES, 0, mesh.solid);
        if k.beside_corners > 0 {
            begin(k.faces);
            gl.uniform_1_i32(gl.get_uniform_location(k.faces, "lamps").as_ref(), 0);
            gl.bind_vertex_array(Some(k.beside_array));
            gl.draw_arrays(glow::TRIANGLES, 0, k.beside_corners);
        }
        if mesh.all > mesh.solid {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            gl.use_program(Some(k.baked_faces));
            gl.bind_vertex_array(Some(k.face_array));
            gl.draw_arrays(glow::TRIANGLES, mesh.solid, mesh.all - mesh.solid);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
        }
    } else {
        begin(k.faces);
        gl.uniform_1_i32(gl.get_uniform_location(k.faces, "lamps").as_ref(), look.lamps.len().min(LAMPS) as i32);
        for (j, name) in ["lamp_at", "lamp_gives", "lamp_way"].iter().enumerate() {
            let all: Vec<f32> = look.lamps.iter().take(LAMPS).flat_map(|l| l[j]).collect();
            if !all.is_empty() {
                gl.uniform_4_f32_slice(gl.get_uniform_location(k.faces, name).as_ref(), &all);
            }
        }
        let mut lit: Vec<f32> = look.lit.iter().take(LIT).flatten().copied().collect();
        lit.resize(LIT * 4, 0.0);
        gl.uniform_4_f32_slice(gl.get_uniform_location(k.faces, "lit").as_ref(), &lit);
        gl.bind_vertex_array(Some(k.face_array));
        gl.draw_arrays(glow::TRIANGLES, 0, mesh.solid);
        if k.beside_corners > 0 {
            gl.bind_vertex_array(Some(k.beside_array));
            gl.draw_arrays(glow::TRIANGLES, 0, k.beside_corners);
        }
        begin(k.lines);
        gl.uniform_1_f32(gl.get_uniform_location(k.lines, "thick").as_ref(), thick);
        gl.bind_vertex_array(Some(k.line_array));
        gl.draw_elements(glow::TRIANGLES, mesh.quads * 6, glow::UNSIGNED_INT, 0);
        if mesh.all > mesh.solid {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.depth_mask(false);
            gl.use_program(Some(k.faces));
            gl.bind_vertex_array(Some(k.face_array));
            gl.draw_arrays(glow::TRIANGLES, mesh.solid, mesh.all - mesh.solid);
            gl.depth_mask(true);
            gl.disable(glow::BLEND);
        }
    }

    // smooth, and into the window
    gl.disable(glow::DEPTH_TEST);
    gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(k.frames[0]));
    gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(k.frames[1]));
    gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
    gl.bind_framebuffer(glow::FRAMEBUFFER, into);
    gl.viewport(x, y, w, h);
    gl.enable(glow::SCISSOR_TEST);
    gl.scissor(x, y, w, h);
    gl.use_program(Some(k.copy));
    gl.active_texture(glow::TEXTURE0);
    gl.bind_texture(glow::TEXTURE_2D, Some(k.drawn));
    gl.uniform_1_i32(gl.get_uniform_location(k.copy, "drawn").as_ref(), 0);
    gl.uniform_2_f32(gl.get_uniform_location(k.copy, "texel").as_ref(), 1.0 / w as f32, 1.0 / h as f32);
    if let Some(bm) = baked {
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "bloom").as_ref(), bm.post.bloom);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "glare").as_ref(), bm.post.glare);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "vignette").as_ref(), bm.post.vignette);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "sharpen").as_ref(), bm.post.sharpen);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "grain").as_ref(), bm.post.grain);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "fsr_upscale").as_ref(), if bm.post.fsr_upscale { 1.0 } else { 0.0 });
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "ab_split").as_ref(), bm.ab_split);
        gl.uniform_1_f32(gl.get_uniform_location(k.copy, "time").as_ref(), bm.time);
    } else {
        for name in ["bloom", "glare", "vignette", "sharpen", "grain", "fsr_upscale", "ab_split", "time"] {
            gl.uniform_1_f32(gl.get_uniform_location(k.copy, name).as_ref(), 0.0);
        }
    }
    gl.bind_vertex_array(Some(k.empty));
    gl.draw_arrays(glow::TRIANGLES, 0, 3);
    gl.bind_vertex_array(None);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn edges_are_lines_once_and_curves_have_none() {
        let from = model::read(&model::open(Path::new("scene/room.sketchcraft")).unwrap(), DVec3::ZERO);
        let s = crate::build::scene(&from);
        let m = &s.sketch;
        let sides: usize = from.surfaces.iter().map(|s| s.outer.len() + s.holes.iter().map(Vec::len).sum::<usize>()).sum();
        assert!(m.quads as usize > sides / 2 - 1 && (m.quads as usize) < sides * 3 / 4, "{} lines for {sides} sides", m.quads);
        assert!(m.lines.len() == m.quads as usize * 128 && m.faces.len() == m.all as usize * 24);
        // there are windows, and a lamp's shade is known for what it is
        assert!(m.solid < m.all && m.faces.chunks_exact(24).any(|v| v[20] != NO_PART));
        assert!(m.lines.chunks_exact(32).any(|v| v[31] == 1) && m.lines.chunks_exact(32).any(|v| v[31] == 0));
    }
}
