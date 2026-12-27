//! A SketchCraft model as plain surfaces: where each one is, what it's painted with, and what it's called.

use anyhow::{anyhow, bail, ensure, Context, Result};
use glam::DVec3;
use sketchcraft::components::WFace;
use sketchcraft::deadline;
use sketchcraft::model::{Id, Material, Model};
use sketchcraft::nesting::MAX_EXPANDED;
use std::collections::HashMap;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Between a material's name and the groups its face is in, while the engine lays the model out (see `label`).
const MARK: char = '\u{1}';

pub struct Surface {
    pub outer: Vec<DVec3>,
    pub holes: Vec<Vec<DVec3>>,
    pub normal: DVec3,
    /// the groups and components it's in, outermost first: "Sofa", "Seat cushion"
    /// (one list for all the faces it's the same for)
    pub names: Arc<[String]>,
    pub material: Option<String>,
    /// sRGB
    pub color: [f32; 3],
    /// the engine's own account of the face: how its picture lies
    pub face: WFace,
}

pub struct Scene {
    pub surfaces: Vec<Surface>,
    pub materials: HashMap<String, Material>,
    /// the ends of edges that are only there to make a curve
    pub soft: Vec<DVec3>,
    /// what stands round it that isn't geometry
    pub scenery: crate::scenery::Scenery,
}

/// The biggest file that's opened, the most triangles in one, and how long it may take. Real models are well below them; a
/// small file can be made to need all the memory there is, or to keep on for days.
const MAX_FILE: u64 = 512 << 20;
const MOST_TRIANGLES: usize = 1_000_000;
const LONGEST: Duration = Duration::from_secs(120);

/// Gives up on `work` when it takes too long. The engine looks at the clock as it goes; loops of ours that could be long do too,
/// with `deadline::poll`.
pub fn in_time<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    within(LONGEST, work)
}

fn within<T>(longest: Duration, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let before = deadline::current();
    deadline::adopt(Some(Instant::now() + longest));
    let done = catch_unwind(AssertUnwindSafe(work));
    deadline::adopt(before);
    match done {
        Ok(r) => r,
        Err(e) if e.is::<deadline::Exceeded>() => bail!("this model takes too long to open: make it lighter in the program it was made in"),
        Err(e) => resume_unwind(e),
    }
}

const UNPAINTED: [f32; 3] = [0.95, 0.94, 0.91];

/// The kinds of files that are opened.
pub const OPENS: [&str; 7] = ["sketchcraft", "skp", "fbx", "obj", "glb", "gltf", "dxf"];

/// One of the kinds the engine reads, but not as a whole model by itself (`library::load_file`).
fn brought_in(path: &Path, kind: &str) -> Result<Model> {
    let bytes = std::fs::read(path)?;
    let called = sketchcraft::library::nice_name(&path.file_stem().unwrap_or_default().to_string_lossy());
    let mut m = Model::default();
    if kind == "dxf" {
        let drawn = sketchcraft::dxf::import(&mut m, &String::from_utf8_lossy(&bytes), &called, None, DVec3::ZERO)?;
        ensure!(drawn.faces > 0, "there are only lines in this drawing, and no surfaces to light: save it as a 3D model, or draw its walls and floors as faces");
    } else {
        // (the engine's reader is only reached as a command)
        let mut engine = sketchcraft::Engine::new();
        let done = engine.exec_json(&serde_json::json!({ "cmd": "import_gltf", "path": path, "name": called }).to_string());
        ensure!(done["ok"] == true, "{}", short(done["error"].as_str().unwrap_or("it couldn't be read"), 400));
        m = std::mem::take(&mut engine.model);
        crate::gltf::finish(&mut m, &bytes);
    }
    sketchcraft::library::ready_to_place(&mut m, &called)?;
    Ok(m)
}

