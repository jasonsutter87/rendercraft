//! Edit in SketchCraft (#96): from the picture back to the model it's of. SketchCraft is only started, or brought to the
//! front if it's open; the model's file isn't touched from here.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use super::{App, Note};

const ID: &str = "com.jasonsutter.sketchcraft";

/// How SketchCraft gets to the model.
#[derive(Debug, PartialEq)]
enum Way {
    /// what's open here is the copy SketchCraft made of its own model, which is still open there: it only has to come forward
    Forward,
    /// a file of the person's own: it's opened there
    File(PathBuf),
}

/// Is it a copy SketchCraft made of its model? They are at …/com.jasonsutter.sketchcraft/rendercraft/<which>/<its name>.sketchcraft.
pub(super) fn is_copy(from: &Path) -> bool {
    let mut up = from.ancestors().skip(1).filter_map(|a| a.file_name()?.to_str());
    up.next().is_some_and(|which| which.len() == 16 && which.bytes().all(|b| b.is_ascii_hexdigit())) && up.next() == Some("rendercraft") && up.next() == Some(ID)
}

fn way(from: &Path) -> Option<Way> {
    let from = std::path::absolute(from).ok()?;
    if !from.extension()?.eq_ignore_ascii_case("sketchcraft") {
        return None;
    }
    // (an assistant's copy is in a folder of the system's that is gone afterwards. Neither that nor SketchCraft's own is what
    // should be edited)
    let passing = from.ancestors().filter_map(|a| a.file_name()?.to_str()).any(|n| n.starts_with("sketchcraft-rendercraft"));
    Some(if is_copy(&from) || passing { Way::Forward } else { Way::File(from) })
}

/// Where SketchCraft's installers put it.
fn places() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return [Some("/Applications/SketchCraft.app".into()), env("HOME").map(|h| h.join("Applications/SketchCraft.app"))].into_iter().flatten().collect();
    }
    if cfg!(windows) {
        return [env("LOCALAPPDATA"), env("ProgramFiles")].into_iter().flatten().map(|d| d.join("SketchCraft").join("sketchcraft-app.exe")).collect();
    }
    vec!["/usr/bin/sketchcraft-app".into(), "/usr/local/bin/sketchcraft-app".into()]
}

/// Starting it does both: one that's open already takes the file over, or just comes to the front.
fn command(app: &Path, way: &Way) -> Command {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/open");
        c.arg("-a").arg(app);
        c
    } else {
        Command::new(app)
    };
    if let Way::File(f) = way {
        c.arg(f);
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

impl App {
    /// Did what's open come from SketchCraft?
    pub(super) fn from_sketchcraft(&self) -> bool {
        self.name.is_some() && self.from.as_deref().and_then(way).is_some()
    }

    pub(super) fn edit_in_sketchcraft(&mut self) {
        let Some(way) = self.from.as_deref().and_then(way) else { return };
        let Some(app) = places().into_iter().find(|p| p.exists()) else {
            self.note = Some(Note::Trouble("SketchCraft wasn't found on this computer. It's free, at trysketchcraft.com".into()));
            return;
        };
        match command(&app, &way).spawn() {
            // (waited for, so that nothing is left of it when it's done)
            Ok(mut c) => _ = std::thread::spawn(move || c.wait()),
            Err(e) => self.note = Some(Note::Trouble(format!("SketchCraft didn't start: {e}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_back_is_to_the_model_and_never_to_a_copy_of_it() {
        let base = std::env::temp_dir();
        let own = base.join("My house.sketchcraft");
        assert_eq!(way(&own), Some(Way::File(own.clone())));
        assert_eq!(way(&base.join(ID).join("rendercraft/0123456789abcdef/live.sketchcraft")), Some(Way::Forward));
        // (one that only looks like it is a file like any other)
        let other = base.join("rendercraft/0123456789abcdef/live.sketchcraft");
        assert_eq!(way(&other), Some(Way::File(other.clone())));
        assert_eq!(way(&base.join("house.glb")), None);
        // a file is one whole argument, whatever it's called, and never an option
        let odd = way(Path::new("-n; rm x.sketchcraft")).unwrap();
        let c = command(Path::new("/x/SketchCraft.app"), &odd);
        let last = c.get_args().last().unwrap();
        assert!(Path::new(last).is_absolute() && last.to_string_lossy().ends_with("-n; rm x.sketchcraft"));
        assert!(!command(Path::new("/x/SketchCraft.app"), &Way::Forward).get_args().any(|a| a.to_string_lossy().ends_with(".sketchcraft")));
    }
}
