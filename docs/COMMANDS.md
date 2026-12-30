# Commands

Everything RenderCraft can do without a window is a **command**: a small piece of JSON with its name in `cmd` and the rest as what it needs.

```json
{"cmd": "render_picture", "model": "scene/room.sketchcraft", "view": "Sofa", "save_to": "sofa.png"}
```

The assistant's tools (`rendercraft mcp`), scripts (`rendercraft run`), `rendercraft serve` and plugins all go through the same commands, so what one can do, all can. The names and arguments are the ones the assistant's tools have always had. Lengths are meters, z is up, y is north.

## The list

```
rendercraft commands
```

prints each command with its arguments, what they are for and which are needed. From a script or a plugin, `{"cmd": "commands"}` gives the same as JSON. The commands today:

- `open_model`: opens a model and says its views (the model's, and the ones saved in the window: `"saved": true`), lights, size, a good sun and where it says it is.
- `scene_info`: what the model has that a picture can be changed by: its materials (by the names `materials` takes, with color, kind and finish), the ready-made materials, its lights and views, how many things and triangles it has, and how big it is. Opens `"model"` if it's given, else says it of the one open.
- `render_picture`: draws a picture, of the model said in `"model"` or else the one opened last. It is kept if `save_to` says where (.png or .jpg); add `"image": true` to have a small copy sent back in the answer.
- `make_film`: starts a film (.mp4 or .gif) and answers at once while it works on.
- `make_walkthrough`: a web page of 360° panoramas from several places, linked by rings, to walk through on a computer, a phone or in a headset's browser (see below). It answers when it's done.
- `save_scene`: the model with what you ask for (the same words as `render_picture`) as one `.rendercraft` file, which opens in the window and in `open_model`, on any computer. `"with_model": false` leaves the model out: then it has to be beside the scene. When a scene is open, pictures and films start from what's in it: `props`, `lights` and other lists are added to, and the rest is replaced by what you say. `make_film` with no move, day, points or `seconds` makes the scene's own film.
- `film_status`, `stop_film`: how far the film is, or give it up (nothing is kept).
- `wait_film`: for scripts: waits until the film is done.
- `plugins`, `run_plugin`: list the installed plugins, or run one by its `"name"` with its `"inputs"` (see [PLUGINS.md](PLUGINS.md)).
- `commands`: the list.

## Walkthroughs

`make_walkthrough` takes the places as `views` (names of the model's views or of ones saved in the window; `"all"` is every one, and is what's used if you name none), and `places`: `[{ "eye": [x, y, z], "name": "Hall" }]`, a spot to stand looking north (a model with a single view needs one of these). `save_to` ends in .html. It takes the lights and the real sun like `render_picture`, and `samples` or `quality` (16 samples if not said) for each place, and `height`: 512, 1024 (if not said) or 2048, the pixels tall of each panorama. From 2 to 12 places, or 8 at 2048.

From the command line: `rendercraft room.sketchcraft --walkthrough --view all -o walk.html`, or `--view Sofa --view Door --stand 3,2,1.6 --pano-height 2048`.

The page is one file with the pictures inside, and fetches nothing. A ring stands where the other place really is, seen from here, and north is the same way in every picture; a place with a wall in the way has no ring but is always in the list of places. You go by looking at a ring and waiting (a headset without a controller), the trigger, a click or a tap, or Enter on the keyboard; the picture dips to dark and comes back, it never slides. It is not live: each place is a picture, so there's nothing to draw while you look around. Eyes stay where the view was saved.

## Size, print and quality

`render_picture` and `make_film` take `size` (`[1920, 1080]`) and `samples`, or `quality`, a name for how clean it is: `draft` (8 samples), `good` (32), `better` (64), `best` (128) or `finest` (512); `samples` wins if both are said. A picture can be up to 8192 pixels across and 36 million in all (a bigger one is made smaller, in its shape, and the answer says so); a film up to 4096 across.

`render_picture` also takes `print`: a sheet to print on (`"A4"`, `"Letter"`, ...; see `commands` for the list), with `landscape` (upright if not said) and `dpi` (300 if not said), in place of `size`. The picture is that many pixels, and a .png or .jpg says its dots an inch, so it prints at the size of the sheet. The answer has the `dpi`. A film has no paper size.

Which graphics card is used is not a command: set `RENDERCRAFT_GPU` to its name (or part of it; `rendercraft gpus` lists them) before RenderCraft starts. If it isn't found the usual one is used.

## Views and focus

`view` takes the name of one of the model's views, or one saved in the window (**My views**), whichever there is, capitals don't matter. A view saved with a blur and a sharp place keeps them. `blur` (0 to 100) and `focus` (meters from the camera) set depth of field: the picture is sharp at `focus` (where the camera looks, if not said) and soft in front and behind, as much as `blur` says. They are in `camera_points` too, and a film moves smoothly from one to the other.

```
{"cmd": "render_picture", "view": "By the sofa", "blur": 40, "focus": 2.5, "save_to": "sofa-soft.png"}
```

## Lights, decals and what's saved beside

- A light in `lights` or `add_lights` can take `profile`, a real fitting's shape of light: `"downlight"`, `"spot"`, `"wall_wash"`, the path of an IES file, or `"none"`. It points along `aim`, or straight down.
- `light_groups` sets lights together: `[{"name": "Reading", "lights": ["Floor lamp", "Table lamp"], "brightness": 1, "color": "#ffd2a0"}]`. Also `on` and `kelvin`. A group's setting goes on top of each light's own.
- `decals` lays pictures on surfaces: `[{"picture": "sign.png", "at": [3, 4.5, 1.9], "width": 1.2, "turn": 8}]`. It goes onto the surface nearest `at` (within half a meter), unless `facing` says which way it faces.
- `materials` makes a surface another material, for that picture only: `[{"name": "oak floor", "ready": "Walnut"}]`, or `[{"name": "#bfd1d4", "color": "#a03020", "rough": 0.2, "metal": 0}]`. `name` is one of those `scene_info` lists (capitals don't matter). `ready` starts from a ready-made material on the shelf (`scene_info` lists them: "Brass", "Light oak", "Clear glass", "Still water", ...), and `color`, `rough` (0 glossy to 1 matte), `metal` (0 to 1), `glass` (`rough` above 0.15 frosts it), `solid` (glass that bends light, like a vase, or `false` for a thin pane; if not said, the shape tells), `glow`, `ripple` (0 to 1: water) and `caustics` change it from there. What's not said is as the model has it. In a film, say `materials` beside `camera_points`, not inside a `light_points` entry.
- `props` places things from the library beside the model: `[{"kind": "armchair", "at": [3, 2, 0], "turn": 30, "scale": 1}]`. `at` is where it stands. At `turn` 0 its front is to the south (-y). `commands` lists the kinds; the ones a person added themselves go by their names (`your_props` in `scene_info`). In place of `kind`, `"file": "car.glb"` places a model file of any kind RenderCraft opens, with `units` (`cm`, `mm`, `in`, `ft`; guessed if not said) and `up` (`y` if it comes out lying down). The ground outside is at the third number of `from` in what `open_model` says, which is often a little below the floor (-0.1 in the sample room).
- `grass` covers level ground between two corners: `[{"from": [-10, -10, 0], "to": [15, 12, 0], "thick": 1, "tall": 1, "plants": 0.1}]`. It leaves out where the model stands.
- `cover` grows something over a surface of the model, whatever its outline, up and down slopes: `[{"at": [2, -6, 0.4], "mix": "meadow", "thick": 1, "tall": 1, "seed": 0}]`. `at` is any place on it, and `mix` is `"lawn"`, `"meadow"`, `"groundcover"` or `"forest"`.
- `rows` plants along paths, each plant on the ground under it: `[{"path": [[-12, 3, 0], [3, 10, 0]], "kinds": ["tree-pine", "tree-pine-young"], "spacing": 4, "uneven": 0.5, "aside": 0.8, "turned": 1, "size": 1, "sizes": 0.3, "seed": 0}]`. A row of only `"hedge"` goes from end to end without gaps.
- `terrain` puts hills and mountains round the model: `[{"form": "mountain", "at": [250, 1500, 0], "wide": 1600, "tall": 480, "turn": 0, "soft": 0.5, "earth": false, "seed": 0}]`. `form` is `"hill"`, `"ridge"`, `"mountain"`, `"volcano"`, `"crater"`, or `"map"` with a `"file"`: a grayscale PNG or JPEG, black for low, north at its top. Props, rows and covers given places on the open ground stand on the hill that's there.
- `woods` plants trees and shrubs in the layers of the picture, set out from where its camera is: `[{"layer": "background", "mix": "forest", "density": 0.75, "clumping": 0.5, "size": 1, "seed": 0}]`. `layer` is `"foreground"` (close to the camera, at the sides), `"middle"` (round what it looks at) or `"background"` (behind that), and `mix` is `"forest"` or `"shrub_border"`. They grow on open ground, lawns and soil: not on paths, in the house or up against its walls.
- In a film, a person can `walk`: `{"kind": "person-man", "at": [0, -4, -0.1], "walk": [[4, -4, -0.1], [4, -8, -0.1]], "pace": 1.3}`, and `"breeze": 0.5` moves plants and grass. A picture shows them standing still.
- `sky` lights the scene with a photographed sky in place of the sun: `"clear"`, `"clouds"`, `"overcast"`, `"golden"`, `"dusk"`, `"night"` (by Poly Haven, fetched from polyhaven.com the first time one is used) or the path of a `.hdr` file. `sky_turn` turns it (degrees), `sky_light` is how strongly it lights and `sky_behind` how bright it looks (0 to 4, 1 as it is).
- `far_haze` is how much things far off fade into the air: 100 as usual, 0 not at all. (`haze` is smoke close by, which shows beams.)
- `watercolor: true` makes a picture or a film look painted: flat washes of color, and dark lines round the model. `paint` says how: `{"lines": 0.5, "wash": 1.5, "color": 1.2, "texture": 1}`, each from 0 (none) to 2, and 1 as usual.
- `backdrop` (`"clear"`, `"#rrggbb"` or a picture) is what shows where the sky would be, and `passes: true` saves the passes beside the picture ("<name> passes.exr", "<name> depth.png", ...).
- Files these name are read only if they're ordinary files on this computer, of a sensible size. Passes never write over a file that wasn't made in the same run, as with `save_to`.

```
{"cmd": "render_picture", "time": "night", "add_lights": [{"kind": "spotlight", "at": [3, 4.3, 2.2], "profile": "wall_wash"}], "save_to": "wash.png"}
```

## Answers and trouble

An answer is a JSON object, for example `render_picture` says `{"message": "Saved sofa.png. The sun is at 120, 35.", "sun": [120, 35], "saved": "sofa.png", "size": [1280, 720]}`. Something that goes wrong is said in plain words, saying what to do about it. A file is never written over unless you say `"replace": true`, and then only if it was made in the same run.

## Scripts

```
rendercraft run script.jsonl
rendercraft run -            # commands typed or piped in
```

One command a line. Blank lines, and lines that start with `//`, are skipped. Each answer is printed as one line of JSON. The first command that goes wrong stops the script with the line number (`line 4: ...`) and a non-zero exit. A film still being made when the script ends is waited for.

An example, that opens a model and saves two pictures:

```
// two pictures of the room
{"cmd": "open_model", "model": "scene/room.sketchcraft"}
{"cmd": "render_picture", "view": "Sofa", "time": "day", "samples": 64, "save_to": "room-day.png"}
{"cmd": "render_picture", "view": "Sofa", "time": "night", "samples": 64, "save_to": "room-night.png"}
```

## Serving

```
rendercraft serve
```

takes commands as they're typed or piped in, one JSON object a line (blank lines and lines that start with `//` are skipped), and answers every one with a line of JSON: the command's answer with `"ok": true` added, or `{"ok": false, "error": "..."}` saying in plain words what to put right. Unlike `run -`, it carries on after a command that goes wrong, so another program can keep one RenderCraft going (the model stays open) and send it commands for as long as it likes. It ends when its input does, and waits for a film still being made. It works over standard input and output only: nothing listens on the network.

```
{"cmd": "open_model", "model": "scene/room.sketchcraft"}
{"cmd": "render_picture", "view": "Attic"}
{"ok": false, "error": "there is no view called \"Attic\"; there is: Sofa, ..."}
```

## Plugins

`plugins` lists the plugins that are installed; `run_plugin` runs one: `{"cmd": "run_plugin", "name": "every-view", "inputs": {"model": "scene/room.sketchcraft", "folder": "views"}}` answers with what the plugin returned (`result`), what it logged (`log`) and how many commands it did. A plugin can't use `plugins` or `run_plugin` itself. From a terminal: `rendercraft plugins`, `rendercraft plugin every-view --input model=scene/room.sketchcraft`. How they work and are written: [PLUGINS.md](PLUGINS.md).

## From an assistant

### In the open window

`rendercraft mcp` has three more tools, for the scene that's open in the window: `window_scene` says what's in it, `change_window` changes it (it takes what `render_picture` does to the camera, light, materials and props, and `remove_props`, `remove_lights` and `restore_materials`), and `see_window` gives the picture. They work only while **Edit › Work with an assistant** is switched on. It's off to begin with, and off again when RenderCraft closes. Each change shows straight away and is one step in **Edit › Undo**. They can't save files, open models or name a file to read.

While it's on, the window listens on 127.0.0.1 only, for one assistant at a time. The port and a secret, new each time, are in a file only you can read (`assistant.json`, in RenderCraft's own folder), and both ends have to prove they know it.

The MCP tools are the commands (`open_model`, `scene_info`, `render_picture`, `make_film`, `make_walkthrough`, `film_status`, `stop_film`, `plugins`, `run_plugin`) and one more, `run`, which takes `{"commands": [ {"cmd": ...}, ... ]}`, does them in order, and answers with the list of answers. It stops at the first one that goes wrong, and says which (`command 2 (make_film) went wrong, after 1 done: ...`). Pictures come back only for a command that says `"image": true`. `wait_film` isn't for it: an assistant asks `film_status`.