/// A model from a file of one of the kinds in `OPENS`.
pub fn open(path: &Path) -> Result<Model> {
    let name = path.to_str().ok_or_else(|| anyhow!("the file's name isn't text"))?;
    let meta = path.metadata().with_context(|| format!("couldn't read {name}"))?;
    ensure!(meta.is_file(), "{name} isn't a file");
    ensure!(meta.len() <= MAX_FILE, "{name} is too big: RenderCraft opens models up to {} MB", MAX_FILE >> 20);
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_lowercase();
    ensure!(OPENS.contains(&kind.as_str()), "{name} isn't a kind of file RenderCraft opens: it opens {}", OPENS.map(|e| format!(".{e}")).join(", "));
    let m = if kind == "sketchcraft" {
        let text = std::fs::read_to_string(path).with_context(|| format!("couldn't read {name}"))?;
        sketchcraft::library::parse_model(&text, name).map_err(|e| anyhow!(short(&format!("{e:#}"), 400)))?.0
    } else if matches!(kind.as_str(), "glb" | "gltf" | "dxf") {
        brought_in(path, &kind).with_context(|| format!("couldn't open {name}"))?
    } else {
        sketchcraft::library::load_file(name).with_context(|| format!("couldn't open {name}"))?
    };
    // (each face carries its material's name)
    let long = |m: &Model| m.materials.keys().chain(m.faces.values().filter_map(|f| f.material.as_ref())).any(|n| n.len() > LONGEST_NAME);
    ensure!(!long(&m) && !m.definitions.values().any(|d| long(&d.model)), "{name} can't be opened: one of its materials has a name that is too long");
    // a component that holds itself, or copies of copies of copies
    m.check_nesting(MAX_EXPANDED).map_err(|why| anyhow!("{name} can't be opened: {}", short(&why, 400)))?;
    let n = m.expanded_triangles().unwrap_or(usize::MAX);
    ensure!(n <= MOST_TRIANGLES, "{name} has {:.1} million triangles, and RenderCraft draws up to {} million: make it lighter in the program it was made in", n as f64 / 1e6, MOST_TRIANGLES / 1_000_000);
    Ok(m)
}

const LONGEST_NAME: usize = 1000;

/// What's in a file can be any length, and it's put on every face, or in front of someone.
fn short(s: &str, most: usize) -> String {
    s.chars().take(most).collect()
}

/// Everything there is to see, for a camera at `eye` (flat people and trees turn to face it).
pub fn read(model: &Model, eye: DVec3) -> Scene {
    let mut chains = Chains { all: vec![], left: MOST_NAMES };
    let turned = model.facing(eye);
    let model = turned.as_ref().unwrap_or(model);
    let mut materials: HashMap<String, Material> = HashMap::new();
    for m in std::iter::once(model).chain(model.definitions.values().map(|d| &*d.model)) {
        for (name, mat) in &m.materials {
            materials.entry(name.clone()).or_insert_with(|| mat.clone());
        }
    }
    let placed: HashMap<Id, Vec<String>> = model.instances.iter().map(|(id, i)| (*id, chains.fits(above(model, i.parent).into_iter().chain((!i.name.is_empty()).then(|| short(&i.name, 200))).collect()))).collect();

    let mut labelled = model.clone();
    label(&mut labelled, None, &mut chains);
    for d in labelled.definitions.values_mut() {
        let name = d.name.clone();
        label(Arc::make_mut(&mut d.model), Some(&name), &mut chains);
    }
    // (a part's names after those of the component that it's in: worked out once for each pair)
    let mut whole: HashMap<(Option<Id>, usize), Arc<[String]>> = HashMap::new();
    let surfaces = labelled.world_faces().into_iter().map(|mut face| {
        let tag = face.material.take().unwrap_or_default();
        let (material, chain) = tag.rsplit_once(MARK).and_then(|(m, n)| Some((m, n.parse::<usize>().ok()?))).unwrap_or((&tag, usize::MAX));
        let material = Some(material).filter(|m| !m.is_empty()).map(str::to_string);
        let owner = Some(face.owner).filter(|o| face.face.is_none() && placed.contains_key(o));
        let names = whole.entry((owner, chain)).or_insert_with(|| {
            let outer = owner.and_then(|o| placed.get(&o)).into_iter().flatten().cloned();
            let own = chains.all.get(chain).cloned().unwrap_or_default();
            chains.fits(outer.chain(own).collect()).into()
        }).clone();
        let color = material.as_ref().and_then(|m| materials.get(m)).map(|m| m.color).or(face.color).unwrap_or(UNPAINTED);
        face.material = material.clone();
        Surface { outer: face.outer.clone(), holes: face.holes.clone(), normal: face.normal, names, material, color, face }
    });
    let soft = model.world_edges().iter().filter(|e| e.soft).flat_map(|e| [e.a, e.b]).collect();
    Scene { surfaces: surfaces.collect(), materials, soft, scenery: crate::scenery::Scenery::of(model) }
}

