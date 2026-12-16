mod build;
#[allow(dead_code)]
mod denoise;
mod look;
mod materials;
mod model;
mod soften;
mod sun;
mod surfaces;
mod trace;

use anyhow::{bail, Context, Result};
use glam::DVec3;
use sketchcraft::render::{camera_for, CameraSpec, RenderOpts};
use std::path::PathBuf;
use std::time::Instant;
use trace::{Camera, Card, Light, Shot};

const HELP: &str = "rendercraft <model.sketchcraft> [options]

  -o picture.png        where to put it (beside the model if you don't say)
  --view NAME           a view saved in the model (the first one if you don't say)
  --eye X,Y,Z --target X,Y,Z --fov DEGREES    or your own (metres)
  --size 1280x720
  --samples 256         more is slower and has less grain
  --sun DIRECTION,HEIGHT    degrees from north, and above the horizon (if you don't say, it finds a good
                        place: through a window, indoors)
  --exposure 1          2 is twice as bright as it would be, 0.5 half";

struct Args {
    model: PathBuf,
    out: Option<PathBuf>,
    view: Option<String>,
    eye: Option<[f64; 3]>,
    target: Option<[f64; 3]>,
    fov: Option<f64>,
    size: [u32; 2],
    samples: u32,
    sun: Option<[f32; 2]>,
    exposure: f32,
}

fn numbers<T: std::str::FromStr + Copy + Default, const N: usize>(flag: &str, text: &str) -> Result<[T; N]> {
    let parts: Vec<T> = text.split([',', 'x']).map(|p| p.trim().parse().ok()).collect::<Option<_>>().unwrap_or_default();
    parts.try_into().ok().with_context(|| format!("{flag} takes {N} number{}, not \"{text}\"", if N == 1 { "" } else { "s" }))
}

fn args() -> Result<Args> {
    let mut a = Args { model: PathBuf::new(), out: None, view: None, eye: None, target: None, fov: None, size: [1280, 720], samples: 256, sun: None, exposure: 1.0 };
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
            "-h" | "--help" => bail!("{HELP}"),
            _ if arg.starts_with('-') => bail!("there is no {arg}\n\n{HELP}"),
            _ => a.model = arg.into(),
        }
    }
    if a.model.as_os_str().is_empty() {
        bail!("{HELP}");
    }
    a.size = a.size.map(|s| s.clamp(16, 8192));
    Ok(a)
}

/// A model without a saved view is seen from a corner, about as high as a person would.
fn from_the_corner(model: &sketchcraft::Model) -> CameraSpec {
    let (lo, hi) = model.world_bounds().unwrap_or((DVec3::splat(-1.0), DVec3::splat(1.0)));
    let (middle, far) = ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(0.05));
    let fov: f64 = 32.0;
    let eye = middle + DVec3::new(1.0, -1.25, 0.34).normalize() * far / (fov.to_radians() * 0.5).sin() * 0.82;
    CameraSpec { eye: eye.to_array(), target: (middle - DVec3::Z * far * 0.04).to_array(), fov }
}

fn run() -> Result<()> {
    let a = args()?;
    let model = model::open(&a.model)?;
    let view = match &a.view {
        Some(v) if !model.views.iter().any(|x| x.name == *v) => {
            let names: Vec<&str> = model.views.iter().map(|v| v.name.as_str()).collect();
            bail!("there is no view called \"{v}\" in this model; it has: {}", if names.is_empty() { "none".into() } else { names.join(", ") })
        }
        Some(v) => v.clone(),
        None => model.views.first().map_or("iso".into(), |v| v.name.clone()),
    };
    let saved = if a.view.is_none() && model.views.is_empty() { from_the_corner(&model) } else { camera_for(&model, &RenderOpts { view, ..Default::default() }) };
    let cam = CameraSpec { eye: a.eye.unwrap_or(saved.eye), target: a.target.unwrap_or(saved.target), fov: a.fov.unwrap_or(saved.fov) };

    let t = Instant::now();
    let scene = build::scene(&model::read(&model, DVec3::from(cam.eye)));
    let card = Card::open()?;
    let up = card.upload(&scene)?;
    println!("{} triangles on {}, ready in {:.1} s", scene.bvh.tris.len(), card.name, t.elapsed().as_secs_f32());

    let camera = Camera { eye: DVec3::from(cam.eye).as_vec3(), target: DVec3::from(cam.target).as_vec3(), fov: cam.fov as f32, lens: 0.0, focus: None };
    let mut light = Light::default();
    light.sun = match a.sun {
        Some([direction, height]) => sun::toward(direction, height),
        None => {
            let p = sun::place(&scene, &camera, a.size[0] as f32 / a.size[1] as f32);
            let direction = p.sun.x.atan2(p.sun.y).to_degrees().rem_euclid(360.0);
            println!("{}: --sun {direction:.0},{:.0}", if p.indoors { "indoors, with the sun coming in" } else { "outdoors" }, p.sun.z.asin().to_degrees());
            p.sun
        }
    };
    let t = Instant::now();
    let [width, height] = a.size;
    // a small, quick picture first, to see how bright this is
    let (w, h) = (width.div_ceil(5), height.div_ceil(5));
    let mut quick = card.start(&up, &camera, &light, &Shot { width: w, height: h, bounces: 12, cap: f32::MAX })?;
    quick.add(48)?;
    let sums = quick.sums()?;
    let guess = look::exposure(&sums.clean(), &sums.open_sky());
    let mut job = card.start(&up, &camera, &light, &Shot { width, height, bounces: 12, cap: 12.0 / guess })?;
    job.add(a.samples.max(1))?;
    let sums = job.sums()?;
    let clean = sums.clean();
    let sky = sums.open_sky();
    let exposure = look::balance(&clean, &sums.colours(), &sky) * look::exposure(&clean, &sky) * a.exposure;
    let out = a.out.unwrap_or_else(|| a.model.with_extension("png"));
    look::picture(&clean, width, height, exposure).save(&out).with_context(|| format!("couldn't write {}", out.display()))?;
    println!("{} in {:.0} s", out.display(), t.elapsed().as_secs_f32());
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        std::process::exit(1);
    }
}
