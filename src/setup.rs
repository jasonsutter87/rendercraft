//! How a model was last lit: kept on this computer, so that it's the same when the model is opened again. The model's own
//! file is never touched.

use crate::look::Post;
use crate::place::Place;
use crate::sun;
use crate::trace::{Coats, Dial, Dials, Light, Own, MOST_OWN};
use crate::weather::Weather;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use sha2::{Digest, Sha256};
use std::io::Read;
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
    /// the materials a person has taken over and changed
    #[serde(default)]
    pub coats: Coats,
    /// the finishing touches: warmth, contrast, bloom
    #[serde(default)]
    pub post: Post,
    /// the sky's mood: clouds and overcast
    #[serde(default)]
    pub weather: Weather,
    /// the sky drawn here, with its weather, even though the model brought its own picture of one
    #[serde(default)]
    pub drawn_sky: bool,
    /// a photographed sky that was picked here, in place of both
    #[serde(default)]
    pub sky: Option<crate::skies::Sky>,
    /// where the model is on Earth, if that's known, and when: for the real sun (#841)
    #[serde(default)]
    pub place: Place,
}

impl Setup {
    /// What there is to see by then.
    pub fn light(&self) -> Light {
        let w = self.weather;
        let mut l = sun::light(self.sun[0], self.sun[1]);
        l.lamps = self.lamps;
        // (the first wisps of haze count most)
        l.haze = (self.haze / 100.0).powi(2) * 0.5;
        l.air = w.sees(l.air);
        // the sky carries its clouds to the shader; overcast softens the sun, dims it, and fills the scene from a greyer sky
        (l.clouds, l.grey) = (w.clouds, w.grey);
        l.sun_strength *= 1.0 - 0.9 * w.grey;
        l.sun_size += w.grey * 7.0;
        l.sky *= 1.0 + 0.8 * w.grey;
        l.map = !self.drawn_sky;
        if let Some(s) = &self.sky {
            s.over(&mut l);
        }
        l.behind = !self.post.backdrop.is_sky();
        l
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

/// The same, for what must not be left there by a test: those have a place of their own.
pub fn own_place() -> Option<PathBuf> {
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("rendercraft-tests-{}", std::process::id())));
    }
    place()
}

/// The file for a model's setup.
pub fn file(model: &Path) -> Option<PathBuf> {
    let whole = model.canonicalize().unwrap_or_else(|_| model.to_path_buf());
    // (not `number`: it's easy to find two paths with the same one, and they would share their lights)
    let name: String = Sha256::digest(whole.to_string_lossy().as_bytes()).iter().take(16).map(|b| format!("{b:02x}")).collect();
    Some(place()?.join("setups").join(format!("{name}.json")))
}

/// Where it's remembered how the window is laid out.
pub fn layout() -> Option<PathBuf> {
    Some(place()?.join("layout.json"))
}

/// The most that's read of a file kept here, and the most there can be in one of anything that's listed.
const MOST: u64 = 16 << 20;
pub const MOST_LISTED: usize = 10_000;

/// Is it something that could have been kept? A file can be damaged, or changed by hand, and one enormous number is enough
/// to make a film of a million pictures, or a window nobody can find.
pub trait Sane {
    fn sane(&self) -> bool;
}

/// A number that a person could have meant.
pub fn usual(x: f32) -> bool {
    x.abs() < 1e7
}

