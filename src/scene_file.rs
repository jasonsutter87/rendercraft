//! A scene as one file (#93): everything that was added to a model here, to send to someone, move to another computer or keep.
//!
//! `NAME.rendercraft` is a line that says what it is, how long the next part is (8 bytes, the smallest first), what's in it as
//! JSON, and then the files it brings, one after another, with nothing round them: pictures, height maps, skies, and the model
//! if it was put in. In the JSON a file is only ever said by its number, so a scene can't point at anything else on the
//! computer it's opened on, and doesn't tell where things were on the one it was made on.

use crate::film::Film;
use crate::land::Form;
use crate::look::Backdrop;
use crate::setup::{self, Sane, Setup};
use crate::skies::From as SkyFrom;
use crate::trace::Camera;
use crate::{model, own, safe, views};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

pub const KIND: &str = "rendercraft";
const SAYS: &[u8] = b"RENDERCRAFT SCENE\n";
/// Goes up when an older RenderCraft would get it wrong.
const VERSION: u32 = 1;
const MOST_HEAD: u64 = 16 << 20;
/// The most files in one, how big one may be, and how big the model may be.
const MOST_FILES: usize = 500;
const MOST_ONE: u64 = 128 << 20;
const MOST_MODEL: u64 = 512 << 20;
/// What a file that comes along may be. (Never something that's run when it's opened.)
const KINDS: [&str; 4] = ["png", "jpg", "jpeg", "hdr"];
/// How many scenes it's remembered of where their model is.
const MOST_KNOWN: usize = 1000;

/// What's kept of a scene: how the window has it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Scene {
    pub setup: Setup,
    #[serde(default)]
    pub film: Film,
    #[serde(default)]
    pub mine: Vec<(String, Camera)>,
    /// where it's looked at from
    #[serde(default)]
    pub camera: Option<Camera>,
    #[serde(default = "yes")]
    pub ceiling: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize)]
struct Head {
    version: u32,
    /// tells this scene from others, to find its model again on this computer
    id: String,
    model: Model,
    files: Vec<Brought>,
    /// models of a person's own that are placed in it: after the files
    #[serde(default)]
    props: Vec<Own>,
    scene: Scene,
}

