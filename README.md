# RenderCraft

Realistic pictures from plain SketchCraft models. One program: it doesn't need SketchCraft or Blender.

This is the look it's after, from the same model with no detail added to it (drawn in Blender, to have something to match):

![The same room in four steps](docs/steps.png)

## Run it

Needs [Rust](https://rustup.rs) to build.

```sh
cargo run --release -- scene/room.sketchcraft
```

## Getting there

- [ ] open any SketchCraft model
- [ ] draw it on the graphics card
- [ ] set the brightness from the picture
- [ ] know what each surface is made of, and give it that material
- [ ] curtains that let light through
- [ ] bring the sun in through the windows
- [ ] light the lamps
- [ ] softer edges and plumper cushions
- [ ] a window to do it all in

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0.
