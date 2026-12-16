# RenderCraft

Realistic pictures from plain SketchCraft models. An experiment, using Blender's Cycles renderer.

![The same room in four steps](docs/steps.png)

Same model in all four, with no detail added to it. Materials and light do most of the work.

## Run it

Needs [Blender](https://www.blender.org/download/) (made with 4.5) and Python 3.

```sh
python3 render.py light        # the finished look; about 4 minutes on an M1 at 256 samples
python3 render.py today        # what SketchCraft's Render with Blender gives now
```

## What's here

| | |
|---|---|
| `scene/` | the room: `room.sketchcraft`, the `.glb` it exports, and the camera |
| `upgrade.py` | rounded edges, then materials, then light |
| `today.py` | SketchCraft's own Blender script, to compare with |
| `room.py` | builds the room from SketchCraft's Warehouse models (needs both SketchCraft repos beside this one) |

To build the room again: `python3 room.py`, then `sketchcraft run scene/room.jsonl --save scene/room.sketchcraft`.

## Not automatic yet

`upgrade.py` only knows this room. Next:

- [ ] know what each surface is (fabric, wood, glass) from its material
- [ ] find the windows, and bring the sun in through them
- [ ] set the exposure from the picture
- [ ] light the lamps
- [ ] swap simple furniture for detailed models

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0.
