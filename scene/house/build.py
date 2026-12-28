#!/usr/bin/env python3
"""The example house: SketchCraft's two-story townhouse (its rooms, stairs and fixtures), dressed as a storybook Tudor on a
street like those of Sacramento's Fabulous Forties. Writes house.jsonl, a SketchCraft command script. Meters; the street is
to the south (-y)."""
import json, math, re, sys
from pathlib import Path
import textures

src = (Path(__file__).parent / "plan.py").read_text()
FT = .3048
# ---- the plan, with its outside changed
src = src[:src.index("here = os.path")]
def swap(a, b, n=1):
    global src
    assert src.count(a) >= 1, a
    src = src.replace(a, b)
swap('    cmd({"cmd": "insert", "asset": "window", "at": at, "rotate": rot, "as": "_w"})\n', '    WINDOWS.append((side, a * FT, b * FT, (z0 + sill) * FT, (z0 + head) * FT, REAR.get(target, 0) * FT))\n')
src = re.sub(r'    cmd\(\{"cmd": "set_attrs", "id": "@_w".*\n', "", src)
swap("out = []\n", "out = []\nWINDOWS = []\n")
swap('box("Driveway", 0.5, -24.0, -0.3, 11.0, -0.5, -0.05, as_="drive")\n', "")
swap('box("Front walk", 13.0, -10.0, -0.3, 17.0, -0.5, -0.05, as_="walk")\n', "")
swap('cmd({"cmd": "paint", "ids": ["@drive", "@walk"], "color": [0.66, 0.65, 0.62]})\n', "")
# the garage is a room now, with a wide window to the street
i = src.index('cut("main_walls", 1.7, -0.2, 0, 9.8'); j = src.index('cut("main_walls", 13.8')
src = src[:i] + 'window("main_walls", "front", 1.9, 9.1, 2.2, 7.0, 0)\n' + src[j:]
i = src.index('cmd({"cmd": "polygon", "points": [m(0, 0, z2 + WALL_H)'); j = src.index("# ---- fixtures (from the plan")
src = src[:i] + src[j:]
i = src.index("room(\"PRIMARY BEDROOM\""); j = src.index("# closet and walk-in shelves")
src = src[:i] + src[j:]
src = src[:src.index("# ---- views ---")]
src = src.replace('"@roof", "@rear_roof"', '"@rear_roof"')
P = {}
exec(compile(src, "plan", "exec"), P)
cmd, cut, WINDOWS = P["cmd"], P["cut"], P["WINDOWS"]

