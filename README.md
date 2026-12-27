<p align="center"><img src="brand/logo/mark.svg" width="140" alt=""></p>
<h1 align="center">RenderCraft</h1>
<p align="center"><b>Your model, in good light.</b><br>Turn a plain SketchCraft or SketchUp model into a realistic picture or film. Free, for Mac, Windows and Linux.</p>
<p align="center"><a href="https://github.com/jasonsutter87/rendercraft/releases/latest"><b>Download</b></a> &nbsp;·&nbsp; <a href="https://tryrendercraft.com/">Website</a> &nbsp;·&nbsp; <a href="CHANGELOG.md">What's new</a></p>

| You open this | You get this |
|:---:|:---:|
| ![A plain model of a living room, in flat colors with black outlines](docs/plain.jpg) | ![The same room as a realistic picture, with sun coming in through the curtains](docs/room.jpg) |

Nobody set up that picture. RenderCraft saw a sofa, a wooden table and two lamps, gave each one the right material, found
where the sun would come in, and set the brightness. It took about a minute on an M1 Mac.

It's one app, and you don't need SketchCraft, SketchUp or Blender to use it. It opens `.sketchcraft`, `.skp`, `.fbx`, `.obj`, `.glb`, `.gltf` and `.dxf` files.

## What you can do with it

![The RenderCraft window: a living room, with the library along the bottom and the settings on the right](docs/window.png)

**Find the best view.** Drag to look around and scroll to walk. While you move you see a quick sketch, and when you stop, the real picture comes in.

**Pick the time of day.** Choose day, dusk or night, or drag the sun across the sky.

| Day | Dusk |
|:---:|:---:|
| ![The living room by day, with sun on the sofa and the floor](docs/day.jpg) | ![The same room at dusk, lit by its two lamps](docs/dusk.jpg) |

**Light it your way.** Click a lamp to switch it off, warm it up or give it a color. Add bulbs, spotlights and glowing panels, and a little haze to see the beams.

**Bring it to life.** Put people, trees, plants and furniture beside your model, and grass around it. In a film, people can walk and plants move in the breeze.

**Set the scene.** Bring in things from the library with a click or a drag, then turn, size and move them right in the picture. Cover the ground with a meadow, raise a mountain behind the house, or choose a photographed sky.

**Have it painted.** One click turns the picture into a watercolor, with sliders for its lines, wash, color and paper.

**Make a film.** Glide through the room, or watch a whole day go by, from sunrise to night. Save it as an MP4 or a GIF.

**Let people walk through it.** Save a web page of 360° pictures that they can look around in and step between, on a computer, a phone or in a headset's browser.

**Work the way you like.** The picture fills the window. Hide the library and the settings when you don't need them, put the settings on either side or on another screen, use it light or dark, and make everything bigger or smaller. You can also use it from the keyboard, and it's built to work with screen readers.

## Get it

[**Download the latest version**](https://github.com/jasonsutter87/rendercraft/releases/latest) and pick the file for your computer:

- **Mac** (12 or later, Intel or Apple): open the `.dmg` and drag RenderCraft to Applications. The first time, macOS will stop it,
  because it isn't signed with an Apple certificate yet. Go to System Settings › Privacy & Security and press Open Anyway.
- **Windows** (64-bit): open the `setup.exe`. It asks for no administrator, and puts RenderCraft in your Start menu. Or take the `.zip`,
  which needs no installing: unzip it and open `RenderCraft.exe`. If Windows warns you, choose More info › Run anyway. It isn't signed for
  Windows yet either, so Windows 11 blocks it where Smart App Control is on.
- **Linux** (x86-64): the `.deb` for Ubuntu, Debian and Mint, the `.rpm` for Fedora and openSUSE, or the `.AppImage`. Or unpack the
  `.tar.gz` and run `./rendercraft`. It needs Vulkan, which comes with most graphics drivers.

RenderCraft works on your graphics card, so a faster one means less waiting. From 0.2.0 on, new versions go in with a click. (A `.deb` or
`.rpm` is updated with the next one: RenderCraft tells you when it's there, and what to do.)

## Good to know

**For the best pictures, name things.** RenderCraft goes by the names of materials and groups. "Oak table" comes out as wood, and "Group 12" just looks painted.

**Your models stay on your computer.** There's no account. RenderCraft goes online to ask GitHub if there's a newer version, to download one when you
want it, and to fetch a ready-made sky from Poly Haven the first time you use it.

**What you make is yours.** RenderCraft puts no terms on it. MP4s are a patented format, so if you sell your films, read [H.264 and patents](#h264-and-patents).

**What's next:** more detailed furniture and trees, and lighting a scene with its own sky picture.

Something looks wrong, or you have an idea? [Open an issue](https://github.com/jasonsutter87/rendercraft/issues).

## For developers

RenderCraft also works from a terminal, and AI assistants can use it over MCP. [docs/developers.md](docs/developers.md) has that, and how to build it yourself.

## H.264 and patents

RenderCraft's code is [MIT licensed](LICENSE), and that covers the code. It doesn't cover patents held by others.

An `.mp4` can be saved two ways, chosen beside **MP4 video**. **AV1** is patent-free the world over, encoded by [`rav1e`](https://github.com/xiph/rav1e), which is built into RenderCraft — nothing to fetch, and it saves on any computer. **H.264** plays on every phone, computer and app, but it's a patented format and RenderCraft carries no encoder for it: it uses the one your operating system already provides — VideoToolbox on macOS, Media Foundation on Windows, and the system's own `ffmpeg` on Linux (install it with your package manager; AV1 and GIFs need nothing). Whoever ships the OS has settled what's owed for that encoder.

If you take the H.264 part ([`src/video.rs`](src/video.rs), [`src/codec.rs`](src/codec.rs)) into your own project, finding out whether you need a patent license is up to you, and so are the risk and any fees. We don't encourage using it in something you make money from without looking into that first. This is a warning, not another condition on the licence.

Making pictures, videos and GIFs with RenderCraft doesn't put you under any of RenderCraft's own terms: what you make is yours.

## Credits

Furniture: SketchCraft Warehouse, CC0. Surface pictures: [ambientCG](https://ambientcg.com), CC0. Type: Hanken Grotesk, SIL Open Font License.
The raccoon is drawn by [`brand/raccoon.py`](brand/raccoon.py), in the hand of SketchCraft's beaver.