#[derive(Serialize, Deserialize)]
struct Model {
    name: String,
    /// how many bytes of it are at the end of the file; none if it isn't in there
    #[serde(default)]
    inside: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct Own {
    /// which: made from what's in it, and checked by that
    hash: String,
    bytes: u64,
    /// what each of its kinds is called
    names: Vec<(String, String)>,
}

#[derive(Serialize, Deserialize)]
struct Brought {
    name: String,
    /// none if it was gone when the scene was saved
    #[serde(default)]
    bytes: Option<u64>,
}

/// A scene that was opened.
pub struct Opened {
    pub scene: Scene,
    /// where its model is; none if it has to be asked for, by this name
    pub model: Option<PathBuf>,
    pub called: String,
    pub id: String,
    /// what was gone already when it was saved
    pub missing: Vec<String>,
    /// tells this very file from what was saved before or after it
    pub mark: String,
}

/// What came of saving one.
pub struct Saved {
    pub missing: Vec<String>,
    pub mark: String,
}

pub fn is_scene(at: &Path) -> bool {
    at.extension().is_some_and(|e| e.eq_ignore_ascii_case(KIND))
}

/// Every file a setup uses.
fn files(s: &mut Setup) -> Vec<&mut PathBuf> {
    let mut all: Vec<&mut PathBuf> = s.coats.decals.iter_mut().map(|d| &mut d.picture).collect();
    all.extend(s.coats.props.lands.iter_mut().filter_map(|l| if let Form::Map(p) = &mut l.form { Some(p) } else { None }));
    if let Backdrop::Photo(p) = &mut s.post.backdrop {
        all.push(p);
    }
    if let Some(SkyFrom::File(p)) = s.sky.as_mut().map(|s| &mut s.from) {
        all.push(p);
    }
    all
}

impl Scene {
    fn files(&mut self) -> Vec<&mut PathBuf> {
        self.film.light.iter_mut().map(|l| &mut l.1).chain(std::iter::once(&mut self.setup)).flat_map(files).collect()
    }
}

/// The models of a person's own that are placed, whichever way up and however big: which, and each of the ways.
fn own_kinds(s: &Scene) -> Vec<(String, Vec<String>)> {
    let mut all: Vec<(String, Vec<String>)> = vec![];
    for p in s.film.light.iter().map(|l| &l.1).chain([&s.setup]).flat_map(|s| &s.coats.props.set) {
        let Some(w) = own::Which::of(&p.kind) else { continue };
        let i = all.iter().position(|a| a.0 == w.hash).unwrap_or_else(|| {
            all.push((w.hash, vec![]));
            all.len() - 1
        });
        if !all[i].1.contains(&p.kind) {
            all[i].1.push(p.kind.clone());
        }
    }
    all
}

impl Sane for Scene {
    fn sane(&self) -> bool {
        let here = self.camera.iter().map(|c| ("here".to_string(), c.clone())).collect();
        self.setup.sane() && self.film.sane() && views::Mine { list: self.mine.clone() }.sane() && views::Mine { list: here }.sane()
    }
}

/// A name for a file of someone else's, that's safe to give one here.
fn tame(name: &str, kinds: &[&str]) -> Result<String> {
    let whole = Path::new(name);
    let kind = whole.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    ensure!(kinds.contains(&kind.as_str()), "it brings a file that isn't of a kind a scene has: {}", name.chars().take(80).collect::<String>());
    let stem: String = name[..name.len() - kind.len() - 1].chars().take(80).collect();
    Ok(safe::view_files(&[&stem], &kind).remove(0))
}

fn hex(of: impl IntoIterator<Item = u8>) -> String {
    of.into_iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Writes, and takes a fingerprint of what's written.
struct Marking<W>(W, Sha256);

impl<W: Write> Write for Marking<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(b)?;
        self.1.update(&b[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// An .obj has its colors in another file beside it, which wouldn't come along. So it goes in as RenderCraft has it once it's
/// open, colors and all. (The other kinds have everything in the one file.)
fn alone(at: &Path) -> Result<Option<Vec<u8>>> {
    if !at.extension().is_some_and(|e| e.eq_ignore_ascii_case("obj")) {
        return Ok(None);
    }
    Ok(Some(serde_json::to_vec(&model::in_time(|| model::open(at))?)?))
}

/// Saves a scene. `inside`: the model goes in too. A picture that's gone is left out, and said.
pub fn save(mut scene: Scene, model: &Path, inside: bool, to: &Path, replace: bool) -> Result<Saved> {
    let called = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    ensure!(scene.sane(), "there's something in this scene that couldn't be read back, so it wasn't saved");
    let (mut from, mut brought): (Vec<PathBuf>, Vec<Brought>) = Default::default();
    for p in scene.files() {
        let i = match from.iter().position(|f| f == p) {
            Some(i) => i,
            None => {
                tame(&called(p), &KINDS)?;
                let bytes = safe::readable(p, MOST_ONE).and_then(|()| Ok(std::fs::metadata(&p)?.len())).ok();
                brought.push(Brought { name: called(p), bytes });
                from.push(p.clone());
                from.len() - 1
            }
        };
        *p = i.to_string().into();
    }
    ensure!(from.len() <= MOST_FILES, "there are more than {MOST_FILES} pictures in this scene");
    let mut missing: Vec<String> = brought.iter().filter(|b| b.bytes.is_none()).map(|b| b.name.clone()).collect();
    let (mut props, mut props_from) = (vec![], vec![]);
    for (hash, kinds) in own_kinds(&scene) {
        let at = own::file(&hash).filter(|p| safe::readable(p, own::MOST_FILE).is_ok());
        let names: Vec<(String, String)> = kinds.into_iter().map(|k| (own::name(&k).unwrap_or_default(), k)).map(|(n, k)| (k, n)).collect();
        match at {
            Some(p) => {
                props.push(Own { hash, bytes: std::fs::metadata(&p)?.len(), names });
                props_from.push(p);
            }
            None => missing.extend(names.into_iter().map(|n| n.1)),
        }
    }
    ensure!(props.len() <= MOST_FILES, "there are more than {MOST_FILES} models of your own in this scene");
    let own = model.metadata().with_context(|| format!("the model {} isn't there any more", model.display()))?.len();
    let whole = if inside { alone(model)? } else { None };
    let own = whole.as_ref().map_or(own, |w| w.len() as u64);
    ensure!(!inside || own <= MOST_MODEL, "the model is too big to put in a scene");
    let id = hex(Sha256::digest(format!("{} {}", safe::fresh(), model.display())));
    let head = Head { version: VERSION, id, model: Model { name: if whole.is_some() { called(&model.with_extension("sketchcraft")) } else { called(model) }, inside: inside.then_some(own) }, files: brought, props, scene };
    let json = serde_json::to_vec(&head)?;
    ensure!(json.len() as u64 <= MOST_HEAD, "there's too much in this scene to save it");
    let (file, part) = safe::scratch(to)?;
    let done = (|| {
        let mut out = Marking(BufWriter::new(file), Sha256::new());
        out.write_all(SAYS)?;
        out.write_all(&(json.len() as u64).to_le_bytes())?;
        out.write_all(&json)?;
        let all = from.iter().map(PathBuf::as_path).zip(head.files.iter().map(|f| f.bytes)).chain(props_from.iter().map(PathBuf::as_path).zip(head.props.iter().map(|p| Some(p.bytes)))).chain([(model, head.model.inside.filter(|_| whole.is_none()))]);
        for (at, bytes) in all {
            let Some(bytes) = bytes else { continue };
            // (it's said how long it is by now: one that changed meanwhile would shift all that's after it)
            let n = std::io::copy(&mut File::open(at)?.take(bytes), &mut out)?;
            ensure!(n == bytes, "{} changed while it was being saved: try again", at.display());
        }
        if let Some(w) = &whole {
            out.write_all(w)?;
        }
        out.flush()?;
        out.0.get_ref().sync_all()?;
        Ok(hex(out.1.finalize()))
    })();
    let mark = match done {
        Ok(m) => m,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e).with_context(|| format!("couldn't write {}", to.display()));
        }
    };
    safe::put(&part, to, replace)?;
    know(&head.id, model);
    Ok(Saved { missing, mark })
}

/// Reads a scene, and puts what it brings in a folder of RenderCraft's own.
pub fn open(at: &Path) -> Result<Opened> {
    open_in(at, &setup::own_place().context("there's nowhere on this computer to keep what a scene brings")?.join("scenes"))
}

fn open_in(at: &Path, folder: &Path) -> Result<Opened> {
    let short = || at.file_name().unwrap_or_default().to_string_lossy().into_owned();
    safe::readable(at, MOST_HEAD + MOST_MODEL + MOST_FILES as u64 * (MOST_ONE + own::MOST_FILE))?;
    let mut f = BufReader::new(File::open(at)?);
    let whole = f.get_ref().metadata()?.len();
    let mut says = [0; SAYS.len()];
    ensure!(f.read_exact(&mut says).is_ok() && says == SAYS, "{} isn't a RenderCraft scene", short());
    let mut long = [0; 8];
    f.read_exact(&mut long).with_context(|| format!("{} is damaged", short()))?;
    let long = u64::from_le_bytes(long);
    ensure!(long <= MOST_HEAD, "{} is damaged", short());
    let mut json = Vec::new();
    f.by_ref().take(long).read_to_end(&mut json)?;
    // (first only which version: a newer one may have something else in it)
    #[derive(Deserialize)]
    struct Which {
        version: u32,
    }
    let which: Which = serde_json::from_slice(&json).with_context(|| format!("{} is damaged", short()))?;
    ensure!(which.version <= VERSION, "{} was made with a newer RenderCraft: update this one to open it", short());
    let mut head: Head = serde_json::from_slice(&json).with_context(|| format!("{} is damaged", short()))?;
    // every file is one that it brings, before anything is looked for or written
    ensure!(head.files.len() <= MOST_FILES, "{} brings too many files", short());
    ensure!(head.files.iter().all(|b| b.bytes.is_none_or(|n| n <= MOST_ONE)) && head.model.inside.is_none_or(|n| n <= MOST_MODEL), "{} brings a file that's too big", short());
    ensure!(head.props.len() <= MOST_FILES && head.props.iter().all(|p| own::is_hash(&p.hash) && p.bytes <= own::MOST_FILE), "{} brings something it can't", short());
    let sizes: u64 = head.files.iter().filter_map(|b| b.bytes).chain(head.props.iter().map(|p| p.bytes)).sum::<u64>() + head.model.inside.unwrap_or(0);
    ensure!(whole == SAYS.len() as u64 + 8 + long + sizes, "{} is damaged: it isn't as long as it should be", short());
    ensure!(head.scene.sane(), "{} has something in it that no scene can have", short());
    let names: Vec<String> = head.files.iter().map(|b| tame(&b.name, &KINDS)).collect::<Result<_>>()?;
    let called = tame(&head.model.name, &model::OPENS)?;
    // (kept by what's in it, so another scene can't put something in its place)
    let mark = {
        let mut all = Sha256::new();
        std::io::copy(&mut File::open(at)?, &mut all)?;
        hex(all.finalize())
    };
    let folder = folder.join(&mark);
    let place = |i: usize| folder.join(i.to_string()).join(&names[i]);
    for p in head.scene.files() {
        let i = p.to_str().and_then(|s| s.parse::<usize>().ok()).filter(|i| *i < names.len()).with_context(|| format!("{} points at a file it doesn't bring", short()))?;
        *p = place(i);
    }
    for (i, b) in head.files.iter().enumerate() {
        if let Some(n) = b.bytes {
            bring(&mut f, n, &place(i))?;
        }
    }
    for p in &head.props {
        // (it's only taken in if it's what it says it is: it could go under the name of another otherwise)
        let to = folder.join("props").join(&p.hash);
        bring(&mut f, p.bytes, &to)?;
        let taken = own::install(&to, &p.hash);
        let _ = std::fs::remove_file(&to);
        taken?;
        p.names.iter().filter(|(k, _)| own::Which::of(k).is_some_and(|w| w.hash == p.hash)).take(20).for_each(|(k, n)| own::named(k, n));
    }
    let model = match head.model.inside {
        Some(n) => {
            let to = folder.join("model").join(&called);
            bring(&mut f, n, &to)?;
            Some(to)
        }
        None => find(&head.id, at, &called),
    };
    let missing = head.files.iter().zip(names).filter(|(b, _)| b.bytes.is_none()).map(|(_, n)| n).collect();
    Ok(Opened { scene: head.scene, model, called, id: head.id, missing, mark })
}

/// The next `bytes` of a scene as a file of their own.
fn bring(from: &mut impl Read, bytes: u64, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    let (mut file, part) = safe::scratch(to)?;
    let n = std::io::copy(&mut from.take(bytes), &mut file);
    drop(file);
    if !matches!(n, Ok(n) if n == bytes) {
        let _ = std::fs::remove_file(&part);
        bail!("what the scene brings couldn't be written in {}", to.parent().unwrap_or(to).display());
    }
    safe::put(&part, to, true)
}

/// The model of a scene that doesn't have it inside: where it was on this computer, or beside the scene.
fn find(id: &str, scene: &Path, called: &str) -> Option<PathBuf> {
    let beside = scene.parent().map(|d| d.join(called));
    known().remove(id).into_iter().chain(beside).find(|p| safe::here(p).is_ok() && p.is_file())
}

#[derive(Default, Serialize, Deserialize)]
struct Known(HashMap<String, PathBuf>);

impl Sane for Known {
    fn sane(&self) -> bool {
        self.0.len() <= MOST_KNOWN
    }
}

fn known() -> HashMap<String, PathBuf> {
    setup::own_place().and_then(|p| setup::read::<Known>(&p.join("scenes.json"))).unwrap_or_default().0
}

/// Remembers where a scene's model is on this computer. (The file itself doesn't say.)
pub fn know(id: &str, model: &Path) {
    let mut all = known();
    if all.len() >= MOST_KNOWN {
        // (the ones whose model is gone; or, if they are all there, it starts afresh, and asks once more for each)
        all.retain(|_, p| p.is_file());
        if all.len() >= MOST_KNOWN {
            all.clear();
        }
    }
    all.insert(id.into(), model.canonicalize().unwrap_or_else(|_| model.into()));
    if let Some(at) = setup::own_place() {
        let _ = setup::write(&at.join("scenes.json"), &Known(all));
    }
}

/// Which scene file was last opened or saved with what's kept for a model (`keep`: where that is).
pub fn mark(keep: &Path) -> Option<String> {
    let m = safe::read_text(&keep.with_extension("scene"), 100).ok()?;
    Some(m.trim().to_string())
}

pub fn set_mark(keep: &Path, mark: &str) {
    if let Err(e) = safe::write(&keep.with_extension("scene"), mark.as_bytes()) {
        eprintln!("it couldn't be remembered which scene this is: {e:#}");
    }
}

/// Says which files weren't there, if any.
pub fn lacks(missing: &[String]) -> Option<String> {
    let mut seen = HashSet::new();
    let all: Vec<&str> = missing.iter().filter(|m| seen.insert(*m)).map(String::as_str).take(5).collect();
    (!all.is_empty()).then(|| format!("Missing from this scene: {}{}. The file was gone when it was saved.", all.join(", "), if missing.len() > 5 { " and others" } else { "" }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::land::Land;
    use crate::props::Prop;
    use crate::skies::Sky;
    use crate::trace::Decal;
    use glam::Vec3;

    fn folder() -> PathBuf {
        let at = std::env::temp_dir().join(format!("rendercraft-scene-{}", safe::fresh()));
        std::fs::create_dir_all(&at).unwrap();
        at
    }

    /// A scene that has one of everything that's in a file.
    fn full(at: &Path) -> Scene {
        for (n, b) in [("sign.png", 1u8), ("hills.png", 2), ("sky.hdr", 3), ("back.jpg", 4)] {
            std::fs::write(at.join(n), vec![b; 100 + b as usize]).unwrap();
        }
        let mut setup = Setup::default();
        setup.coats.decals = vec![Decal::new(at.join("sign.png"), Vec3::ONE, Vec3::Y); 2];
        setup.coats.props.set = vec![Prop::new("person-man", Vec3::ONE)];
        setup.coats.props.lands = vec![Land::new(Form::Map(at.join("hills.png")), Vec3::ZERO)];
        setup.post.backdrop = Backdrop::Photo(at.join("back.jpg"));
        setup.sky = Some(Sky::new(SkyFrom::File(at.join("sky.hdr"))));
        let mut film = Film::default();
        film.put_light(1.0, setup.clone());
        let camera = Camera { eye: Vec3::ONE, target: Vec3::ZERO, fov: 40.0, lens: 0.0, focus: None, shape: Default::default(), cut: None };
        Scene { setup, film, mine: vec![("Door".into(), camera.clone())], camera: Some(camera), ceiling: false }
    }

    fn rest(of: &mut Scene) -> Vec<Vec<u8>> {
        of.files().into_iter().map(|p| std::fs::read(p).unwrap()).collect()
    }

    #[test]
    fn the_example_house_opens_with_its_garden_and_has_what_its_views_show() {
        let there = folder();
        let o = open_in(Path::new("scene/house.rendercraft"), &there).unwrap();
        assert!(o.missing.is_empty() && o.scene.camera.is_some());
        let p = &o.scene.setup.coats.props;
        assert!(p.set.len() > 50 && !p.rows.is_empty() && !p.covers.is_empty());
        // (clearer than usual, so that the street's trees and houses keep their colors)
        assert!(o.scene.setup.weather.clear > 0.5);
        let opened = model::open(o.model.as_deref().unwrap()).unwrap();
        let views: Vec<&str> = opened.views.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(views, ["Front walk", "From the street", "Front door", "Down the block"]);
        std::fs::remove_dir_all(&there).unwrap();
    }

    #[test]
    fn a_scene_comes_back_on_another_computer_with_all_it_needs() {
        let (here, there) = (folder(), folder());
        let model = here.join("Café.sketchcraft");
        std::fs::write(&model, "the model").unwrap();
        let mut was = full(&here);
        let to = here.join("a.rendercraft");
        assert!(save(was.clone(), &model, true, &to, false).unwrap().missing.is_empty());
        assert!(save(was.clone(), &model, true, &to, false).is_err(), "it's there already");
        let bytes = std::fs::read(&to).unwrap();
        // it doesn't tell where things were
        let word = here.file_name().unwrap().to_str().unwrap().as_bytes();
        assert!(!bytes.windows(word.len()).any(|w| w == word));
        let had = rest(&mut was);
        let moved = there.join("b.rendercraft");
        std::fs::rename(&to, &moved).unwrap();
        std::fs::remove_dir_all(&here).unwrap();
        let mut got = open_in(&moved, &there.join("kept")).unwrap();
        assert_eq!(std::fs::read(got.model.as_ref().unwrap()).unwrap(), b"the model");
        assert_eq!(got.model.as_ref().unwrap().file_name().unwrap(), "Café.sketchcraft");
        assert_eq!(rest(&mut got.scene), had);
        assert!(got.scene.files().into_iter().all(|p| p.starts_with(there.join("kept"))));
        // and all the rest is as it was
        for (a, b) in got.scene.files().into_iter().zip(was.files()) {
            *a = b.clone();
        }
        assert_eq!(got.scene, was);
        std::fs::remove_dir_all(&there).unwrap();
    }

    #[test]
    fn a_model_that_is_not_inside_is_found_beside_it_or_asked_for() {
        let at = folder();
        let model = at.join("room.obj");
        std::fs::write(&model, "v 0 0 0").unwrap();
        let mut s = full(&at);
        std::fs::remove_file(at.join("sign.png")).unwrap();
        let to = at.join("a.rendercraft");
        let done = save(s.clone(), &model, false, &to, false).unwrap();
        assert_eq!(done.missing, ["sign.png"]);
        let o = open_in(&to, &at.join("kept")).unwrap();
        assert_eq!((o.model.unwrap().file_name().unwrap().to_str(), &o.missing[..], o.mark), (Some("room.obj"), &["sign.png".to_string()][..], done.mark));
        assert!(lacks(&o.missing).unwrap().contains("sign.png") && lacks(&[]).is_none());
        std::fs::remove_file(&model).unwrap();
        let o = open_in(&to, &at.join("kept")).unwrap();
        assert!(o.model.is_none() && o.called == "room.obj");
        s.setup.sun[0] = f32::NAN;
        assert!(save(s, &to, false, &at.join("b.rendercraft"), false).is_err());
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn an_obj_keeps_its_colors_when_it_goes_along() {
        let (here, there) = (folder(), folder());
        let at = here.join("My house.OBJ");
        std::fs::write(&at, "mtllib colors.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl door\nf 1 2 3\n").unwrap();
        std::fs::write(here.join("colors.mtl"), "newmtl door\nKd 0.8 0.1 0.2\n").unwrap();
        let look = |p: &Path| model::read(&model::open(p).unwrap(), glam::DVec3::ZERO).surfaces.iter().map(|s| (s.material.clone(), s.color)).collect::<Vec<_>>();
        let was = look(&at);
        assert_eq!(was, [(Some("obj:door".to_string()), [0.8, 0.1, 0.2])]);
        let (to, moved) = (here.join("a.rendercraft"), there.join("a.rendercraft"));
        let done = save(full(&here), &at, true, &to, false).unwrap();
        std::fs::rename(&to, &moved).unwrap();
        std::fs::remove_dir_all(&here).unwrap();
        let got = open_in(&moved, &there.join("kept")).unwrap();
        assert_eq!((got.called.as_str(), got.mark), ("My house.sketchcraft", done.mark));
        assert_eq!(look(&got.model.unwrap()), was);
        std::fs::remove_dir_all(&there).unwrap();
    }

    /// A file from a stranger, with what it says changed.
    fn forged(at: &Path, good: &[u8], change: impl FnOnce(&mut serde_json::Value)) -> Result<Opened> {
        let n = u64::from_le_bytes(good[SAYS.len()..SAYS.len() + 8].try_into().unwrap()) as usize;
        let mut head: serde_json::Value = serde_json::from_slice(&good[SAYS.len() + 8..SAYS.len() + 8 + n]).unwrap();
        change(&mut head);
        let json = serde_json::to_vec(&head).unwrap();
        let bad = at.join("bad.rendercraft");
        std::fs::write(&bad, [SAYS, &(json.len() as u64).to_le_bytes(), &json, &good[SAYS.len() + 8 + n..]].concat()).unwrap();
        open_in(&bad, &at.join("kept"))
    }

    #[test]
    fn a_scene_cannot_reach_anything_but_what_it_brings() {
        let at = folder();
        let model = at.join("room.glb");
        std::fs::write(&model, "v 0 0 0").unwrap();
        let to = at.join("a.rendercraft");
        save(full(&at), &model, true, &to, false).unwrap();
        let good = std::fs::read(&to).unwrap();
        assert!(forged(&at, &good, |_| ()).is_ok());
        let _ = std::fs::remove_dir_all(at.join("kept"));
        for p in ["/etc/passwd", "../../a", r"\\server\share\a.png", "99", "-1", "", "0/../1"] {
            assert!(forged(&at, &good, |h| h["scene"]["setup"]["coats"]["decals"][0]["picture"] = p.into()).is_err(), "{p}");
            assert!(forged(&at, &good, |h| h["scene"]["film"]["light"][0][1]["sky"]["from"]["file"] = p.into()).is_err(), "{p}");
        }
        for n in ["a.sh", "a", "a.png.exe", ".png/x", "a.command"] {
            assert!(forged(&at, &good, |h| h["files"][0]["name"] = n.into()).is_err(), "{n}");
        }
        assert!(forged(&at, &good, |h| h["model"]["name"] = "a.app".into()).is_err());
        assert!(forged(&at, &good, |h| h["files"][0]["bytes"] = u64::MAX.into()).is_err());
        assert!(forged(&at, &good, |h| h["files"][0]["bytes"] = 7.into()).is_err(), "all that's after it would be shifted");
        assert!(forged(&at, &good, |h| h["scene"]["film"]["length"] = 1e30.into()).is_err());
        assert!(forged(&at, &good, |h| h["version"] = 2.into()).is_err_and(|e| format!("{e:#}").contains("newer")));
        assert!(!at.join("kept").exists(), "nothing is written for one that's refused");
        // names that would be somewhere else are only names
        let o = forged(&at, &good, |h| (h["files"][0]["name"], h["model"]["name"]) = ("../../../evil.png".into(), r"C:\Windows\..\con.obj".into())).unwrap();
        assert!(o.model.unwrap().starts_with(at.join("kept")) && !at.join("evil.png").exists());
        for cut in [0, 5, SAYS.len() + 3, SAYS.len() + 8, good.len() - 1] {
            let bad = at.join("cut.rendercraft");
            std::fs::write(&bad, &good[..cut]).unwrap();
            assert!(open_in(&bad, &at.join("kept")).is_err());
        }
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn a_model_of_ones_own_goes_along_and_is_checked() {
        let at = folder();
        let model = at.join("room.obj");
        std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n").unwrap();
        let hash = own::bring(&model).unwrap();
        let kind = own::Which { hash: hash.clone(), up: 1, unit: 2 }.kind();
        own::add(&kind, "Tile").unwrap();
        let mut s = Scene { setup: Setup::default(), film: Film::default(), mine: vec![], camera: None, ceiling: true };
        s.setup.coats.props.set = vec![Prop::new(&kind, Vec3::ZERO), Prop::new(&kind, Vec3::ONE)];
        let to = at.join("a.rendercraft");
        save(s.clone(), &model, true, &to, false).unwrap();
        // as if it had never been here
        let kept = own::file(&hash).unwrap();
        let was = std::fs::read(&kept).unwrap();
        std::fs::remove_file(&kept).unwrap();
        assert_eq!(save(s, &model, true, &at.join("b.rendercraft"), false).unwrap().missing, ["Tile"]);
        assert_eq!(open_in(&to, &at.join("kept")).unwrap().scene.setup.coats.props.set[1].kind, kind);
        assert_eq!(std::fs::read(&kept).unwrap(), was);
        // one that isn't what it says
        std::fs::remove_file(&kept).unwrap();
        let mut bad = std::fs::read(&to).unwrap();
        let i = bad.windows(was.len()).position(|w| w == was).unwrap();
        bad[i + 10] ^= 1;
        std::fs::write(&to, bad).unwrap();
        assert!(open_in(&to, &at.join("kept")).is_err() && !kept.exists());
        std::fs::remove_dir_all(&at).unwrap();
    }
}
