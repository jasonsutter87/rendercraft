mod model;

use anyhow::{Context, Result};
use std::path::PathBuf;

fn main() -> Result<()> {
    let path: PathBuf = std::env::args_os().nth(1).context("which model? rendercraft <model.sketchcraft>")?.into();
    let scene = model::open(&path)?;
    let mut things: Vec<&str> = scene.surfaces.iter().filter_map(|s| s.names.first()).map(String::as_str).collect();
    things.sort_unstable();
    things.dedup();
    println!("{}: {} surfaces, {} materials, {} views\n{}", path.display(), scene.surfaces.len(), scene.materials.len(), scene.views.len(), things.join(", "));
    Ok(())
}
