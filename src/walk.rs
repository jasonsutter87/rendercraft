//! The walkthrough as one file to share: a web page of linked 360 panoramas, one from each place a person picked, with a ring in
//! the direction of every other place to look at (or point to) and go there. The picture is inside the page, so it works offline,
//! on a computer, on a phone, and in a headset through WebXR. Nothing is fetched.
//!
//! A path tracer can't draw ninety pictures a second, so this isn't live: each place is a picture, and you move between them with
//! a short fade, never a slide, which is what makes people ill.
//!
//! Every panorama is drawn looking north, so north is the same way in all of them and a ring points where the place really lies.
//! Eyes stay where each view was saved: a view is a choice, and moving it to a "standing height" could put it inside a table.

use crate::trace::{Camera, Scene};
use anyhow::{ensure, Result};
use glam::Vec3;
use image::RgbImage;
use serde_json::{json, Value};
use std::io::Cursor;

/// The most places in a walkthrough at the usual size, so the page stays a size a phone can hold (about 12 MB).
pub const MOST_PLACES: usize = 12;
/// The most at the largest size.
pub const MOST_PLACES_BIG: usize = 8;
/// How tall a panorama may be (it is twice as wide): a small one for a phone, the usual, and the largest a phone's graphics can hold.
pub const HEIGHTS: [u32; 3] = [512, 1024, 2048];
/// How tall a panorama is, if not said.
pub const USUAL_HEIGHT: u32 = 1024;
/// The most characters of a place's name that the page keeps.
const LONGEST: usize = 80;
/// How far down (metres) the floor may be for a ring to stand on it, and not in the air where the eye is.
const FLOOR_WITHIN: f32 = 2.6;

/// How many places a walkthrough of panoramas this tall may have.
pub fn most_places(height: u32) -> usize {
    if height > 1024 { MOST_PLACES_BIG } else { MOST_PLACES }
}

/// A way to another place, as seen from one.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// which place it leads to
    pub to: usize,
    /// where it is: degrees clockwise from north, and above the horizon
    pub az: f32,
    pub el: f32,
    /// how far, in metres
    pub metres: f32,
    /// whether the other place can be seen from here, with nothing solid between; a ring for one that can't isn't shown (it is
    /// still in the list of places)
    pub clear: bool,
}

/// A place to stand, with the ways to the others.
#[derive(Clone, Debug, PartialEq)]
pub struct Stop {
    pub name: String,
    pub eye: Vec3,
    /// the way the view was saved looking: degrees clockwise from north, and above the horizon
    pub look: f32,
    pub pitch: f32,
    pub markers: Vec<Marker>,
}

/// Degrees clockwise from north (the +y axis) of a way across the ground.
fn bearing(v: Vec3) -> f32 {
    v.x.atan2(v.y).to_degrees().rem_euclid(360.0)
}

/// A name as the page keeps it: no control characters (a name is data, and one from a stranger's model), and not too long.
pub fn clean(name: &str) -> String {
    let said: String = name.chars().map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c }).take(LONGEST).collect();
    let said = said.trim();
    if said.is_empty() { "A place".into() } else { said.into() }
}

/// Where a person would stand to be in this place: on the floor below the eye if that's near, else the eye itself.
fn standing(scene: &Scene, eye: Vec3) -> Vec3 {
    match scene.bvh.hit(eye, -Vec3::Z) {
        Some((t, _)) if t <= FLOOR_WITHIN => eye - Vec3::Z * t,
        _ => eye,
    }
}

/// Whether `to` can be seen from `from`, with no wall between.
fn in_sight(scene: &Scene, from: Vec3, to: Vec3) -> bool {
    let way = to - from;
    let far = way.length();
    // (a little short of it, so a floor or a table under the other eye doesn't count as in the way)
    way.try_normalize().is_none_or(|d| scene.bvh.hit(from, d).is_none_or(|h| h.0 >= far - 0.25))
}

