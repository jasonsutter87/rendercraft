//! Tells SketchCraft what was saved of its model (#117), so that it can show the pictures and films there.
//!
//! SketchCraft puts a copy of its model in a folder of its own, and beside it `model.json`: which of the person's files the copy
//! is of. What is saved of it here is added to `pictures.json` in the same folder: where it is, when it was made and of which
//! file. Only names are written, only there, and only when SketchCraft asked by saying whose copy it is. A model that was opened
//! any other way, or one that hasn't been saved in SketchCraft yet, is not listed anywhere.
//!
//! Materials go back the same way, but only when the person asks (Edit › Send materials to SketchCraft…): what was changed
//! here is written to `materials.json` beside the copy, in SketchCraft's own words and numbers, and SketchCraft is brought
//! forward. It shows what would change and makes the changes as one step that can be undone, after a yes. The model's file
//! is never written from here. What SketchCraft's materials can't hold (water, how glass bends light, a name given here)
//! stays here.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use super::{App, Note};
use crate::trace::{Coat, Coats};

const MODEL: &str = "model.json";
const LIST: &str = "pictures.json";
const SENT: &str = "materials.json";
/// The newest that are listed, of all models together.
const MOST: usize = 500;
const BIGGEST: u64 = 4 << 20;
/// The longest a model's place may be, in bytes (Windows allows 32767 characters at most)
const MOST_SAID: usize = 32 << 10;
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
    let said = read_own(&from.with_file_name(MODEL), 64 << 10)?;
    // (what it says is only ever written back, but it's for SketchCraft to read: a file's place, no more)
    serde_json::from_str::<Whose>(&said).ok()?.model.filter(|m| !m.is_empty() && m.len() <= MOST_SAID && !m.chars().any(char::is_control))
}

/// What is in a file beside the copy, if it's one of its own: one that leads elsewhere isn't read.
fn read_own(at: &Path, most: u64) -> Option<String> {
    let linked = std::fs::symlink_metadata(at).ok()?.file_type().is_symlink();
    if linked {
        return None;
    }
    crate::safe::read_text(at, most).ok()
}

/// Adds what was made to the list beside the copy. One that's saved over is listed once, as the new one.
fn add(from: &Path, model: &str, made: &[PathBuf]) -> Result<()> {
    let new: Vec<PathBuf> = made.iter().filter(|f| crate::studio::is_kind(f, KINDS)).map(std::path::absolute).collect::<Result<_, _>>()?;
    if new.is_empty() {
        return Ok(());
    }
    let to = from.with_file_name(LIST);
    // (a list that can't be read is begun again: the pictures themselves are where they were saved)
    let mut list: List = read_own(&to, BIGGEST).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    list.pictures.retain(|p| !new.contains(&p.file));
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    list.pictures.extend(new.into_iter().map(|file| Made { model: model.into(), file, at }));
    list.pictures.drain(..list.pictures.len().saturating_sub(MOST));
    crate::safe::write(&to, &serde_json::to_vec(&list)?)
}

/// One material as SketchCraft is to have it: only what was changed here, and only what SketchCraft's materials can hold.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
struct Sent {
    /// sRGB, 0 to 1, as SketchCraft keeps it
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    roughness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metalness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    glass: Option<bool>,
    /// SketchCraft's glow, 0 to 100
    #[serde(skip_serializing_if = "Option::is_none")]
    emission: Option<f32>,
}

#[derive(Serialize, Deserialize)]
struct Sending {
    model: String,
    /// ms since 1970
    at: u64,
    materials: std::collections::BTreeMap<String, Sent>,
}

