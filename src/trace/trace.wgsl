// The path tracer. It follows light backwards from the camera, as SketchCraft's does (pt/gpu.wgsl), which this grew from.

struct Params {
  eye: vec4f,      // w: negative for a 360 panorama
  fwd: vec4f,      // to the middle of the picture (not always of length 1)
  right: vec4f,    // as far as the right edge; w: 1 if the picture is flat (orthographic)
  up: vec4f,       // as far as the top; w: the sky's strength
  sun: vec4f,      // w: cosine of half the angle it covers
  sun_e: vec4f,    // w: the most light one path may bring (keeps bright specks out)
  air: vec4f,      // x: how far one sees through the haze (metres); y: light a metre of smoke catches; z: the time (s); w: cloud in the sky
  size: vec4u,     // width, height, bounces, seed
  job: vec4u,      // first row, rows, first sample, samples
  lens: vec4f,     // radius, distance in focus, how overcast (0..1), triangles (bits)
  lamps: vec4u,    // how many, and where in `mats`; _; how many of them, the first, are seen themselves
  env: vec4f,      // width (0 for procedural sky), height, rotation in radians; w: 1 if open sky seen straight on is left black
  cut: vec4f,      // a section: what's past dot(xyz, p) > w is cut away (xyz 0 and w 1: nothing is)
  skies: vec4f,    // the picture of a sky: x: how strongly it lights; y: how bright it is looked straight at; _; _
  rest: vec4f,     // xyz: the light that comes to where a path is stopped, in place of following it further
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> nodes: array<vec4f>;   // 2 each: lo + first (bits), hi + count (bits)
@group(0) @binding(2) var<storage, read> tris: array<vec4f>;    // 3 each: corner + material (bits), two edges
@group(0) @binding(3) var<storage, read> corners: array<vec4f>; // 4 each: three normals, and three places in the picture
@group(0) @binding(4) var<storage, read> mats: array<vec4f>;    // MAT each, then one per picture: offset, w, h (bits)
@group(0) @binding(5) var<storage, read> texels: array<vec2u>;  // three 16-bit parts
@group(0) @binding(6) var<storage, read_write> sums: array<vec4f>; // 3 each: light + saw the sky, albedo, normal

@group(0) @binding(7) var<storage, read> environment: array<vec4f>; // radiance + cumulative probability
@group(0) @binding(8) var<storage, read> decals: array<vec4u>;       // how many, and where the placed things start; four rows each; their texels (sRGB + alpha)
// Placed things (props) share that buffer, since a shader may only count on eight. From `decals[0].y` on (0: there are none):
// a tree of boxes, 2 rows each as in `nodes`, whose leaves hold copies; then from `decals[0].z`, 4 rows for each copy: three
// that take a place in the world to where it is in the thing's own space, and where in `nodes` its tree starts, and a tint.

const PI = 3.14159265358979;
const TAU = 6.28318530717959;
const FAR = 1e30;
const MAT = 4u;
const NONE = 0xffffffffu;
const GLASS = 1u;
const LIGHT = 2u;

// ---- chance
var<private> rng: u32;
fn mix32(v: u32) -> u32 {
  let s = v * 747796405u + 2891336453u;
  let w = ((s >> ((s >> 28u) + 4u)) ^ s) * 277803737u;
  return (w >> 22u) ^ w;
}
fn rnd() -> f32 {
  rng = rng * 747796405u + 2891336453u;
  let w = ((rng >> ((rng >> 28u) + 4u)) ^ rng) * 277803737u;
  return f32(((w >> 22u) ^ w) >> 8u) / 16777216.0;
}

// ---- what a ray meets
// `copy`: which placed thing it's on (NONE: the model itself)
struct Hit { t: f32, tri: u32, u: f32, v: f32, copy: u32 }

fn slab(i: u32, o: vec3f, inv: vec3f, tmax: f32) -> f32 {
  let a = (nodes[2u * i].xyz - o) * inv;
  let b = (nodes[2u * i + 1u].xyz - o) * inv;
  let lo = min(a, b);
  let hi = max(a, b);
  let tn = max(lo.x, max(lo.y, lo.z));
  let tf = min(hi.x, min(hi.y, hi.z));
  return select(FAR * 4.0, tn, tf >= max(tn, 0.0) && tn < tmax);
}
fn away(v: f32) -> f32 { return select(v, select(1e-9, -1e-9, v < 0.0), abs(v) < 1e-9); }
fn mat_of(tri: u32) -> u32 { return bitcast<u32>(tris[3u * tri].w) * MAT; }
fn kind_of(tri: u32) -> u32 { return bitcast<u32>(mats[mat_of(tri) + 1u].y); }

fn prop_slab(at: u32, o: vec3f, inv: vec3f, tmax: f32) -> f32 {
  let a = (bitcast<vec3f>(decals[at].xyz) - o) * inv;
  let b = (bitcast<vec3f>(decals[at + 1u].xyz) - o) * inv;
  let lo = min(a, b);
  let hi = max(a, b);
  let tn = max(lo.x, max(lo.y, lo.z));
  let tf = min(hi.x, min(hi.y, hi.z));
  return select(FAR * 4.0, tn, tf >= max(tn, 0.0) && tn < tmax);
}

/// The nearest hit within `far`. With `shadow` it stops at the first thing that is not glass (t = -1), and otherwise gives
/// some pane of glass, or nothing.
/// The model's tree and then the placed things' are gone through by the same few lines, with the ray put into each thing's own
/// space (lengths along it stay the world's). Not a function for one tree, called for each: a shader's functions are copied to
/// where they're called, this one is called in many places, and Windows' software card then took over a minute to get it ready.
fn closest(o: vec3f, d: vec3f, far: f32, shadow: bool) -> Hit {
  // how far past the section the ray starts, and how fast it goes there
  let cut_o = dot(P.cut.xyz, o) - P.cut.w;
  let cut_d = dot(P.cut.xyz, d);
  let inv = 1.0 / vec3f(away(d.x), away(d.y), away(d.z));
  let props = decals[0].y;
  let copies = decals[0].z;
  var best = Hit(FAR, NONE, 0.0, 0.0, NONE);
  var tmax = far;
  // the tree it's in now, and the ray as that has it
  var copy = NONE;
  var ro = o;
  var rd = d;
  var rinv = inv;
  var stack: array<u32, 64>;
  var sp = 0u;
  var node = select(NONE, 0u, bitcast<u32>(P.lens.w) > 0u && slab(0u, o, inv, far) <= FAR);
  // the tree of placed things: boxes to look in yet, and the copies of the leaf it's at
  var above: array<u32, 32>;
  var up = select(0u, 1u, props > 0u);
  above[0] = 0u;
  var one = 0u;
  var end = 0u;
  loop {
    if (node == NONE) {
      if (one < end) {
        // into the next copy
        let r = copies + 4u * one;
        let r0 = bitcast<vec4f>(decals[r]);
        let r1 = bitcast<vec4f>(decals[r + 1u]);
        let r2 = bitcast<vec4f>(decals[r + 2u]);
        let root = decals[r + 3u].x;
        copy = one;
        one++;
        ro = vec3f(dot(r0.xyz, o) + r0.w, dot(r1.xyz, o) + r1.w, dot(r2.xyz, o) + r2.w);
        rd = vec3f(dot(r0.xyz, d), dot(r1.xyz, d), dot(r2.xyz, d));
        rinv = 1.0 / vec3f(away(rd.x), away(rd.y), away(rd.z));
        if (slab(root, ro, rinv, tmax) <= FAR) { node = root; }
        continue;
      }
      if (up == 0u) { break; }
      up--;
      let at = props + 2u * above[up];
      if (prop_slab(at, o, inv, tmax) > FAR) { continue; }
      let first = decals[at].w;
      let count = decals[at + 1u].w;
      if (count > 0u) {
        one = first;
        end = first + count;
        continue;
      }
      // the nearer one last, so that it's looked in first
      let dl = prop_slab(props + 2u * first, o, inv, tmax);
      let dr = prop_slab(props + 2u * first + 2u, o, inv, tmax);
      let near = select(1u, 0u, dl < dr);
      if (max(dl, dr) <= FAR && up < 32u) { above[up] = first + 1u - near; up++; }
      if (min(dl, dr) <= FAR && up < 32u) { above[up] = first + near; up++; }
      continue;
    }
    let first = bitcast<u32>(nodes[2u * node].w);
    let count = bitcast<u32>(nodes[2u * node + 1u].w);
    var next = NONE;
    if (count > 0u) {
      for (var i = first; i < first + count; i++) {
        let a = tris[3u * i].xyz;
        let e1 = tris[3u * i + 1u].xyz;
        let e2 = tris[3u * i + 2u].xyz;
        let p = cross(rd, e2);
        let det = dot(e1, p);
        if (abs(det) < 1e-12) { continue; }
        let k = 1.0 / det;
        let s = ro - a;
        let u = dot(s, p) * k;
        if (u < 0.0 || u > 1.0) { continue; }
        let q = cross(s, e1);
        let v = dot(rd, q) * k;
        if (v < 0.0 || u + v > 1.0) { continue; }
        let t = dot(e2, q) * k;
        if (t > 1e-4 && t < tmax && cut_o + cut_d * t <= 0.0) {
          best = Hit(t, i, u, v, copy);
          if (!shadow) { tmax = t; } else if (kind_of(i) != GLASS) { return Hit(-1.0, i, u, v, copy); }
        }
      }
    } else {
      let dl = slab(first, ro, rinv, tmax);
      let dr = slab(first + 1u, ro, rinv, tmax);
      let l = dl <= FAR;
      let r = dr <= FAR;
      if (l && r) {
        let near_left = dl < dr;
        next = select(first + 1u, first, near_left);
        if (sp < 64u) {
          stack[sp] = select(first, first + 1u, near_left);
          sp++;
        }
      } else if (l) { next = first; } else if (r) { next = first + 1u; }
    }
    // a box put aside may lie behind what was hit since
    while (next == NONE && sp > 0u) {
      sp--;
      if (slab(stack[sp], ro, rinv, tmax) <= FAR) { next = stack[sp]; }
    }
    node = next;
  }
  return best;
}

/// A direction square to a face of a placed thing (or along it, near enough: they're turned and scaled, hardly ever slanted),
/// from its own space to the world's. Not of length 1.
fn out_of(copy: u32, v: vec3f) -> vec3f {
  if (copy == NONE) { return v; }
  let r = decals[0].z + 4u * copy;
  return bitcast<vec3f>(decals[r].xyz) * v.x + bitcast<vec3f>(decals[r + 1u].xyz) * v.y + bitcast<vec3f>(decals[r + 2u].xyz) * v.z;
}
/// Which way the triangle that was hit faces.
fn square_to(h: Hit) -> vec3f { return normalize(out_of(h.copy, cross(tris[3u * h.tri + 1u].xyz, tris[3u * h.tri + 2u].xyz))); }

/// Solid glass: how much of the light its surface mirrors, met at this cosine; `eta`: how much slower light is where it comes from.
fn fresnel(c: f32, eta: f32) -> f32 {
  let k = 1.0 - eta * eta * (1.0 - c * c);
  if (k <= 0.0) { return 1.0; }
  let t = sqrt(k);
  let a = (eta * c - t) / (eta * c + t);
  let b = (c - eta * t) / (c + eta * t);
  return min(0.5 * (a * a + b * b), 1.0);
}
/// What so much solid glass swallows: ten centimetres of it are as dark as its colour.
fn dyed(color: vec3f, far: f32) -> vec3f { return pow(clamp(color, vec3f(0.002), vec3f(1.0)), vec3f(10.0 * far)); }

/// what a pane lets through, of the light that isn't mirrored
fn pane(color: vec3f) -> vec3f { return pow(max(color, vec3f(0.002)), vec3f(0.1)); }
/// how much of the light a pane (two surfaces) mirrors, met at this cosine
fn mirrored(c: f32) -> f32 {
  let x = clamp(1.0 - c, 0.0, 1.0);
  let f = 0.04 + 0.96 * x * x * x * x * x;
  return min(2.0 * f / (1.0 + f), 1.0);
}

/// light from direction `to`, starting `far` away, reaching `p`: glass lets it through, tinted
fn visible(p: vec3f, to: vec3f, far: f32) -> vec3f {
  let any = closest(p, to, far, true);
  if (any.tri == NONE) { return vec3f(1.0); }
  if (any.t < 0.0) { return vec3f(0.0); }
  var o = p;
  var left = far;
  var through = vec3f(1.0);
  var into = far; // what was left where it last went into solid glass, or where it set out
  for (var i = 0; i < 12; i++) {
    let h = closest(o, to, left, false);
    if (h.tri == NONE) { return through; }
    if (kind_of(h.tri) != GLASS) { return vec3f(0.0); }
    let n = square_to(h);
    let m = mat_of(h.tri);
    // solid glass bends light, but it's let straight on here, dimmed as it would be: where it gathers isn't found
    let solid = mats[m + 3u].x > 0.0;
    let out_at = left - h.t;
    if (solid) {
      through *= 1.0 - fresnel(abs(dot(n, to)), 1.0 / mats[m + 3u].x);
      if (dot(n, to) > 0.0) { through *= dyed(mats[m].xyz, into - out_at); }
      into = out_at;
    } else {
      through *= pane(mats[m].xyz) * (1.0 - mirrored(abs(dot(n, to))));
    }
    // through ripples, light is gathered into some places and spread from others: caustics, as strong as the water says
    let ripple = mats[m + 3u].z;
    let caustics = mats[m + 3u].w;
    if (ripple > 0.0 && caustics > 0.0) {
      through *= max(mix(1.0, gathered((o + to * h.t).xy, ripple, far - left + h.t), caustics), 0.0);
    }
    let on = select(1e-3, 2e-4, solid);
    o += to * (h.t + on);
    left -= h.t + on;
  }
  return through;
}

// ---- the surface there
struct Surf {
  n: vec3f, ns: vec3f, kind: u32, albedo: vec3f, rough: f32, metal: f32, glow: f32,
  through: f32, // the part of its scattered light that comes out on the other side: thin cloth, paper, leaves
  sheen: f32,   // the pale rim of cloth seen edge on
  ripple: f32,  // water: how choppy, 0 for none
}

fn texel(i: u32, uv: vec2f) -> vec3f {
  let head = mats[i];
  let w = bitcast<u32>(head.y);
  let h = bitcast<u32>(head.z);
  let x = min(u32((uv.x - floor(uv.x)) * f32(w)), w - 1u);
  let y = min(u32((1.0 - (uv.y - floor(uv.y))) * f32(h)), h - 1u);
  let c = texels[bitcast<u32>(head.x) + y * w + x];
  return vec3f(f32(c.x & 0xffffu), f32(c.x >> 16u), f32(c.y & 0xffffu)) / 65535.0;
}

// Pictures laid on surfaces: as far as each covers, it's what the surface is coloured. Only the side it faces has it.
fn decal(s_in: Surf, p: vec3f) -> Surf {
  var s = s_in;
  let n = decals[0].x;
  for (var i = 0u; i < n; i++) {
    let r0 = decals[1u + 4u * i];
    let r1 = decals[2u + 4u * i];
    let r2 = decals[3u + 4u * i];
    let facing = bitcast<vec3f>(decals[4u + 4u * i].xyz);
    let off = p - bitcast<vec3f>(r0.xyz);
    if (abs(dot(off, facing)) > 0.03 || dot(s.n, facing) < 0.5) { continue; }
    let a = dot(off, bitcast<vec3f>(r1.xyz)) + 0.5;
    let b = dot(off, bitcast<vec3f>(r2.xyz)) + 0.5;
    if (a < 0.0 || a >= 1.0 || b < 0.0 || b >= 1.0) { continue; }
    let x = min(u32(a * f32(r0.w)), r0.w - 1u);
    let y = min(u32((1.0 - b) * f32(r1.w)), r1.w - 1u);
    let at = r2.w + y * r0.w + x;
    let c = unpack4x8unorm(decals[at / 4u][at % 4u]);
    s.albedo = mix(s.albedo, pow(c.rgb, vec3f(2.2)), c.a);
    s.metal = mix(s.metal, 0.0, c.a);
    s.rough = mix(s.rough, 0.5, c.a);
    s.ns = normalize(mix(s.ns, s.n, c.a));
  }
  return s;
}

// Ripples finer than those seen in reflections, which make the net of bright lines on the floor of a pool; they drift as
// the water does.
fn fine_slope(xy: vec2f, choppy: f32, time: f32) -> vec2f {
  var grad = vec2f(0.0);
  var amp = 1.0;
  var freq = 6.0;
  var heading = 0.4;
  for (var i = 0; i < 7; i++) {
    // (each a golden angle round from the last, and a little finer, so that no two line up)
    let dir = vec2f(cos(heading), sin(heading));
    let ph = dot(xy, dir) * freq + time * (1.1 + f32(i) * 0.37) + f32(i) * 1.7;
    grad += dir * cos(ph) * amp;
    amp *= 0.86;
    freq *= 1.23;
    heading += 2.39996;
  }
  return grad * choppy * 0.10;
}

fn bent(xy: vec2f, choppy: f32) -> vec2f {
  return ripple_slope(xy, choppy, P.air.z) + fine_slope(xy, choppy, P.air.z);
}

// How much of the light through rippled water reaches a place this far under where it went through, beside still water:
// where the ripples bend it together it's brighter, where they spread it, darker. (Each tilt of the surface bends the
// light about a quarter as much, so a patch of it lands spread by one plus depth over four times how the tilts part.)
fn gathered(at: vec2f, choppy: f32, depth: f32) -> f32 {
  let e = 0.005;
  let parting = (bent(at + vec2f(e, 0.0), choppy).x - bent(at - vec2f(e, 0.0), choppy).x
    + bent(at + vec2f(0.0, e), choppy).y - bent(at - vec2f(0.0, e), choppy).y) / (2.0 * e);
  let bend = 0.25 * min(depth, 4.0);
  let spread = 1.0 + bend * parting;
  // Seen from one place on the surface only, the light seems to grow where ripples cross; so it's divided by how much,
  // on average, for ripples that bend it as much (worked out beforehand, as a quarter of a spread of 0 to 3).
  let k = clamp(bend * choppy * 1.424 * 4.0, 0.0, 11.999);
  let i = u32(k);
  let more = mix(GROWS[i], GROWS[i + 1u], k - f32(i));
  return min(1.0 / max(abs(spread), 0.1), 8.0) / more;
}

const GROWS = array<f32, 13>(1.0, 1.079, 1.512, 1.832, 1.813, 1.719, 1.597, 1.479, 1.378, 1.283, 1.205, 1.135, 1.064);

fn surface(h: Hit, d: vec3f) -> Surf {
  let e1 = out_of(h.copy, tris[3u * h.tri + 1u].xyz);
  let e2 = out_of(h.copy, tris[3u * h.tri + 2u].xyz);
  let m = mat_of(h.tri);
  var s: Surf;
  s.n = square_to(h);
  s.kind = bitcast<u32>(mats[m + 1u].y);
  let c0 = corners[4u * h.tri];
  let c1 = corners[4u * h.tri + 1u];
  let c2 = corners[4u * h.tri + 2u];
  let c3 = corners[4u * h.tri + 3u];
  s.ns = normalize(out_of(h.copy, c0.xyz * (1.0 - h.u - h.v) + c1.xyz * h.u + c2.xyz * h.v));
  // shade the side we see
  if (dot(s.n, d) > 0.0) { s.n = -s.n; }
  if (dot(s.ns, s.n) < 0.0) { s.ns = -s.ns; }
  s.albedo = mats[m].xyz;
  if (h.copy != NONE) { s.albedo *= unpack4x8unorm(decals[decals[0].z + 4u * h.copy + 3u].y).xyz; }
  s.rough = mats[m].w;
  s.metal = mats[m + 1u].x;
  s.glow = mats[m + 3u].y;
  s.through = mats[m + 2u].w;
  s.sheen = mats[m + 3u].x;
  s.ripple = mats[m + 3u].z;
  let tex = bitcast<u32>(mats[m + 1u].z);
  let maps = bitcast<vec3u>(mats[m + 2u].xyz);
  if (tex == NONE) { return s; }
  let uv0 = vec2f(c0.w, c1.w);
  let d1 = vec2f(c2.w, c3.x) - uv0;
  let d2 = c3.yz - uv0;
  let uv = uv0 + d1 * h.u + d2 * h.v;
  s.albedo *= texel(tex, uv);
  if (maps.x != NONE) { s.rough *= texel(maps.x, uv).y; }
  if (maps.y != NONE) { s.metal *= texel(maps.y, uv).z; }
  let det = d1.x * d2.y - d2.x * d1.y;
  if (maps.z != NONE && abs(det) > 1e-12) {
    // along the picture, and up it
    let along = (e1 * d2.y - e2 * d1.y) / det;
    let upward = (e2 * d1.x - e1 * d2.x) / det;
    let t = normalize(along - s.ns * dot(along, s.ns));
    var b = cross(s.ns, t);
    if (dot(b, upward) < 0.0) { b = -b; }
    let c = texel(maps.z, uv) * 2.0 - 1.0;
    let k = mats[m + 1u].w;
    s.ns = normalize(t * (c.x * k) + b * (c.y * k) + s.ns * max(c.z, 0.05));
  }
  return s;
}

// ---- how it answers light
struct Frame { t: vec3f, b: vec3f }
fn basis(n: vec3f) -> Frame {
  let s = select(-1.0, 1.0, n.z >= 0.0);
  let a = -1.0 / (s + n.z);
  let b = n.x * n.y * a;
  return Frame(vec3f(1.0 + s * n.x * n.x * a, s * b, -s * n.x), vec3f(b, s + n.y * n.y * a, -n.y));
}
fn schlick(f0: vec3f, c: f32) -> vec3f {
  let x = clamp(1.0 - c, 0.0, 1.0);
  let x2 = x * x;
  return f0 + (1.0 - f0) * (x2 * x2 * x);
}
fn smith(nv: f32, a: f32) -> f32 {
  let a2 = a * a;
  return 2.0 * nv / max(nv + sqrt(a2 + (1.0 - a2) * nv * nv), 1e-12);
}
/// xyz: the response to light from `wi` seen from `wo`; w: the chance the bounce picks `wi`
fn bsdf(s: Surf, wo: vec3f, wi: vec3f, p_spec: f32) -> vec4f {
  let ci = dot(s.ns, wi);
  let diffuse = s.albedo * (1.0 - s.metal) / PI;
  if (ci <= 0.0) {
    return vec4f(0.96 * diffuse * s.through, (1.0 - p_spec) * s.through * -ci / PI);
  }
  let a = max(s.rough * s.rough, 0.002);
  let nwo = max(dot(s.ns, wo), 1e-4);
  let h = normalize(wi + wo);
  let nh = max(dot(s.ns, h), 0.0);
  let hw = max(dot(h, wo), 1e-6);
  let fr = schlick(mix(vec3f(0.04), s.albedo, s.metal), hw);
  let a2 = a * a;
  let k = nh * nh * (a2 - 1.0) + 1.0;
  let dist = a2 / max(PI * k * k, 1e-12);
  let spec = fr * (dist * smith(nwo, a) * smith(ci, a) / max(4.0 * nwo * ci, 1e-6));
  let x = 1.0 - hw;
  let rim = (0.3 + 0.7 * s.albedo) * (s.sheen * x * x * x * x * x / PI);
  return vec4f((1.0 - fr) * diffuse * (1.0 - s.through) + spec + rim, p_spec * dist * nh / (4.0 * hw) + (1.0 - p_spec) * (1.0 - s.through) * ci / PI);
}

// ---- clouds: a drifting field over the sky dome
fn hash2(p: vec2f) -> f32 {
  let h = fract(p * vec2f(0.1031, 0.1030));
  let q = h + dot(h, h.yx + 33.33);
  return fract((q.x + q.y) * q.x * 2.0);
}
fn vnoise(p: vec2f) -> f32 {
  let i = floor(p);
  let f = fract(p);
  let u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash2(i), hash2(i + vec2f(1.0, 0.0)), u.x), mix(hash2(i + vec2f(0.0, 1.0)), hash2(i + vec2f(1.0, 1.0)), u.x), u.y);
}
fn fbm(p0: vec2f) -> f32 {
  var v = 0.0;
  var a = 0.5;
  var p = p0;
  for (var i = 0; i < 5; i++) {
    v += a * vnoise(p);
    p = p * 2.02 + vec2f(1.7, 9.2);
    a *= 0.5;
  }
  return v;
}
/// How much cloud lies along `d`: where the ray meets a layer overhead, drifting with the time. 0 below the horizon.
fn cloudiness(d: vec3f, amount: f32) -> f32 {
  if (amount <= 0.0 || d.z <= 0.03) { return 0.0; }
  let at = d.xy / d.z * 1.1 + vec2f(P.air.z * 0.02, P.air.z * 0.012); // the cloud layer, drifting
  let n = fbm(at);
  // more cloud lowers the bar for what counts as covered
  let cover = mix(0.72, 0.18, clamp(amount, 0.0, 1.0));
  let c = smoothstep(cover, cover + 0.22, n);
  return c * smoothstep(0.03, 0.22, d.z); // thinner toward the horizon
}

