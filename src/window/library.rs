//! The library (#88): everything that can be put in a scene, in one place, with a picture of each. Type a few letters, pick
//! one, and click in the picture where it goes. The pictures are drawn by RenderCraft itself (see `draw_the_pictures`).

use crate::cover::{Mix, MOST_COVERS};
use crate::land::{Form, MOST_LANDS};
use crate::props::MOST_PROPS;
use crate::rows::{Row, MOST_ROWS};
use crate::shapes::{Group, LIBRARY};
use crate::skies::{self, READY as SKIES};
use crate::style::{self, button, colours, hint, strong};
use crate::trace::{Ready, READY as MATERIALS};
use eframe::egui::{self, RichText, TextureHandle, TextureOptions};
use super::props::PropClick;
use super::{App, Click};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Skies,
    Plants,
    Scatter,
    Terrain,
    People,
    Furniture,
    Yours,
    Materials,
}

const KINDS: [Kind; 8] = [Kind::Skies, Kind::Plants, Kind::Scatter, Kind::Terrain, Kind::People, Kind::Furniture, Kind::Yours, Kind::Materials];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Skies => "Skies",
            Kind::Plants => "Plants",
            Kind::Scatter => "Scatter",
            Kind::Terrain => "Terrain",
            Kind::People => "People",
            Kind::Furniture => "Furniture",
            Kind::Yours => "Yours",
            Kind::Materials => "Materials",
        }
    }

    /// What else a person may type for one of these.
    fn words(self) -> &'static str {
        match self {
            Kind::Skies => "sky hdri light weather",
            Kind::Plants => "plant garden green",
            Kind::Scatter => "cover grass ground planting surface",
            Kind::Terrain => "land landscape ground hills",
            Kind::People => "person figure human",
            Kind::Furniture => "",
            Kind::Yours => "own mine model",
            Kind::Materials => "material surface finish",
        }
    }
}

#[derive(Clone)]
enum What {
    Sky(&'static str),
    Prop(String),
    Cover(Mix),
    Row(&'static [&'static str]),
    Land(Form),
    Material(&'static Ready),
}

struct Thing {
    /// which picture is its own: never changes
    id: String,
    name: String,
    kind: Kind,
    what: What,
}

/// All there is, kind by kind.
fn things() -> Vec<Thing> {
    let thing = |id: String, name: &str, kind, what| Thing { id, name: name.into(), kind, what };
    let props = |g: Group, kind: Kind| LIBRARY.iter().filter(move |e| e.group == g).map(move |e| thing(format!("prop/{}", e.id), e.name, kind, What::Prop(e.id.into())));
    let mut all: Vec<Thing> = SKIES.iter().map(|s| thing(format!("sky/{}", s.id), s.name, Kind::Skies, What::Sky(s.id))).collect();
    all.extend(props(Group::Plants, Kind::Plants));
    all.extend(Mix::ALL.map(|m| thing(format!("cover/{}", m.name()), m.name(), Kind::Scatter, What::Cover(m))));
    all.push(thing("row/trees".into(), "A row of trees", Kind::Scatter, What::Row(&["tree-pine", "tree-pine-young"])));
    all.push(thing("row/hedge".into(), "A hedge along a path", Kind::Scatter, What::Row(&["hedge"])));
    all.extend(Form::MADE.map(|f| thing(format!("land/{}", f.id()), &f.name(), Kind::Terrain, What::Land(f.clone()))));
    all.extend(props(Group::People, Kind::People));
    all.extend(props(Group::Furniture, Kind::Furniture));
    all.extend(MATERIALS.iter().map(|m| thing(format!("material/{}", m.name), m.name, Kind::Materials, What::Material(m))));
    all
}

/// The models a person added.
fn yours() -> Vec<Thing> {
    crate::own::list().into_iter().map(|e| Thing { id: e.kind.clone(), name: e.name, kind: Kind::Yours, what: What::Prop(e.kind) }).collect()
}

/// Those that are looked for: every word typed is in its name, its kind or what else it's called. Names that begin with it first.
fn found<'a>(all: &'a [Thing], kind: Option<Kind>, find: &str) -> Vec<&'a Thing> {
    let find = find.to_lowercase();
    let has = |t: &Thing| {
        let more = if let What::Material(m) = &t.what { m.group.name() } else { "" };
        let text = format!("{} {} {} {more}", t.name, t.kind.name(), t.kind.words()).to_lowercase();
        find.split_whitespace().all(|w| text.contains(w))
    };
    let mut out: Vec<&Thing> = all.iter().filter(|t| kind.is_none_or(|k| t.kind == k) && has(t)).collect();
    let find = find.trim();
    if !find.is_empty() {
        out.sort_by_key(|t| { let n = t.name.to_lowercase(); if n.starts_with(find) { 0 } else if n.contains(find) { 1 } else { 2 } });
    }
    out
}

