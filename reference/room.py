"""Make scene/room.jsonl: a living room as SketchCraft commands. The furniture is the Warehouse's own build steps
(CC0), unchanged; only the room's shell is written here."""
import base64, json, pathlib, subprocess

HERE = pathlib.Path(__file__).resolve().parent.parent
SITE = HERE.parent / "trysketchcraft/static/warehouse"
REPO = HERE.parent / "sketchcraft"
out = []
def cmd(c, **k): out.append({"cmd": c, **k})

def picture(name):
    jpg = subprocess.run(["git", "-C", str(REPO), "show", f"origin/develop:app/public/textures/{name}.jpg"], capture_output=True, check=True).stdout
    return "data:image/jpeg;base64," + base64.b64encode(jpg).decode()

cmd("material", name="wall paint", color=[0.86, 0.84, 0.79], roughness=0.9)
cmd("material", name="ceiling paint", color=[0.93, 0.93, 0.92], roughness=0.95)
cmd("texture", name="oak floor", data=picture("Planks021"), width=1.4, height=1.4)

n = 0
def box(name, lo, hi, mat):
    global n; n += 1
    g, f = f"shell{n}", f"shellf{n}"
    cmd("begin_group", name=name, **{"as": g})
    cmd("rect", **{"from": [lo[0], lo[1], lo[2]], "to": [hi[0], hi[1], lo[2]], "as": f})
    cmd("pushpull", face="@" + f, distance=hi[2] - lo[2])
    cmd("paint", ids=["@" + g], material=mat)
    cmd("end_group")

W, D, H, T = 5.4, 4.7, 2.7, 0.2
box("Floor", (-T, -T, -0.1), (W + T, D + T, 0), "oak floor")
box("Ceiling", (-T, -T, H), (W + T, D + T, H + 0.15), "ceiling paint")
box("Back wall", (0, D, 0), (W, D + T, H), "wall paint")
box("Front wall", (0, -T, 0), (W, 0, H), "wall paint")
box("Right wall", (W, -T, 0), (W + T, D + T, H), "wall paint")
SILL, WH, WW, AT = 0.85, 1.22, 1.52, (1.3, 3.35)
edges = [-T, AT[0] - WW / 2, AT[0] + WW / 2, AT[1] - WW / 2, AT[1] + WW / 2, D + T]
box("Window wall below", (-T, -T, 0), (0, D + T, SILL), "wall paint")
box("Window wall above", (-T, -T, SILL + WH), (0, D + T, H), "wall paint")
for a, b in ((0, 1), (2, 3), (4, 5)):
    box("Window wall pier", (-T, edges[a], SILL), (0, edges[b], SILL + WH), "wall paint")

def place(model, at, turn=0, variant=0):
    """Replay a Warehouse model's steps, then put its group where it goes."""
    steps = json.loads((SITE / f"{model}.steps.jsonl").read_text().splitlines()[variant])
    top = next(c["as"] for c in steps["commands"] if c["cmd"] == "begin_group")
    out.extend(steps["commands"])
    if turn: cmd("rotate", ids=["@" + top], center=[0, 0, 0], angle=turn)
    if any(at): cmd("move", ids=["@" + top], by=list(at))

I, L, B, A = "interior-design/decor/", "interior-design/living-room/", "interior-design/bedroom/", "architecture/"
for y in AT:
    place(A + "doors-and-windows/picture-window", (-0.1, y, SILL), 90)
    place(I + "curtains", (0.002, y, 0), 90)
place(L + "sofa", (2.75, D - 0.52, 0))
place(L + "rug", (2.75, 2.75, 0.001), 90)
place(L + "coffee-table", (2.75, 2.75, 0.011))
place(L + "armchair", (1.0, 2.45, 0), 72)
place(L + "floor-lamp", (1.3, D - 0.3, 0))
place(L + "side-table", (4.15, D - 0.45, 0))
place(B + "table-lamp", (4.15, D - 0.45, 0.55))
place(I + "potted-plant", (4.95, D - 0.5, 0))
place(I + "framed-picture", (2.4, D - 0.002, 0.15))
place(I + "framed-picture", (3.1, D - 0.002, 0.15))
place(I + "centrepiece-bowl", (2.5, 2.8, 0.461))
place(I + "candle-set", (3.05, 2.7, 0.461))

cmd("export_glb", path="scene/room.glb")
(HERE / "scene/room.jsonl").write_text("\n".join(json.dumps(c) for c in out) + "\n")
print(len(out), "commands")