// ---- the model's latitude-longitude sky, with SketchCraft's counter-clockwise rotation
fn sky_cell(d: vec3f) -> u32 {
  let size = vec2u(P.env.xy);
  let longitude = select(atan2(d.y, d.x), 0.0, d.x == 0.0 && d.y == 0.0);
  let uv = vec2f(fract(0.5 - (longitude - P.env.z) / TAU), acos(clamp(d.z, -1.0, 1.0)) / PI);
  let cell = min(vec2u(uv * P.env.xy), size - 1u);
  return cell.y * size.x + cell.x;
}

fn sky_pdf(i: u32) -> f32 {
  var mass = environment[i].w;
  if (i > 0u) { mass -= environment[i - 1u].w; }
  let row = f32(i / u32(P.env.x));
  let area = TAU / P.env.x * 2.0 * sin(PI * (row + 0.5) / P.env.y) * sin(0.5 * PI / P.env.y);
  return mass / area;
}

// Pick a bright pixel, then a direction uniform in solid angle within that pixel.
fn sky_sample() -> vec4f {
  let pick = rnd();
  var lo = 0u;
  var hi = u32(P.env.x * P.env.y) - 1u;
  while (lo < hi) {
    let mid = (lo + hi) / 2u;
    if (environment[mid].w <= pick) { lo = mid + 1u; } else { hi = mid; }
  }
  let row = f32(lo / u32(P.env.x));
  let lon = P.env.z + TAU * (0.5 - (f32(lo % u32(P.env.x)) + rnd()) / P.env.x);
  let z = mix(cos(PI * row / P.env.y), cos(PI * (row + 1.0) / P.env.y), rnd());
  let r = sqrt(max(0.0, 1.0 - z * z));
  return vec4f(r * cos(lon), r * sin(lon), z, f32(lo));
}

