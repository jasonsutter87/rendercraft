//! How a model was last lit: kept on this computer, so that it's the same when the model is opened again. The model's own
//! file is never touched.

use crate::sun;
use crate::trace::{Dials, Light};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Setup {
    pub sun: [f32; 2],
    pub brighter: f32,
    pub haze: f32,
    pub lamps: bool,
    pub dials: Dials,
    /// what the model's own lights are called here, if not as they came
    pub names: HashMap<u64, String>,
}

impl Setup {
    /// What there is to see by then.
    pub fn light(&self) -> Light {
        // (the first wisps of haze count most)
        Light { lamps: self.lamps, haze: (self.haze / 100.0).powi(2) * 0.5, ..sun::light(self.sun[0], self.sun[1]) }
    }
}

/// A number for some bytes that is the same in every version of this program (FNV-1a).
pub fn number(of: &[u8]) -> u64 {
    of.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// Where this program keeps things on this computer.
pub fn place() -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).filter(|v| !v.is_empty()).map(PathBuf::from);
    let at = if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        var("APPDATA")?
    } else {
        var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?
    };
    Some(at.join("RenderCraft"))
}

/// The file for a model's setup.
pub fn file(model: &Path) -> Option<PathBuf> {
    let whole = model.canonicalize().unwrap_or_else(|_| model.to_path_buf());
    Some(place()?.join("setups").join(format!("{:016x}.json", number(whole.to_string_lossy().as_bytes()))))
}

/// Where it's remembered how the window is laid out.
pub fn layout() -> Option<PathBuf> {
    Some(place()?.join("layout.json"))
}

/// None when there isn't one, or it can't be read: then the model is lit as it came.
pub fn read<T: serde::de::DeserializeOwned>(at: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(at).ok()?).ok()
}

/// All of it or nothing: half a file would lose what was there.
pub fn write(at: &Path, s: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = at.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = at.with_extension("new");
    std::fs::write(&new, serde_json::to_vec(s)?)?;
    std::fs::rename(&new, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Dial, Own, Within};
    use glam::Vec3;

    #[test]
    fn a_setup_comes_back_as_it_was() {
        let dial = Dial { on: false, kelvin: 5000.0, colour: Some(Vec3::X), stops: -1.5, beam: Some(30.0), aim: Some(Vec3::Y) };
        let shade = Within { ray: [Vec3::X, Vec3::Z], lo: Vec3::ZERO, hi: Vec3::ONE, mouth: Some([Vec3::Y, Vec3::Z]) };
        let own = vec![Own { shade: Some(shade), name: "Key light".into(), radius: 0.2, ..Own::new(Vec3::ONE, dial) }, Own { panel: Some([Vec3::X, Vec3::Y]), ..Own::new(Vec3::ZERO, dial) }];
        let s = Setup { sun: [250.0, -14.0], brighter: 0.5, haze: 35.0, lamps: true, dials: Dials { set: [(u64::MAX, dial)].into(), own }, names: [(7, "By the door".into())].into() };
        let at = std::env::temp_dir().join(format!("rendercraft-setup-{}", std::process::id())).join("a.json");
        assert!(read::<Setup>(&at).is_none());
        write(&at, &s).unwrap();
        write(&at, &s).unwrap();
        assert_eq!(read(&at), Some(s));
        std::fs::write(&at, b"{\"sun\":").unwrap();
        assert!(read::<Setup>(&at).is_none());
        let _ = std::fs::remove_dir_all(at.parent().unwrap());
    }
}
