#!/bin/sh
# Makes ../house.rendercraft, the example house: the model with SketchCraft's command line, then the garden and the light
# with RenderCraft's. Needs Python with Pillow. SKETCHCRAFT and RENDERCRAFT say where the programs are, if not on the path.
#
#   plan.py      SketchCraft's townhouse example: the rooms, stairs and fixtures (as it is there)
#   build.py     the outside: a storybook Tudor, its street and its neighbors
#   textures.py  the pictures of brick, shingles and siding, drawn here
#   garden.py    trees, hedges, bushes and lawns
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
cd "$work"
python3 "$here/build.py" "Fabulous Forties house.sketchcraft"
"${SKETCHCRAFT:-sketchcraft}" run house.jsonl > built.log || { tail -5 built.log; exit 1; }
if grep '"ok": *false' built.log; then exit 1; fi
python3 "$here/garden.py"
python3 - > save.jsonl <<'P'
import json
print(json.dumps({"cmd": "open_model", "model": "Fabulous Forties house.sketchcraft"}))
print(json.dumps({"cmd": "save_scene", "view": "Front walk", "sun": [236, 24], "brighter": -0.5, "far_haze": 25, "save_to": "house.rendercraft", **json.load(open("green.json"))}))
P
"${RENDERCRAFT:-rendercraft}" run save.jsonl
cp house.rendercraft "$here/../house.rendercraft"
rm -r "$work"
ls -l "$here/../house.rendercraft"