/// The pictures, side by side in one, and whose each is, in order.
const PICTURES: &[u8] = include_bytes!("../../assets/library.jpg");
const WHOSE: &str = include_str!("../../assets/library.txt");
const ACROSS: usize = 10;
/// How big one is there, and how big it's shown.
#[cfg(test)]
const PIXELS: u32 = 160;
const SIZE: f32 = 104.0;

/// Where the picture of a thing is in the whole.
fn place(id: &str) -> Option<egui::Rect> {
    let ids: Vec<&str> = WHOSE.lines().collect();
    let i = ids.iter().position(|l| *l == id)?;
    let size = egui::vec2(1.0 / ACROSS as f32, 1.0 / ids.len().div_ceil(ACROSS) as f32);
    Some(egui::Rect::from_min_size(egui::pos2((i % ACROSS) as f32 * size.x, (i / ACROSS) as f32 * size.y), size))
}

#[derive(Default)]
pub(super) struct Shelf {
    pub(super) open: bool,
    find: String,
    kind: Option<Kind>,
    pictures: Option<TextureHandle>,
    /// it was just opened: one can type at once
    fresh: bool,
    /// for so many frames more, the keyboard goes to the picture: one that was just closed doesn't let go of it at once
    to_picture: u8,
}

impl App {
    pub(super) fn open_library(&mut self) {
        (self.shelf.open, self.shelf.fresh, self.shelf.kind) = (true, true, None);
        self.shelf.find.clear();
    }

    /// The button that opens it, at the top of a page.
    pub(super) fn browse(&mut self, ui: &mut egui::Ui) {
        if style::says(button(ui, None, "Browse the library…", false, Some(style::WIDE)), "Everything you can put in a scene, with a picture of each").clicked() {
            self.open_library();
        }
        ui.add_space(4.0);
    }