// As it's looked straight at: evenly from one of its pixels to the next, since a screen has many more to each.
fn sky_seen(d: vec3f) -> vec3f {
  let size = vec2u(P.env.xy);
  let longitude = select(atan2(d.y, d.x), 0.0, d.x == 0.0 && d.y == 0.0);
  let at = vec2f(fract(0.5 - (longitude - P.env.z) / TAU) * P.env.x + P.env.x - 0.5, max(acos(clamp(d.z, -1.0, 1.0)) / PI * P.env.y - 0.5, 0.0));
  let part = fract(at);
  let x0 = u32(at.x) % size.x;
  let x1 = (x0 + 1u) % size.x;
  let y0 = min(u32(at.y), size.y - 1u);
  let y1 = min(y0 + 1u, size.y - 1u);
  let above = mix(environment[y0 * size.x + x0].xyz, environment[y0 * size.x + x1].xyz, part.x);
  let below = mix(environment[y1 * size.x + x0].xyz, environment[y1 * size.x + x1].xyz, part.x);
  return mix(above, below, part.y) * P.skies.y;
}

fn sky(d: vec3f) -> vec3f {
  if (P.env.x > 0.0) { return environment[sky_cell(d)].xyz * P.skies.x; }
  // pale at the horizon, where there is most air to look through, and deep blue overhead
  let z = max(d.z, 0.0);
  let base = mix(vec3f(0.10, 0.22, 0.56), vec3f(0.80, 0.88, 1.0), exp(-4.2 * z));
  let dark = bitcast<f32>(P.lamps.z);
  let night = mix(vec3f(0.09, 0.14, 0.40), vec3f(0.34, 0.42, 0.70), exp(-3.0 * z));
  let g = max(dot(d, P.sun.xyz), 0.0);
  let low = 1.0 - clamp(P.sun.z * 1.6, 0.0, 1.0);
  let grey = P.lens.z;
  // overcast hides the sun's glow behind the cloud
  let glow = (pow(g, 6.0) * 0.28 + pow(g, 90.0) * 1.1) * (1.0 - 0.9 * grey);
  // the last of the sun lies along the horizon, on the side where it went
  let dusk = clamp(-P.sun.z * 14.0, 0.0, 1.0);
  let ember = vec3f(1.0, 0.42, 0.16) * (dusk * (0.35 + 1.4 * pow(g, 3.0)) * exp(-9.0 * z)) * (1.0 - 0.9 * grey);
  var col = mix(base, night, max(dark, dusk * 0.75)) + ember + mix(vec3f(1.0, 0.95, 0.85), vec3f(1.0, 0.75, 0.45), low) * glow * (1.0 - 0.9 * dark);
  // a flat grey dome for overcast
  let flat = mix(vec3f(0.80, 0.82, 0.86), vec3f(0.62, 0.64, 0.70), exp(-2.2 * z)) * (1.0 - 0.75 * dark);
  col = mix(col, flat, grey);
  // clouds over it: brighter where the sun lights their edge, dimmer at night
  let cl = cloudiness(d, P.air.w);
  if (cl > 0.0) {
    let lit = mix(vec3f(0.62, 0.64, 0.70), vec3f(1.05, 1.02, 0.96), pow(g, 2.0) * (1.0 - grey));
    col = mix(col, lit * (1.0 - 0.85 * dark), cl);
  }
  return col * 0.75 * P.up.w;
}

