// (a window shouldn't bring a console along on Windows)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod build;
mod codec;
mod commands;
mod cover;
mod land;
mod contributors;
#[allow(dead_code)]
mod denoise;
mod film;
mod gltf;
mod link;
mod look;
mod materials;
mod mcp;
mod model;
mod output;
mod own;
mod pano;
mod passes;
mod place;
mod plugin;
mod props;
mod rooms;
mod rows;
mod safe;
mod scene_file;
mod scenery;
mod setup;
mod skies;
mod shapes;
mod sketch;
mod solid;
mod steady;
mod soften;
mod studio;
mod style;
mod sun;
mod surfaces;
mod trace;
mod update;
mod views;
mod video;
mod walk;
mod walkthrough;
mod watercolor;
mod weather;
mod woods;
mod window;

use anyhow::{bail, ensure, Context, Result};
use glam::DVec3;
use std::path::{Path, PathBuf};
use std::time::Instant;
use studio::Stage;
use trace::{Card, Light};

const HELP: &str = "rendercraft                         opens the window
rendercraft <model> --window        with a model in it; with --follow, it's taken in again when the file changes
rendercraft mcp                     for an assistant to work with, over MCP
rendercraft run script.jsonl        does the commands in a file, one a line (- for what's typed in)
rendercraft serve                   takes commands as they're typed or piped in, a line of JSON each, and answers each with a line
                                    (one that goes wrong is answered too, and it carries on; nothing listens on the network)
rendercraft commands                lists the commands and what they take (docs/COMMANDS.md)
rendercraft plugins [PATH...]       lists the plugins (JavaScript that runs sandboxed and can only do commands) in RenderCraft's
                                    plugins folder, and those you name
rendercraft plugin NAME|PATH [--input key=value ...]    runs one, by its name there or by the path of its folder or .js file
rendercraft gpus                    lists the graphics cards here, to choose one with --gpu
rendercraft --version               says which version this is
rendercraft <model> [options]       draws a picture without one (.sketchcraft, .skp, .fbx, .obj, .glb, .gltf, .dxf)

rendercraft NAME.rendercraft        the same for a scene that was saved in the window, as it was left; with -o film.mp4 (or .gif)
                                    the film that's in it. --view, --sun and the like go on top

  -o picture.png        where to put it (beside the model if you don't say)
  --replace             write over a file that's there
  --view NAME           a view saved in the model (the first one if you don't say)
  --view all            a picture of every view, into the folder -o names (a folder beside the model if
                        you don't say), each called after its view
  --eye X,Y,Z --target X,Y,Z --fov DEGREES    or your own (meters)
  --walkthrough         makes a walkthrough instead: one web page of 360 panoramas from several places, with
                        rings to go from one to the next, for a computer, a phone or a headset's browser
                        (-o walk.html). The places are every view, or each --view NAME you give (--view can be
                        said again and again), and each --stand X,Y,Z (the eye, in meters; again and again)
  --pano-height 1024    how tall each panorama is: 512, 1024 or 2048 (a walkthrough has up to 12 places, or 8 at 2048)
  --cut-above 1.5       a section: everything above that height (meters) is cut away, to look in from above
  --shape upright       walls stay upright however the camera tips; flat: no perspective (plans,
                        elevations); usual is as the eye sees
  --size 1280x720       or square, portrait, landscape, 4:3, 3:2, 16:9, 21:9, 4:5 or 9:16 (up to 8192 across and
                        36 million pixels in all; a bigger one is made smaller, in its shape)
  --print A4            makes it the size of a sheet to print on (A5 A4 A3 A2 Letter Legal Tabloid, \"Photo 4x6 in\",
                        \"Photo 8x10 in\") instead of --size, and says the dots an inch in the file; upright unless
                        you add --landscape
  --dpi 300             dots an inch for --print (36 to 1200)
  --samples 32          more is slower and has less grain
  --quality NAME        or by name: draft (8 samples), good (32), better (64), best (128) or finest (512)
  --gpu NAME            which graphics card to use, if there is more than one (or say it in RENDERCRAFT_GPU); if
                        it isn't found the usual one is used
  --sun DIRECTION,HEIGHT    degrees from north, and above the horizon (if you don't say, it finds a good
                        place: through a window, indoors). Below it, -4 is dusk and -14 night
  --date 2026-06-21     the real sun, for the place the model says it's at, on that day (today if you only
  --time 15:30          give a time); the time is 13:00 if you only give a date. A model without a place has
                        no real sun: it says so. --sun, if given, is used instead
  --sky NAME            a photographed sky to light it with, in place of the sun: clear, clouds, overcast, golden, dusk
                        or night (by Poly Haven; fetched from polyhaven.com the first time), or your own .hdr file
  --sky-turn 90         turns that sky, in degrees, anticlockwise from above
  --exposure 1          2 is twice as bright as it would be, 0.5 half
  --passes              also save the picture's passes beside it: an OpenEXR of the light before the film
                        curve with depth (Z), normals, color and material and object ids; and pictures of
                        the depth, the normals and the ids
  --watercolor          as if it were painted: flat washes of color, and dark lines round the model
  --backdrop clear      what's behind the model where the sky would be: clear (see-through, a .png),
                        a color like '#ffffff', or a picture's file (the sky still lights it)
  --move NAME           makes a film instead (-o film.mp4 or .gif): pan-left, pan-right, tilt-up, tilt-down,
                        track-left, track-right, push-in, pull-back or go-round
  --day                 a film of a day going by, which may have a move in it too
  --seconds 5           how long the film is
  --ease NAME           how a film starts and stops: smooth (the usual), soft or even
  --fps 24              pictures a second in an .mp4: 24, 30 or 60 (a .gif keeps its own)
  --av1                 pack an .mp4 as AV1 (patent-free, smaller); the default is H.264, which plays everywhere
  --no-lamps            by daylight only
  --no-ceiling          leave a room open if it was drawn without a ceiling";

struct Args {
    model: PathBuf,
    out: Option<PathBuf>,
    view: Option<String>,
    /// every --view said, for a walkthrough
    views: Vec<String>,
    walkthrough: bool,
    stand: Vec<[f32; 3]>,
    pano_height: u32,
    eye: Option<[f64; 3]>,
    target: Option<[f64; 3]>,
    fov: Option<f32>,
    backdrop: look::Backdrop,
    passes: bool,
    watercolor: bool,
    shape: Option<trace::Shape>,
    cut_above: Option<f32>,
    size: [u32; 2],
    /// a sheet to print on, which way up, and the dots an inch, instead of a size
    print: Option<String>,
    landscape: Option<bool>,
    dpi: Option<u32>,
    samples: u32,
    sun: Option<[f32; 2]>,
    /// the day and the time of day (hours) for the real sun at the model's place
    date: Option<place::Date>,
    time: Option<f32>,
    sky: Option<skies::Sky>,
    sky_turn: f32,
    exposure: f32,
    how: Option<film::Move>,
    day: bool,
    seconds: f32,
    ease: f32,
    fps: f32,
    dark: bool,
    bare: bool,
    window: bool,
    /// take the model in again whenever its file changes
    follow: bool,
    /// write over a file that's there
    replace: bool,
    /// which encoder packs an .mp4
    codec: codec::Codec,
}

fn numbers<T: std::str::FromStr + Copy + Default, const N: usize>(flag: &str, text: &str) -> Result<[T; N]> {
    let parts: Vec<T> = text.split([',', 'x']).map(|p| p.trim().parse().ok()).collect::<Option<_>>().unwrap_or_default();
    parts.try_into().ok().with_context(|| format!("{flag} takes {N} number{}, not \"{text}\"", if N == 1 { "" } else { "s" }))
}

fn args() -> Result<Args> {
    let mut a = Args { model: PathBuf::new(), out: None, view: None, views: vec![], walkthrough: false, stand: vec![], pano_height: walk::USUAL_HEIGHT, eye: None, target: None, fov: None, backdrop: Default::default(), passes: false, watercolor: false, shape: None, cut_above: None, size: studio::DEFAULT_SIZE, print: None, landscape: None, dpi: None, samples: 32, sun: None, date: None, time: None, sky: None, sky_turn: 0.0, exposure: 1.0, how: None, day: false, seconds: 5.0, ease: 1.0, fps: film::FRAME_RATES[0], dark: false, bare: false, window: false, follow: false, replace: false, codec: codec::Codec::H264 };
    let mut given = std::env::args().skip(1);
    while let Some(arg) = given.next() {
        let mut value = || given.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "-o" | "--out" => a.out = Some(value()?.into()),
            "--view" => {
                let name = value()?;
                a.views.push(name.clone());
                a.view = Some(name);
            }
            "--walkthrough" => a.walkthrough = true,
            "--stand" => a.stand.push(numbers(&arg, &value()?)?),
            "--pano-height" => a.pano_height = numbers::<_, 1>(&arg, &value()?)?[0],
            "--eye" => a.eye = Some(numbers(&arg, &value()?)?),
            "--target" => a.target = Some(numbers(&arg, &value()?)?),
            "--fov" => a.fov = Some(numbers::<_, 1>(&arg, &value()?)?[0]),
            "--backdrop" => a.backdrop = look::Backdrop::parse(&value()?).map_err(anyhow::Error::msg)?,
            "--shape" => a.shape = Some(serde_json::from_value(serde_json::Value::String(value()?)).map_err(|_| anyhow::anyhow!("--shape is usual, upright or flat"))?),
            "--size" => a.size = output::shape(&value()?)?,
            "--print" => a.print = Some(value()?),
            "--landscape" => a.landscape = Some(true),
            "--dpi" => a.dpi = Some(numbers::<_, 1>(&arg, &value()?)?[0]),
            "--quality" => a.samples = output::quality(&value()?)?,
            "--gpu" => trace::prefer(Some(value()?)),
            "--samples" => a.samples = numbers::<_, 1>(&arg, &value()?)?[0],
            "--sun" => a.sun = Some(numbers(&arg, &value()?)?),
            "--date" => a.date = Some(place::Date::parse(&value()?).map_err(anyhow::Error::msg)?),
            "--time" => a.time = Some(place::parse_time(&value()?).map_err(anyhow::Error::msg)?),
            "--sky" => a.sky = Some(skies::Sky::new(skies::said(&value()?))),
            "--sky-turn" => a.sky_turn = numbers::<_, 1>(&arg, &value()?)?[0],
            "--exposure" => a.exposure = numbers::<_, 1>(&arg, &value()?)?[0],
            "--move" => {
                let name = value()?;
                a.how = Some(film::named(&name).with_context(|| format!("there is no move called \"{name}\""))?);
            }
            "--day" => a.day = true,
            "--seconds" => a.seconds = numbers::<_, 1>(&arg, &value()?)?[0],
            "--ease" => {
                let name = value()?;
                a.ease = film::eased(&name).with_context(|| format!("there is no \"{name}\" way to ease; there is: {}", film::EASES.map(|e| film::called(e.1)).join(", ")))?;
            }
            "--fps" => {
                a.fps = numbers::<_, 1>(&arg, &value()?)?[0];
                ensure!(film::FRAME_RATES.contains(&a.fps), "a film has 24, 30 or 60 pictures a second");
            }
            "--no-lamps" => a.dark = true,
            "--no-ceiling" => a.bare = true,
            "--av1" => a.codec = codec::Codec::Av1,
            "--window" => a.window = true,
            "--follow" => a.follow = true,
            "--replace" => a.replace = true,
            "--passes" => a.passes = true,
            "--watercolor" => a.watercolor = true,
            "--cut-above" => a.cut_above = Some(numbers::<_, 1>(&arg, &value()?)?[0]),
            "-h" | "--help" => bail!("{HELP}"),
            _ if arg.starts_with('-') => bail!("there is no {arg}\n\n{HELP}"),
            _ => a.model = arg.into(),
        }
    }
    if let Some(s) = &mut a.sky {
        s.turn = a.sky_turn;
        ensure!(s.sane(), "--sky-turn is a number of degrees, and --sky a file on this computer");
    }
    Ok(a)
}

/// The size it comes to, when everything about it is known: a size or a sheet to print on, within what can be made.
fn sized(a: &mut Args, filmed: bool) -> Result<()> {
    ensure!(!(filmed && a.print.is_some()), "a film has no paper size: --print is for a picture");
    let s = output::asked(a.print.is_none().then_some(a.size), a.print.as_deref(), a.landscape, a.dpi, a.size)?;
    if s.limited {
        eprintln!("that is more than can be made, so it is {} x {}", s.size[0], s.size[1]);
    }
    (a.size, a.dpi) = (s.size, s.dpi);
    Ok(())
}

/// What -o names has to be of a kind that's made here, and isn't written over unless that's meant: "-o notes.txt" is a slip.
/// Said before the work, which can take a while.
fn may_write(to: &Path, kinds: &[&str], replace: bool) -> Result<()> {
    ensure!(studio::is_kind(to, kinds), "{} should end in .{}", to.display(), kinds.join(" or ."));
    ensure!(replace || to.symlink_metadata().is_err(), "{} is there already; add --replace to write over it", to.display());
    Ok(())
}

/// The real sun, when a day or a time of day was asked for and the sun wasn't said: it needs a place, which only a model that
/// has one can give.
fn real_sun(a: &Args, location: Option<place::Spot>) -> Result<Option<[f32; 2]>> {
    if a.sun.is_some() || (a.date.is_none() && a.time.is_none()) {
        return Ok(None);
    }
    let Some(spot) = location else {
        bail!("{} doesn't say where it is, so there is no real sun to find for a date and time. Say where the sun is with --sun, or set a location in SketchCraft and save it again.", a.model.display())
    };
    let at = place::Place { file: Some(spot), ..Default::default() }.sun_on(a.date, a.time, place::local_offset()).context("no sun")?;
    let day = a.date.unwrap_or_else(place::Date::today);
    println!("the sun at {}, {} {}: --sun {:.0},{:.0}", spot.said(), day, place::clock(a.time.unwrap_or(13.0)), at[0], at[1]);
    Ok(Some(at))
}

/// Makes sure the sky that was asked for is here, before the work.
fn get_sky(a: &Args) -> Result<()> {
    a.sky.as_ref().map_or(Ok(()), |s| s.from.get())
}

/// Where the sun goes: as said, or somewhere good for this view.
fn sun_for(a: &Args, scene: &trace::Scene, camera: &trace::Camera) -> [f32; 2] {
    a.sun.unwrap_or_else(|| {
        let p = sun::place(scene, camera, a.size[0] as f32 / a.size[1] as f32);
        let at = sun::where_is(p.sun);
        println!("{}: --sun {:.0},{:.0}", if p.indoors { "indoors, with the sun coming in" } else { "outdoors" }, at[0], at[1]);
        at
    })
}

/// One picture, from `camera`, to `out`, with the sun where it's put.
fn still(card: &Card, stage: &Stage, a: &Args, camera: &trace::Camera, [direction, height]: [f32; 2], out: &Path) -> Result<()> {
    let up = stage.seen(camera, !a.bare).1;
    let mut light = Light { lamps: !a.dark, behind: !a.backdrop.is_sky(), ..sun::light(direction, height) };
    if let Some(s) = &a.sky {
        s.over(&mut light);
    }
    let t = Instant::now();
    let by = studio::meter(card, up, camera, &light, a.size)?;
    let mut job = card.start(up, camera, &light, &studio::shot(a.size, by.exposure))?;
    job.add(a.samples.max(1))?;
    let (sums, post) = (job.sums()?, look::Post { backdrop: a.backdrop.clone(), passes: a.passes, watercolor: a.watercolor, ..Default::default() });
    let scene = stage.seen(camera, !a.bare).0;
    studio::keep(&sums, a.exposure, light.dark, None, &post, &studio::develop(&sums, a.exposure, light.dark, None, &post), out, (a.replace, a.replace), (scene, &Default::default(), camera), a.dpi)?;
    println!("{} in {:.0} s", out.display(), t.elapsed().as_secs_f32());
    Ok(())
}

/// A picture of each view the model has, in a folder, named after the view.
fn every_view(card: &Card, stage: &Stage, a: &Args) -> Result<()> {
    let folder = a.out.clone().unwrap_or_else(|| a.model.with_file_name(format!("{} views", a.model.file_stem().unwrap_or_default().to_string_lossy())));
    let files = safe::view_files(&stage.views.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(), "png");
    // (said before the work, which can take a while)
    for f in &files {
        may_write(&folder.join(f), &["png"], a.replace)?;
    }
    std::fs::create_dir_all(&folder).with_context(|| format!("couldn't make {}", folder.display()))?;
    for ((_, camera), f) in stage.views.iter().zip(&files) {
        let mut camera = camera.clone();
        camera.fov = a.fov.unwrap_or(camera.fov);
        camera.shape = a.shape.unwrap_or(camera.shape);
        camera.cut = a.cut_above.map(|at| trace::Cut { toward: glam::Vec3::Z, at }).or(camera.cut);
        let sun = sun_for(a, stage.seen(&camera, !a.bare).0, &camera);
        still(card, stage, a, &camera, sun, &folder.join(f))?;
    }
    println!("{} pictures in {}", files.len(), folder.display());
    Ok(())
}

/// `--walkthrough`: a web page of panoramas from each place, linked.
fn walk_through(mut a: Args) -> Result<()> {
    ensure!(a.how.is_none() && !a.day, "a walkthrough is made of pictures, not a film");
    ensure!(a.eye.is_none() && a.target.is_none(), "--walkthrough takes its places from --view and --stand; --eye and --target are for one picture");
    let out = a.out.clone().unwrap_or_else(|| a.model.with_file_name(format!("{}-walkthrough.html", a.model.file_stem().unwrap_or_default().to_string_lossy())));
    may_write(&out, &["html"], a.replace)?;
    let t = Instant::now();
    get_sky(&a)?;
    let card = Card::open()?;
    let stage = Stage::open(&card, &a.model, None)?;
    if let Some(what) = scenery::Scenery::say(&stage.unknown) {
        eprintln!("{what}");
    }
    println!("{} triangles on {}, ready in {:.1} s", stage.scene.bvh.tris.len(), card.name, t.elapsed().as_secs_f32());
    a.sun = a.sun.or(real_sun(&a, stage.location)?);
    let stands: Vec<_> = a.stand.iter().map(|e| walkthrough::Stand { name: None, eye: glam::Vec3::from(*e) }).collect();
    let places = walkthrough::choose(&stage.views, &views::load(&a.model), &a.views, &stands)?;
    let first = places.first().map(|p| p.1.clone()).context("a walkthrough needs places")?;
    let [direction, height] = sun_for(&a, stage.seen(&first, !a.bare).0, &first);
    let setup = setup::Setup { sun: [direction, height], brighter: a.exposure.log2(), lamps: !a.dark, sky: a.sky.clone(), post: look::Post { watercolor: a.watercolor, ..Default::default() }, ..Default::default() };
    let walk = walkthrough::Walk { name: a.model.file_stem().unwrap_or_default().to_string_lossy().into_owned(), places, setup, ceiling: !a.bare, height: a.pano_height, samples: a.samples.max(1), to: out, replace: a.replace };
    walk.check()?;
    println!("{} places: {}", walk.places.len(), walk.places.iter().map(|p| safe::plain(&p.0)).collect::<Vec<_>>().join(", "));
    let t = Instant::now();
    walkthrough::make(&card, &stage, &walk, |_| true)?;
    println!("{}: {:.1} MB, in {:.0} s", walk.to.display(), std::fs::metadata(&walk.to).map_or(0, |m| m.len()) as f64 / 1e6, t.elapsed().as_secs_f32());
    Ok(())
}

/// A scene that was saved: a picture of it as it was left (or its film, if -o says .mp4 or .gif), with what's asked for on top.
fn draw_scene(mut a: Args) -> Result<()> {
    ensure!(!a.walkthrough && a.view.as_deref() != Some("all") && a.how.is_none() && !a.day, "a scene is drawn as a picture, or as the film that's in it: for a walkthrough, every view or a camera move, use the window or the commands");
    let out = a.out.clone().unwrap_or_else(|| a.model.with_extension("png"));
    let filmed = studio::is_kind(&out, &["mp4", "gif"]);
    may_write(&out, if filmed { &["mp4", "gif"] } else { &["png", "jpg", "jpeg"] }, a.replace)?;
    sized(&mut a, filmed)?;
    get_sky(&a)?;
    let o = scene_file::open(&a.model)?;
    if let Some(m) = scene_file::lacks(&o.missing) {
        eprintln!("{m}");
    }
    let model = o.model.with_context(|| format!("this scene's model, {}, isn't in it: put it beside the scene", o.called))?;
    let (kept, card) = (o.scene, Card::open()?);
    let stage = Stage::open(&card, &model, None)?;
    if let Some(what) = scenery::Scenery::say(&stage.unknown) {
        eprintln!("{what}");
    }
    let mut camera = match &a.view {
        Some(v) => views::find(&stage.views, &kept.mine, v).with_context(|| format!("there is no view called \"{v}\""))?.clone(),
        None => kept.camera.unwrap_or_else(|| stage.views[0].1.clone()),
    };
    camera.eye = a.eye.map_or(camera.eye, |p| DVec3::from(p).as_vec3());
    camera.target = a.target.map_or(camera.target, |p| DVec3::from(p).as_vec3());
    camera.fov = a.fov.unwrap_or(camera.fov);
    camera.shape = a.shape.unwrap_or(camera.shape);
    camera.cut = a.cut_above.map(|at| trace::Cut { toward: glam::Vec3::Z, at }).or(camera.cut);
    let sun = a.sun.or(real_sun(&a, stage.location)?);
    let mut setup = kept.setup;
    if let Some(s) = sun {
        (setup.sun, setup.sky) = (s, None);
    }
    setup.sky = a.sky.clone().or(setup.sky);
    setup.lamps &= !a.dark;
    setup.brighter += a.exposure.log2();
    setup.post.passes = a.passes;
    setup.post.watercolor |= a.watercolor;
    if !a.backdrop.is_sky() {
        setup.post.backdrop = a.backdrop.clone();
    }
    let (ceiling, samples, t) = (kept.ceiling && !a.bare, a.samples.max(1), Instant::now());
    if filmed {
        ensure!(!(kept.film.camera.is_empty() && kept.film.light.is_empty()), "there is no film in this scene");
        let take = studio::Take { film: kept.film, camera, setup, ceiling, size: a.size.map(|s| s & !1), samples, to: out, replace: a.replace, codec: a.codec };
        studio::shoot(&card, &stage, &take, |_, _, _| true)?;
        println!("{}: {} pictures in {:.0} s", take.to.display(), take.frames(), t.elapsed().as_secs_f32());
        return Ok(());
    }
    studio::still_kept(&card, &stage, &camera, &setup, ceiling, a.size, samples, Some((&out, a.replace, a.dpi)))?;
    println!("{} in {:.0} s", out.display(), t.elapsed().as_secs_f32());
    Ok(())
}

fn draw(mut a: Args) -> Result<()> {
    if scene_file::is_scene(&a.model) {
        return draw_scene(a);
    }
    if a.walkthrough {
        return walk_through(a);
    }
    let filmed = a.how.is_some() || a.day;
    let every = a.view.as_deref() == Some("all");
    sized(&mut a, filmed)?;
    ensure!(!(every && filmed), "--view all makes pictures; for a film, name a view");
    ensure!(!(every && (a.eye.is_some() || a.target.is_some())), "--view all takes each view as it is saved; --eye and --target are for one");
    let out = a.out.clone().unwrap_or_else(|| a.model.with_extension(if filmed { "mp4" } else { "png" }));
    if !every {
        may_write(&out, if filmed { &["mp4", "gif"] } else { &["png", "jpg", "jpeg"] }, a.replace)?;
    }
    let t = Instant::now();
    get_sky(&a)?;
    let card = Card::open()?;
    let stage = Stage::open(&card, &a.model, a.eye)?;
    if let Some(what) = scenery::Scenery::say(&stage.unknown) {
        eprintln!("{what}");
    }
    println!("{} triangles on {}, ready in {:.1} s", stage.scene.bvh.tris.len(), card.name, t.elapsed().as_secs_f32());
    a.sun = a.sun.or(real_sun(&a, stage.location)?);
    if every {
        return every_view(&card, &stage, &a);
    }
    let mut camera = match &a.view {
        Some(v) => match stage.views.iter().find(|x| x.0 == *v) {
            Some(x) => x.1.clone(),
            None => bail!("there is no view called \"{v}\" in this model; it has: {}", stage.views.iter().map(|v| v.0.as_str()).collect::<Vec<_>>().join(", ")),
        },
        None => stage.views[0].1.clone(),
    };
    camera.eye = a.eye.map_or(camera.eye, |p| DVec3::from(p).as_vec3());
    camera.target = a.target.map_or(camera.target, |p| DVec3::from(p).as_vec3());
    camera.fov = a.fov.unwrap_or(camera.fov);
    camera.shape = a.shape.unwrap_or(camera.shape);
    camera.cut = a.cut_above.map(|at| trace::Cut { toward: glam::Vec3::Z, at }).or(camera.cut);

    let scene = stage.seen(&camera, !a.bare).0;
    let [direction, height] = sun_for(&a, scene, &camera);
    if filmed {
        let setup = setup::Setup { sun: [direction, height], brighter: a.exposure.log2(), lamps: !a.dark, sky: a.sky.clone(), post: look::Post { watercolor: a.watercolor, ..Default::default() }, ..Default::default() };
        let mut film = film::Film { length: a.seconds.clamp(film::SHORTEST, film::LONGEST), ease: a.ease, fps: a.fps, ..Default::default() };
        if let Some(how) = a.how {
            film.go(camera.clone(), how, |p, d| scene.bvh.hit(p, d).map_or(f32::MAX, |h| h.0));
        }
        if a.day {
            film.day(&setup);
        }
        let take = studio::Take { film, camera, setup, ceiling: !a.bare, size: a.size.map(|s| s & !1), samples: a.samples.max(1), to: out, replace: a.replace, codec: a.codec };
        let t = Instant::now();
        studio::shoot(&card, &stage, &take, |_, _, _| true)?;
        println!("{}: {} pictures in {:.0} s", take.to.display(), take.frames(), t.elapsed().as_secs_f32());
        return Ok(());
    }
    still(&card, &stage, &a, &camera, [direction, height], &out)
}

/// `rendercraft serve`: commands from standard input, one a line, each answered; what goes wrong is answered too.
fn serve() -> Result<()> {
    let session = commands::Session::new();
    let done = commands::serve(std::io::stdin().lock(), &session, std::io::stdout().lock());
    // (a film still being made when the input ends is waited for, as `run` does)
    session.finish(done.is_ok());
    done
}

/// `rendercraft plugins [PATH...]`: what plugins there are, and what is wrong with any that can't be used.
fn list_plugins(named: &[String]) -> Result<()> {
    let (found, trouble) = plugin::all(&named.iter().map(PathBuf::from).collect::<Vec<_>>());
    println!("plugins are kept in {}", plugin::folder().map_or("(nowhere here)".into(), |f| f.display().to_string()));
    for p in &found {
        println!("\n{} {}: {}", p.manifest.name, safe::plain(&p.manifest.version), safe::plain(&p.manifest.description));
        for i in &p.manifest.inputs {
            let kind = match i.kind {
                plugin::Kind::Choice => safe::plain(&i.choices.join(" | ")),
                plugin::Kind::YesNo => "yes | no".into(),
                plugin::Kind::Number => "a number".into(),
                plugin::Kind::Text => "text".into(),
            };
            let (needed, usual) = (if i.required && i.default.is_none() { ", needed" } else { "" }, i.default.as_ref().map_or(String::new(), |d| format!(", usually {}", safe::plain(&d.to_string()))));
            println!("    --input {}=...  ({kind}{needed}{usual}){}", i.name, if i.help.is_empty() { String::new() } else { format!(": {}", safe::plain(&i.help)) });
        }
    }
    if found.is_empty() {
        println!("\nthere are none: put a folder (with plugin.json and main.js) or a .js file there, or name one: rendercraft plugins PATH");
    }
    for t in &trouble {
        eprintln!("\nnot usable: {}", safe::plain(t));
    }
    Ok(())
}

/// `rendercraft plugin NAME [--input key=value ...]`: the plugin's commands are done, and what it gave back is printed.
fn run_plugin(what: &str, words: &[String]) -> Result<()> {
    let (mut inputs, mut given) = (vec![], words.iter());
    while let Some(w) = given.next() {
        match w.as_str() {
            "--input" => inputs.push(given.next().context("--input needs key=value")?.clone()),
            other => bail!("there is no {other} for a plugin: it is --input key=value"),
        }
    }
    let (plugin, session) = (plugin::find(what)?, commands::Session::new());
    let said = session.run_plugin(&plugin, &plugin::said(&inputs)?);
    session.finish(said.is_ok());
    let said = said?;
    for line in said["log"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
        eprintln!("{}", safe::plain(line));
    }
    println!("{said}");
    Ok(())
}

/// `rendercraft run FILE`: the commands in it, one a line, each answered with a line of JSON.
fn run_script(from: &str) -> Result<()> {
    use std::io::BufReader;
    let session = commands::Session::new();
    let out = std::io::stdout().lock();
    let done = if from == "-" {
        commands::script(std::io::stdin().lock(), &session, out)
    } else {
        let file = std::fs::File::open(from).with_context(|| format!("there is no {from}"))?;
        commands::script(BufReader::new(file), &session, out)
    };
    // (a film still being made is waited for; after a failure it's given up)
    session.finish(done.is_ok());
    done
}

fn run() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return mcp::run();
    }
    match (std::env::args().nth(1).as_deref(), std::env::args().nth(2)) {
        (Some("commands"), _) => {
            print!("{}", commands::describe());
            return Ok(());
        }
        (Some("gpus"), _) => {
            let all = trace::cards();
            println!("{}", if all.is_empty() { "no graphics card was found".to_string() } else { all.join("\n") });
            return Ok(());
        }
        (Some("-V" | "--version"), _) => {
            println!("RenderCraft {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        (Some("serve"), _) => return serve(),
        (Some("plugins"), _) => return list_plugins(&std::env::args().skip(2).collect::<Vec<_>>()),
        (Some("plugin"), Some(what)) => return run_plugin(&what, &std::env::args().skip(3).collect::<Vec<_>>()),
        (Some("plugin"), None) => bail!("plugin needs the name of one (rendercraft plugins lists them), or the path of its folder or file: rendercraft plugin every-view --input folder=views"),
        (Some("run"), Some(from)) => return run_script(&from),
        (Some("run"), None) => bail!("run needs a file of commands, one a line (or - for what's typed in): rendercraft run script.jsonl"),
        _ => {}
    }
    let a = args()?;
    if a.window || a.model.as_os_str().is_empty() {
        return window::open((!a.model.as_os_str().is_empty()).then_some(a.model), a.follow);
    }
    draw(a)
}

/// Started from a Windows console, this prints to it.
#[cfg(windows)]
fn console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // SAFETY: takes a number and touches no memory of ours; without a console to attach to it only says so.
    unsafe { AttachConsole(PARENT) };
}

fn main() {
    #[cfg(windows)]
    console();
    if let Err(e) = run() {
        eprintln!("{}", safe::plain(&format!("{e:#}")));
        // opened by a double click, there is nowhere to read that
        if std::env::args().len() == 1 {
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("RenderCraft couldn't start").set_description(format!("{e:#}")).show();
        }
        std::process::exit(1);
    }
}
