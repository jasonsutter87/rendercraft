# Changelog

## 0.2.0

### New
- A new look, light and dark, with a raccoon.
- A sketch to look around in, as quick as SketchCraft; the real picture comes when you stop.
- Day, dusk and night, and the sun dragged across the sky.
- Lights: a list of every one, with names of your own. Each can be on or off, warm or cool, brighter, or a colour. Add bulbs, spotlights and glowing panels, and haze to see the beams in.
- Video: camera moves, sunrise to night, and lights that change, as MP4 or GIF.
- Panels that go on either side, hide, or move to another screen.
- A model is lit as you left it.
- Opened from SketchCraft, a model that changes there is taken in here, and your lights and video stay. (The button comes with a SketchCraft release.)
- It works from a terminal, and over MCP for AI assistants.
- Newer versions are put in with a click.
- Names in Chinese, Japanese, Korean, Thai and Lao.

### Changed
- MP4s are written by Cisco's OpenH264, which is fetched from Cisco the first time you save one. It can be turned off, beside MP4 video.

### Security
- **Updates**: an update is only taken from RenderCraft's own releases on GitHub, over HTTPS, and only if its SHA-256 matches; an older version is never put in, and if anything goes wrong the one you have stays.
- **Updates**: it's unpacked in a folder that nobody else can have made beforehand.
- **Updates**: a release whose tag isn't the app's own version can't be built.
- **Video**: Cisco's encoder is only used if its SHA-256 is the one this version knows, and it's checked again every time.
- **Opening files**: names in a model are cut at 200 characters, so a small file with enormous names can't hang RenderCraft.
- **Opening files**: only an ordinary file is opened, so a pipe or a folder with a model's name can't make it wait forever.
- **Opening files**: what's wrong with a broken file is said in 400 characters at most, instead of repeating what's in it.
- **AI assistants**: without `replace`, nothing is written through a link either, even one that leads nowhere yet.
- **Opening files**: a `.sketchcraft` model is now checked the same way as `.skp`, `.fbx` and `.obj` -- a component that contains itself, or that would explode into billions of copies, is refused instead of hanging the renderer.
- **Opening files**: a model file is read only up to a sane size, so a tiny file can't be crafted to exhaust memory.
- **Saving a picture or film**: the name has to end in a kind that's actually written (a mistyped `-o notes.txt` no longer turns the file into a video), and a file that's already there is kept unless you pass `--replace`.
- **Saving a picture or film**: every write goes to a fresh, unguessable file beside the target and is then renamed into place, so a planted link can't redirect it onto one of your files, and an interrupted save never leaves a half-written one.
- **AI assistants**: a film can't be asked for at a size, length and quality that would tie up the renderer indefinitely.