// ---- lamps: 4 entries each in `mats`
//   a point, or a triangle's corner; its kind (0: a small ball, 1: a triangle, 2: a ball that shines one way,
//     3: a sheet, from a corner, that shines to one side; 4: a ball that is seen)
//   a triangle's edge, or which way;  the chance of this one or an earlier one
//   its other edge, or the cosine of half the beam (x);  the chance of this one
//   how bright;         a ball's radius, or a triangle's area
struct Lit { to: vec3f, far: f32, light: vec3f }

/// one of the lamps, chosen by how strong they are
fn which_lamp() -> u32 {
  let goal = rnd();
  var lo = 0u;
  var hi = P.lamps.x - 1u;
  while (lo < hi) {
    let mid = (lo + hi) / 2u;
    if (mats[P.lamps.y + 4u * mid + 1u].w <= goal) { lo = mid + 1u; } else { hi = mid; }
  }
  return P.lamps.y + 4u * lo;
}

/// its light, falling on `p`
fn lamp(at: u32, p: vec3f) -> Lit {
  let a = mats[at];
  let e1 = mats[at + 1u].xyz;
  let e2 = mats[at + 2u];
  let l = mats[at + 3u];
  if (a.w != 1.0 && a.w != 3.0) {
    // anywhere in the ball, so its shadows are soft
    let z = rnd() * 2.0 - 1.0;
    let turn = TAU * rnd();
    let flat_r = sqrt(max(1.0 - z * z, 0.0));
    let v = a.xyz + vec3f(flat_r * cos(turn), flat_r * sin(turn), z) * l.w - p;
    let d = max(length(v), 1e-4);
    var part = 1.0;
    if (a.w == 2.0) {
      // softer toward the edge of the beam
      let off = dot(e1, -v / d);
      part = smoothstep(e2.x, mix(e2.x, 1.0, 0.35), off);
    }
    if (a.w == 5.0) {
      // a real fitting's shape: how bright it is this far round from where it points, 32 steps from 0 to 180 degrees
      let at_step = acos(clamp(dot(e1, -v / d), -1.0, 1.0)) / PI * 31.0;
      let i = min(u32(at_step), 30u);
      let first = bitcast<u32>(e2.x);
      let lo = mats[first + i / 4u][i % 4u];
      let hi = mats[first + (i + 1u) / 4u][(i + 1u) % 4u];
      part = mix(lo, hi, at_step - f32(i));
    }
    return Lit(v / d, d - 1e-3, l.xyz * (part / (max(d * d, l.w * l.w) * e2.w)));
  }
  let sheet = a.w == 3.0;
  let r0 = rnd();
  let r = select(sqrt(r0), r0, sheet);
  let u = rnd();
  let v = select(a.xyz + e1 * (r * (1.0 - u)) + e2.xyz * (r * u), a.xyz + e1 * r + e2.xyz * u, sheet) - p;
  let d = max(length(v), 1e-4);
  let toward = dot(normalize(cross(e1, e2.xyz)), v / d);
  let facing = select(abs(toward), max(-toward, 0.0), sheet);
  return Lit(v / d, d - 2e-3, l.xyz * (l.w * facing / (max(d * d, 1e-5) * e2.w)));
}

