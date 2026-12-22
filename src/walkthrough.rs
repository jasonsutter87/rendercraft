//! Making a walkthrough: a panorama from each place, all looking north, and the page that links them (see `walk`).

use crate::setup::Setup;
use crate::studio::{pano_picture, Stage};
use crate::trace::{Camera, Card};
use crate::walk;
use anyhow::{bail, ensure, Result};
use glam::Vec3;
use std::path::PathBuf;

/// A walkthrough to make: the places, how they're lit, how tall each panorama is (it is twice as wide), how clean, and where it goes.
pub struct Walk {
    /// what the page is called (the model's name)
    pub name: String,
    pub places: Vec<(String, Camera)>,
    pub setup: Setup,
    pub ceiling: bool,
    pub height: u32,
    pub samples: u32,
    pub to: PathBuf,
    /// write over a file that's there (the window has asked already; a command or a script may not)
    pub replace: bool,
}

impl Walk {
    /// Said before the work, which takes a while: is it a walkthrough that can be made?
    pub fn check(&self) -> Result<()> {
        ensure!(self.places.len() >= 2, "a walkthrough goes between places: it needs at least two (a view, or a place to stand with eye)");
        ensure!(walk::HEIGHTS.contains(&self.height), "a panorama is {} pixels tall", walk::HEIGHTS.map(|h| h.to_string()).join(", "));
        let most = walk::most_places(self.height);
        ensure!(self.places.len() <= most, "{} places is more than a phone can hold: a walkthrough with panoramas {} tall has up to {most}", self.places.len(), self.height);
        Ok(())
    }

    /// How much there is to do, in samples.
    pub fn work(&self) -> u32 {
        self.samples * self.places.len() as u32
    }
}

/// Draws each place and writes the page. `on(done)` says how many samples are done of `work()`, and returns false to stop (nothing
/// is written then).
pub fn make(card: &Card, stage: &Stage, walk: &Walk, mut on: impl FnMut(u32) -> bool) -> Result<bool> {
    walk.check()?;
    let stops = walk::plan(&walk.places, |c| stage.seen(c, walk.ceiling).0);
    let mut pictures = Vec::with_capacity(walk.places.len());
    for (i, (_, camera)) in walk.places.iter().enumerate() {
        let before = i as u32 * walk.samples;
        match pano_picture(card, stage, &walk::facing_north(camera), &walk.setup, walk.ceiling, walk.height, walk.samples, |done| on(before + done))? {
            Some(p) => pictures.push(p),
            None => return Ok(false),
        }
    }
    let page = walk::page(&walk.name, &stops, &pictures)?;
    crate::safe::bytes(&walk.to, page.as_bytes(), walk.replace)?;
    Ok(true)
}

/// A place to stand that isn't a view: where the eye is (metres), looking north, with a name if it has one.
pub struct Stand {
    pub name: Option<String>,
    pub eye: Vec3,
}

