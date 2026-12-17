// (a window shouldn't bring a console along on Windows)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod build;
mod codec;
#[allow(dead_code)]
mod denoise;
mod film;
mod look;
mod materials;
mod mcp;
mod model;
mod rooms;
mod safe;
mod setup;
mod sketch;
mod steady;
mod soften;
mod studio;
mod style;
mod sun;
mod surfaces;
mod trace;
mod update;
mod video;
mod window;

use anyhow::{bail, ensure, Context, Result};
use glam::DVec3;
use std::path::PathBuf;
use std::time::Instant;
use studio::Stage;
use trace::{Card, Light};

const HELP: &str = "rendercraft                         opens the window
rendercraft <model> --window        with a model in it; with --follow, it's taken in again when the file changes
rendercraft mcp                     for an assistant to work with, over MCP
rendercraft <model> [options]       draws a picture without one (.sketchcraft, .skp, .fbx, .obj)

  -o picture.png        where to put it (beside the model if you don't say)
  --replace             let -o overwrite a file that's already there
  --view NAME           a view saved in the model (the first one if you don't say)
  --eye X,Y,Z --target X,Y,Z --fov DEGREES    or your own (metres)
  --size 1280x720
  --samples 32          more is slower and has less grain
  --sun DIRECTION,HEIGHT    degrees from north, and above the horizon (if you don't say, it finds a good
                        place: through a window, indoors). Below it, -4 is dusk and -14 night
  --exposure 1          2 is twice as bright as it would be, 0.5 half
  --move NAME           makes a film instead (-o film.mp4 or .gif): pan-left, pan-right, tilt-up, tilt-down,
                        track-left, track-right, push-in, pull-back or go-round
  --day                 a film of a day going by, which may have a move in it too
  --seconds 5           how long the film is
  --no-lamps            by daylight only
  --no-ceiling          leave a room open if it was drawn without a ceiling";

struct Args {
    model: PathBuf,
    out: Option<PathBuf>,
    view: Option<String>,
    eye: Option<[f64; 3]>,
    target: Option<[f64; 3]>,
    fov: Option<f32>,
    size: [u32; 2],
    samples: u32,
    sun: Option<[f32; 2]>,
    exposure: f32,
    how: Option<film::Move>,
    day: bool,
    seconds: f32,
    dark: bool,
    bare: bool,
    window: bool,
    /// take the model in again whenever its file changes
    follow: bool,
    /// let -o overwrite a file that is already there
    replace: bool,
}

fn numbers<T: std::str::FromStr + Copy + Default, const N: usize>(flag: &str, text: &str) -> Result<[T; N]> {
    let parts: Vec<T> = text.split([',', 'x']).map(|p| p.trim().parse().ok()).collect::<Option<_>>().unwrap_or_default();
    parts.try_into().ok().with_context(|| format!("{flag} takes {N} number{}, not \"{text}\"", if N == 1 { "" } else { "s" }))
}

fn args() -> Result<Args> {
    let mut a = Args { model: PathBuf::new(), out: None, view: None, eye: None, target: None, fov: None, size: [1280, 720], samples: 32, sun: None, exposure: 1.0, how: None, day: false, seconds: 5.0, dark: false, bare: false, window: false, follow: false, replace: false };
    let mut given = std::env::args().skip(1);
    while let Some(arg) = given.next() {
        let mut value = || given.next().with_context(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "-o" | "--out" => a.out = Some(value()?.into()),
            "--view" => a.view = Some(value()?),
            "--eye" => a.eye = Some(numbers(&arg, &value()?)?),
            "--target" => a.target = Some(numbers(&arg, &value()?)?),
            "--fov" => a.fov = Some(numbers::<_, 1>(&arg, &value()?)?[0]),
            "--size" => a.size = numbers(&arg, &value()?)?,
            "--samples" => a.samples = numbers::<_, 1>(&arg, &value()?)?[0],
            "--sun" => a.sun = Some(numbers(&arg, &value()?)?),
            "--exposure" => a.exposure = numbers::<_, 1>(&arg, &value()?)?[0],
            "--move" => {
                let name = value()?;
                a.how = Some(film::named(&name).with_context(|| format!("there is no move called \"{name}\""))?);
            }
            "--day" => a.day = true,
            "--seconds" => a.seconds = numbers::<_, 1>(&arg, &value()?)?[0],
            "--no-lamps" => a.dark = true,
            "--no-ceiling" => a.bare = true,
            "--window" => a.window = true,
            "--follow" => a.follow = true,
            "--replace" => a.replace = true,
            "-h" | "--help" => bail!("{HELP}"),
            _ if arg.starts_with('-') => bail!("there is no {arg}\n\n{HELP}"),
            _ => a.model = arg.into(),
        }
    }
    a.size = a.size.map(|s| s.clamp(16, 8192));
    Ok(a)
}

/// Refuse to write where the user didn't mean to (BURN1T-001): the name has to end in a kind we write, and
/// an `-o` path that already points at something is only overwritten with `--replace` -- so a mistyped name
/// can't quietly turn someone's notes.txt into an mp4, or clobber a file they wanted to keep.
fn may_write(to: &std::path::Path, named: bool, replace: bool, kinds: &[&str]) -> Result<()> {
    let ext = to.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
    ensure!(ext.as_deref().is_some_and(|e| kinds.contains(&e)), "{} should end in {}", to.display(), kinds.iter().map(|k| format!(".{k}")).collect::<Vec<_>>().join(" or "));
    if named && to.symlink_metadata().is_ok() {
        ensure!(replace, "{} already exists -- add --replace to write over it", to.display());
    }
    Ok(())
}

fn draw(a: Args) -> Result<()> {
    let t = Instant::now();
    let card = Card::open()?;
    let stage = Stage::open(&card, &a.model, a.eye)?;
    println!("{} triangles on {}, ready in {:.1} s", stage.scene.bvh.tris.len(), card.name, t.elapsed().as_secs_f32());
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

    let (scene, up) = stage.seen(&camera, !a.bare);
    let [direction, height] = a.sun.unwrap_or_else(|| {
        let p = sun::place(scene, &camera, a.size[0] as f32 / a.size[1] as f32);
        let at = sun::where_is(p.sun);
        println!("{}: --sun {:.0},{:.0}", if p.indoors { "indoors, with the sun coming in" } else { "outdoors" }, at[0], at[1]);
        at
    });
    if a.how.is_some() || a.day {
        let setup = setup::Setup { sun: [direction, height], brighter: a.exposure.log2(), lamps: !a.dark, ..Default::default() };
        let mut film = film::Film { length: a.seconds.clamp(film::SHORTEST, film::LONGEST), ..Default::default() };
        if let Some(how) = a.how {
            film.go(camera.clone(), how, |p, d| scene.bvh.hit(p, d).map_or(f32::MAX, |h| h.0));
        }
        if a.day {
            film.day(&setup);
        }
        let to = a.out.clone().unwrap_or_else(|| a.model.with_extension("mp4"));
        may_write(&to, a.out.is_some(), a.replace, &["mp4", "gif"])?;
        let take = studio::Take { film, camera, setup, ceiling: !a.bare, size: a.size.map(|s| s & !1), samples: a.samples.max(1), to };
        let t = Instant::now();
        studio::shoot(&card, &stage, &take, |_, _, _| true)?;
        println!("{}: {} pictures in {:.0} s", take.to.display(), take.frames(), t.elapsed().as_secs_f32());
        return Ok(());
    }
    let light = Light { lamps: !a.dark, ..sun::light(direction, height) };
    let t = Instant::now();
    let by = studio::meter(&card, up, &camera, &light, a.size)?;
    let mut job = card.start(up, &camera, &light, &studio::shot(a.size, by.exposure))?;
    job.add(a.samples.max(1))?;
    let out = a.out.clone().unwrap_or_else(|| a.model.with_extension("png"));
    may_write(&out, a.out.is_some(), a.replace, &["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff"])?;
    studio::develop(&job.sums()?, a.exposure, light.dark, None).save(&out).with_context(|| format!("couldn't write {}", out.display()))?;
    println!("{} in {:.0} s", out.display(), t.elapsed().as_secs_f32());
    Ok(())
}

fn run() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        return mcp::run();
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
        eprintln!("{e:#}");
        // opened by a double click, there is nowhere to read that
        if std::env::args().len() == 1 {
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("RenderCraft couldn't start").set_description(format!("{e:#}")).show();
        }
        std::process::exit(1);
    }
}