// ---- a path
struct Path { light: vec3f, albedo: vec3f, normal: vec3f, missed: f32, far: f32, sunlit: f32 }

fn capped(l: vec3f) -> vec3f {
  let top = max(l.x, max(l.y, l.z));
  return l * select(1.0, P.sun_e.w / top, top > P.sun_e.w);
}

/// What the smoke between here and `far` sends this way: light from the sun and from a lamp, once scattered.
// The colour of the air far off along `d`: the sky's at the horizon. (Of a picture of a sky, a wide piece of it: the
// horizon's own trees and clouds would come down over the ground as stripes.)
fn far_air(d: vec3f) -> vec3f {
  if (P.env.x <= 0.0) { return sky(normalize(vec3f(d.xy, 0.01))); }
  let by = (rnd() - 0.5) * 0.7;
  let turned = vec2f(d.x * cos(by) - d.y * sin(by), d.x * sin(by) + d.y * cos(by));
  return sky(normalize(vec3f(turned, (0.01 + 0.05 * rnd()) * length(turned))));
}

// How much of the light that meets smoke goes on toward the eye, by how far it's turned: dust and haze send most of it on
// nearly as it was going (Henyey-Greenstein), so a shaft is bright looking toward its light and the air aside stays clear.
const FORWARD: f32 = 0.55;
fn scatter(cos_turn: f32) -> f32 {
  let g2 = FORWARD * FORWARD;
  return (1.0 - g2) / (4.0 * PI * pow(max(1.0 + g2 - 2.0 * FORWARD * cos_turn, 1e-4), 1.5));
}

