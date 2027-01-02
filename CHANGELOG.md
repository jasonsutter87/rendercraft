# Changelog

## Unreleased

- **Help › About thanks the sponsors**, who pay for the code signing of all the Craft apps: Alvaro Celis, Clark Wray, Endi Rabbit, yangtzu520, Evan Witek, and those who'd rather stay private. Thank you!
- **Faster pictures**: light that would hardly show is given up sooner. A house among trees is as clean in about three quarters of the time.
- **Quicker while you drag**: when you move a light, a thing or a slider, the picture keeps up better, in light that's nearly right. The real light comes in when you let go.
- Rooms lit by lamps at night are as bright as they should be. They were about a tenth too dark.
- **Watercolor, your way.** Four sliders under **Look** when the picture is painted: **Lines**, **Wash**, **Color** and **Texture**. Commands have the same as `paint`.
- **A new example: a house in the Fabulous Forties.** SketchCraft's two-story townhouse as a storybook Tudor on a street like Sacramento's, with its garden, big street trees and neighbors. It's on the first screen and in the **File** menu, beside the living room.
- **Far haze**, a slider under **Daylight**: how much trees, hills and houses far off fade into the air. Turn it down to keep their colors rich. Commands have it as `far_haze`.
- **Woods and borders** on the Props page: **Put it in the woods** surrounds a house with trees in one click. The **Foreground**, the **Middle** and the **Background** each have a forest, a shrub border or both, with **Density**, **Clumping** and **Size**. Nothing grows on paths or in the house. Commands have it as `woods`.
- **Thirds**, a switch under **Camera**: lines over the picture to compose by, in the shape that will be saved. They're never in a saved picture or video.
- **SketchCraft can show what you make of its model.** A picture or film saved here, of a model that came with **Open in RenderCraft**, is listed for SketchCraft, which shows it with that model. Only where the file is gets written down, on this computer. This needs the next SketchCraft.
- **Send materials to SketchCraft**, in the Edit menu: the colors, finish, metal, glass and glow you changed here go back to the model in SketchCraft, which shows what would change and makes it one step you can undo, only after you say yes. Nothing is written to the model's file from here. Water, glass that bends light and names you gave stay here. This needs the next SketchCraft.

## 0.3.3

### A new window

- The picture fills the window, and everything else floats over it.
- **The library is a strip along the bottom.** It stays open while you work, with search, kinds and a picture of each thing. **In the scene** beside it lists what you've added.
- **Settings are on the right** (or the left, or in a window of their own), in parts that fold and stay folded: **Camera**, **Daylight**, **Look**, **File** and **Live picture**.
- Hide what you don't need: **L** for the library, **S** for the settings, **H** for both. **R** goes from one view to the next, and **/** searches the library.
- **Put down several**: pick something in the library, then click as many places as you like. **Done** or Esc stops. You see each thing under the pointer before it's placed, and each is one step to undo.
- **Drag from the library** into the picture to place one.
- **Click anything in the picture to change it**, whichever page is open: a wall shows its material, a lamp its brightness, a tree its size. Click the sky, or press Esc, for the picture's own settings.
- **Turn and resize in the picture**: a prop that's picked has a handle on its ring to turn it, and one at its corner to make it bigger or smaller. Hold Shift for even steps. Its settings come first on the **Props** page.
- **Delete** or **Backspace** takes away what's picked in the scene.
- **Undo**, **Redo**, **Picture | Video** and **Save** are at the top. How saving goes shows in a corner of the picture.
- **Video** has its settings in one place: camera moves, timing, sunrise to night, breeze and the file. The strip is the timeline, one click from the library.
- **Open a model** and the example room are in the **File** menu.

### Watercolor

- **Realistic | Watercolor | Sketch** at the top left of the picture. **Watercolor** is the rendered picture as if it were painted: flat washes of color, and dark lines round the model.
- Pictures, panoramas and videos are saved in it too. In commands it's `watercolor: true`, and on the command line `--watercolor`.

