<p align="center"><img src="brand/logo/mark.svg" width="140" alt=""></p>
<h1 align="center">RenderCraft</h1>
<p align="center"><b>Your model, in good light.</b><br>Realistic pictures from plain SketchCraft and SketchUp models. Free, open source, and one program: it doesn't need SketchCraft or Blender.</p>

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

## Without a window

```
rendercraft model.skp -o picture.png --sun 250,30
rendercraft model.skp -o day.mp4 --day --move track-right --seconds 8
rendercraft --help
```

An assistant can use it too, over [MCP](https://modelcontextprotocol.io). It runs on your computer and opens no network port. In the assistant's settings:

```json
{ "mcpServers": { "rendercraft": { "command": "/Applications/RenderCraft.app/Contents/MacOS/rendercraft", "args": ["mcp"] } } }
```

On Windows and Linux, `command` is where you put `RenderCraft.exe` or `rendercraft`. It can open a model, draw pictures, and make films. It won't write over a file unless it's told to.

## Getting there

- [x] open any SketchCraft model
- [x] draw it on the graphics card
- [x] set the brightness from the picture
- [x] know what each surface is made of, and give it that material
- [x] curtains that let light through
- [x] bring the sun in through the windows
- [x] light the lamps
- [x] day, dusk and night
- [x] each lamp by itself: on or off, warm or cool, brighter, a colour
- [x] spotlights, and haze in the air to see their beams in
- [x] a list of every light, with names of your own; each model is lit as you left it
- [x] bulbs and glowing panels to move, drag out and resize
- [x] video: camera moves, a whole day going by, lights that change, as MP4 or GIF
- [x] a sketch to look around in, as quick as SketchCraft itself; the real picture comes when you stop
- [x] one click from SketchCraft: the model opens here, and when it changes there it's taken in, with your lights and film kept
- [x] panels to put on either side, hide, or move to another screen
- [x] work without a mouse, with a screen reader, and at any size of text
- [x] work without a window, from a terminal or over MCP
- [x] newer versions put in with a click. It asks GitHub once when it starts; set `RENDERCRAFT_NO_UPDATES=1` and it never does
- [x] softer edges and plumper cushions
- [x] a better sky and ground outdoors
- [x] a window to do it all in
- [x] a ceiling for rooms drawn without one
- [x] an app to download (Mac, Windows, Linux)
- [x] a window that's a pleasure to use, light or dark
- [ ] detailed furniture and trees in place of simple ones
- [ ] light a scene with a model's own HDRI

## H.264 and patents

RenderCraft's code is [MIT licensed](LICENSE), and that covers the code. It doesn't cover patents held by others. The `.mp4` files are H.264, a patented format, written by Cisco's [OpenH264](https://www.openh264.org/faq.html).

OpenH264 isn't part of RenderCraft. The first time you save an `.mp4`, RenderCraft fetches it from Cisco (about half a megabyte), checks that it's the right file, and keeps it on your computer. Cisco covers the patent fees for that file, [on its conditions](assets/OpenH264-BINARY_LICENSE.txt), which speak of personal use and use that isn't paid for. You can turn it off, beside **MP4 video**, which also takes it away. GIFs and pictures don't need it. *OpenH264 Video Codec provided by Cisco Systems, Inc.*

If you take that part ([`src/video.rs`](src/video.rs), [`src/codec.rs`](src/codec.rs)) into your own project, finding out whether you need a patent licence is up to you, and so are the risk and any fees. We don't encourage using it in something you make money from without looking into that first. This is a warning, not another condition on the licence.

Making pictures, videos and GIFs with RenderCraft doesn't put you under any of RenderCraft's own terms: what you make is yours.

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0. Type: Hanken Grotesk, SIL Open Font License.
The raccoon is drawn by [`brand/raccoon.py`](brand/raccoon.py), in the hand of SketchCraft's beaver.