impl Sane for Setup {
    fn sane(&self) -> bool {
        let dial = |d: &Dial| usual(d.kelvin) && d.stops.abs() <= 16.0 && d.beam.is_none_or(usual) && [d.colour, d.aim].into_iter().flatten().all(|v| v.to_array().into_iter().all(usual)) && d.profile.as_ref().is_none_or(crate::trace::profile_sane);
        let group = |g: &crate::trace::LightGroup| g.name.chars().count() <= 200 && usual(g.kelvin) && g.stops.abs() <= 16.0 && g.colour.is_none_or(|c| c.to_array().into_iter().all(|v| usual(v) && v >= 0.0));
        // (a picture on another computer isn't even looked for: on Windows that says who you are)
        let decal = |d: &crate::trace::Decal| crate::safe::here(&d.picture).is_ok() && [d.at, d.facing].iter().all(|v| v.to_array().into_iter().all(usual)) && d.width > 0.0 && usual(d.width) && usual(d.turn);
        let own = |o: &Own| dial(&o.dial) && usual(o.radius) && std::iter::once(o.at).chain(o.panel.into_iter().flatten()).all(|v| v.to_array().into_iter().all(usual));
        [self.sun[0], self.sun[1], self.brighter, self.haze].into_iter().all(usual)
            && self.dials.set.len().max(self.names.len()) <= MOST_LISTED
            && self.dials.own.len() <= MOST_OWN
            && self.coats.set.len() <= MOST_LISTED
            && self.post.sane()
            && self.weather.sane()
            && self.place.sane()
            && self.sky.as_ref().is_none_or(crate::skies::Sky::sane)
            && self.dials.set.values().all(dial)
            && self.dials.own.iter().all(own)
            && self.coats.set.values().all(|c| c.sane())
            && self.dials.groups.len() < 250
            && self.dials.groups.iter().all(group)
            && self.coats.decals.len() <= crate::trace::MOST_DECALS
            && self.coats.decals.iter().all(decal)
            && self.coats.props.sane()
    }
}

/// None when there isn't one, or it can't be read: then the model is lit as it came.
pub fn read<T: serde::de::DeserializeOwned + Sane>(at: &Path) -> Option<T> {
    let mut all = Vec::new();
    std::fs::File::open(at).ok()?.take(MOST).read_to_end(&mut all).ok()?;
    serde_json::from_slice(&all).ok().filter(T::sane)
}

