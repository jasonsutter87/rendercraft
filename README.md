# RenderCraft

Realistic pictures from plain SketchCraft models. One program: it doesn't need SketchCraft or Blender.

![A living room with sun coming in through the curtains](docs/room.jpg)

That room is boxes and flat colours. RenderCraft works the rest out by itself: what each thing is made of (from its name),
where the bulbs are, where the sun would come in, how bright to make it, and that a cushion is soft. About a minute on an M1.

It opens `.sketchcraft`, `.skp`, `.fbx` and `.obj` files.

![The window](docs/window.png)

## Get it

[Download the latest version](https://github.com/jasonsutter87/rendercraft/releases/latest). It's one file, with nothing else to install:

- **Mac** (12 or later, Intel or Apple): open the `.dmg` and drag RenderCraft to Applications. It isn't signed with an Apple
  certificate yet, so the first time macOS stops it: go to System Settings › Privacy & Security and press Open Anyway.
- **Windows** (64-bit): unzip it and open `RenderCraft.exe`. Windows may warn that it doesn't know the app: More info › Run anyway.
- **Linux** (x86-64): unpack it and run `./rendercraft`. It needs Vulkan, which comes with most graphics drivers.

It works on the graphics card, so a faster one means less waiting.

## Or build it

Needs [Rust](https://rustup.rs).

```sh
cargo run --release                                  # the window: open a model, look around, save a picture
cargo run --release -- scene/room.sketchcraft        # or straight to a picture
packaging/mac.sh                                     # the Mac app, in dist/
```

`--help` lists the rest: your own camera, size, sun and brightness.

## Getting there

- [x] open any SketchCraft model
- [x] draw it on the graphics card
- [x] set the brightness from the picture
- [x] know what each surface is made of, and give it that material
- [x] curtains that let light through
- [x] bring the sun in through the windows
- [x] light the lamps
- [x] softer edges and plumper cushions
- [x] a better sky and ground outdoors
- [x] a window to do it all in
- [x] a ceiling for rooms drawn without one
- [x] an app to download (Mac, Windows, Linux)
- [ ] detailed furniture and trees in place of simple ones
- [ ] light a scene with a model's own HDRI

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0.
