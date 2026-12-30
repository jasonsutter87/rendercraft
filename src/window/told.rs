//! Tells SketchCraft what was saved of its model (#117), so that it can show the pictures and films there.
//!
//! SketchCraft puts a copy of its model in a folder of its own, and beside it `model.json`: which of the person's files the copy
//! is of. What is saved of it here is added to `pictures.json` in the same folder: where it is, when it was made and of which
//! file. Only names are written, only there, and only when SketchCraft asked by saying whose copy it is. A model that was opened
//! any other way, or one that hasn't been saved in SketchCraft yet, is not listed anywhere.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use super::App;

const MODEL: &str = "model.json";
const LIST: &str = "pictures.json";
/// The newest that are listed, of all models together.
const MOST: usize = 500;
const BIGGEST: u64 = 4 << 20;
/// What SketchCraft can show. (A web page to walk about in is neither.)
const KINDS: &[&str] = &["png", "jpg", "jpeg", "mp4", "gif"];

#[derive(Deserialize)]
struct Whose {
    model: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Made {
    /// the person's file, as SketchCraft calls it
    model: String,
    file: PathBuf,
    /// ms since 1970
    at: u64,
}

#[derive(Serialize, Deserialize, Default)]
struct List {
    pictures: Vec<Made>,
}

/// Which file of the person's the copy at `from` is of, if it's a copy of SketchCraft's and it says so.
pub(super) fn whose(from: &Path) -> Option<String> {
    if !super::back::is_copy(from) {
        return None;
    }
    let said = crate::safe::read_text(&from.with_file_name(MODEL), 64 << 10).ok()?;
    serde_json::from_str::<Whose>(&said).ok()?.model.filter(|m| !m.is_empty())
}

/// Adds what was made to the list beside the copy. One that's saved over is listed once, as the new one.
fn add(from: &Path, model: &str, made: &[PathBuf]) -> Result<()> {
    let new: Vec<PathBuf> = made.iter().filter(|f| crate::studio::is_kind(f, KINDS)).map(std::path::absolute).collect::<Result<_, _>>()?;
    if new.is_empty() {
        return Ok(());
    }
    let to = from.with_file_name(LIST);
    // (a list that can't be read is begun again: the pictures themselves are where they were saved)
    let mut list: List = crate::safe::read_text(&to, BIGGEST).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    list.pictures.retain(|p| !new.contains(&p.file));
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    list.pictures.extend(new.into_iter().map(|file| Made { model: model.into(), file, at }));
    list.pictures.drain(..list.pictures.len().saturating_sub(MOST));
    crate::safe::write(&to, &serde_json::to_vec(&list)?)
}

impl App {
    pub(super) fn tell_sketchcraft(&self, made: &[PathBuf]) {
        let (Some(from), Some(model)) = (&self.from, &self.whose) else { return };
        // (the picture is saved, and that is what was asked for)
        if let Err(e) = add(from, model, made) {
            eprintln!("SketchCraft couldn't be told of what was saved: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("rendercraft-told-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let at = base.join("com.jasonsutter.sketchcraft/rendercraft/0123456789abcdef");
        std::fs::create_dir_all(&at).unwrap();
        (base, at.join("live.sketchcraft"))
    }

    fn list(copy: &Path) -> Vec<Made> {
        serde_json::from_slice::<List>(&std::fs::read(copy.with_file_name(LIST)).unwrap()).unwrap().pictures
    }

    #[test]
    fn only_a_copy_that_says_whose_it_is_counts() {
        let (base, copy) = copy("whose");
        let says = |what: &str| std::fs::write(copy.with_file_name(MODEL), what).unwrap();
        assert_eq!(whose(&copy), None);
        says(r#"{"model": "/me/House.sketchcraft"}"#);
        assert_eq!(whose(&copy).as_deref(), Some("/me/House.sketchcraft"));
        for odd in [r#"{"model": null}"#, r#"{"model": ""}"#, "{}", "not json"] {
            says(odd);
            assert_eq!(whose(&copy), None, "{odd}");
        }
        // a file of the person's own is no copy, whatever is beside it
        let own = base.join("House.sketchcraft");
        std::fs::write(own.with_file_name(MODEL), r#"{"model": "x"}"#).unwrap();
        assert_eq!(whose(&own), None);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_is_saved_is_listed_once_with_its_model() {
        let (base, copy) = copy("list");
        let (a, b, film) = (base.join("a.png"), base.join("b.JPG"), base.join("f.mp4"));
        add(&copy, "/me/House.sketchcraft", &[a.clone(), base.join("walk.html")]).unwrap();
        add(&copy, "/me/Shed.sketchcraft", &[b.clone(), film.clone()]).unwrap();
        let of = |l: &[Made]| l.iter().map(|p| (p.model.clone(), p.file.clone())).collect::<Vec<_>>();
        let (house, shed) = ("/me/House.sketchcraft".to_string(), "/me/Shed.sketchcraft".to_string());
        assert_eq!(of(&list(&copy)), [(house, a.clone()), (shed.clone(), b.clone()), (shed.clone(), film.clone())]);
        // saved over, of another model: it's of that one now
        add(&copy, &shed, &[a.clone()]).unwrap();
        assert_eq!(of(&list(&copy)), [(shed.clone(), b), (shed.clone(), film), (shed.clone(), a)]);
        // a broken list doesn't stop it, and a long one stays short
        std::fs::write(copy.with_file_name(LIST), "{").unwrap();
        let many: Vec<PathBuf> = (0..MOST + 3).map(|i| base.join(format!("{i}.png"))).collect();
        add(&copy, &shed, &many).unwrap();
        let l = list(&copy);
        assert_eq!((l.len(), l[0].file.clone()), (MOST, many[3].clone()));
        // (a page alone is nothing to list)
        std::fs::remove_file(copy.with_file_name(LIST)).unwrap();
        add(&copy, &shed, &[base.join("walk.html")]).unwrap();
        assert!(!copy.with_file_name(LIST).exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