fn smoke(o: vec3f, d: vec3f, far: f32) -> vec3f {
  var got = vec3f(0.0);
  if (max(P.sun_e.x, max(P.sun_e.y, P.sun_e.z)) > 0.0) {
    let t = rnd() * far;
    got += P.sun_e.xyz * (P.air.y * scatter(dot(P.sun.xyz, d)) * far * exp(-P.air.y * t) * visible(o + d * t, P.sun.xyz, FAR));
  }
  if (P.lamps.x > 0u) {
    // more often near the lamp, where it's brightest
    let at = which_lamp();
    var m = mats[at].xyz;
    if (mats[at].w == 1.0) { m += (mats[at + 1u].xyz + mats[at + 2u].xyz) / 3.0; }
    if (mats[at].w == 3.0) { m += (mats[at + 1u].xyz + mats[at + 2u].xyz) / 2.0; }
    let near = dot(m - o, d);
    let h = max(length(m - o - d * near), 0.02);
    let a = atan(-near / h);
    let b = atan((far - near) / h);
    let x = h * tan(mix(a, b, rnd()));
    let t = clamp(near + x, 0.0, far);
    let l = lamp(at, o + d * t);
    let one = l.light * (P.air.y * scatter(dot(l.to, d)) * exp(-P.air.y * t) * (b - a) * (h * h + x * x) / h);
    if (l.far > 0.0 && max(one.x, max(one.y, one.z)) > 1e-8) { got += one * visible(o + d * t, l.to, l.far); }
  }
  return got;
}

/// The first of the lamps that are seen themselves, nearer than `far`: how far, and how bright.
struct Bare { t: f32, light: vec3f, n: vec3f }
fn bare(o: vec3f, d: vec3f, far: f32) -> Bare {
  var best = Bare(far, vec3f(0.0), vec3f(0.0));
  for (var i = 0u; i < P.lamps.w; i++) {
    let at = P.lamps.y + 4u * i;
    let a = mats[at];
    let l = mats[at + 3u];
    if (a.w == 3.0) {
      let e1 = mats[at + 1u].xyz;
      let e2 = mats[at + 2u].xyz;
      let c = cross(e1, e2);
      let k = dot(d, c);
      if (k >= 0.0) { continue; } // from behind
      let t = dot(a.xyz - o, c) / k;
      let p = o + d * t - a.xyz;
      let u = dot(cross(p, e2), c) / dot(c, c);
      let v = dot(cross(e1, p), c) / dot(c, c);
      if (t > 1e-3 && t < best.t && u >= 0.0 && u <= 1.0 && v >= 0.0 && v <= 1.0) { best = Bare(t, l.xyz, normalize(c)); }
    } else {
      let m = a.xyz - o;
      let near = dot(m, d);
      let h = l.w * l.w - (dot(m, m) - near * near);
      if (h <= 0.0) { continue; }
      let t = near - sqrt(h);
      if (t > 1e-3 && t < best.t) { best = Bare(t, l.xyz / (PI * l.w * l.w), normalize(o + d * t - a.xyz)); }
    }
  }
  return best;
}

/// Smoke doesn't reach further than this.
const SMOKE: f32 = 30.0;

/// The slope of gentle water ripples at a world spot, from a few crossing waves that drift with the time (P.air.z). `choppy`
/// (0..1) how rough the water is. Returned as tangent-plane slopes, to tilt the surface normal by.
fn ripple_slope(xy: vec2f, choppy: f32, time: f32) -> vec2f {
  var grad = vec2f(0.0);
  var amp = 1.0;
  var freq = 0.9;
  var dir = normalize(vec2f(0.8, 0.5));
  for (var i = 0; i < 4; i++) {
    let ph = dot(xy, dir) * freq + time * (0.9 + f32(i) * 0.35);
    grad += dir * cos(ph) * amp * freq;
    amp *= 0.55;
    freq *= 1.9;
    // turn each wave to a new heading so they cross
    dir = vec2f(dir.x * 0.60 - dir.y * 0.80, dir.x * 0.80 + dir.y * 0.60);
  }
  return grad * choppy * 0.10;
}

/// A direction of the little mirrors a rough surface is made of, about `n`.
fn facet(n: vec3f, rough: f32) -> vec3f {
  let a = max(rough * rough, 0.002);
  let u = rnd();
  let turn = TAU * rnd();
  let th = atan(a * sqrt(u / max(1.0 - u, 1e-6)));
  let f = basis(n);
  return normalize(f.t * (sin(th) * cos(turn)) + f.b * (sin(th) * sin(turn)) + n * cos(th));
}

/// Glass rougher than this is frosted.
const FROST: f32 = 0.15;