/// The places, each with a ring for every other: in the direction it really lies, hidden if a wall is in the way. `scene_of` is
/// what there is to see from a camera.
pub fn plan<'a>(places: &[(String, Camera)], scene_of: impl Fn(&Camera) -> &'a Scene) -> Vec<Stop> {
    places
        .iter()
        .enumerate()
        .map(|(i, (name, from))| {
            let scene = scene_of(from);
            let markers = places
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(j, (_, other))| {
                    // (the ring stands where the other person would: on the floor there)
                    let spot = standing(scene_of(other), other.eye);
                    let way = spot - from.eye;
                    let across = way.truncate().length();
                    // (two places on top of each other: the ring is at their feet, which way round doesn't matter)
                    let az = if across < 0.05 { 0.0 } else { bearing(way) };
                    // (a ring at the eye's own height would sit on the horizon, and one straight down is no place to look)
                    let el = way.z.atan2(across).to_degrees().clamp(-75.0, 25.0);
                    Marker { to: j, az, el, metres: way.length(), clear: in_sight(scene, from.eye, other.eye) || in_sight(scene, from.eye, spot) }
                })
                .collect();
            let look = (from.target - from.eye).normalize_or(Vec3::Y);
            Stop { name: clean(name), eye: from.eye, look: if look.truncate().length() < 1e-3 { 0.0 } else { bearing(look) }, pitch: look.z.clamp(-1.0, 1.0).asin().to_degrees(), markers }
        })
        .collect()
}

/// A view as it is drawn for a panorama: where it stands, looking north, as sharp all over and without a cut. The picture then has
/// north in the middle for every place.
pub fn facing_north(c: &Camera) -> Camera {
    Camera { target: c.eye + Vec3::Y, lens: 0.0, focus: None, cut: None, shape: Default::default(), ..c.clone() }
}

/// A picture as a JPEG.
fn jpeg(img: &RgbImage) -> Result<Vec<u8>> {
    let mut jpg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut jpg), 84).encode_image(img)?;
    Ok(jpg)
}

/// Text for the middle of an HTML element or a quoted attribute.
pub fn html(text: &str) -> String {
    text.chars().fold(String::with_capacity(text.len()), |mut out, c| {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
        out
    })
}