/// All of it or nothing: half a file would lose what was there.
pub fn write(at: &Path, s: &impl Serialize) -> anyhow::Result<()> {
    crate::safe::write(at, &serde_json::to_vec(s)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::{Coat, Coats, Dial, Own, Within};
    use crate::place::{Date, Spot};
    use crate::props::{Lawn, Prop, Props};
    use glam::Vec3;

    #[test]
    fn a_setup_comes_back_as_it_was() {
        let dial = Dial { on: false, kelvin: 5000.0, colour: Some(Vec3::X), stops: -1.5, beam: Some(30.0), aim: Some(Vec3::Y), profile: Some(crate::trace::Profile::WallWash), group: 1 };
        let shade = Within { ray: [Vec3::X, Vec3::Z], lo: Vec3::ZERO, hi: Vec3::ONE, mouth: Some([Vec3::Y, Vec3::Z]) };
        let own = vec![Own { shade: Some(shade), name: "Key light".into(), radius: 0.2, ..Own::new(Vec3::ONE, dial) }, Own { panel: Some([Vec3::X, Vec3::Y]), ..Own::new(Vec3::ZERO, dial) }];
        let coat = Coat { name: Some("Oak".into()), rough: Some(0.2), glass: Some(true), color: Some(Vec3::new(0.3, 0.2, 0.1)), ..Default::default() };
        let post = Post { warmth: 0.4, contrast: -0.2, bloom: 0.3, ..Default::default() };
        let weather = Weather { clouds: 0.7, grey: 0.3, clear: 0.6 };
        let s = Setup { sun: [250.0, -14.0], brighter: 0.5, haze: 35.0, lamps: true, dials: Dials { set: [(u64::MAX, dial)].into(), own, groups: vec![crate::trace::LightGroup { name: "Ceiling".into(), stops: -1.0, ..Default::default() }] }, names: [(7, "By the door".into())].into(), coats: Coats { set: [("walnut".into(), coat)].into(), decals: vec![crate::trace::Decal::new("sign.png".into(), Vec3::ONE, Vec3::Y)], props: Props { set: vec![Prop { turn: 90.0, walk: vec![Vec3::X], pace: 2.0, ..Prop::new("person-man", Vec3::ONE) }], lawns: vec![Lawn::new(Vec3::ZERO, Vec3::ONE)], lands: vec![crate::land::Land::new(crate::land::Form::Map("h.png".into()), Vec3::ONE)], rows: vec![crate::rows::Row { path: vec![Vec3::X, Vec3::Y], ..crate::rows::Row::new(&["tree-pine"]) }], covers: vec![crate::cover::Cover::new(Vec3::ONE, crate::cover::Mix::Meadow)], woods: vec![crate::woods::Wood { layer: crate::woods::Layer::Background, mix: crate::woods::Growth::ShrubBorder, eye: Vec3::ONE, at: Vec3::X, wide: 30.0, density: 0.6, clumping: 0.4, size: 1.2, seed: 3, hidden: true }], breeze: 0.5, now: None } }, post, weather, drawn_sky: true, sky: Some(crate::skies::Sky { turn: 40.0, behind: 0.5, ..crate::skies::Sky::new(crate::skies::said("golden")) }), place: Place { own: Some(Spot { lat: -23.5, lon: -46.6, north: 15.0 }), file: None, real: true, date: Some(Date { year: 2026, month: 6, day: 21 }), hours: 16.5 } };
        let at = std::env::temp_dir().join(format!("rendercraft-setup-{}", std::process::id())).join("a.json");
        assert!(read::<Setup>(&at).is_none());
        write(&at, &s).unwrap();
        write(&at, &s).unwrap();
        assert_eq!(read(&at), Some(s));
        std::fs::write(&at, b"{\"sun\":").unwrap();
        assert!(read::<Setup>(&at).is_none());
        let _ = std::fs::remove_dir_all(at.parent().unwrap());
    }

    #[test]
    fn a_setup_kept_before_places_still_opens_and_one_nobody_could_have_made_does_not() {
        // (as 0.3 wrote it: nothing about a place)
        let old = r#"{"sun":[250.0,30.0],"brighter":0.0,"haze":0.0,"lamps":true,"dials":{"set":{},"own":[]},"names":{}}"#;
        let s: Setup = serde_json::from_str(old).unwrap();
        assert!(s.sane() && s.place == Place::default() && s.place.hours == 13.0 && !s.place.real);
        let at = std::env::temp_dir().join(format!("rendercraft-place-{}.json", crate::safe::fresh()));
        for (place, ok) in [(r#"{"own":{"lat":-23.5,"lon":-46.6}}"#, true), (r#"{"own":{"lat":123.0,"lon":0.0}}"#, false), (r#"{"hours":30.0}"#, false), (r#"{"date":{"year":2026,"month":2,"day":31}}"#, false), (r#"{"own":{"lat":1.0,"lon":1.0,"north":720.0}}"#, false)] {
            std::fs::write(&at, old.replace(r#""names":{}"#, &format!(r#""names":{{}},"place":{place}"#))).unwrap();
            assert_eq!(read::<Setup>(&at).is_some(), ok, "{place}");
        }
        std::fs::remove_file(at).unwrap();
    }

    #[test]
    fn what_nobody_could_have_kept_is_left_alone() {
        use crate::film::Film;
        let at = std::env::temp_dir().join(format!("rendercraft-sane-{}.json", crate::safe::fresh()));
        let film = |length: &str| {
            std::fs::write(&at, format!("{{\"length\":{length},\"camera\":[],\"light\":[]}}")).unwrap();
            read::<Film>(&at).is_some()
        };
        assert!(film("5") && !film("1e30") && !film("1e300") && !film("-1"));
        let mut s = Setup::default();
        for (n, ok) in [(MOST_OWN, true), (MOST_OWN + 1, false)] {
            s.dials.own = vec![Own { at: Vec3::ZERO, dial: Dial::default(), shade: None, name: String::new(), radius: 0.1, panel: None, id: 0 }; n];
            write(&at, &s).unwrap();
            assert_eq!(read::<Setup>(&at).is_some(), ok);
        }
        std::fs::remove_file(at).unwrap();
    }
}