fn trace(o0: vec3f, d0: vec3f) -> Path {
  var o = o0;
  var d = d0;
  var out = Path(vec3f(0.0), vec3f(0.0), vec3f(0.0), 0.0, 1e4, 0.0);
  var beta = vec3f(1.0);
  var luck = 1.0; // how many paths that were given up this one stands in for
  var bounce_pdf = 0.0;
  var sees_lights = true; // false: the sun and the lamps were asked for directly, so finding one by luck doesn't count
  var first = true; // nothing but glass so far: the denoiser is told what is behind a window, not the pane
  var bounce = 0u;
  var bends = 0.0;          // in solid glass: how much slower light is there (0: it isn't in any)
  var dye = vec3f(1.0);
  var steps = P.size.z + 8u; // (each surface of solid glass gives one more, up to a point)
  for (var step = 0u; step < steps && bounce < P.size.z; step++) {
    let hit = closest(o, d, FAR, false);
    var s: Surf;
    let own = bare(o, d, hit.t);
    var t = own.t;
    if (first && P.air.y > 0.0) {
      let far = min(t, SMOKE);
      out.light += luck * capped(beta * smoke(o, d, far));
      beta *= exp(-P.air.y * far);
    }
    if (own.t < hit.t) {
      if (first) { out.albedo = vec3f(1.0); out.normal = own.n; out.far = dot(o + d * t - o0, d0); }
      if (sees_lights) { out.light += luck * capped(beta * own.light); }
      break;
    }
    if (hit.tri != NONE) {
      s = surface(hit, d);
      if (decals[0].x > 0u) { s = decal(s, o + d * t); }
      // a section through something solid: the ray crossed the cut and then met the inside of a face, so it is in the
      // thing; what it sees is the cut face, filled in, where it crossed
      let cross_at = (P.cut.w - dot(P.cut.xyz, o)) / dot(P.cut.xyz, d);
      if (dot(P.cut.xyz, P.cut.xyz) > 0.5 && cross_at > 0.0 && cross_at < t && dot(square_to(hit), d) > 0.0) {
        s.n = select(P.cut.xyz, -P.cut.xyz, dot(P.cut.xyz, d) > 0.0);
        s.ns = s.n;
        s.kind = 0u;
        s.albedo = vec3f(0.22);
        s.rough = 0.9;
        s.metal = 0.0;
        s.glow = 0.0;
        s.through = 0.0;
        s.sheen = 0.0;
        s.ripple = 0.0;
        t = cross_at;
      }
      if (P.air.x > 0.0 && t > 30.0) {
        // the air between
        let haze = 1.0 - exp(-(t - 30.0) / P.air.x);
        out.light += luck * capped(beta * haze * far_air(d));
        beta *= 1.0 - haze;
      }
    } else {
      if (step == 0u) {
        out.missed = 1.0;
        // something else goes behind the model there, later
        if (P.env.w > 0.5) { break; }
      }
      var l = sky(d);
      // (still the way it set out: straight, or through a window)
      if (P.env.x > 0.0 && all(d == d0)) { l = sky_seen(d); }
      if (first) { out.albedo = min(l, vec3f(1.0)); }
      if (P.env.x > 0.0 && bounce_pdf > 0.0) {
        l *= bounce_pdf / (bounce_pdf + sky_pdf(sky_cell(d)));
      }
      if (sees_lights && dot(d, P.sun.xyz) > P.sun.w) { l += P.sun_e.xyz * 2000.0 * (1.0 - P.lens.z); }
      out.light += luck * capped(beta * l);
      break;
    }
    let p = o + d * t;
    if (bends > 0.0) { beta *= dyed(dye, t); }
    if (s.kind == GLASS) {
      let frosted = s.rough > FROST && s.ripple == 0.0;
      if (frosted) {
        if (step == 0u) { out.normal = s.n; out.albedo = vec3f(1.0); out.far = t; }
        first = false;
        // the sun or a lamp behind it, spread out: too small to be met by luck
        let lamp_too = P.lamps.x > 0u;
        let sun_too = P.env.x <= 0.0;
        if (sees_lights && bends == 0.0 && (lamp_too || sun_too)) {
          var l = Lit(P.sun.xyz, FAR, P.sun_e.xyz);
          if (lamp_too && (!sun_too || rnd() < 0.5)) { l = lamp(which_lamp(), p); }
          let c = -dot(s.n, l.to);
          if (c > 0.0 && l.far > 0.0) {
            let a2 = pow(s.rough, 4.0);
            let h = normalize(l.to + 2.0 * c * s.n - d);
            let nh = max(dot(s.n, h), 0.0);
            let k = nh * nh * (a2 - 1.0) + 1.0;
            let spread = a2 * nh / max(PI * k * k * 4.0 * max(-dot(h, d), 1e-3), 1e-12);
            let light = l.light * (spread * select(1.0, 2.0, lamp_too && sun_too));
            // (from this side of it: the glass itself takes its part)
            out.light += luck * capped(beta * light * visible(p + s.n * 1e-3, l.to, l.far));
          }
        }
        sees_lights = false;
      }
      if (s.sheen > 0.0) {
        // solid: into it, or out of it
        steps = min(steps + 1u, P.size.z + 32u);
        let leaving = bends > 0.0;
        let eta = select(1.0 / s.sheen, bends, leaving);
        var n = select(s.n, s.ns, dot(s.ns, d) < -1e-3);
        if (frosted) {
          let m = facet(n, s.rough);
          if (dot(m, d) < -1e-3) { n = m; }
        }
        let f = fresnel(-dot(n, d), eta);
        var on = reflect(d, n);
        var through = false;
        if (rnd() >= f) {
          on = normalize(refract(d, n, eta));
          through = true;
        } else if (!leaving) {
          bounce_pdf = 0.0;
        }
        // (a smooth curve is drawn on flat pieces: it mustn't end up on the wrong side of one)
        let past = dot(on, s.n);
        if (through && past >= 0.0) { on = normalize(on - s.n * (past + 1e-3)); }
        if (!through && past <= 0.0) { on = normalize(on - s.n * (past - 1e-3)); }
        if (step == 0u && !through) {
          first = false;
          out.normal = s.n;
          out.albedo = vec3f(1.0);
          out.far = t;
        }
        if (through) {
          bends = select(s.sheen, 0.0, leaving);
          dye = s.albedo;
        }
        d = on;
        o = p + d * 2e-4;
        continue;
      }
      // water: tilt the surface by its ripples (which drift with the time), so the reflections dance
      if (s.ripple > 0.0) {
        let slope = ripple_slope(p.xy, s.ripple, P.air.z);
        let fr = basis(s.n);
        s.n = normalize(s.n + fr.t * slope.x + fr.b * slope.y);
        if (dot(s.n, d) > 0.0) { s.n = -s.n; }
      }
      let f = mirrored(abs(dot(s.n, d)));
      if (rnd() < f) {
        d = reflect(d, s.n);
        bounce_pdf = 0.0;
        first = false;
        if (step == 0u) { out.normal = s.n; out.albedo = vec3f(1.0); out.far = t; }
      } else {
        beta *= pane(s.albedo);
        if (frosted) {
          // it's spread as a rough mirror would, but on the other side
          let r = reflect(d, facet(s.n, s.rough));
          if (dot(r, s.n) > 0.0) { d = r - 2.0 * dot(r, s.n) * s.n; }
        }
      }
      if (step == 0u && max(s.albedo.x, max(s.albedo.y, s.albedo.z)) < 0.1) {
        // dark glass is seen for itself more than for what's behind it
        out.normal = s.n;
        out.albedo = vec3f(0.5);
        out.far = t;
        first = false;
      }
      o = p + d * 1e-3;
      continue;
    }
    if (first) {
      out.albedo = s.albedo;
      out.normal = s.ns;
      out.far = dot(p - o0, d0);
      first = false;
    }
    if (s.kind == LIGHT) {
      if (sees_lights || P.lamps.x == 0u) { out.light += luck * capped(beta * s.albedo * s.glow); }
      break;
    }
    let wo = -d;
    let p_spec = 0.25 + 0.75 * s.metal;
    // a mirror finds its lights by looking; anything duller asks for them
    let mirror = s.rough < 0.12;
    var dull = s;
    if (mirror) { dull.rough = 1.0; dull.albedo *= 1.0 - s.metal; dull.metal = 0.0; }
    // Balance a sample of the map against the surface's own sample. A mirror can find
    // a small reflection much more easily than a random point in the sky can.
    if (P.env.x > 0.0) {
      let sample = sky_sample();
      let to = sample.xyz;
      let i = u32(sample.w);
      let pdf = sky_pdf(i);
      let side = select(-1.0, 1.0, dot(s.n, to) > 0.0);
      let ci = dot(s.ns, to) * side;
      if (pdf > 0.0 && ci > 0.0 && (side > 0.0 || s.through > 0.0)) {
        let response = bsdf(s, wo, to, p_spec);
        let light = environment[i].xyz * P.skies.x * response.xyz * (ci / (pdf + response.w));
        out.light += luck * capped(beta * light * visible(p + s.n * (1e-3 * side), to, FAR));
      }
    } else {
      // straight from the sun, somewhere on its disk
      let side = select(-1.0, 1.0, dot(s.n, P.sun.xyz) > 0.0);
      if (side > 0.0 || s.through > 0.0) {
        let f = basis(P.sun.xyz);
        let r = sqrt(rnd() * (1.0 - P.sun.w * P.sun.w));
        let turn = TAU * rnd();
        let to = normalize(P.sun.xyz + (f.t * cos(turn) + f.b * sin(turn)) * r);
        let ci = dot(s.ns, to) * side;
        if (ci > 0.0) {
          let light = P.sun_e.xyz * bsdf(dull, wo, to, p_spec).xyz * ci;
          let open = vec3f(visible(p + s.n * (1e-3 * side), to, FAR));
          if (bounce == 0u) { out.sunlit = max(open.x, max(open.y, open.z)); }
          out.light += luck * capped(beta * light * open);
        }
      }
    }
    if (P.lamps.x > 0u) {
      let l = lamp(which_lamp(), p);
      let side = select(-1.0, 1.0, dot(s.n, l.to) > 0.0);
      let ci = dot(s.ns, l.to) * side;
      if (ci > 0.0 && l.far > 0.0 && (side > 0.0 || s.through > 0.0)) {
        let light = l.light * bsdf(dull, wo, l.to, p_spec).xyz * ci;
        // (too faint to see isn't worth a look)
        if (max(light.x, max(light.y, light.z)) * max(beta.x, max(beta.y, beta.z)) > 1e-7) {
          out.light += luck * capped(beta * light * visible(p + s.n * (1e-3 * side), l.to, l.far));
        }
      }
    }
    // on to the next surface
    var wi: vec3f;
    let f = basis(s.ns);
    let u1 = rnd();
    let turn = TAU * rnd();
    var goes = 1.0;
    sees_lights = false;
    if (rnd() < p_spec) {
      sees_lights = mirror;
      let a = max(s.rough * s.rough, 0.002);
      let th = atan(a * sqrt(u1 / max(1.0 - u1, 1e-6)));
      wi = reflect(d, normalize(f.t * (sin(th) * cos(turn)) + f.b * (sin(th) * sin(turn)) + s.ns * cos(th)));
    } else {
      if (rnd() < s.through) { goes = -1.0; }
      wi = normalize(f.t * (sqrt(u1) * cos(turn)) + f.b * (sqrt(u1) * sin(turn)) + s.ns * (goes * sqrt(max(1.0 - u1, 0.0))));
    }
    let ci = dot(s.ns, wi) * goes;
    if (ci <= 0.0 || dot(s.n, wi) * goes <= 0.0) { break; }
    let r = bsdf(s, wo, wi, p_spec);
    if (r.w < 1e-8) { break; }
    bounce_pdf = r.w;
    beta *= r.xyz * (ci / r.w);
    // most paths with little left to bring stop here; the rest stand in for them (which counts after `capped`: a path isn't
    // too bright for standing in for others, and what's cut off it would make a room lit by lamps darker)
    // (the root of it: giving up more of them is quicker still, but leaves more grain in a room)
    if (bounce >= 1u) {
      let q = clamp(sqrt(max(beta.x, max(beta.y, beta.z)) * luck), 0.1, 0.95);
      if (rnd() > q) { break; }
      luck /= q;
    }
    o = p + s.n * (1e-3 * goes);
    d = wi;
    bounce++;
    if (bounce == P.size.z) { out.light += luck * capped(beta * P.rest.xyz); }
  }
  return out;
}

