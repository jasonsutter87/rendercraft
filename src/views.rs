//! Views a person saved, with a name: kept on this computer beside how the model was lit. The model's own file is never touched.

use crate::setup::{self, usual, Sane, MOST_LISTED};
use crate::trace::Camera;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The most characters in a name, so one can't fill the panel.
const LONGEST: usize = 60;

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Mine {
    pub list: Vec<(String, Camera)>,
}

impl Sane for Mine {
    fn sane(&self) -> bool {
        let camera = |c: &Camera| c.eye.to_array().into_iter().chain(c.target.to_array()).chain([c.fov, c.lens]).chain(c.focus).all(usual)
            && (0.1..=179.0).contains(&c.fov)
            && c.cut.is_none_or(|k| k.toward.is_normalized() && usual(k.at));
        self.list.len() <= MOST_LISTED && self.list.iter().all(|(n, c)| !n.trim().is_empty() && n.chars().count() <= LONGEST && camera(c))
    }
}

/// Where saved views are kept, beside the file that has how the model is lit.
pub fn beside(setup: &Path) -> PathBuf {
    setup.with_extension("views.json")
}

/// Where a model's saved views are kept.
pub fn file(model: &Path) -> Option<PathBuf> {
    Some(beside(&setup::file(model)?))
}

/// What was saved, in the file there is for it; nothing if there's nothing, or it can't be read.
pub fn read(at: &Path) -> Vec<(String, Camera)> {
    setup::read::<Mine>(at).map(|m| m.list).unwrap_or_default()
}

/// What was saved for a model.
pub fn load(model: &Path) -> Vec<(String, Camera)> {
    file(model).map(|f| read(&f)).unwrap_or_default()
}

/// A name as it's kept: no space round it, and not too long.
pub fn clean(name: &str) -> String {
    name.trim().chars().take(LONGEST).collect::<String>().trim_end().to_string()
}

/// Is it a name of one of these already? (Capitals don't make another.)
pub fn taken(name: &str, lists: &[&[(String, Camera)]]) -> bool {
    lists.iter().flat_map(|l| l.iter()).any(|v| v.0.eq_ignore_ascii_case(name))
}

/// "View 1", "View 2"...: the first that isn't a name yet.
pub fn next_name(lists: &[&[(String, Camera)]]) -> String {
    (1..).map(|i| format!("View {i}")).find(|n| !taken(n, lists)).unwrap_or_default()
}

/// A view by its name, one of the model's or one that was saved (capitals don't matter).
pub fn find<'a>(model: &'a [(String, Camera)], mine: &'a [(String, Camera)], name: &str) -> Option<&'a Camera> {
    model.iter().chain(mine).find(|v| v.0.eq_ignore_ascii_case(name)).map(|v| &v.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    fn at(x: f32) -> Camera {
        Camera { eye: Vec3::new(x, -3.0, 1.5), target: Vec3::new(x, 0.0, 1.5), fov: 45.0, lens: 0.02, focus: Some(2.5), shape: Default::default(), cut: None }
    }

    #[test]
    fn saved_views_come_back_and_names_are_kept_apart() {
        let model = vec![("Sofa".to_string(), at(0.0))];
        let mine = vec![("By the door".to_string(), at(1.0))];
        assert_eq!(find(&model, &mine, "by the DOOR"), Some(&mine[0].1));
        assert_eq!(find(&model, &mine, "sofa"), Some(&model[0].1));
        assert!(find(&model, &mine, "Kitchen").is_none());
        assert!(taken("SOFA", &[&model, &mine]) && !taken("Hall", &[&model, &mine]));
        assert_eq!(next_name(&[&[("View 1".to_string(), at(0.0))], &mine]), "View 2");
        assert_eq!(clean("  Hall  "), "Hall");
        assert_eq!(clean(&"x".repeat(200)).len(), LONGEST);
        // (kept with its blur and what's sharp, and read back the same)
        let at_ = std::env::temp_dir().join(format!("rendercraft-views-{}.json", crate::safe::fresh()));
        setup::write(&at_, &Mine { list: mine.clone() }).unwrap();
        assert_eq!(setup::read::<Mine>(&at_).map(|m| m.list), Some(mine));
        // (and what nobody could have saved is left alone)
        std::fs::write(&at_, r#"{"list":[["",{"eye":[0,0,0],"target":[0,1,0],"fov":45.0,"lens":0.0,"focus":null}]]}"#).unwrap();
        assert!(setup::read::<Mine>(&at_).is_none());
        std::fs::write(&at_, r#"{"list":[["Hall",{"eye":[0,0,1e30],"target":[0,1,0],"fov":45.0,"lens":0.0,"focus":null}]]}"#).unwrap();
        assert!(setup::read::<Mine>(&at_).is_none());
        for odd in [r#""fov":0.0"#, r#""fov":-45.0"#, r#""fov":1e6"#, r#""fov":45.0,"cut":{"toward":[0,0,0],"at":1}"#, r#""fov":45.0,"cut":{"toward":[0,0,1],"at":1e30}"#] {
            std::fs::write(&at_, format!(r#"{{"list":[["Hall",{{"eye":[0,0,0],"target":[0,1,0],{odd},"lens":0.0,"focus":null}}]]}}"#)).unwrap();
            assert!(setup::read::<Mine>(&at_).is_none(), "{odd}");
        }
        std::fs::remove_file(at_).unwrap();
    }
}