# ---- shapes ---------------------------------------------------------------------------------------------------------
add = lambda a, b: [a[i] + b[i] for i in range(3)]
sub = lambda a, b: [a[i] - b[i] for i in range(3)]
mul = lambda a, k: [v * k for v in a]
dot = lambda a, b: sum(x * y for x, y in zip(a, b))
cross = lambda a, b: [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
def unit(a):
    l = math.sqrt(dot(a, a)); return mul(a, 1 / l)
def normal(p):
    n = [0, 0, 0]
    for a, b in zip(p, p[1:] + p[:1]):
        n = add(n, cross(a, b))
    return unit(n)
WHERE = [lambda p: p]
parts = {}
def put(name, mat, faces):
    """Faces for a thing called `name`, all of one material."""
    parts.setdefault((name, mat), []).extend([[round(v, 4) for v in WHERE[-1](p)] for p in f] for f in faces)
def prism(name, mat, pts, by):
    pts = [list(map(float, p)) for p in pts]
    if dot(normal(pts), by) > 0:
        pts = pts[::-1]
    top = [add(p, by) for p in pts]
    put(name, mat, [pts, top[::-1]] + [[a, add(a, by), add(b, by), b] for a, b in zip(pts, pts[1:] + pts[:1])])
def block(name, mat, x0, y0, z0, x1, y1, z1):
    prism(name, mat, [[x0, y0, z0], [x1, y0, z0], [x1, y1, z0], [x0, y1, z0]], [0, 0, z1 - z0])
def slab(name, mat, pts, t):
    """A sloping piece of roof, `t` thick upward."""
    n = normal(pts); n = n if n[2] > 0 else mul(n, -1)
    prism(name, mat, pts, mul(n, t))
def beam(name, mat, a, b, wide, out, n):
    """A board from a to b on a wall that faces n."""
    side = mul(unit(cross(n, sub(b, a))), wide / 2)
    prism(name, mat, [sub(a, side), add(a, side), add(b, side), sub(b, side)], mul(n, out))

BRICK, STUCCO, TIMBER, ROOF, STONE = "Clinker brick", "Cream stucco", "Dark timber", "Asphalt shingles", "Limestone trim"
S, N, E, W = [0, -1, 0], [0, 1, 0], [1, 0, 0], [-1, 0, 0]

def window(o, n, w, h, style="lead", frame=TIMBER, curtain=True, panes=None):
    """A window in a wall: o its lower left seen from outside, n the way the wall faces."""
    u = cross([0, 0, 1], n); at = lambda x, z, d=0.: add(add(o, mul(u, x)), add([0, 0, z], mul(n, d)))
    def bar(x0, z0, x1, z1, d0, d1, mat=frame, name="Window frame"):
        prism(name, mat, [at(x0, z0, d0), at(x1, z0, d0), at(x1, z1, d0), at(x0, z1, d0)], mul(n, d1 - d0))
    f = .07
    for r in ((0, 0, w, f), (0, h - f, w, h), (0, f, f, h - f), (w - f, f, w, h - f)):
        bar(*r, -.12, .035)
    bar(-.08, -.09, w + .08, 0, -.02, .09, STONE if frame == TIMBER else frame, "Window sill")
    k = panes or max(1, round(w / .62)); cw = (w - 2 * f - (k - 1) * .06) / k
    put("Window glass", "Window glass", [[at(f, f, -.07), at(w - f, f, -.07), at(w - f, h - f, -.07), at(f, h - f, -.07)]])
    for i in range(k):
        x0 = f + i * (cw + .06); x1, z0, z1 = x0 + cw, f, h - f
        if i:
            bar(x0 - .06, f, x0, h - f, -.1, .02)
        def line(a, b, t, mat, name):
            # (flat: this thin, nobody sees its sides)
            a, b = at(*a, -.056), at(*b, -.056); side = mul(unit(cross(n, sub(b, a))), t / 2)
            put(name, mat, [[sub(a, side), sub(b, side), add(b, side), add(a, side)]])
        if style == "lead":
            sx, sz = .15, .21; g = sz / sx
            c = math.floor((z0 - g * x1) / sz) * sz
            while c < z1 + g * x1:
                for s in (1, -1):
                    # z = c + s g (x - x0), kept inside the pane
                    b = c if s > 0 else c + g * x0
                    xs = [x0, x1] + [x0 + (z - b) / (s * g) for z in (z0, z1)]
                    ok = sorted(x for x in xs if x0 - 1e-6 <= x <= x1 + 1e-6 and z0 - 1e-6 <= b + s * g * (x - x0) <= z1 + 1e-6)
                    if len(ok) > 1 and ok[-1] - ok[0] > .03:
                        a_, b_ = ok[0], ok[-1]
                        line((a_, b + s * g * (a_ - x0)), (b_, b + s * g * (b_ - x0)), .011, "Lead iron", "Window lead")
                c += sz
        else:
            line((x0, (z0 + z1) / 2), (x1, (z0 + z1) / 2), .05, frame, "Window frame")
            for q in range(1, 3):
                line((x0 + cw * q / 3, z0), (x0 + cw * q / 3, z1), .022, frame, "Window frame")
            for q in (1, 3):
                line((x0, z0 + (z1 - z0) * q / 4), (x1, z0 + (z1 - z0) * q / 4), .022, frame, "Window frame")
    if curtain:
        for a, b in ((-.05, w * .2), (w * .8, w + .05)):
            m = 5; pts = [(a + (b - a) * i / m, -.3 - (.05 if i % 2 else 0)) for i in range(m + 1)]
            put("Curtain", "Linen curtain", [[at(p[0], -.1, p[1]), at(q[0], -.1, q[1]), at(q[0], h + .05, q[1]), at(p[0], h + .05, p[1])] for p, q in zip(pts, pts[1:])])

# ---- the main house: brick below, half-timber above, a steep gable to the street -----------------------------------------
X, Y, YB, F2, EAVE, G = 22 * FT, 35 * FT, 48 * FT, 10 * FT, 19 * FT, -.155
T = math.tan(math.radians(50)); MID = X / 2; RIDGE = EAVE + MID * T
for side, a, b, lo, hi, rear in WINDOWS:
    if side == "front": window([a, 0, lo], S, b - a, hi - lo)
    elif side == "right": window([X, a, lo], E, b - a, hi - lo)
    else: window([b, rear, lo], N, b - a, hi - lo)
for y, n in ((0, S), (Y - .15, N)):
    prism("Gable wall", STUCCO, [[0, y, EAVE - .02], [X, y, EAVE - .02], [MID, y, RIDGE - .02]], [0, .15, 0])
oh, ov = .42, .32   # over the gables, and at the eaves
for s in (0, 1):
    fx = (lambda x: x) if s == 0 else (lambda x: X - x)
    slab("Roof", ROOF, [[fx(-ov), -oh, EAVE - ov * T], [fx(-ov), Y + oh, EAVE - ov * T], [MID, Y + oh, RIDGE], [MID, -oh, RIDGE]], .11)
    for y in (-oh - .03, Y + oh):
        d = .26
        prism("Bargeboard", TIMBER, [[fx(-ov), y, EAVE - ov * T + .1], [MID, y, RIDGE + .13], [MID, y, RIDGE + .13 - d * 1.5], [fx(-ov), y, EAVE - ov * T + .1 - d * 1.5]], [0, .05, 0])
block("Roof ridge", ROOF, MID - .1, -oh, RIDGE + .06, MID + .1, Y + oh, RIDGE + .2)
def T_(a, b, wide=.15, n=S, out=.05): beam("Half-timber", TIMBER, a, b, wide, out, n)
z0, z1 = F2 - .12, EAVE
T_([0, 0, F2 - .1], [X, 0, F2 - .1], .3, out=.14)
T_([0, 0, F2 + 3 * FT - .16], [X, 0, F2 + 3 * FT - .16], .13)
T_([0, 0, EAVE - .1], [X, 0, EAVE - .1], .22, out=.09)
for x in (.08, 3.3 * FT - .1, 9.3 * FT + .1, 12.2 * FT - .1, 18.3 * FT + .1, X - .08):
    T_([x, 0, z0], [x, 0, z1], .16)
for x in (3.3 * FT + .6, 3.3 * FT + 1.2, 12.2 * FT + .6, 12.2 * FT + 1.25):
    T_([x, 0, F2], [x, 0, F2 + 3 * FT - .16], .12)
for a, b in ((.16, 3.3 * FT - .18), (X - .16, 18.3 * FT + .18)):
    T_([a, 0, F2 + .95], [b, 0, z1 - .2], .12)
# the gable: posts up to the rake, a collar beam, a small window, braces
zc = EAVE + 1.72
top = lambda x: EAVE + min(x, X - x) * T - .2
T_([MID - (RIDGE - zc) / T + .05, 0, zc], [MID + (RIDGE - zc) / T - .05, 0, zc], .16)
for k in (-2, -1, 1, 2):
    x = MID + k * .82
    T_([x, 0, EAVE], [x, 0, min(zc, top(x)) if abs(k) > 1 else zc], .13)
T_([MID, 0, zc], [MID, 0, RIDGE - .25], .14)
for s in (-1, 1):
    T_([MID + s * .08, 0, zc + .75], [MID + s * .95, 0, zc + .02], .11)
    T_([MID + s * 1.72, 0, EAVE + .98], [MID + s * 2.5, 0, EAVE + .05], .11)
window([MID - .5, -.13, EAVE + .42], S, 1.0, 1.05, curtain=False)
put("Attic room", "Dark window", [[[MID - .5, -.012, EAVE + .42], [MID + .5, -.012, EAVE + .42], [MID + .5, -.012, EAVE + 1.47], [MID - .5, -.012, EAVE + 1.47]]])
for y in [.1, 2.2 * FT - .1, 5.7 * FT + .1, 3.4, 5.0, 6.7, 28.2 * FT - .1, 32 * FT + .1, Y - .1]:
    T_([X, y, z0], [X, y, z1], .15, E)
T_([X, 0, F2 - .1], [X, Y, F2 - .1], .28, E, .1); T_([X, 0, F2 + 3 * FT - .16], [X, Y, F2 + 3 * FT - .16], .12, E); T_([X, 0, EAVE - .1], [X, Y, EAVE - .1], .2, E)
for a, b in ((3.5, 4.9), (6.6, 5.1)):
    T_([X, a, F2 + .9], [X, b, EAVE - .2], .12, E)
# brackets under the timbered floor
for x in (.1, 3.35, X - .1):
    prism("Bracket", TIMBER, [[x - .06, 0, F2 - .75], [x - .06, -.02, F2 - .75], [x - .06, -.2, F2 - .24], [x - .06, 0, F2 - .24]], [.12, 0, 0])

# ---- the wing ---------------------------------------------------------------------------------------------------------------
WX, WY0, WY1, WF, WE = -6.6, 2.1, 10.1, 2.75, 4.35
WM = (WY0 + WY1) / 2; WR = WE + (WM - WY0) * T
def walls(name, z, h, mat):
    t = .1
    cmd({"cmd": "wall", "points": [[WX + t, WY0 + t, z], [-t, WY0 + t, z], [-t, WY1 - t, z], [WX + t, WY1 - t, z]], "thickness": .2, "height": h, "closed": True, "as": name})
    cmd({"cmd": "rename", "id": f"@{name}", "name": name.replace("_", " ").capitalize()})
    return mat
walls("wing_walls", -.3, WF + .3, 0); walls("wing_upper", WF, WE - WF, 0)
def hole(t, x0, y0, z0, x1, y1, z1): cut(t, *[v / FT for v in (x0, y0, z0, x1, y1, z1)])
DX0, DX1 = -5.35, -2.95; DM = (DX0 + DX1) / 2
hole("wing_walls", DM - 1.25, WY0 - .1, .65, DM + 1.25, WY0 + .4, 2.35); window([DM - 1.25, WY0, .65], S, 2.5, 1.7)
hole("wing_walls", WX - .1, 5.0, .8, WX + .4, 6.8, 2.3); window([WX, 6.8, .8], W, 1.8, 1.5)
hole("wing_upper", DM - .8, WY0 - .1, 3.35, DM + .8, WY0 + .4, WE + .1)
block("Wing floor", "Oak floor", WX + .2, WY0 + .2, -.2, -.2, WY1 - .2, 0); block("Wing upper floor", "Oak floor", WX + .2, WY0 + .2, WF - .12, -.2, WY1 - .2, WF)
prism("Wing gable", STUCCO, [[WX, WY0, WE - .02], [WX, WY1, WE - .02], [WX, WM, WR - .02]], [.15, 0, 0])
wo = .35
xv = lambda z: max(0., (z - EAVE) / T)      # where the main roof is, this high
def yz(y): return WE + (y - WY0) * T
ye = WY0 - wo; yv = WY0 + (EAVE - WE) / T
slab("Wing roof", ROOF, [[WX - .35, ye, yz(ye)], [DX0, ye, yz(ye)], [DX0, WM, WR], [WX - .35, WM, WR]], .11)
slab("Wing roof", ROOF, [[DX0, WY0 + .02, yz(WY0 + .02)], [DX1, WY0 + .02, yz(WY0 + .02)], [DX1, WM, WR], [DX0, WM, WR]], .11)
slab("Wing roof", ROOF, [[DX1, ye, yz(ye)], [0, ye, yz(ye)], [0, yv, EAVE], [xv(WR), WM, WR], [DX1, WM, WR]], .11)
m_ = lambda y: 2 * WM - y
slab("Wing roof", ROOF, [[WX - .35, m_(ye), yz(ye)], [0, m_(ye), yz(ye)], [0, m_(yv), EAVE], [xv(WR), WM, WR], [WX - .35, WM, WR]], .11)
block("Roof ridge", ROOF, WX - .35, WM - .1, WR + .06, xv(WR), WM + .1, WR + .2)
for s in (0, 1):
    fy = (lambda y: y) if s == 0 else m_
    prism("Bargeboard", TIMBER, [[WX - .39, fy(ye), yz(ye) + .1], [WX - .39, WM, WR + .13], [WX - .39, WM, WR - .26], [WX - .39, fy(ye), yz(ye) - .29]], [.05, 0, 0])
for y in (WY0 + 1.2, WY0 + 2.6, WM, WM + 1.4, WM + 2.8):
    T_([WX, y, WE], [WX, y, WE + (min(y - WY0, WY1 - y)) * T - .2], .14, W)
T_([WX, WY0, WE], [WX, WY1, WE], .2, W, .08); T_([WX, WY0, WF - .02], [WX, WY1, WF - .02], .24, W, .08)
T_([WX, WY0 + 1.9, WE + 2.0], [WX, WY1 - 1.9, WE + 2.0], .14, W)
T_([WX, WY0, WF - .02], [0, WY0, WF - .02], .24, S, .1)
for x in (WX + .08, -.08, -2.55):
    T_([x, WY0, WF], [x, WY0, WE - .1], .15)
# its wall dormer
DE = 5.15; DT = math.tan(math.radians(54)); DR = DE + (DX1 - DX0) / 2 * DT
prism("Dormer wall", STUCCO, [[DX0, WY0, WE - .02], [DM - .8, WY0, WE - .02], [DM - .8, WY0, 4.85], [DM + .8, WY0, 4.85], [DM + .8, WY0, WE - .02], [DX1, WY0, WE - .02], [DX1, WY0, DE], [DM, WY0, DR - .02], [DX0, WY0, DE]], [0, .15, 0])
back = lambda z: WY0 + (z - WE) / T
for x, k in ((DX0, 1), (DX1, -1)):
    prism("Dormer cheek", STUCCO, [[x, WY0, WE], [x, WY0, DE], [x, back(DE), DE]], [k * .1, 0, 0])
    e = .25; xe, ze = x - k * e, DE - e * DT
    slab("Dormer roof", ROOF, [[xe, WY0 - .35, ze], [xe, back(ze), ze], [DM, back(DR), DR], [DM, WY0 - .35, DR]], .1)
    prism("Bargeboard", TIMBER, [[xe, WY0 - .38, ze + .1], [DM, WY0 - .38, DR + .13], [DM, WY0 - .38, DR - .2], [xe, WY0 - .38, ze - .23]], [0, .05, 0])
window([DM - .8, WY0, 3.35], S, 1.6, 1.5)
for x in (DX0 + .07, DM - .88, DM + .88, DX1 - .07): T_([x, WY0, WF], [x, WY0, DE - .05], .14)
T_([DX0, WY0, 4.95], [DX1, WY0, 4.95], .16); T_([DM, WY0, 4.95], [DM, WY0, DR - .2], .13)
for s in (-1, 1): T_([DM + s * .1, WY0, DR - .95], [DM + s * .75, WY0, 5.05], .1)

# ---- the chimney ---------------------------------------------------------------------------------------------------------------
cx = -1.45
block("Chimney", BRICK, cx - 1.0, 1.3, -.3, cx + 1.0, WY0 + .1, 2.7)
prism("Chimney", BRICK, [[cx - 1.0, 1.3, 2.7], [cx + 1.0, 1.3, 2.7], [cx + .55, 1.3, 3.7], [cx - .55, 1.3, 3.7]], [0, .9, 0])
prism("Chimney shoulder", STONE, [[cx - 1.04, 1.26, 2.66], [cx - .55, 1.26, 3.76], [cx - .55, 1.26, 3.84], [cx - 1.06, 1.26, 2.72]], [0, .9, 0])
prism("Chimney shoulder", STONE, [[cx + 1.04, 1.26, 2.66], [cx + .55, 1.26, 3.76], [cx + .55, 1.26, 3.84], [cx + 1.06, 1.26, 2.72]], [0, .9, 0])
block("Chimney", BRICK, cx - .55, 1.3, 3.7, cx + .55, 2.2, 9.9)
for z, k in ((9.55, .06), (9.7, .12), (9.85, .07)): block("Chimney cap", BRICK if k > .06 else STONE, cx - .55 - k, 1.3 - k, z, cx + .55 + k, 2.2 + k, z + .15)
def ring(c, r, z, n=14): return [[c[0] + r * math.cos(2 * math.pi * i / n), c[1] + r * math.sin(2 * math.pi * i / n), z] for i in range(n)]
for x in (cx - .27, cx + .27):
    prism("Chimney pot", "Clay terracotta", ring((x, 1.75), .16, 9.95), [0, 0, .6]); prism("Chimney pot", "Clay terracotta", ring((x, 1.75), .2, 10.42), [0, 0, .09])

# ---- the entry: a small brick gable with a round arch -----------------------------------------------------------------------------
VX0, VX1, VY, VE = 3.66, 5.64, -1.45, 2.3; VM = (VX0 + VX1) / 2; VT = math.tan(math.radians(53)); VR = VE + (VX1 - VX0) / 2 * VT
r, sp, k = .62, 1.42, 16
arc = lambda r, c=sp: [[VM + r * math.cos(math.pi * i / k), VY, c + r * math.sin(math.pi * i / k)] for i in range(k + 1)]
prism("Entry wall", BRICK, [[VM + r, VY, -.3], [VX1, VY, -.3], [VX1, VY, VE], [VM, VY, VR], [VX0, VY, VE], [VX0, VY, -.3], [VM - r, VY, -.3]] + arc(r)[::-1], [0, .25, 0])
for x in (VX0, VX1 - .2): block("Entry wall", BRICK, x, VY + .25, -.3, x + .2, 0, VE)
for s in (-1, 1):
    e = .22; xe, ze = VM + s * ((VX1 - VX0) / 2 + e), VE - e * VT
    slab("Entry roof", ROOF, [[xe, VY - .3, ze], [xe, 0, ze], [VM, 0, VR], [VM, VY - .3, VR]], .09)
    prism("Bargeboard", TIMBER, [[xe, VY - .33, ze + .09], [VM, VY - .33, VR + .12], [VM, VY - .33, VR - .17], [xe, VY - .33, ze - .2]], [0, .05, 0])
o, i_ = arc(r + .2), arc(r)
for a in range(k):
    if a % 2 == 0 or True:
        g = .008; q = [i_[a], o[a], o[a + 1], i_[a + 1]]
        prism("Arch stone", STONE, [[p[0], VY, p[2]] for p in q], [0, -.05 - .015 * (a % 2), 0])
for q in range(5):
    z = -.1 + q * .304; w = .2 if q % 2 else .3
    for s in (-1, 1):
        a, b = VM + s * r, VM + s * (r + w); block("Arch stone", STONE, min(a, b), VY - .05, z, max(a, b), VY, z + .296)
prism("Arch stone", STONE, [[VM - .1, VY, sp + r - .03], [VM + .1, VY, sp + r - .03], [VM + .15, VY, sp + r + .3], [VM - .15, VY, sp + r + .3]], [0, -.1, 0])
dy = VY + .5
prism("Front door", "Carved oak door", [[p[0], dy, p[2]] for p in arc(r + .03)] + [[VM - r - .03, dy, 0], [VM + r + .03, dy, 0]], [0, .06, 0])
for q in range(1, 6):
    x = VM - r + q * r / 3; block("Door groove", "Dark timber", x - .006, dy - .004, .02, x + .006, dy, sp + math.sqrt(max(0, r * r - (x - VM) ** 2)) - .02)
for z in (.35, 1.4): block("Door strap", "Black iron", VM - r + .02, dy - .015, z, VM + .25, dy, z + .06)
prism("Door ring", "Black iron", [[VM + .42 + .05 * math.cos(a * math.pi / 6), dy - .03, .98 + .05 * math.sin(a * math.pi / 6)] for a in range(12)], [0, .02, 0])
window([VM - .16, dy - .012, 1.25], S, .32, .42, frame="Black iron", curtain=False)
block("Entry floor", STONE, VX0 + .2, VY + .25, -.25, VX1 - .2, 0, 0)
block("Step", STONE, VM - .95, VY - .75, -.3, VM + .95, VY, 0); block("Step", STONE, VM - 1.2, VY - 1.1, -.3, VM + 1.2, VY - .75, -.075)
def lantern(name, x, y, z, glow):
    block(name, "Black iron", x - .02, y, z + .3, x + .02, y + .2, z + .34)
    for dx in (-.075, .06):
        for d in (-.075, .06): block(name, "Black iron", x + dx, y + d, z, x + dx + .015, y + d + .015, z + .25)
    block(name, "Black iron", x - .08, y - .08, z - .02, x + .08, y + .08, z)
    put(name, "Black iron", [[[x - .1, y - .1, z + .25], [x + .1, y - .1, z + .25], [x, y, z + .37]], [[x + .1, y - .1, z + .25], [x + .1, y + .1, z + .25], [x, y, z + .37]], [[x + .1, y + .1, z + .25], [x - .1, y + .1, z + .25], [x, y, z + .37]], [[x - .1, y + .1, z + .25], [x - .1, y - .1, z + .25], [x, y, z + .37]]])
    block(name + " bulb", glow, x - .035, y - .035, z + .03, x + .035, y + .035, z + .2)
for x in (VX0 + .16, VX1 - .16): lantern("Porch lantern", x, VY - .2, 1.62, "Porch glow")

# ---- rooms lit from inside at dusk ----------------------------------------------------------------------------------------------
for x, y, z in ((1.7, 2.6, 2.7), (4.9, 1.5, 2.7), (4.9, 8, 2.7), (1.8, 7.6, 2.7), (1.7, 2.4, 5.7), (5.0, 2.0, 5.7), (5.2, 9.2, 5.7), (-4.1, 4.8, 2.55), (-4.1, 4.6, 5.3), (MID, 1.6, 7.0)):
    prism("Ceiling light", "Room glow", ring((x, y), .16, z), [0, 0, -.05])

# ---- the garden and the street ---------------------------------------------------------------------------------------------------
SW0, SW1, CURB = -10.0, -8.6, -12.6     # the sidewalk, and the edge of the street
ST = CURB - 9.8                         # the other side of it
L0, L1 = -10.6, 11.4                    # this lot
def lot(x0, x1, back, name="Lawn"): block(name, "Lawn", x0, SW1, -.6, x1 - .01, back, G)
lot(L0, L1, 24); lot(L0 - 21, L0, 24); lot(L1, L1 + 21, 24)
FAR0, FAR1 = L0 - 42, L1 + 42
lot(FAR0, L0 - 21, 24); lot(L1 + 21, FAR1, 24)
seams = 1.5
x = FAR0
while x < FAR1:
    block("Sidewalk", "Sidewalk concrete", x + .006, SW0, -.6, x + seams - .006, SW1, G + .05); block("Sidewalk", "Sidewalk concrete", x + .006, 2 * CURB - 9.8 - SW1, -.6, x + seams - .006, 2 * CURB - 9.8 - SW0, G + .05)
    x += seams
for y0, y1 in ((CURB + .16, SW0), (2 * CURB - 9.8 - SW0, ST - .16)):
    for a, b in ((FAR0, L0), (L0, 7.0), (10.2, L1 + 21), (L1 + 21, FAR1)) if y0 > ST else ((FAR0, L0 + 5), (L0 + 5, FAR1)):
        block("Planting strip", "Lawn", a, y0, -.6, b - .01, y1, G)
for y0, y1 in ((CURB, CURB + .16), (ST - .16, ST)): block("Curb", "Concrete curb", FAR0, y0, -.6, FAR1, y1, G + .02)
block("Street", "Asphalt street", FAR0, ST, -.6, FAR1, CURB, -.32)
YF = 2 * CURB - 9.8                       # what mirrors this side onto the other
block("Lawn across", "Lawn", FAR0, YF - 24, -.6, FAR1, YF - SW1, G)
# a brick walk that wanders to the door, and the driveway: two ribbons of concrete with grass between
walk = [(VM - 1.7 * math.sin(math.pi * t / 16) ** 2 * (1 - .25 * t / 16), VY - 1.1 - t / 16 * (SW1 * -1 + VY - 1.1 + .0)) for t in range(17)]
for (xa, ya), (xb, yb) in zip(walk, walk[1:]):
    prism("Front walk", "Brick paving", [[xa - .62, ya, -.4], [xa + .62, ya, -.4], [xb + .62, yb, -.4], [xb - .62, yb, -.4]], [0, 0, .4 + G + .05])
for a in (7.45, 9.15):
    block("Driveway", "Concrete driveway", a, SW1, -.6, a + .75, 17, G + .05)
block("Driveway apron", "Concrete driveway", 7.1, CURB, -.6, 10.1, SW0, G + .03)
# an old street lamp by the walk
def street_lamp(x, y):
    n = "Street lamp"
    prism(n, "Dark green iron", ring((x, y), .16, G), [0, 0, .5]); prism(n, "Dark green iron", ring((x, y), .065, G + .5), [0, 0, 2.9]); prism(n, "Dark green iron", ring((x, y), .13, G + 3.4), [0, 0, .12])
    for a, b, h in ((.13, .2, .18), (.2, .17, .2), (.17, .05, .16)):
        z = G + 3.52 + {.13: 0, .2: .18, .17: .38}[a]
        lo, hi = ring((x, y), a, z), ring((x, y), b, z + h)
        put(n + " globe", "Street glow", [[p, q, s, t] for p, q, s, t in zip(lo, lo[1:] + lo[:1], hi[1:] + hi[:1], hi)])
    prism(n, "Dark green iron", ring((x, y), .05, G + 4.06), [0, 0, .16])
for x, y in ((2.0, CURB + .7), (-23, CURB + .7), (27, CURB + .7), (-10, ST - .7), (15, ST - .7)): street_lamp(x, y)

# ---- flowers: azaleas and camellias by the house, roses along the walk
import random
rnd = random.Random(40)
def flowers(name, mat, x, y, z, wide, tall, n, size):
    fs = []
    for _ in range(n):
        a, e = rnd.uniform(0, 2 * math.pi), math.asin(rnd.uniform(-.1, 1))
        d = [math.cos(a) * math.cos(e), math.sin(a) * math.cos(e), math.sin(e)]
        k = rnd.uniform(.86, 1.03)
        o_ = [x + d[0] * wide * k, y + d[1] * wide * k, z + tall * .45 + d[2] * tall * .55 * k]
        u = unit(cross(d, [rnd.uniform(-1, 1), rnd.uniform(-1, 1), .3])); v = cross(d, u); q = size * rnd.uniform(.7, 1.2)
        # five petals' worth in two crossed squares, a little cupped
        for w1, w2, up_ in ((u, v, 0), (unit(add(u, v)), unit(sub(v, u)), .012)):
            fs.append([add(add(add(o_, mul(w1, q * i)), mul(w2, q * j)), mul(d, up_)) for i, j in ((-.5, -.5), (.5, -.5), (.5, .5), (-.5, .5))])
    put(name, mat, fs)
BEDS = [[[WX - .2, .35], [cx - 1.1, .35], [cx - 1.1, WY0], [WX - .2, WY0]], [[cx - 1.1, -.25], [0.0, -.25], [0.0, 1.3], [cx - 1.1, 1.3]], [[0.0, -1.35], [VX0 - .1, -1.35], [VX0 - .1, -.16], [0.0, -.16]], [[VX1 + .05, -1.35], [X + .15, -1.35], [X + .15, -.16], [VX1 + .05, -.16]]]
for b in BEDS: prism("Flower bed", "Bark mulch", [[p[0], p[1], G] for p in b], [0, 0, .045])
BUSH = [(-6.2, 1.25, .62, .95, "Azalea pink flower"), (-5.1, 1.15, .55, .8, "Azalea white flower"), (-4.0, 1.2, .62, .9, "Azalea pink flower"), (-3.0, 1.2, .5, .75, "Azalea white flower"), (.55, -.8, .5, .75, "Azalea white flower"), (1.55, -.8, .56, .82, "Azalea pink flower"), (2.65, -.8, .52, .78, "Azalea rose flower"), (6.35, -.8, .42, .8, "Azalea pink flower")]
for x, y, w_, t_, mat in BUSH: flowers("Azalea flowers", mat, x, y, G, w_, t_, 130, .075)
json.dump([[x, y, w_, t_] for x, y, w_, t_, _ in BUSH], open("bushes.json", "w"))
json.dump([[x, y] for x, y in walk], open("walk.json", "w"))

# ---- the neighbors -------------------------------------------------------------------------------------------------------------------
def gable_house(w, d, h, pitch, wall, roof, frame, shutters, door):
    t = math.tan(math.radians(pitch)); rz = h + d / 2 * t
    block("Neighbor walls", wall, 0, 0, -.3, w, d, h)
    for x in (0, w - .1): prism("Neighbor gable", wall, [[x, 0, h], [x, d, h], [x, d / 2, rz]], [.1, 0, 0])
    e = .4
    for s in (0, 1):
        fy = (lambda y: y) if s == 0 else (lambda y: d - y)
        slab("Neighbor roof", roof, [[-e, fy(-e), h - e * t], [w + e, fy(-e), h - e * t], [w + e, d / 2, rz], [-e, d / 2, rz]], .1)
    block("Neighbor cornice", frame, -.05, -.18, h - .32, w + .05, 0, h - .06)
    block("Neighbor chimney", BRICK, w - .1, d / 2 - .7, -.3, w + .7, d / 2 + .7, rz + 1.2)
    n = 5
    for f, z in ((0, .9), (1, 3.75)):
        for i in range(n):
            x = w * (i + .5) / n
            if f == 0 and i == 2:
                block("Neighbor door", door, x - .5, -.05, 0, x + .5, 0, 2.15)
                for s in (-1, 1): block("Neighbor porch", frame, x + s * .95 - .11, -1.2, -.2, x + s * .95 + .11, -.98, 2.6)
                block("Neighbor porch", frame, x - 1.3, -1.35, 2.6, x + 1.3, 0, 2.85); prism("Neighbor porch", frame, [[x - 1.4, -1.4, 2.85], [x + 1.4, -1.4, 2.85], [x, -1.4, 3.5]], [0, 1.4, 0]); block("Neighbor step", STONE, x - 1.3, -1.7, -.3, x + 1.3, 0, 0)
                continue
            # (set on the wall, not in it)
            window([x - .5, -.13, z], S, 1.0, 1.55, "sash", frame, False, 1)
            lit = (i * 3 + f * 2 + int(w * 2)) % 5 in (1, 2)
            put("Neighbor lit window" if lit else "Neighbor room", "Evening glow" if lit else "Dark window", [[[x - .5, -.012, z], [x + .5, -.012, z], [x + .5, -.012, z + 1.55], [x - .5, -.012, z + 1.55]]])
            if shutters:
                for s in (-1, 1): block("Neighbor shutter", shutters, x + s * .76 - .2, -.05, z - .02, x + s * .76 + .2, 0, z + 1.57)
def at(x, y, flip=False): WHERE.append((lambda p: [x + p[0], y + p[1], p[2]]) if not flip else (lambda p: [x - p[0], YF - y - p[1], p[2]]))
at(L0 - 16.5, .6); gable_house(12, 8.5, 5.9, 38, "White painted siding", "Asphalt shingles gray", "White trim", "Black shutters", "Red door"); WHERE.pop()
at(L1 + 4.2, .3); gable_house(12.5, 8.5, 5.6, 24, "Spanish stucco", "Clay pantiles brick", "White trim", None, "Carved oak door"); WHERE.pop()
at(-2, .5, True); gable_house(12, 8.5, 5.8, 40, BRICK, "Asphalt shingles gray", "White trim", "Black shutters", "Black shutters"); WHERE.pop()
at(21, 1, True); gable_house(12, 8.5, 5.9, 36, "White painted siding", "Asphalt shingles", "White trim", "Green shutters", "Red door"); WHERE.pop()
at(-24, 1, True); gable_house(12, 8.5, 5.6, 24, "Spanish stucco", "Clay pantiles brick", "White trim", None, "Carved oak door"); WHERE.pop()

# ---- what it's all made of -------------------------------------------------------------------------------------------------------------
c = lambda h: [round(int(h[i:i + 2], 16) / 255, 3) for i in (1, 3, 5)]
AVG = {BRICK: "#8b5242", "Brick paving": "#8d5a49", ROOF: "#5f564e", "Asphalt shingles gray": "#55585c", "Clay pantiles brick": "#a4603f", "White painted siding": "#dcd6c8"}
for name, (data, w, h) in textures.all_of_them().items():
    cmd({"cmd": "texture", "name": name, "data": data, "width": w, "height": h, "color": c(AVG[name])})
cmd({"cmd": "material", "name": "White painted siding", "roughness": .8})
for name, h in {STUCCO: "#e9dcc0", TIMBER: "#35261d", STONE: "#cfc3aa", "Carved oak door": "#6a4024", "Oak floor": "#a37a4e", "Clay terracotta": "#a85c3c", "Linen curtain": "#efe8da", "Lawn": "#4d6b2c", "Bark mulch": "#4a3527", "Azalea pink flower": "#e0568e", "Azalea white flower": "#f4eef0", "Azalea rose flower": "#b8264f", "Sidewalk concrete": "#b9b4a9", "Concrete curb": "#aaa69c", "Concrete driveway": "#b0aba0", "Asphalt street": "#4e4e50", "White trim": "#f0ece2", "Spanish stucco": "#efe4cf", "Black shutters": "#20262a", "Green shutters": "#2c4438", "Red door": "#7c1f1f", "Dark window": "#2a2e30"}.items():
    cmd({"cmd": "material", "name": name, "color": c(h)})
cmd({"cmd": "material", "name": STONE, "color": c("#cfc3aa"), "roughness": .75})
# (house paint that has weathered: with a shine, a low sun turns a red door pink and black shutters gray)
for n, h in (("Red door", "#7c1f1f"), ("Black shutters", "#20262a"), ("Green shutters", "#2c4438"), ("White trim", "#e6e1d5")): cmd({"cmd": "material", "name": n, "color": c(h), "roughness": .85})
for n, h in (("Black iron", "#1d1d1f"), ("Lead iron", "#3c3d40"), ("Dark green iron", "#1f3029")): cmd({"cmd": "material", "name": n, "color": c(h), "roughness": .5})
cmd({"cmd": "material", "name": "Window glass", "color": c("#b8c8cc"), "glass": True, "roughness": .03})
for n, lm in (("Porch glow", 2600), ("Room glow", 16000), ("Street glow", 30000), ("Evening glow", 5000)):
    cmd({"cmd": "material", "name": n, "color": c("#ffd9a0"), "lamp": {"lumens": lm, "kelvin": 2700}})
i = 0
for (name, mat), faces in parts.items():
    i += 1
    cmd({"cmd": "begin_group", "name": name, "as": f"p{i}"}); cmd({"cmd": "polygons", "items": faces, "exact": True}); cmd({"cmd": "end_group"}); cmd({"cmd": "paint", "ids": [f"@p{i}"], "material": mat})
cmd({"cmd": "paint", "ids": ["@main_walls", "@foundation", "@wing_walls"], "material": BRICK})
cmd({"cmd": "paint", "ids": ["@upper_walls", "@wing_upper"], "material": STUCCO})
# ---- views -----------------------------------------------------------------------------------------------------------------------------
for name, eye, target, fov in (
    ("Front walk", [8.9, -13.9, 1.6], [-.4, 1.5, 3.7], 52),
    ("From the street", [-6.2, -19.5, 1.65], [.8, 0, 4.0], 46),
    ("Front door", [6.9, -7.6, 1.55], [4.0, -.5, 1.8], 44),
    ("Down the block", [15.5, -16.6, 1.7], [-14, -13, 4.2], 50)):
    cmd({"cmd": "save_view", "name": name, "eye": eye, "target": target, "fov": fov})
cmd({"cmd": "save", "path": sys.argv[1] if len(sys.argv) > 1 else "house.sketchcraft"})
with open("house.jsonl", "w") as f:
    for q in P["out"]: f.write(json.dumps(q) + "\n")
print(len(P["out"]), "commands,", sum(map(len, parts.values())), "faces")