/// A face that has only a color and no material of its own is known here by that color ("#bfd1d4"): there is no material
/// in SketchCraft to change.
fn only_a_color(id: &str) -> bool {
    id.len() == 7 && id.starts_with('#') && id[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// What of a coat SketchCraft can take, and whether some of it has to stay here.
fn sendable(coat: &Coat) -> (Sent, bool) {
    let unit = |v: f32| v.clamp(0.0, 1.0);
    let sent = Sent {
        color: coat.color.map(|c| c.to_array().map(|v| unit(crate::gltf::srgb(unit(v))))),
        roughness: coat.rough.map(unit),
        metalness: coat.metal.map(unit),
        glass: coat.glass,
        emission: coat.glow.filter(|g| *g > 0.0).map(|g| (g / crate::build::GLOW).clamp(0.0, 100.0)),
    };
    let stays = coat.name.is_some() || coat.solid.is_some() || coat.ripple.is_some() || coat.caustics.is_some();
    (sent, stays)
}

/// Everything there is to send, by material, and whether anything has to stay here.
fn to_send(coats: &Coats) -> (std::collections::BTreeMap<String, Sent>, bool) {
    let mut stays = false;
    let mut all = std::collections::BTreeMap::new();
    for (id, coat) in &coats.set {
        if only_a_color(id) {
            stays |= !coat.bare();
            continue;
        }
        let (sent, more) = sendable(coat);
        stays |= more;
        if sent != Sent::default() {
            all.insert(id.clone(), sent);
        }
    }
    (all, stays)
}

fn send(from: &Path, model: &str, materials: std::collections::BTreeMap<String, Sent>) -> Result<()> {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    crate::safe::write(&from.with_file_name(SENT), &serde_json::to_vec(&Sending { model: model.into(), at, materials })?)
}

impl App {
    /// Only for SketchCraft's own copy of a saved model, and only when there is something to send.
    pub(super) fn can_send_materials(&self) -> bool {
        self.name.is_some() && self.from.is_some() && self.whose.is_some() && !to_send(&self.coats).0.is_empty()
    }

    pub(super) fn send_materials(&mut self) {
        let (Some(from), Some(model)) = (self.from.clone(), self.whose.clone()) else { return };
        let (materials, stays) = to_send(&self.coats);
        if materials.is_empty() {
            return;
        }
        let count = materials.len();
        if let Err(e) = send(&from, &model, materials) {
            self.note = Some(Note::Trouble(format!("The materials couldn't be sent to SketchCraft: {e}")));
            return;
        }
        self.edit_in_sketchcraft();
        if matches!(self.note, Some(Note::Trouble(_))) {
            return;
        }
        let what = if count == 1 { "1 material".to_string() } else { format!("{count} materials") };
        let kept = if stays { " Water, how glass bends light, names you gave and colors of faces without a material stay here." } else { "" };
        self.note = Some(Note::Said(format!("Sent {what} to SketchCraft. Nothing changes there until you say yes.{kept}")));
    }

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
        let long = format!(r#"{{"model": "/{}"}}"#, "a".repeat(MOST_SAID));
        for odd in [r#"{"model": null}"#, r#"{"model": ""}"#, "{}", "not json", r#"{"model": "/me/a\u001b[2Jb"}"#, &long] {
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

    #[cfg(unix)]
    #[test]
    fn a_file_beside_the_copy_that_leads_elsewhere_is_not_read() {
        let (base, copy) = copy("linked");
        let (elsewhere, other) = (base.join("elsewhere.json"), base.join("other.png"));
        std::fs::write(&elsewhere, serde_json::to_vec(&List { pictures: vec![Made { model: "/me/x".into(), file: other.clone(), at: 1 }] }).unwrap()).unwrap();
        std::os::unix::fs::symlink(&elsewhere, copy.with_file_name(LIST)).unwrap();
        std::fs::write(base.join("says.json"), r#"{"model": "/me/House.sketchcraft"}"#).unwrap();
        std::os::unix::fs::symlink(base.join("says.json"), copy.with_file_name(MODEL)).unwrap();
        assert_eq!(whose(&copy), None);
        let a = base.join("a.png");
        add(&copy, "/me/House.sketchcraft", &[a.clone()]).unwrap();
        // the list is begun again in its own place, and what the link led to is as it was
        assert!(!std::fs::symlink_metadata(copy.with_file_name(LIST)).unwrap().file_type().is_symlink());
        assert_eq!(list(&copy).iter().map(|p| p.file.clone()).collect::<Vec<_>>(), [a]);
        assert_eq!(serde_json::from_slice::<List>(&std::fs::read(&elsewhere).unwrap()).unwrap().pictures[0].file, other);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn what_is_sent_is_in_sketchcrafts_own_words_and_numbers() {
        let mut coats = Coats::default();
        let coat = |c: Coat| c;
        coats.set.insert("Oak floor".into(), coat(Coat { color: Some(glam::Vec3::new(0.0, 0.214, 1.0)), rough: Some(0.3), metal: Some(1.5), ..Default::default() }));
        coats.set.insert("Lamp shade".into(), coat(Coat { glow: Some(40.0), glass: Some(false), ..Default::default() }));
        // what SketchCraft's materials can't hold is left out, and said to stay
        coats.set.insert("Pond".into(), coat(Coat { ripple: Some(0.5), name: Some("Garden pond".into()), ..Default::default() }));
        coats.set.insert("#bfd1d4".into(), coat(Coat { rough: Some(0.1), ..Default::default() }));
        let (all, stays) = to_send(&coats);
        assert!(stays);
        assert_eq!(all.keys().collect::<Vec<_>>(), ["Lamp shade", "Oak floor"]);
        let oak = &all["Oak floor"];
        let c = oak.color.unwrap();
        assert!(c[0] == 0.0 && (c[1] - 0.5).abs() < 0.01 && (c[2] - 1.0).abs() < 1e-6, "{c:?}");
        assert_eq!((oak.roughness, oak.metalness, oak.glass, oak.emission), (Some(0.3), Some(1.0), None, None));
        assert_eq!(all["Lamp shade"], Sent { glass: Some(false), emission: Some(2.0), ..Default::default() });
        // a glow of none is no glow to send; only what can go back was changed: nothing has to stay
        let mut plain = Coats::default();
        plain.set.insert("Wall".into(), Coat { glow: Some(0.0), rough: Some(0.9), ..Default::default() });
        let (all, stays) = to_send(&plain);
        assert!(!stays && all["Wall"] == Sent { roughness: Some(0.9), ..Default::default() });
        assert!(only_a_color("#A0b1c2") && !only_a_color("#oak123") && !only_a_color("Brick"));
    }

    #[test]
    fn materials_are_written_beside_the_copy_and_nowhere_else() {
        let (base, copy) = copy("send");
        let mut coats = Coats::default();
        coats.set.insert("Brick".into(), Coat { rough: Some(0.8), ..Default::default() });
        send(&copy, "/me/House.sketchcraft", to_send(&coats).0).unwrap();
        let said: serde_json::Value = serde_json::from_slice(&std::fs::read(copy.with_file_name(SENT)).unwrap()).unwrap();
        assert_eq!(said["model"], "/me/House.sketchcraft");
        assert_eq!(said["materials"], serde_json::json!({ "Brick": { "roughness": 0.8 } }));
        assert!(said["at"].as_u64().unwrap() > 0);
        let there: Vec<_> = std::fs::read_dir(copy.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(there, [SENT]);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
