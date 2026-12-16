"""Render the room.   python3 render.py today | bright | edges | materials | light [samples]
today: SketchCraft's own Blender render. bright: the same, 2.5 stops brighter. The rest are upgrade.py's steps.
Pictures go to out/. Set BLENDER if it isn't in the usual place."""
import json, os, pathlib, shutil, subprocess, sys

HERE = pathlib.Path(__file__).resolve().parent.parent
MAC = "/Applications/Blender.app/Contents/MacOS/Blender"
STEPS = {"edges": 2, "materials": 3, "light": 4}

what = sys.argv[1] if len(sys.argv) > 1 else "light"
samples = int(sys.argv[2]) if len(sys.argv) > 2 else 128
if what not in ("today", "bright", *STEPS):
    raise SystemExit(__doc__)
blender = os.environ.get("BLENDER") or shutil.which("blender") or MAC
out = HERE / "out"
out.mkdir(exist_ok=True)
png = out / f"{what}.png"
if what in STEPS:
    args = [HERE / "reference/upgrade.py", "--", STEPS[what], png, samples]
else:
    cfg = json.loads((HERE / "scene/view.json").read_text())
    cfg.update(glb=str(HERE / "scene/room.glb"), png=str(png), samples=samples, sun_strength=2.0, sky_strength=0.15)
    if what == "today":
        cfg["exposure"] = 1.0
    (out / "scene.json").write_text(json.dumps(cfg))
    args = [HERE / "reference/today.py", "--", out / "scene.json"]
subprocess.run([blender, "-b", "--factory-startup", "--python-exit-code", "1", "--python", *map(str, args)], check=True)
print(png)
