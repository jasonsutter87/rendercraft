"""Read a .sketchcraft file into pieces: one mesh for each group, with the names it sits under. Plain Python, no Blender.

A .sketchcraft file is JSON: points, faces, groups (each may sit in another), materials, and components (a model of its
own, placed many times). Metres, Z up. Colours are sRGB."""
import json
from dataclasses import dataclass, field

MAX_DEPTH = 32
IDENTITY = (1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1)  # by columns


@dataclass
class Mesh:
    points: list = field(default_factory=list)
    faces: list = field(default_factory=list)  # (outer loop, [holes], material name or None, uv of each corner or None)
    soft: set = field(default_factory=set)  # edges inside a curved surface: (low point, high point)


@dataclass
class Piece:
    names: tuple  # outermost group first: ("Sofa", "Seat cushion")
    mesh: Mesh  # shared by every placement of a component
    matrix: tuple  # 16 numbers, by columns


@dataclass
class Model:
    pieces: list
    materials: dict
    views: list
    sky: dict | None  # the HDRI the model is lit by, as the file has it


def load(path):
    with open(path, encoding="utf-8") as f:
        return read(json.load(f))


def read(d):
    pieces, materials = [], {}
    _walk(d, (), IDENTITY, pieces, materials, {}, "", 0)
    return Model(pieces, materials, d.get("views") or [], d.get("hdri"))


def _walk(d, names, matrix, pieces, materials, made, where, depth):
    for name, m in (d.get("materials") or {}).items():
        materials.setdefault(name, m)
    groups = d.get("groups") or {}
    off = {t for t, on in (d.get("tags") or {}).items() if on is False}

    def above(gid):
        """the names a group sits under, itself last; None when it or one above it is hidden"""
        out, seen = [], set()
        while gid is not None and str(gid) in groups and gid not in seen:
            seen.add(gid)
            g = groups[str(gid)]
            if g.get("hidden") or g.get("tag") in off:
                return None
            out.append(g.get("name") or "")
            gid = g.get("parent")
        return tuple(reversed(out))

    if where not in made:
        made[where] = _meshes(d, materials)
    for gid, mesh in made[where].items():
        under = above(gid)
        if under is not None:
            pieces.append(Piece(names + under, mesh, matrix))
    if depth >= MAX_DEPTH:
        return
    for i in (d.get("instances") or {}).values():
        what = (d.get("definitions") or {}).get(str(i.get("def")))
        under = above(i.get("parent"))
        if what is None or under is None or i.get("hidden") or i.get("tag") in off:
            continue
        own = names + under + (i.get("name") or what.get("name") or "",)
        _walk(what["model"], own, _times(matrix, i["transform"]), pieces, materials, made, f"{where}/{i['def']}", depth + 1)


def _meshes(d, materials):
    """group (or None) -> Mesh"""
    points, out, place = d.get("vertices") or {}, {}, {}

    def at(gid, vid):
        key = (gid, vid)
        if key not in place:
            m = out[gid]
            place[key] = len(m.points)
            m.points.append(tuple(points[str(vid)]["p"]))
        return place[key]

    for f in (d.get("faces") or {}).values():
        if f.get("hidden") or len(f["outer"]) < 3:
            continue
        gid = f.get("group")
        mesh = out.setdefault(gid, Mesh())
        loops = [f["outer"], *[h for h in f.get("holes") or [] if len(h) >= 3]]
        if any(str(v) not in points for loop in loops for v in loop):
            continue
        uv = _uv(f, loops, points, materials)
        outer, *holes = [[at(gid, v) for v in loop] for loop in loops]
        mesh.faces.append((outer, holes, f.get("material"), uv))
    for e in (d.get("edges") or {}).values():
        a, b = place.get((e.get("group"), e["a"])), place.get((e.get("group"), e["b"]))
        if e.get("soft") and a is not None and b is not None:
            out[e.get("group")].soft.add((min(a, b), max(a, b)))
    return out


def _uv(f, loops, points, materials):
    """where the material's picture lands on each corner: the rule SketchCraft draws by (core/src/texmap.rs)"""
    t = (materials.get(f.get("material")) or {}).get("texture")
    if not t:
        return None
    own = f.get("uv")
    if own:
        rings = [own["outer"], *(own.get("holes") or [])]
        if [len(r) for r in rings] == [len(loop) for loop in loops]:
            return [tuple(p) for r in rings for p in r]
    pts = [points[str(v)]["p"] for loop in loops for v in loop]
    n = _normal(pts[: len(loops[0])])
    project, place = t.get("project"), f.get("tex")
    origin = (0, 0, 0)
    if project:
        u, v = _basis(_unit([-c for c in project]))
        origin = t.get("origin") or origin
    elif place and place.get("material") == f.get("material"):
        u, v, origin = place["u"], place["v"], place["origin"]
    else:
        u, v = _basis(n)
    w, h = max(t["width"], 1e-6), max(t["height"], 1e-6)
    return [(_dot(_sub(p, origin), u) / w, _dot(_sub(p, origin), v) / h) for p in pts]


# ---- the sums -----------------------------------------------------------------------------------------------------------
def _sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _unit(a):
    size = _dot(a, a) ** 0.5
    return (a[0] / size, a[1] / size, a[2] / size) if size > 1e-12 else (0.0, 0.0, 1.0)


def _normal(loop):
    n = [0.0, 0.0, 0.0]
    for a, b in zip(loop, loop[1:] + loop[:1]):
        n[0] += (a[1] - b[1]) * (a[2] + b[2])
        n[1] += (a[2] - b[2]) * (a[0] + b[0])
        n[2] += (a[0] - b[0]) * (a[1] + b[1])
    return _unit(n)


def _basis(n):
    u = _unit(_cross((0, 0, 1), n) if abs(n[2]) < 0.9 else _cross((1, 0, 0), n))
    return u, _cross(n, u)


def _times(a, b):
    return tuple(sum(a[k * 4 + r] * b[c * 4 + k] for k in range(4)) for c in range(4) for r in range(4))