/// How many bytes of names a model's faces have between them; the rest go without. (A file can have a name for every face,
/// in as many groups as it likes, and repeat them all a million times.)
const MOST_NAMES: usize = 128 << 20;

/// The names of groups in groups, each list of them once.
struct Chains {
    all: Vec<Vec<String>>,
    left: usize,
}

impl Chains {
    /// The list, if there's room for it.
    fn fits(&mut self, names: Vec<String>) -> Vec<String> {
        let takes = names.iter().map(|n| n.len() + 24).sum::<usize>() + 24;
        match self.left.checked_sub(takes) {
            Some(left) => {
                self.left = left;
                names
            }
            None => vec![],
        }
    }
}

/// The engine lays faces out in the world, but doesn't say which group inside a component each came from. So each face
/// carries that along in its material's name, as a number.
fn label(m: &mut Model, component: Option<&str>, chains: &mut Chains) {
    let mut known: HashMap<Option<Id>, usize> = HashMap::new();
    let mut faces = std::mem::take(&mut m.faces);
    for f in faces.values_mut() {
        let at = *known.entry(f.group).or_insert_with(|| {
            let names = component.map(|n| short(n, 200)).into_iter().chain(above(m, f.group)).collect();
            let names = chains.fits(names);
            chains.all.push(names);
            chains.all.len() - 1
        });
        f.material = Some(format!("{}{MARK}{at}", f.material.take().unwrap_or_default()));
    }
    m.faces = faces;
}

