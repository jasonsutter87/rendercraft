# RenderCraft

Realistic pictures from plain SketchCraft models. One program: it doesn't need SketchCraft or Blender.

![A living room with sun coming in through the curtains](docs/room.jpg)

That room is boxes and flat colours. RenderCraft works the rest out by itself: what each thing is made of (from its name),
where the bulbs are, where the sun would come in, how bright to make it, and that a cushion is soft. About a minute on an M1.

It opens `.sketchcraft`, `.skp`, `.fbx` and `.obj` files.

## Run it

Needs [Rust](https://rustup.rs) to build.

```sh
cargo run --release -- scene/room.sketchcraft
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
- [ ] a better sky and ground outdoors
- [ ] a window to do it all in

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0.