### New
- Windows: an installer beside the `.zip`. It asks for no administrator, puts RenderCraft in the Start menu, and it can be removed again under Settings › Apps. Your lights and settings stay. The copy it installs updates itself like the one from the `.zip`.
- Linux: a `.deb` (Ubuntu, Debian, Mint) and an `.rpm` (Fedora, openSUSE) beside the `.tar.gz` and the AppImage. RenderCraft doesn't write over a copy that came as a package: it tells you when there's a new version, and how to put it in.
- `rendercraft --version`.
- Opens `.glb` and `.gltf` models, with their pictures, how rough and metal they are, bumps, glass and glow. A `.gltf` has to have its pictures and shapes inside it: if they are in files beside it, save it as `.glb`.
- Opens `.dxf` drawings that have surfaces in them (3D faces, closed outlines, hatches). A drawing of only loose lines has nothing to light, and it says so.
- **Photographed skies**, under **Sky and weather**: pick one of six (clear midday, partly cloudy, overcast, golden hour, dusk, night) or your own `.hdr` file, and it lights the scene in place of the sun. **Turn** it, and set how strongly it lights the scene (**Light**) and how bright it looks behind it (**Behind**) apart. The six are by Poly Haven (CC0). Each comes from polyhaven.com the first time you pick it, and is only used if it's the very file we chose; after that it's on your computer. It's kept per model, and the model's file is left alone. On the command line, `--sky` and `--sky-turn`; in the commands, `sky`, `sky_turn`, `sky_light` and `sky_behind`. (#84)
- **Cover a surface**, on the **Props** page: pick a lawn, a meadow, groundcover or a forest floor, and click a surface of the model. It's covered to its edges, whatever its outline, and up and down slopes, but not under floors or anything else less than 2.5 m overhead. Set how thick and how tall it grows, or arrange it another way. In the commands, `cover`. Lawns you had stay as they are. (#85)
- **Pines and hedges**, on the **Props** page: an old pine with a bare trunk, a young one, and a clipped hedge. **Plant along a path**: click the places a row goes past, and choose what's in it, how far apart, how uneven, and how much the plants differ in turn and size. Each stands on the ground under it, and a hedge follows a slope from end to end. In the commands, `rows`. (#86)
- **Hills and mountains** round the model, on the **Props** page: a hill, a ridge, a mountain, a volcano or a crater, or your own height map from a grayscale picture. Set the turn, width, height and how softly the edge meets the ground; the steep parts are rock, and the rest grass or bare earth. Props, rows of trees and planting stand on them, and go along when you change them. In the commands, `terrain`. (#87)
- **A library** of everything you can put in a scene, with a picture of each: skies, plants, planting, terrain, people, furniture and materials. It's the strip along the bottom of the window; **View › Library…** (⌘L, or Ctrl+L) goes to its search. Type a few letters, press Enter or click one, then click in the picture where it goes. (#88)
- **A list of what's in the scene**, on the **Props** page: every prop, row, covered surface, lawn, hill and light you've added, with a search box. Pick one to set it, type its exact position, turn and size, hide it for now, duplicate it or remove it. (#89)
- **Undo and redo**, in the new **Edit** menu, which says what will be undone (⌘Z and ⇧⌘Z, or Ctrl+Z and Ctrl+Shift+Z or Ctrl+Y). They cover everything you add or change: lights, props, planting, terrain, materials, decals, the sky, the look, saved views and the film. Dragging something, or pulling a slider, is one step, and moving the camera isn't a step. (#92)
- **Scene files**: **File › Save scene as…** puts everything you added in RenderCraft in one `.rendercraft` file, with the pictures, height maps and skies it uses, and the model too if you like. **File › Open scene…** (or dropping it on the window) opens it, on this computer or another. If the model isn't in it or beside it, it asks where it is. The file doesn't say where anything was on your computer. In the commands, `save_scene`, and `open_model` opens one; on the command line, `rendercraft NAME.rendercraft -o picture.png`. (#93)
- **Your own models in the library**: **Add your own…**, on the **Props** page or in the library, takes a model file of any kind RenderCraft opens. Stand it up, say what it was drawn in, give it a name, and place it like any other prop. It stays in the library with a picture until you take it out, and goes along in a scene file. In the commands, a prop can have a `file`. (#94)
- **Work with an assistant** in the open window: switch it on in the **Edit** menu, and an AI assistant can see the scene and change it with you. Each change shows straight away and can be undone. The top bar says so while one is connected, with a button that stops it. It's off until you switch it on, and only programs on your own computer can connect. (#91)
- **Edit › Edit in SketchCraft** goes from the picture back to the model: SketchCraft comes to the front with it. (#96)
- **Solid glass**: a vase, a bottle or a glass block bends light, and its color deepens with how thick it is. It's picked by itself for closed, thick shapes, and **Solid glass** on the **Materials** page changes it. Windows are drawn as before. (#95)
- **SketchCraft's landscapes and plants** open here: Coast, Countryside and Mountains, in RenderCraft's own version, and pines, shrubs, maple, rocks and moss in full detail, each where it stands. Lamps set in lumens and kelvin are as bright and as warm as they say. If a model has something RenderCraft doesn't know, it says so. The landscapes and plants are by @rsiqueira in SketchCraft. (#90)
- **Frosted glass** is frosted: glass with **Finish** turned down (or a material called frosted) blurs what's behind it. (#95)

### Fixed
- If something goes wrong while a model is opened or drawn, RenderCraft says so and carries on. It used to stop answering until it was started again.
- A model file made to do harm could keep RenderCraft busy for good when it was opened, or use up the computer's memory. Scenes with a camera that no lens could have aren't opened.
- A prop, material or sky you changed while making a film with light points is still there when you go back to the picture. It used to go back to how it was before you started the film.
- A lawn that isn't at full thickness is as thin all over. It used to show light and dark squares.
- Trees in the sketch look like trees: whole trunks and full crowns, and pines are pines. They used to float, with bits of brown on the ground under them. A hedge is a green block.
- The panel beside the picture keeps its margin on both sides. With **My views** open (or **Location**, or **Save several views**) everything in it was pushed against the left edge, and the button ran up to the right one.
- The **Props** tab no longer lies partly under the panel's ••• button.
- A scene or model from someone else can't ask for more grass, or more models of its own, than a computer can hold.
- Mac: giving up a video halfway could crash RenderCraft.
- **Work with an assistant** says what an assistant's tools can do outside the window, and with the switch off.
- What a plugin or a model says is printed in a terminal without control characters.

### Changed
- American spelling throughout: color, meter, gray. In the commands it's now `color`; `colour` still works, and `scene_info` gives both.

## 0.3.2

### New
- **Plugins**: small JavaScript programs that run sandboxed and can only do commands, to do the same thing over and over, like a picture of every view by day, dusk and night. A plugin is a folder (`plugin.json` and `main.js`) or one `.js` file in RenderCraft's `plugins` folder, or one you name. `rendercraft plugins` lists them, `rendercraft plugin NAME --input key=value` runs one, and an assistant has `plugins` and `run_plugin`. A plugin has no files, network, processes or environment of its own; its commands get the same checks as any others; its own running is stopped after 10 seconds, its memory at 64 MB, and what it asks for at 500 commands. Two come to try, in `plugins/`: `every-view` and `try-finishes`. How to write one: docs/PLUGINS.md. (#46)
- `rendercraft serve`: commands from standard input as they come, one a line of JSON, each answered with a line of JSON. One that goes wrong gets an `"ok": false` and what to put right, and the next is done (a script stops at the first). Nothing listens on the network. (#46)
- `scene_info`, a command and an assistant's tool: what a model has that a picture can be changed by, its materials with their colour and finish, the ready-made ones, its lights and views, how big it is. (#46)
- `materials` in `render_picture` and `make_film`: make a surface another material for that picture, by a ready-made one from the shelf (`"ready": "Brass"`) or by colour, gloss, metal, glass, glow and water. The model's file is left alone. (#46)
- **Props**: people, trees, plants and furniture to put in the picture beside the model. On the new **Props** page, pick one and click where it goes; drag it in the picture to move it, turn it, or make it bigger or smaller. They're lit, reflected and shadowed like the rest, kept per model on your computer, and the model's file is left alone. In the commands, `props`. (#16)
- **Grass** over the ground, on the same page: how thick, how long, how far it goes, and small plants among it. It doesn't come up through floors. In the commands, `grass`. (#17)
- **Save walkthrough**, beside the 360° panorama: one web page that walks between several places. Tick the views you want under **Save several views** (the model's, and ones you saved), press the button, and open the file in any browser, on a phone, or in a headset's browser. It has a 360° picture from each place and a ring toward every other place, in the direction it really lies and with north the same way in all of them; look at a ring and wait (or click, tap, press the trigger or Enter) and the picture dips to dark and comes back there. It never slides, which is what makes people ill. A place with a wall in the way has no ring, but every place is in the list (button **Places**, or the key P). It works from the keyboard, says where you are to a screen reader, keeps names as plain text, works offline (nothing is fetched) and holds one picture at a time in memory. Up to 12 places. It is not live: each place is a picture, and drawing as you look around in a headset isn't there. On the command line, `--walkthrough` with `--view` (said again for each) or `--view all`, `--stand X,Y,Z` for a spot of your own and `--pano-height`; in the commands, `make_walkthrough`. (#25)
- **People who walk and plants that move**, in a video: pick a person on the **Props** page, press **Walk in the video** and click where to go; **Breeze in the video** moves trees, shrubs and grass. A picture still shows everyone standing still. In the commands, `walk` and `pace` on a prop, and `breeze`. (#24)

### Fixed
- The 360° panorama's web page showed the world the wrong way round (left was right): the picture is drawn with its left side to the right of where the camera looks, and the page read it the other way. A panorama page saved before this needs saving again.

## 0.3.1

### New
- **Light fittings with a real shape**: a light can be a **Fitting** as well as all round or a spotlight. Pick a downlight, a narrow spot or a wall washer, or read a maker's IES file (LM-63) to light as their fitting does, and aim it like a spotlight. In the commands, `profile` on a light: `"downlight"`, `"spot"`, `"wall_wash"`, an IES file, or `"none"`. (#28)
- **Groups of lights**, a light mix: put lights in a named group (**Group** in a light's settings), then turn each group up, down, off, warmer, cooler or to one colour from the list of lights. In the commands, `light_groups`. (#29)
- **Decals**: lay a picture on a surface, like a sign, a logo or a poster (**Add a decal** under the materials, then click where it goes). It takes the light there like the surface does, and where a PNG is see-through the surface shows. Make it wider, turn it, move it or remove it; the model is left as it was. In the commands, `decals`. (#32)
- **Caustics**: rippled water throws a moving net of bright lines on what's under it, from the sun and from lamps, without adding any light. Set how strong with **Caustics** on water (100% as real water does it; off for none). Glass doesn't focus light into a spot yet: in RenderCraft it's a thin sheet that doesn't bend light. (#38)
- **Cut through the model** under **Views**: a section, to see inside. **From above** slices the model at a height you slide (a plan with the furniture in it); **From the front** takes away what's between you and a plane, as far in as you slide. Walls and floors that are cut are filled in, so they read as solid; the model itself isn't changed. The cut is kept with the view, the sketch view cuts the same, and `--cut-above 1.5` / `cut_above` do a plan from the command line and the commands. (#35)
- **Save the passes too**, under the picture's size and quality: beside the picture, an OpenEXR of its light before the film look (high range, linear, for finishing in another program) with depth (Z), normals, colour (albedo) and material and object ids in it; and plain pictures of the depth, the normals, the materials and the things, for programs that don't read EXR. `--passes` on the command line, `passes` in the commands. (#36)
- **Behind the model**, in the Scene panel: what shows where the camera sees open sky. **Nothing (see-through)** saves a .png you can lay over anything; **A colour** puts a plain one behind; **A picture** puts a photo behind, filling the frame, for a quick photomontage. The sky still lights the scene and is still seen in reflections and through windows, and the edges against it stay clean. Kept per model; films and 360° panoramas keep the sky. `--backdrop clear`, `--backdrop '#ffffff'` or `--backdrop photo.jpg` on the command line, and `backdrop` in the commands. (#34)
- **Shape** under the view's **Width**: **Walls upright** keeps tall things from leaning however you tip the camera (two-point perspective, like a shifted lens), and **Flat (no perspective)** draws a plan or an elevation, where things are as big far off as near. The shape stays as you move between views, and works in saved pictures, films, `--shape upright` / `--shape flat` on the command line, and `shape` in the commands. (#22)
- A shelf of ready-made materials in the **Materials** panel: brick, woods, concrete, stone, metals, fabric, tile, paint, glass and water. Pick a surface, click one to put it on, then tweak it with the usual sliders; **Use the model's own** takes it off. (#31)
- Depth of field. In **Views**, **Click what's sharp**, then click in the picture: that is in focus, and the rest falls out of focus as far as the **Blur** slider says (it starts at a gentle amount the first time). **Reset** puts the sharp place back where the camera looks. It is kept with a saved view, carried through a film (what's sharp slides from one moment to the next), and saved with the picture. `render_picture` and `make_film` take `blur` (0 to 100) and `focus` (metres) for an assistant or a script. (#21)
- Saved views. **My views**, under **Views**: type a name and **Save this view** to keep where the camera is, click it to go back, and rename or delete it from the dots beside it. They are kept per model on your computer (the model's file isn't touched), can be ticked in **Save several views**, put in a film with **Put in the film** (the camera is there at the moment you are at), and used by name as `view` in `render_picture` and `make_film`. (#23)
- Commands: everything RenderCraft can do without a window is now a JSON command like `{"cmd": "render_picture", "model": "room.sketchcraft", "save_to": "a.png"}`, shared by the assistant's tools and the command line. `rendercraft run script.jsonl` (or `-` for what's typed in) does a file of them, one a line, and stops at the first that goes wrong with its line number; `rendercraft commands` lists them; the assistant gets a `run` tool for a list in one go. See docs/COMMANDS.md. The first step towards plugins. (#46)
- The real sun for a model that says where it is. If the SketchCraft model has a location (and which way north is), the sun in **Time of day** is the real one for that place, at a **Date** and a **Time** you choose (today at 13:00 to begin with), turned by the model's north. **Day** is 13:00, **Dusk** the time that day when the sun is as low as dusk is here, and **Night** when it is as dark as night. **Find a good spot**, or moving the sun by hand, steps away from the real sun, and **Use the real sun** brings it back. A model with no location says **No location set** and works as before. Thanks to SketchCraft for saving it. (SketchCraft #841)
- **Location** in the Scene panel: type or paste a latitude and longitude (like `-23.5614, -46.6559`) and which way north is, to give a model a place, or a different one than its file has. It's kept per model on your computer and the model's file is never written to; **Use the model's location** goes back. If the file's own location changes later, the file's wins again. On the command line, `--date 2026-06-21 --time 15:30` draws with the real sun for the model's place (and says so if it has none); `render_picture` and `make_film` take `date` and `clock` for an assistant. (SketchCraft #841)
- Save several views at once. Under **Views**, **Save several views** lets you tick the views you want and press one button: a folder is asked for once, and each view is saved as a picture named after it, with the progress shown and a **Stop** that keeps the ones already done. Nothing there is written over (a clash gets a number). It is lit as it is now, so set **Day** or **Dusk** first for a before and after. On the command line, `--view all` does the same into a folder. (#40)
- Films feel less mechanical. A film starts and stops gently by default, and **Easing** on the timeline lets you choose **Even**, **Soft** or **Smooth**. **Hold** makes everything stand still for half a second, a second or two, while what comes after waits. An .mp4 can be 24, 30 or 60 pictures a second (in the video controls, or `--fps` and `--ease` on the command line). Films you saved before are exactly as they were. (#39)
- **Help › About RenderCraft** (on a Mac, **RenderCraft › About RenderCraft**): the version, the links, and a thank-you to everyone who has written code for RenderCraft — read from the project's history when the app is built, so nobody is left off by hand.
- A model that carries its own sky — an HDRI made in SketchCraft — is lit by it: the light, the reflections and what you see through the windows all come from the picture of the sky. Thanks to @rsiqueira. (#49, #15)
- A model that brings its own sky (an HDRI) now says so in the **Weather** section, with a **The model's own sky** switch: on, the model's sky lights the scene and the weather buttons step aside; off, the sky and its weather are set here as for any other model. Kept per model. (#50)
- **Live picture** settings, in the Scene panel: stop the picture on the screen at the number of samples you choose (say 15, for a quick look), and/or after a number of seconds (say 8) — whichever comes first — and the **Rendering** sign counts towards it. They're kept between runs, and only change the picture on the screen; saved pictures and films still use Draft, Good or Best.
- **Redraw when the model is saved**: a model you open in RenderCraft is now watched, so saving in SketchUp draws the picture again with your lights, materials and view kept. It's on by default and can be turned off in the same section. (`--follow` still works from the command line.)
- Size, shape and print. **Picture size** now has 21:9, 3:2, 4:3, square, portrait (4:5) and tall (9:16) beside the usual sizes, **Custom size** (any width and height) and **Print size**: pick a sheet (A5, A4, A3, A2, Letter, Legal, Tabloid, 4 × 6 or 8 × 10 in), tall or wide, and the dots an inch, and the picture is made that many pixels and says its dots an inch (in a PNG or a JPEG, which can now be saved from the window too) so it prints at the size of the sheet. A picture can be up to 8192 pixels across and 36 million in all; a bigger ask is made smaller in its shape and says so. On the command line: `--size 1920x1080` or `--size square`, `--print A4 --landscape --dpi 300`; for an assistant, `size` or `print`, `landscape` and `dpi`. (#33)
- Quality. Draft, Good, Better, Best and Finest (512 samples) for a picture or a film, and **Custom**: as many samples as you say. `--quality best` on the command line, `quality` for an assistant. (#37)
- Graphics card. If the computer has more than one, **Graphics card** in the Scene panel lets you choose which draws (it's used from the next time RenderCraft opens; if it's gone, the fastest is used). `rendercraft gpus` lists them, `--gpu NAME` (or `RENDERCRAFT_GPU`, which commands and assistants can use) picks one. (#37)
- A queue of saves. While a picture, video, panorama or set of views is being saved, **Save another picture** (or video) sets more going: they wait their turn, each shows its name, how far the one at work has come, and a **Cancel**; **Stop this one** and **Stop all** stop the one at work, or everything. What you change meanwhile is for the next one you set going. (#37)

### Changed
- **Haze** sends light on mostly the way it was going, as dust and mist do: shafts of sun through a window and the beams of lamps and spotlights are brighter looking toward their light, and the air off to the side is clearer. The slider says what it's for. (#30)
- **Help › About** on a build that isn't a release says so after the version, with its commit (*Version 0.3.0 + development (abc1234)*), so a test build isn't taken for the release.
- The controls are no longer locked while a picture, video or panorama is being saved: change the lights, materials, weather or the film timeline as you like. The save keeps the settings it started with; what you change shows in the sketch view meanwhile, and in the realistic one when the save is done. Opening another model and starting another save still wait.

### Fixed
- Safer with files named by others (an assistant, a script, a shared setup): saving passes never writes over files that weren't made just then, files to read must be ordinary files of a sensible size on this computer (not a pipe, a device or another computer's share), and numbers are checked before they're used.
- Several things asked of the picture-making thread while a picture was being saved could be lost; now all of them are done once it's saved.
- On Windows the picture is now made with Microsoft's newer shader compiler (DXC), built into the program, instead of the old one Windows has, which got the sky lighting wrong and could hang. (#51)

## 0.3.0

### New
- A 360 panorama you can share. **Save 360° panorama** from where the camera stands writes a single web page — the picture is inside it, so there's nothing to fetch — that you open to look all the way around by dragging, by moving a phone, or in a VR headset. No account, just a file.
- Sky and weather, in a new **Weather** section of the Scene panel: **Clear**, **A few clouds**, **Cloudy** or **Overcast**. The sky and the light in the scene both change to match — clear brings crisp warm sun and sharp shadows, overcast a soft flat grey with no harsh shadows — and the clouds drift in a film.
- Water. Turn any flat surface — a pool, a pond, a lake — into water from the **Materials** panel: a **Water** switch makes it see-through and reflective, and a **Ripples** slider takes it from still to choppy. The colour tints its depth, and in a film the ripples drift, so reflections move.
- Look controls to finish a picture, in a new **Look** section of the Scene panel: **Warmth** to cool or warm it, **Contrast** to flatten or add punch, and a gentle **Bloom** that glows off the bright spots — windows, lamps, candles. Nothing is baked into the scene; set a slider to the middle and the picture is exactly as it was.
- Materials you can click and change. Pick a surface in the picture, or from the new **Materials** list beside **Lights**, and make it matte or glossy, metal, see-through like glass or water, a colour of your own, or set it to glow. Each can be renamed, and it's remembered per model on your computer — the model's own file is left alone.
- A menu bar: **File**, **View** and **Help**, plus the usual **RenderCraft** and **Window** menus on a Mac. Open, save a picture, video or 360° panorama, put the panels back, make everything bigger or smaller, check for updates, or report a problem, with the keys you'd expect (⌘O, ⌘S, ⇧⌘S, ⌘+, ⌘−, ⌘0; Ctrl on Windows and Linux). It's the system's own menu on macOS and Windows.
- You can see the picture being made: while the realistic view is still getting better after you stop moving, a **Rendering 42%** sign with a spinner sits in the corner of the picture, and goes when it's done. (#53)

### Changed
- On Windows, updating from inside the app now brings the files that come with RenderCraft too, not only `RenderCraft.exe`, so later versions can ship what they need beside it.
- **Check for updates** says so when you already have the newest version.

## 0.2.1

### New
- Linux: the app also comes as an AppImage, with update metadata, so managers like AppManager and AppImageUpdate can spot a new release and fetch only what changed.

### Changed
- MP4s can be saved as AV1 (patent-free, built in, nothing to fetch) or H.264, chosen beside MP4 video. H.264 uses the encoder your system already has — VideoToolbox on macOS, Media Foundation on Windows, `ffmpeg` on Linux — so RenderCraft bundles and fetches nothing patented.

## 0.2.0

### New
- A new look, light and dark, with a raccoon.
- A sketch to look around in, as quick as SketchCraft; the real picture comes when you stop.
- Day, dusk and night, and the sun dragged across the sky.
- Lights: a list of every one, with names of your own. Each can be on or off, warm or cool, brighter, or a colour. Add bulbs, spotlights and glowing panels, and haze to see the beams in.
- Video: camera moves, sunrise to night, and lights that change, as MP4 or GIF.
- Panels that go on either side, hide, or move to another screen.
- It can be used without a mouse: Tab goes from one thing to the next, and the arrows look around the picture, move the sun and go along a film. Enter puts a new light in the middle of the picture, and F2 renames one.
- Screen readers (VoiceOver, Narrator, NVDA, Orca) are told what everything is and how it's set, and when a picture is saved or something goes wrong.
- Everything can be made bigger or smaller with Ctrl or Cmd and + or -, and stays that way.
- A model is lit as you left it.
- Opened from SketchCraft, a model that changes there is taken in here, and your lights and video stay. (The button comes with a SketchCraft release.)
- It works from a terminal, and over MCP for AI assistants.
- Newer versions are put in with a click.
- Names in Chinese, Japanese, Korean, Thai and Lao.

### Changed
- MP4s can be saved as AV1 (patent-free, built in, nothing to fetch) or H.264, chosen beside MP4 video. H.264 uses the encoder your system already has — VideoToolbox on macOS, Media Foundation on Windows, `ffmpeg` on Linux — so RenderCraft bundles and fetches nothing patented.

### Security
- **Updates**: a new version is only put in if it's signed with a key that isn't on GitHub, and is the version it says it is. Getting into the project's account isn't enough to send you one.
- **Updates**: one is only taken from RenderCraft's own releases, over HTTPS, and only if its SHA-256 matches. An older version is never put in.
- **Updates**: it's unpacked in a new folder that only you can open.
- **Updates**: the new version takes the old one's place in one step (Mac and Linux), and the old one is kept until the new one has started.
- **Updates**: a release whose tag isn't the app's own version can't be built.
- **Opening files**: a small file that turns into an enormous model is refused: parts that hold themselves, copies of copies, and packed data that swells. So is one that takes more than two minutes, or has more than a million triangles.
- **Opening files**: big models open several times faster, as what things are called is worked out once and not for every triangle.
- **Opening files**: names in a model are cut at 200 characters, so a small file with enormous names can't hang RenderCraft.
- **Opening files**: only an ordinary file is opened, so a pipe or a folder with a model's name can't make it wait forever.
- **Opening files**: what's wrong with a broken file is said in 400 characters at most, instead of repeating what's in it.
- **Opening files**: a model that's followed is taken in once it's done changing, and not over and over while it's written.
- **Saving**: a picture or film only gets its name once it's whole. A save that's broken off leaves what was there, and a link can't send it to another file.
- **Saving**: in a terminal, nothing is written over without `--replace`, and a name has to end in a kind that's made (`-o notes.txt` was turned into a video).
- **Kept lights and films**: a damaged file is left alone instead of being believed.
- **AI assistants**: they can only write over pictures and films they made in the same session, never over yours.
- **AI assistants**: a film that would take days, and a message without end, are refused.