/// JSON that can sit inside a `<script>`: nothing in it can close the script, open a comment, or end a line for the script.
fn script_safe(json: &str) -> String {
    json.replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

fn round(v: f32) -> f64 {
    (f64::from(v) * 10.0).round() / 10.0
}

/// What the page reads: its title, and each place with its picture and the ways out of it.
fn data(name: &str, stops: &[Stop], pictures: &[String]) -> Value {
    json!({
        "title": clean(name),
        "places": stops.iter().zip(pictures).map(|(s, image)| json!({
            "name": s.name, "image": image, "look": round(s.look), "pitch": round(s.pitch),
            "markers": s.markers.iter().map(|m| json!({ "to": m.to, "az": round(m.az), "el": round(m.el), "metres": round(m.metres), "clear": m.clear })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

/// The page, from the places and the panorama (north in the middle) of each.
pub fn page(name: &str, stops: &[Stop], panoramas: &[RgbImage]) -> Result<String> {
    ensure!(!stops.is_empty() && stops.len() == panoramas.len(), "a walkthrough needs a picture of each place");
    let pictures = panoramas.iter().map(|p| Ok(format!("data:image/jpeg;base64,{}", crate::pano::base64(&jpeg(p)?)))).collect::<Result<Vec<_>>>()?;
    Ok(assemble(name, stops, &data(name, stops, &pictures)))
}

/// The template with what goes in it. Each piece is put in the page as it stands, never searched for what it might hold: a name
/// that spells out where something goes is only a name.
fn assemble(name: &str, stops: &[Stop], data: &Value) -> String {
    const TITLE: &str = "<!--TITLE-->";
    const LIST: &str = "<!--PLACES-->";
    const DATA: &str = "<!--DATA-->";
    let (before, rest) = PAGE.split_once(TITLE).unwrap_or((PAGE, ""));
    let (middle, rest) = rest.split_once(LIST).unwrap_or((rest, ""));
    let (after, end) = rest.split_once(DATA).unwrap_or((rest, ""));
    let list: String = stops.iter().map(|s| format!("<li>{}</li>", html(&s.name))).collect();
    format!("{before}{}{middle}{list}{after}{}{end}", html(&format!("{} walkthrough", clean(name))), script_safe(&data.to_string()))
}

const PAGE: &str = include_str!("walk.html");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{self, Surface};
    use glam::DVec3;
    use sketchcraft::components::WFace;

    fn at(x: f32, y: f32, z: f32, toward: Vec3) -> Camera {
        Camera { eye: Vec3::new(x, y, z), target: Vec3::new(x, y, z) + toward, fov: 45.0, lens: 0.02, focus: Some(2.0), shape: Default::default(), cut: None }
    }

    /// A floor 20 m across, and a wall across it (from x -10 to 10) at y = 2 if `wall`, made of slabs.
    fn ground(wall: bool) -> Scene {
        let mut f = vec![];
        let mut slab = |lo: [f64; 3], hi: [f64; 3]| {
            for axis in 0..3 {
                for side in [0, 1] {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let mut outer: Vec<DVec3> = [(0, 0), (1, 0), (1, 1), (0, 1)].iter().map(|(x, y)| {
                        let mut p = DVec3::ZERO;
                        (p[axis], p[u], p[v]) = ([lo, hi][side][axis], [lo, hi][*x][u], [lo, hi][*y][v]);
                        p
                    }).collect();
                    let mut normal = DVec3::ZERO;
                    normal[axis] = side as f64 * 2.0 - 1.0;
                    if side == 0 {
                        outer.reverse();
                    }
                    let face = WFace { owner: f.len() as u32, group: None, face: None, outer: outer.clone(), holes: vec![], normal, color: None, back_color: None, material: None, place: None, uv: None, vcol: None, uv2: None, cut: 0, tag: None };
                    f.push(Surface { outer, holes: vec![], normal, names: ["Part".into()].into(), material: None, color: [0.8; 3], face });
                }
            }
        };
        slab([-10.0, -10.0, -0.1], [10.0, 10.0, 0.0]);
        if wall {
            slab([-10.0, 2.0, 0.0], [10.0, 2.1, 3.0]);
        }
        crate::build::scene(&model::Scene { surfaces: f, materials: Default::default(), soft: vec![], scenery: Default::default() })
    }

    fn open_air() -> Scene {
        ground(false)
    }

    #[test]
    fn a_ring_points_the_way_the_other_place_really_lies() {
        let places = vec![("Door".to_string(), at(0.0, 0.0, 1.6, Vec3::X)), ("Window".to_string(), at(0.0, 5.0, 1.6, Vec3::X)), ("Sofa".to_string(), at(-4.0, 0.0, 1.6, Vec3::Y))];
        let scene = open_air();
        let stops = plan(&places, |_| &scene);
        // (clockwise from north: 0 is north, 90 east, 270 west)
        let door = &stops[0];
        let (window, sofa) = (&door.markers[0], &door.markers[1]);
        assert_eq!((window.to, sofa.to), (1, 2));
        assert!(window.az.abs() < 0.1 || (window.az - 360.0).abs() < 0.1, "{}", window.az);
        assert!((sofa.az - 270.0).abs() < 0.1, "{}", sofa.az);
        // (to where the other would stand, on the floor 1.6 m below the eye)
        assert!((window.metres - (25.0f32 + 1.6 * 1.6).sqrt()).abs() < 0.01, "{}", window.metres);
        // the way each was saved looking is kept, so the page can start there
        assert!((stops[0].look - 90.0).abs() < 0.1 && stops[2].look.abs() < 0.1);
        // and from the other place the same two lie the opposite way: north stays north
        let back = &stops[1].markers[0];
        assert_eq!(back.to, 0);
        assert!((back.az - 180.0).abs() < 0.1, "{}", back.az);
    }

    #[test]
    fn a_ring_is_on_the_floor_and_never_straight_down_or_off_the_page() {
        let places = vec![("A".to_string(), at(0.0, 0.0, 1.6, Vec3::Y)), ("B".to_string(), at(0.0, 0.0, 1.6, Vec3::Y)), ("Up".to_string(), at(0.0, 3.0, 400.0, Vec3::Y))];
        let scene = open_air();
        let stops = plan(&places, |_| &scene);
        for s in &stops {
            for m in &s.markers {
                assert!((-75.0..=25.0).contains(&m.el) && m.az.is_finite() && (0.0..360.0).contains(&m.az), "{m:?}");
            }
        }
        // two places on one spot don't make a ring that spins
        assert_eq!(stops[0].markers[0].az, 0.0);
    }

    #[test]
    fn a_place_nobody_could_see_from_here_is_not_shown_but_is_still_there() {
        let places = [("Here".to_string(), at(0.0, 0.0, 1.6, Vec3::Y)), ("Beyond".to_string(), at(0.0, 4.0, 1.6, Vec3::Y)), ("Beside".to_string(), at(3.0, 0.0, 1.6, Vec3::Y))];
        let (open, walled) = (open_air(), ground(true));
        let say = |scene: &Scene| plan(&places, |_| scene).into_iter().map(|s| s.markers.iter().map(|m| m.clear).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!(say(&open), vec![vec![true, true], vec![true, true], vec![true, true]]);
        // a wall between Here and Beyond: not in sight either way, and Beside is still there to go to
        let behind = say(&walled);
        assert_eq!(behind[0], vec![false, true]);
        assert_eq!(behind[1], vec![false, false]);
        // (every place keeps a way to each other: it is only the ring that is hidden)
        assert!(plan(&places, |_| &walled).iter().all(|s| s.markers.len() == 2));
    }

    #[test]
    fn a_name_is_kept_short_and_plain() {
        assert_eq!(clean("  Hall\n\u{0}way  "), "Hall  way");
        assert_eq!(clean("").as_str(), "A place");
        assert_eq!(clean(&"x".repeat(500)).chars().count(), LONGEST);
        assert_eq!(most_places(1024), MOST_PLACES);
        assert_eq!(most_places(2048), MOST_PLACES_BIG);
    }

    #[test]
    fn a_panorama_is_drawn_from_the_same_place_looking_north_and_sharp() {
        let c = Camera { cut: Some(crate::trace::Cut { toward: Vec3::Z, at: 1.0 }), ..at(1.0, 2.0, 3.0, Vec3::X) };
        let n = facing_north(&c);
        assert_eq!((n.eye, (n.target - n.eye).normalize()), (c.eye, Vec3::Y));
        assert!(n.cut.is_none() && n.lens == 0.0 && n.focus.is_none());
    }

    fn hostile() -> String {
        "</script><img src=x onerror=\"document.title='pwned'\"><!--PLACES--><!--DATA--> \u{2028}'\"&".to_string()
    }

    #[test]
    fn a_name_from_a_stranger_cannot_break_out_of_the_page() {
        let name = hostile();
        let stops = vec![Stop { name: clean(&name), eye: Vec3::ZERO, look: 0.0, pitch: 0.0, markers: vec![Marker { to: 1, az: 10.0, el: -20.0, metres: 3.0, clear: true }] }, Stop { name: "Other".into(), eye: Vec3::X, look: 0.0, pitch: 0.0, markers: vec![] }];
        let img = RgbImage::from_pixel(8, 4, image::Rgb([120, 90, 60]));
        let page = page(&clean(&name), &stops, &[img.clone(), img]).unwrap();
        // the only scripts are the page's own: one for the data and one for the code, and the one ends where the template says
        assert_eq!(page.matches("<script").count(), 2, "{page}");
        assert_eq!(page.matches("</script>").count(), 2);
        // nothing of the name is live: no tag of its own, in the title, the list for those without scripts, or the data
        assert!(!page.contains("<img") && !page.contains("onerror=\"") && !page.contains('\u{2028}'));
        assert!(page.contains("&lt;/script&gt;&lt;img src=x onerror=&quot;document.title=&#39;pwned&#39;&quot;&gt;"));
        assert!(page.contains("\\u003c/script\\u003e\\u003cimg src=x onerror=\\\"document.title=\\u0027") || page.contains("\\u003c/script\\u003e\\u003cimg src=x onerror=\\\"document.title='pwned'"));
        // a name that spells out where the page's own pieces go is only a name: they are each in the page once
        assert_eq!(page.matches("<!--PLACES-->").count(), 0);
        assert_eq!(page.matches("<!--DATA-->").count(), 0);
        // and the data is still the data: read back, the name is what it was
        let start = page.find("id=\"data\">").unwrap() + "id=\"data\">".len();
        let json: Value = serde_json::from_str(&page[start..page[start..].find("</script>").unwrap() + start]).unwrap();
        assert_eq!(json["places"][0]["name"], clean(&name));
        assert_eq!(json["places"][0]["markers"][0]["to"], 1);
    }

    /// Writes a page whose places are named to attack it, under RENDERCRAFT_WALK, to open in a browser and see that nothing runs.
    #[test]
    #[ignore = "writes a page to look at; run with --ignored and RENDERCRAFT_WALK set"]
    fn a_page_with_hostile_names_to_look_at() {
        let Some(dir) = std::env::var_os("RENDERCRAFT_WALK").map(std::path::PathBuf::from) else { return };
        let names = [hostile(), "<img src=x onerror=\"document.title='pwned2'\">".to_string(), "Fine".to_string()];
        let stops: Vec<Stop> = names.iter().enumerate().map(|(i, n)| Stop { name: clean(n), eye: Vec3::X * i as f32, look: 0.0, pitch: 0.0, markers: (0..3).filter(|j| *j != i).map(|to| Marker { to, az: 40.0 * to as f32, el: -12.0, metres: 2.0, clear: true }).collect() }).collect();
        let img = RgbImage::from_pixel(64, 32, image::Rgb([120, 90, 60]));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hostile.html"), page(&names[0], &stops, &[img.clone(), img.clone(), img]).unwrap()).unwrap();
    }

    #[test]
    fn the_page_is_one_self_contained_file_with_every_place_in_it() {
        let stops: Vec<Stop> = ["Hall", "Kitchen"].iter().enumerate().map(|(i, n)| Stop { name: n.to_string(), eye: Vec3::X * i as f32, look: 90.0, pitch: -5.0, markers: vec![Marker { to: 1 - i, az: 90.0, el: -15.0, metres: 2.0, clear: i == 0 }] }).collect();
        let img = RgbImage::from_pixel(16, 8, image::Rgb([120, 90, 60]));
        let page = page("My house", &stops, &[img.clone(), img]).unwrap();
        assert!(page.starts_with("<!DOCTYPE html>") && page.contains("<title>My house walkthrough</title>") && page.contains("immersive-vr"));
        assert_eq!(page.matches("data:image/jpeg;base64,").count(), 2);
        // nothing is fetched: no address anywhere to ask, and no pieces of the template left over
        for bad in ["http://", "https://", "src=\"http", "fetch(", "XMLHttpRequest", "<!--TITLE-->", "<!--PLACES-->", "<!--DATA-->", "importScripts"] {
            assert!(!page.contains(bad), "{bad}");
        }
        // it is for those who can't see it, too
        for want in ["aria-live", "aria-label", "role=\"application\"", "<noscript>", "lang=\"en\"", "<li>Hall</li>", "<li>Kitchen</li>"] {
            assert!(page.contains(want), "{want}");
        }
        assert!(page.len() < 100_000, "{}", page.len());
        assert!(super::page("x", &[], &[]).is_err());
    }
}