/// The places of a walkthrough: views by name (`all` is every one, the model's and then those saved here), then places to stand. With
/// neither asked for, every view.
pub fn choose(model: &[(String, Camera)], mine: &[(String, Camera)], views: &[String], stands: &[Stand]) -> Result<Vec<(String, Camera)>> {
    let mut all: Vec<(String, Camera)> = vec![];
    let add = |v: &(String, Camera), all: &mut Vec<(String, Camera)>| {
        if !all.iter().any(|a| a.0.eq_ignore_ascii_case(&v.0)) {
            all.push(v.clone());
        }
    };
    if views.is_empty() && stands.is_empty() {
        model.iter().chain(mine).for_each(|v| add(v, &mut all));
    }
    for name in views {
        if name.eq_ignore_ascii_case("all") {
            model.iter().chain(mine).for_each(|v| add(v, &mut all));
            continue;
        }
        let Some(camera) = crate::views::find(model, mine, name) else {
            bail!("there is no view called \"{name}\"; there is: {}", model.iter().chain(mine).map(|v| v.0.as_str()).collect::<Vec<_>>().join(", "));
        };
        add(&(name.clone(), camera.clone()), &mut all);
    }
    for stand in stands {
        ensure!(stand.eye.is_finite(), "a place to stand is three numbers");
        let name = stand.name.as_deref().map(crate::views::clean).filter(|n| !n.is_empty()).unwrap_or_else(|| (all.len() + 1..).map(|i| format!("Place {i}")).find(|n| !all.iter().any(|a| a.0.eq_ignore_ascii_case(n))).unwrap_or_default());
        all.push((name, Camera { eye: stand.eye, target: stand.eye + Vec3::Y, fov: 60.0, lens: 0.0, focus: None, shape: Default::default(), cut: None }));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(name: &str, x: f32) -> (String, Camera) {
        (name.to_string(), Camera { eye: Vec3::new(x, 0.0, 1.6), target: Vec3::new(x, 3.0, 1.6), fov: 45.0, lens: 0.02, focus: Some(2.0), shape: Default::default(), cut: None })
    }

    fn names(v: &[(String, Camera)]) -> Vec<&str> {
        v.iter().map(|v| v.0.as_str()).collect()
    }

    #[test]
    fn the_places_are_the_views_asked_for_then_places_to_stand() {
        let (model, mine) = ([view("Sofa", 0.0), view("Door", 2.0)], [view("By the window", 4.0)]);
        // nothing said: every view
        assert_eq!(names(&choose(&model, &mine, &[], &[]).unwrap()), ["Sofa", "Door", "By the window"]);
        assert_eq!(names(&choose(&model, &mine, &["all".into()], &[]).unwrap()), ["Sofa", "Door", "By the window"]);
        // by name, capitals not mattering, and none twice
        assert_eq!(names(&choose(&model, &mine, &["door".into(), "SOFA".into(), "Door".into()], &[]).unwrap()), ["door", "SOFA"]);
        // a place to stand looks north, and is called Place n if it isn't named
        let all = choose(&model, &mine, &["Sofa".into()], &[Stand { name: None, eye: Vec3::new(1.0, 2.0, 1.6) }, Stand { name: Some("  Back  ".into()), eye: Vec3::new(1.0, 5.0, 1.6) }]).unwrap();
        assert_eq!(names(&all), ["Sofa", "Place 2", "Back"]);
        assert_eq!((all[1].1.target - all[1].1.eye).normalize(), Vec3::Y);
        // only places to stand
        assert_eq!(choose(&model, &mine, &[], &[Stand { name: None, eye: Vec3::ZERO }]).unwrap().len(), 1);
        let e = choose(&model, &mine, &["Kitchen".into()], &[]).unwrap_err().to_string();
        assert!(e.contains("no view called \"Kitchen\"") && e.contains("Sofa, Door, By the window"), "{e}");
        assert!(choose(&model, &mine, &[], &[Stand { name: None, eye: Vec3::new(f32::NAN, 0.0, 0.0) }]).is_err());
    }

    #[test]
    fn what_cannot_be_made_is_said_before_the_work() {
        let walk = |n: usize, height: u32| Walk { name: "m".into(), places: (0..n).map(|i| view(&format!("V{i}"), i as f32)).collect(), setup: Default::default(), ceiling: true, height, samples: 4, to: "a.html".into(), replace: false };
        assert!(walk(1, 1024).check().unwrap_err().to_string().contains("at least two"));
        assert!(walk(2, 1024).check().is_ok() && walk(12, 1024).check().is_ok() && walk(13, 1024).check().is_err());
        assert!(walk(8, 2048).check().is_ok() && walk(9, 2048).check().unwrap_err().to_string().contains("up to 8"));
        assert!(walk(2, 1000).check().unwrap_err().to_string().contains("512, 1024, 2048"));
        assert_eq!(walk(3, 1024).work(), 12);
    }
}