/// The group's name after those around it.
fn above(m: &Model, mut at: Option<Id>) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(g) = at.and_then(|id| m.groups.get(&id)) {
        out.push(short(&g.name, 200));
        if out.len() > 64 {
            break; // groups that hold each other
        }
        at = g.parent;
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_knows_its_furniture() {
        let s = read(&open(Path::new("scene/room.sketchcraft")).unwrap(), DVec3::ZERO);
        let shade = s.surfaces.iter().find(|f| f.names.first().is_some_and(|n| n == "Floor lamp") && f.names.last().is_some_and(|n| n == "Shade"));
        assert_eq!(shade.unwrap().material.as_deref(), Some("linen"));
        assert!(s.surfaces.iter().any(|f| f.material.as_deref() == Some("glass") && f.names[0] == "Picture window"));
    }

    /// A model with components (by number) that hold others: (which, how many times).
    fn nested(parts: &[(u64, u64, usize)], top: (u64, usize)) -> String {
        let place = |(def, n): (u64, usize)| -> serde_json::Map<String, serde_json::Value> { (0..n).map(|i| ((100 + i).to_string(), serde_json::json!({ "def": def, "name": "", "transform": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, i, 0, 0, 1] }))).collect() };
        let triangle = serde_json::json!({ "next_id": 9, "vertices": { "1": { "p": [0, 0, 0] }, "2": { "p": [1, 0, 0] }, "3": { "p": [0, 1, 0] } }, "edges": {}, "faces": { "4": { "outer": [1, 2, 3] } }, "groups": {}, "materials": {} });
        let holding = |i| serde_json::json!({ "next_id": 9999, "vertices": {}, "edges": {}, "faces": {}, "groups": {}, "materials": {}, "instances": i });
        let mut defs = serde_json::Map::from_iter([("1".into(), serde_json::json!({ "name": "Leaf", "model": triangle }))]);
        defs.extend(parts.iter().map(|(id, def, n)| (id.to_string(), serde_json::json!({ "name": format!("Part {id}"), "model": holding(place((*def, *n))) }))));
        let mut m = holding(place(top));
        m["definitions"] = defs.into();
        m.to_string()
    }

    #[test]
    fn a_small_file_that_is_an_enormous_model_is_refused() {
        let dir = std::env::temp_dir().join(format!("rendercraft-model-{}", crate::safe::fresh()));
        let open = |text: String| {
            crate::safe::write(&dir.join("a.sketchcraft"), text.as_bytes()).unwrap();
            super::open(&dir.join("a.sketchcraft"))
        };
        assert!(open(nested(&[(2, 1, 10)], (2, 10))).is_ok());
        let says = |text| format!("{:#}", open(text).err().unwrap());
        assert!(says(nested(&[(2, 2, 1)], (2, 1))).contains("contains itself"));
        assert!(says(nested(&[(2, 1, 1000), (3, 2, 1000)], (3, 1000))).contains("can't be opened"));
        assert!(says(nested(&[(2, 1, 150), (3, 2, 150)], (3, 60))).contains("1.4 million triangles"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_takes_too_long_is_given_up() {
        let e = within(Duration::ZERO, || -> Result<()> {
            loop {
                deadline::poll();
            }
        });
        assert!(e.unwrap_err().to_string().contains("too long"));
        assert!(deadline::current().is_none());
        assert_eq!(in_time(|| Ok(1)).unwrap(), 1);
    }

    #[test]
    fn what_is_too_long_is_cut_short() {
        let dir = std::env::temp_dir().join(format!("rendercraft-model-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.sketchcraft")).unwrap();
        assert!(open(&dir.join("folder.sketchcraft")).unwrap_err().to_string().contains("isn't a file"));
        let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read("scene/room.sketchcraft").unwrap()).unwrap();
        for g in m["groups"].as_object_mut().unwrap().values_mut() {
            g["name"] = "é".repeat(5_000).into();
        }
        std::fs::write(dir.join("long.sketchcraft"), m.to_string()).unwrap();
        let s = read(&open(&dir.join("long.sketchcraft")).unwrap(), DVec3::ZERO);
        assert!(s.surfaces.iter().flat_map(|f| f.names.iter()).all(|n| n.chars().count() <= 200));
        m["materials"] = "x".repeat(50_000).into();
        std::fs::write(dir.join("bad.sketchcraft"), m.to_string()).unwrap();
        assert!(format!("{:#}", open(&dir.join("bad.sketchcraft")).err().unwrap()).len() < 2_000);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_are_shared_and_only_so_many_are_kept() {
        let mut c = Chains { all: vec![], left: 100 };
        assert_eq!(c.fits(vec!["x".repeat(40)]).len(), 1);
        assert!(c.fits(vec!["x".repeat(40)]).is_empty() && c.left == 12);
        let s = read(&open(Path::new("scene/room.sketchcraft")).unwrap(), DVec3::ZERO);
        let different: std::collections::HashSet<_> = s.surfaces.iter().map(|f| f.names.as_ptr()).collect();
        assert!(different.len() * 3 < s.surfaces.len(), "{} of {}", different.len(), s.surfaces.len());
    }

    #[test]
    fn a_component_names_its_parts() {
        let inner: Model = serde_json::from_value(serde_json::json!({
            "next_id": 9,
            "vertices": {"1": {"p": [0, 0, 0], "group": 5}, "2": {"p": [1, 0, 0], "group": 5}, "3": {"p": [0, 1, 0], "group": 5}},
            "edges": {}, "faces": {"4": {"outer": [1, 2, 3], "material": "clear", "group": 5}},
            "groups": {"5": {"name": "Pane"}}, "materials": {"clear": {"color": [0.5, 0.6, 0.7]}}
        }))
        .unwrap();
        let mut m = Model::default();
        m.definitions.insert(1, serde_json::from_value(serde_json::json!({"name": "Window", "model": inner})).unwrap());
        for (id, name, x) in [(2, "Left", 0.0), (3, "", 5.0)] {
            m.instances.insert(id, serde_json::from_value(serde_json::json!({"def": 1, "name": name, "transform": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, 0, 0, 1]})).unwrap());
        }
        let s = read(&m, DVec3::ZERO);
        assert_eq!(s.surfaces.iter().map(|f| f.names.join("/")).collect::<Vec<_>>(), ["Left/Window/Pane", "Window/Pane"]);
        assert_eq!((s.surfaces[0].material.as_deref(), s.surfaces[0].color), (Some("clear"), [0.5, 0.6, 0.7]));
        assert_eq!(s.surfaces[1].outer[0].x, 5.0);
    }
}