    /// Over everything while it's open; Escape, a click outside or Close puts it away.
    pub(super) fn library_window(&mut self, ctx: &egui::Context) {
        if !self.shelf.open {
            if self.shelf.to_picture > 0 {
                self.shelf.to_picture -= 1;
                ctx.memory_mut(|m| m.request_focus(super::stage::stage_id()));
                ctx.request_repaint();
            }
            return;
        }
        let pictures = self.shelf.pictures.get_or_insert_with(|| {
            let i = image::load_from_memory(PICTURES).map(|i| i.to_rgb8()).unwrap_or_default();
            ctx.load_texture("library", egui::ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw()), TextureOptions::LINEAR)
        }).clone();
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.border)).inner_margin(22.0).corner_radius(14.0);
        let room = ctx.content_rect().size();
        let (wide, high) = ((room.x - 90.0).clamp(300.0, 790.0), (room.y - 260.0).clamp(140.0, 520.0));
        let mut all = things();
        all.extend(yours());
        let own: std::collections::HashMap<String, TextureHandle> = all.iter().filter(|t| t.kind == Kind::Yours).filter_map(|t| Some((t.id.clone(), self.own_picture(ctx, &t.id)?))).collect();
        let (mut to, mut add) = (None, false);
        let shown = egui::Modal::new(egui::Id::unique("the library")).frame(frame).show(ctx, |ui| {
            ui.set_width(wide);
            ui.label(RichText::new("Library").font(strong(22.0)));
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(&mut self.shelf.find).desired_width(wide - 12.0).margin(egui::Margin::symmetric(8, 7)).hint_text("Search everything"));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Search the library"));
            style::focus(ui, &r);
            if std::mem::take(&mut self.shelf.fresh) {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                for (kind, name) in std::iter::once((None, "All")).chain(KINDS.map(|k| (Some(k), k.name()))) {
                    if ui.selectable_label(self.shelf.kind == kind, name).clicked() {
                        self.shelf.kind = kind;
                    }
                }
            });
            ui.add_space(6.0);
            let some = found(&all, self.shelf.kind, &self.shelf.find);
            if enter {
                // (Enter takes the first, as one sees it)
                to = some.first().map(|t| t.what.clone());
            }
            egui::ScrollArea::vertical().id_salt("library").min_scrolled_height(high).max_height(high).auto_shrink(false).show(ui, |ui| {
                if some.is_empty() {
                    hint(ui, if self.shelf.kind == Some(Kind::Yours) && self.shelf.find.is_empty() { "Nothing here yet. Add a model file: a chair, a car, a tree." } else { "Nothing here is called that." });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                    for t in some {
                        if tile(ui, t, &pictures, own.get(&t.id)).clicked() {
                            to = Some(t.what.clone());
                        }
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let close = button(ui, None, "Close", false, None).clicked();
                add = style::says(button(ui, None, "Add your own…", false, None), "A model file, to place like the rest").clicked();
                hint(ui, "Pick one, then click in the picture where it goes. Skies are by Poly Haven (CC0), and are fetched the first time.");
                close
            }).inner
        });
        if add {
            (self.shelf.open, self.tab) = (false, 3);
            self.pick_own();
        } else if let Some(what) = to {
            self.shelf.open = false;
            self.take_up(what, ctx);
        } else if shown.inner || shown.should_close() {
            self.shelf.open = false;
        }
    }

    /// Goes to the page of what was picked, ready for the click that puts it in the picture. (A sky needs none.)
    fn take_up(&mut self, what: What, ctx: &egui::Context) {
        (self.click, self.prop, self.prop_click, self.decal_click, self.mat_put) = (Click::Look, None, PropClick::Pick, None, None);
        let p = &self.coats.props;
        let full = match &what {
            What::Prop(_) => p.set.len() >= MOST_PROPS,
            What::Cover(_) => p.covers.len() >= MOST_COVERS,
            What::Row(_) => p.rows.len() >= MOST_ROWS,
            What::Land(_) => p.lands.len() >= MOST_LANDS,
            What::Sky(_) | What::Material(_) => false,
        };
        if full {
            self.note = Some(super::Note::Trouble("There's no room for more of those. Remove one first.".into()));
            return;
        }
        self.tab = match &what {
            What::Sky(_) => 0,
            What::Material(_) => 2,
            _ => 3,
        };
        match what {
            What::Sky(id) => self.get_sky(skies::From::Ready(id.into()), ctx),
            What::Material(m) => (self.mat_put, self.paint) = (Some(m), None),
            What::Prop(id) => self.prop_click = PropClick::New(id),
            What::Cover(m) => self.prop_click = PropClick::Cover(m),
            What::Land(f) => self.prop_click = PropClick::Land(f),
            What::Row(kinds) => self.new_row(Row::new(kinds)),
        }
        // (so that it can be put there from the keyboard too)
        if self.tab != 0 {
            self.shelf.to_picture = 2;
            ctx.request_repaint();
        }
    }
}