@compute @workgroup_size(8, 4)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let x = id.x;
  let y = P.job.x + id.y;
  if (x >= P.size.x || id.y >= P.job.y) { return; }
  let i = y * P.size.x + x;
  var light = vec4f(0.0);
  var albedo = vec3f(0.0);
  var normal = vec3f(0.0);
  var far = 0.0;
  var sunlit = 0.0;
  for (var s = P.job.z; s < P.job.z + P.job.w; s++) {
    rng = mix32(i + mix32(s + mix32(P.size.w)));
    // one ray per pixel: where it starts and which way it points. (A struct `var` here, assigned
    // in both arms, crashed the D3D12 driver on Windows; a plain origin + direction translates cleanly.)
    var rayOrigin = P.eye.xyz;
    var dir = vec3f(0.0, 0.0, 1.0);
    if (P.eye.w < 0.0) {
      // a 360 panorama: every pixel is a direction on the sphere, longitude across and latitude up it (equirectangular)
      let lon = ((f32(x) + rnd()) / f32(P.size.x) - 0.5) * TAU;
      let lat = (0.5 - (f32(y) + rnd()) / f32(P.size.y)) * PI;
      // measured from where the camera looks (its horizontal heading), turning up through world up (z)
      let fwd_h = normalize(vec2f(P.fwd.x, P.fwd.y));
      let left_h = vec2f(-fwd_h.y, fwd_h.x);
      let h = fwd_h * cos(lon) + left_h * sin(lon);
      dir = vec3f(h * cos(lat), sin(lat));
    } else {
      let px = (f32(x) + rnd()) / f32(P.size.x) * 2.0 - 1.0;
      let py = 1.0 - (f32(y) + rnd()) / f32(P.size.y) * 2.0;
      let across = P.right.xyz * px + P.up.xyz * py;
      if (P.right.w > 0.5) {
        // flat: every ray goes the same way, from its own place on the picture
        rayOrigin = P.eye.xyz + across;
        dir = normalize(P.fwd.xyz);
      } else {
        let ray = P.fwd.xyz + across;
        let r = P.lens.x * sqrt(rnd());
        let turn = TAU * rnd();
        let at = normalize(P.right.xyz) * (r * cos(turn)) + normalize(P.up.xyz) * (r * sin(turn));
        rayOrigin = P.eye.xyz + at;
        dir = normalize(ray * P.lens.y - at);
      }
    }
    let path = trace(rayOrigin, dir);
    // a number that is none would spread over the picture
    if (all(path.light < vec3f(1e20)) && all(path.light >= vec3f(0.0))) { light += vec4f(path.light, path.missed); }
    albedo += path.albedo;
    normal += path.normal;
    far += min(path.far, 1e4);
    sunlit += path.sunlit;
  }
  sums[3u * i] += light;
  sums[3u * i + 1u] += vec4f(albedo, sunlit);
  sums[3u * i + 2u] += vec4f(normal, far);
}
