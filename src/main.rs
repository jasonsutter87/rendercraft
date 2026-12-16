// (a window shouldn't bring a console along on Windows)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod build;
#[allow(dead_code)]
mod denoise;
mod look;
mod materials;
mod model;
mod rooms;
mod soften;
mod studio;
mod style;
mod sun;
mod surfaces;
mod trace;
mod window;

use anyhow::{bail, Context, Result};
use glam::DVec3;
use std::path::PathBuf;
use std::time::Instant;
use studio::Stage;
use trace::{Card, Light};

const HELP: &str = "rendercraft                         opens the window
rendercraft <model> --window        with a model in it
rendercraft <model> [options]       draws a picture without one (.sketchcraft, .skp, .fbx, .obj)

  -o picture.png        where to put it (beside the model if you don't say)
  --view NAME           a view saved in the model (the first one if you don't say)
  --eye X,Y,Z --target X,Y,Z --fov DEGREES    or your own (metres)
  --size 1280x720
  --samples 32          more is slower and has less grain
  --sun DIRECTION,HEIGHT    degrees from north, and above the horizon (if you don't say, it finds a good
                        place: through a window, indoors)
  --exposure 1          2 is twice as bright as it would be, 0.5 half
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
    dark: bool,
    bare: bool,
    window: bool,
}

fn numbers<T: std::str::FromStr + Copy + Default, const N: usize>(flag: &str, text: &str) -> Result<[T; N]> {
    let parts: Vec<T> = text.split([',', 'x']).map(|p| p.trim().parse().ok()).collect::<Option<_>>().unwrap_or_default();
    parts.try_into().ok().with_context(|| format!("{flag} takes {N} number{}, not \"{text}\"", if N == 1 { "" } else { "s" }))
}

fn args() -> Result<Args> {
    let mut a = Args { model: PathBuf::new(), out: None, view: None, eye: None, target: None, fov: None, size: [1280, 720], samples: 32, sun: None, exposure: 1.0, dark: false, bare: false, window: false };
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
            "--no-lamps" => a.dark = true,
            "--no-ceiling" => a.bare = true,
            "--window" => a.window = true,
            "-h" | "--help" => bail!("{HELP}"),
            _ if arg.starts_with('-') => bail!("there is no {arg}\n\n{HELP}"),
            _ => a.model = arg.into(),
        }
    }
    a.size = a.size.map(|s| s.clamp(16, 8192));
    Ok(a)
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
    let mut light = Light { lamps: !a.dark, ..Default::default() };
    light.sun = match a.sun {
        Some([direction, height]) => sun::toward(direction, height),
        None => {
            let p = sun::place(scene, &camera, a.size[0] as f32 / a.size[1] as f32);
            let direction = p.sun.x.atan2(p.sun.y).to_degrees().rem_euclid(360.0);
            println!("{}: --sun {direction:.0},{:.0}", if p.indoors { "indoors, with the sun coming in" } else { "outdoors" }, p.sun.z.asin().to_degrees());
            p.sun
        }
    };
    let t = Instant::now();
    let exposure = studio::meter(&card, up, &camera, &light, a.size)?;
    let mut job = card.start(up, &camera, &light, &studio::shot(a.size, exposure))?;
    job.add(a.samples.max(1))?;
    let out = a.out.unwrap_or_else(|| a.model.with_extension("png"));
    studio::develop(&job.sums()?, a.exposure, None).save(&out).with_context(|| format!("couldn't write {}", out.display()))?;
    println!("{} in {:.0} s", out.display(), t.elapsed().as_secs_f32());
    Ok(())
}

fn run() -> Result<()> {
    let a = args()?;
    if a.window || a.model.as_os_str().is_empty() {
        return window::open((!a.model.as_os_str().is_empty()).then_some(a.model));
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