/// One of them: its picture, and its name under it.
fn tile(ui: &mut egui::Ui, t: &Thing, pictures: &TextureHandle, own: Option<&TextureHandle>) -> egui::Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE + 22.0), egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &t.name));
    if ui.is_rect_visible(rect) {
        let square = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(SIZE));
        if let Some(p) = own {
            egui::Image::new((p.id(), square.size())).corner_radius(8.0).paint_at(ui, square);
        } else if let Some(uv) = place(&t.id) {
            egui::Image::new((pictures.id(), square.size())).uv(uv).corner_radius(8.0).paint_at(ui, square);
        }
        if r.hovered() || r.has_focus() {
            ui.painter().rect_stroke(square, 8.0, egui::Stroke::new(2.5, c.brand), egui::StrokeKind::Inside);
        }
        let mut words = egui::text::LayoutJob::simple_singleline(t.name.clone(), egui::FontId::proportional(12.5), ui.visuals().text_color());
        words.wrap = egui::text::TextWrapping::truncate_at_width(SIZE);
        let words = ui.painter().layout_job(words);
        ui.painter().galley(egui::pos2(square.center().x - words.size().x * 0.5, square.bottom() + 4.0), words, ui.visuals().text_color());
    }
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&t.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shapes::{self, sheet};
    use crate::trace::{Card, Mat};
    use glam::Vec3;

    #[test]
    fn everything_has_a_picture_and_is_found_by_its_name() {
        let all = things();
        for t in &all {
            assert!(place(&t.id).is_some(), "{} has no picture: run draw_the_pictures", t.id);
            assert!(found(&all, None, &t.name).iter().any(|f| f.id == t.id) && found(&all, Some(t.kind), "").iter().any(|f| f.id == t.id));
        }
        let mut ids: Vec<&str> = all.iter().map(|t| t.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
        assert_eq!(found(&all, None, " PINE yo")[0].name, "Pine, young");
        assert_eq!(found(&all, None, "hedge")[0].name, "Hedge");
        assert!(found(&all, None, "sky").len() >= SKIES.len() && found(&all, None, "zzz").is_empty());
        let i = image::load_from_memory(PICTURES).unwrap();
        assert!(i.width() == PIXELS * ACROSS as u32 && i.height() == PIXELS * WHOSE.lines().count().div_ceil(ACROSS) as u32);
    }

    #[test]
    #[ignore = "draws the pictures on the graphics card: set LIBRARY_OUT to a folder, and copy them to assets"]
    fn draw_the_pictures() {
        let Ok(dir) = std::env::var("LIBRARY_OUT").map(std::path::PathBuf::from) else { return println!("no folder: not drawn") };
        let card = Card::open().unwrap();
        let all = things();
        let mut whole = image::RgbImage::from_pixel(PIXELS * ACROSS as u32, PIXELS * all.len().div_ceil(ACROSS) as u32, image::Rgb([200; 3]));
        let pale = Vec3::splat(0.55);
        // (twice as big as it's kept: it comes out smooth)
        let draw = |s: &crate::trace::Scene, eye: Vec3, at: Vec3, fov: f32| sheet::draw(&card, s, &sheet::camera(eye, at, fov), &sheet::sun(), [PIXELS * 2; 2], 20);
        let look = |s: &shapes::Shape, far: f32, ground: Vec3| {
            let (lo, hi) = sheet::span(s);
            let (mid, r) = ((lo + hi) * 0.5, (hi - lo).length() * 0.5);
            draw(&sheet::scene_of(&[(s, Vec3::ZERO, 0.0)], ground), mid + Vec3::new(0.55, -0.85, 0.38).normalize() * r * far, mid, 30.0)
        };
        let ball = |m: Mat| {
            let (n, r) = (48, 0.5);
            let at = |i: usize, j: usize| { let (a, b) = (i as f32 / n as f32 * std::f32::consts::TAU, j as f32 / n as f32 * std::f32::consts::PI); Vec3::new(a.cos() * b.sin(), a.sin() * b.sin(), -b.cos()) };
            let mut s = shapes::Shape { tris: vec![], normals: vec![], uv: vec![], mat: vec![], mats: vec![m], pictures: vec![], rough: vec![] };
            for (i, j) in (0..n).flat_map(|i| (0..n).map(move |j| (i, j))) {
                for t in [[at(i, j), at(i + 1, j), at(i + 1, j + 1)], [at(i, j), at(i + 1, j + 1), at(i, j + 1)]] {
                    if (t[1] - t[0]).cross(t[2] - t[0]).length() > 1e-9 {
                        s.tris.push(t.map(|p| (p + Vec3::Z) * r));
                        s.normals.push(t);
                        s.uv.push([glam::Vec2::ZERO; 3]);
                        s.mat.push(0);
                    }
                }
            }
            s
        };
        for (i, t) in all.iter().enumerate() {
            let p = match &t.what {
                What::Prop(id) => look(&shapes::make(id).unwrap(), if t.kind == Kind::Plants { 3.7 } else { 4.1 }, pale),
                What::Material(m) => {
                    let mut mat = Mat::default();
                    m.coat().apply(&mut mat);
                    look(&ball(mat), 2.8, pale)
                }
                What::Land(f) => {
                    let form = match f { Form::Hill => shapes::Form::Hill, Form::Ridge => shapes::Form::Ridge, Form::Mountain => shapes::Form::Mountain, Form::Volcano => shapes::Form::Volcano, _ => shapes::Form::Crater };
                    let tall = match f { Form::Hill => 2.2, Form::Crater => 1.8, Form::Ridge => 2.2, _ => 3.6 };
                    look(&shapes::land(&form, 10.0, tall, 0.5, 0, *f == Form::Crater), 2.9, Vec3::new(0.09, 0.12, 0.04))
                }
                What::Cover(m) => {
                    let make = |k: u32| match m { Mix::Lawn => shapes::grass_tile(0), Mix::Meadow => shapes::grass_tile(if k % 3 == 0 { 3 } else { 2 }), Mix::Groundcover => shapes::groundcover_part(0, None), Mix::Forest => shapes::litter_part(0, None) };
                    let tiles: Vec<_> = (0..9).map(make).collect();
                    let set: Vec<_> = tiles.iter().enumerate().map(|(k, s)| (s, Vec3::new((k % 3) as f32 - 1.0, (k / 3) as f32 - 1.0, 0.0), (k % 4) as f32 * std::f32::consts::FRAC_PI_2)).collect();
                    draw(&sheet::scene_of(&set, Vec3::new(0.12, 0.09, 0.05)), Vec3::new(0.7, -2.0, 1.1), Vec3::new(0.0, -0.1, 0.05), 32.0)
                }
                What::Row(kinds) => {
                    let made: Vec<_> = kinds.iter().map(|k| shapes::make(k).unwrap()).collect();
                    let hedge = kinds.len() == 1;
                    let (gap, far) = if hedge { (1.0, 0.33) } else { (4.0, 1.9) };
                    let set: Vec<_> = (0..5).map(|k| (&made[[0, 1, 0, 0, 1][k] % made.len()], Vec3::X * (k as f32 - 2.0) * gap, if hedge { 0.0 } else { k as f32 * 1.7 })).collect();
                    draw(&sheet::scene_of(&set, Vec3::new(0.09, 0.12, 0.04)), Vec3::new(-11.0, -13.0, 5.0) * far, Vec3::Z * if hedge { 0.4 } else { 5.5 }, 32.0)
                }
                What::Sky(id) => {
                    let s = skies::Sky::new(skies::From::Ready((*id).into()));
                    let hdr = s.from.read().expect("fetch the skies first");
                    let wide = hdr.h / 2;
                    // (toward where it's brightest, low down, and as light as one can see it by)
                    let bright = |c: Vec3| crate::look::luminance(c).min(50.0);
                    let toward = (0..hdr.w).max_by(|a, b| {
                        let sum = |x: usize| (hdr.h * 2 / 5..hdr.h / 2).map(|y| bright(hdr.px[y * hdr.w + x])).sum::<f32>();
                        sum(*a).total_cmp(&sum(*b))
                    }).unwrap();
                    let from = toward + hdr.w - wide / 2;
                    let mean = (0..wide * wide).step_by(7).map(|i| bright(hdr.px[(i / wide) * hdr.w + (from + i % wide) % hdr.w])).sum::<f32>() / (wide * wide / 7) as f32;
                    let level = if s.from.ready().unwrap().dark > 0.0 { if *id == "night" { 0.09 / mean } else { 0.35 / mean } } else { s.levels()[1] };
                    image::RgbImage::from_fn(PIXELS * 2, PIXELS * 2, |x, y| {
                        let at = |v: u32, of: usize| (v as usize * of) / (PIXELS as usize * 2);
                        let c = hdr.px[at(y, wide) * hdr.w + (from + at(x, wide)) % hdr.w] * level;
                        image::Rgb(c.to_array().map(|v| ((1.0 - (-1.3 * v).exp()).max(0.0).powf(1.0 / 2.2) * 255.0) as u8))
                    })
                }
            };
            let p = image::imageops::resize(&p, PIXELS, PIXELS, image::imageops::FilterType::Lanczos3);
            image::imageops::replace(&mut whole, &p, i64::from(PIXELS) * (i % ACROSS) as i64, i64::from(PIXELS) * (i / ACROSS) as i64);
        }
        let mut out = std::io::BufWriter::new(std::fs::File::create(dir.join("library.jpg")).unwrap());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86).encode_image(&whole).unwrap();
        std::fs::write(dir.join("library.txt"), all.iter().map(|t| format!("{}\n", t.id)).collect::<String>()).unwrap();
    }
}
