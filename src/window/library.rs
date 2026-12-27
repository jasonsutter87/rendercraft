//! The library (#88, #118): everything that can be put in a scene, in a strip along the bottom, with a picture of each. Type a
//! few letters, pick one, and click in the picture where it goes. The strip stays there. The pictures are drawn by RenderCraft itself (see `draw_the_pictures`).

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

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Kind {
    Skies,
    #[default]
    Plants,
    Scatter,
    Terrain,
    People,
    Furniture,
    Yours,
    Materials,
}

const KINDS: [Kind; 8] = [Kind::Plants, Kind::Scatter, Kind::Terrain, Kind::People, Kind::Furniture, Kind::Materials, Kind::Skies, Kind::Yours];

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Skies => "Skies",
            Kind::Plants => "Plants",
            Kind::Scatter => "Planting",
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
            Kind::Scatter => "scatter cover grass ground surface",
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
const SIZE: f32 = 82.0;

/// Where the picture of a thing is in the whole.
fn place(id: &str) -> Option<egui::Rect> {
    let ids: Vec<&str> = WHOSE.lines().collect();
    let i = ids.iter().position(|l| *l == id)?;
    let size = egui::vec2(1.0 / ACROSS as f32, 1.0 / ids.len().div_ceil(ACROSS) as f32);
    Some(egui::Rect::from_min_size(egui::pos2((i % ACROSS) as f32 * size.x, (i / ACROSS) as f32 * size.y), size))
}

#[derive(Default)]
pub(super) struct Shelf {
    find: String,
    kind: Kind,
    pictures: Option<TextureHandle>,
    /// the box to search is to have the keyboard
    fresh: bool,
    /// for so many frames more, the keyboard goes to the picture: the box doesn't let go of it at once
    to_picture: u8,
    /// something from here is being dragged into the picture
    pub(super) carry: bool,
    /// while a video is made: the strip shows this, and not the timeline
    pub(super) in_film: bool,
}

/// With less room than this, what's in the scene is only on the Props page.
const ROOM_FOR_LIST: f32 = 900.0;
const LIST: f32 = 232.0;

impl App {
    /// Shows the library, ready to type in.
    pub(super) fn open_library(&mut self) {
        (self.desk.strip, self.shelf.in_film, self.shelf.fresh) = (true, true, true);
        self.shelf.find.clear();
    }

    /// Lets the keyboard go back to the picture once something was picked.
    pub(super) fn shelf_keys(&mut self, ctx: &egui::Context) {
        if self.shelf.to_picture > 0 {
            self.shelf.to_picture -= 1;
            ctx.memory_mut(|m| m.request_focus(super::stage::stage_id()));
            ctx.request_repaint();
        }
    }

    /// Is this what the next click in the picture puts there?
    fn armed(&self, w: &What) -> bool {
        match (w, &self.prop_click) {
            (What::Material(m), _) => self.mat_put.is_some_and(|p| p.name == m.name),
            (What::Prop(id), PropClick::New(k)) => id == k,
            (What::Cover(m), PropClick::Cover(n)) => m == n,
            (What::Land(f), PropClick::Land(g)) => f == g,
            _ => false,
        }
    }

    /// The strip along the bottom: everything there is to put in the scene, and what's in it. It stays there.
    pub(super) fn library(&mut self, ui: &mut egui::Ui) {
        let all = ui.max_rect();
        let list = all.width() > ROOM_FOR_LIST;
        let shelf = if list { all.with_max_x(all.right() - LIST) } else { all };
        ui.scope_builder(egui::UiBuilder::new().max_rect(shelf.shrink2(egui::vec2(12.0, 9.0))), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(shelf));
            self.shelf_of(ui);
        });
        if list {
            ui.painter().vline(shelf.right(), all.y_range(), egui::Stroke::new(1.0, colours(ui).border));
            ui.scope_builder(egui::UiBuilder::new().max_rect(all.with_min_x(shelf.right()).shrink2(egui::vec2(12.0, 9.0))), |ui| self.short_list(ui));
        }
    }

    fn shelf_of(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let pictures = self.shelf.pictures.get_or_insert_with(|| {
            let i = image::load_from_memory(PICTURES).map(|i| i.to_rgb8()).unwrap_or_default();
            ctx.load_texture("library", egui::ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw()), TextureOptions::LINEAR)
        }).clone();
        let mut all = things();
        all.extend(yours());
        let own: std::collections::HashMap<String, TextureHandle> = all.iter().filter(|t| t.kind == Kind::Yours).filter_map(|t| Some((t.id.clone(), self.own_picture(&ctx, &t.id)?))).collect();
        let (mut to, mut add, mut drag) = (None, false, None);
        let idle = !self.saving();
        // (in a small window there's no room beside the kinds: the button is with one's own models)
        let roomy = ui.available_width() > 640.0;
        let own_button = |ui: &mut egui::Ui| style::says(button(ui, None, "Add your own…", false, None), "A model file, to place like the rest").clicked();
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut self.shelf.find).desired_width(if roomy { 150.0 } else { 104.0 }).margin(egui::Margin::symmetric(8, 8)).hint_text(if roomy { "Search the library" } else { "Search" }));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Search the library"));
            style::focus(ui, &r);
            if std::mem::take(&mut self.shelf.fresh) {
                r.request_focus();
            }
            if r.lost_focus() && idle {
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    // (Enter takes the first, as one sees it)
                    to = found(&all, None, &self.shelf.find).first().filter(|_| !self.shelf.find.trim().is_empty()).map(|t| t.what.clone());
                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.shelf.find.clear();
                    self.shelf.to_picture = 2;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if style::sign(ui, style::Sign::Down, "Hide the library (L)").clicked() {
                    self.desk.strip = false;
                }
                if roomy {
                    add = ui.add_enabled_ui(idle, own_button).inner;
                }
                // (what's left is for the kinds; in a small window they slide)
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.style_mut().always_scroll_the_only_direction = true;
                    egui::ScrollArea::horizontal().id_salt("kinds").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for k in KINDS {
                            let r = ui.selectable_label(self.shelf.find.trim().is_empty() && self.shelf.kind == k, k.name());
                            style::focus(ui, &r);
                            if r.gained_focus() {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                self.shelf.kind = k;
                                self.shelf.find.clear();
                            }
                        }
                    }));
                });
            });
        });
        // (what's typed is looked for among all of it)
        let some = found(&all, Some(self.shelf.kind).filter(|_| self.shelf.find.trim().is_empty()), &self.shelf.find);
        if some.is_empty() {
            hint(ui, if self.shelf.find.trim().is_empty() { "Nothing here yet. Add a model file: a chair, a car, a tree." } else { "Nothing in the library is called that." });
        }
        ui.style_mut().always_scroll_the_only_direction = true;
        egui::ScrollArea::horizontal().id_salt(("library", self.shelf.kind.name())).auto_shrink(false).show(ui, |ui| ui.add_enabled_ui(idle, |ui| ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if !roomy && self.shelf.kind == Kind::Yours {
                add |= own_button(ui);
            }
            for t in some {
                let r = tile(ui, t, &pictures, own.get(&t.id), self.armed(&t.what));
                if r.clicked() {
                    to = Some(t.what.clone());
                }
                if r.drag_started() && !matches!(t.what, What::Sky(_) | What::Row(_)) {
                    drag = Some(t.what.clone());
                }
            }
        })));
        if let Some(what) = drag {
            self.take_up(what, &ctx);
            self.shelf.carry = self.armed_for_click();
        }
        if add {
            self.tab = 3;
            self.pick_own();
        } else if let Some(what) = to {
            if self.armed(&what) {
                // (pressed again: never mind)
                (self.prop_click, self.mat_put) = (PropClick::Pick, None);
            } else {
                self.take_up(what, &ctx);
            }
        }
    }

    /// What's in the scene, to pick one of. (All that can be done with it is on the Props page.)
    fn short_list(&mut self, ui: &mut egui::Ui) {
        let all = self.all_held();
        ui.horizontal(|ui| {
            ui.label(RichText::new("In the scene").font(strong(14.0)));
            hint(ui, &all.len().to_string());
        });
        if all.is_empty() {
            hint(ui, "What you add is listed here.");
        }
        egui::ScrollArea::vertical().id_salt("short list").auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (h, name) in all {
                let r = ui.add(egui::Button::selectable(self.prop == Some(h), (name, egui::Atom::grow())).truncate().min_size(egui::vec2(ui.available_width(), 30.0)));
                style::focus(ui, &r);
                if r.clicked() {
                    (self.prop, self.prop_click) = (if self.prop == Some(h) { None } else { Some(h) }, PropClick::Pick);
                    // (its settings are what one wants to see)
                    if self.prop.is_some() {
                        (self.tab, self.desk.side) = (3, true);
                    }
                }
            }
        });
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
fn tile(ui: &mut egui::Ui, t: &Thing, pictures: &TextureHandle, own: Option<&TextureHandle>, armed: bool) -> egui::Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(SIZE, SIZE + 22.0), egui::Sense::click_and_drag());
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), armed, &t.name));
    if ui.is_rect_visible(rect) {
        let square = egui::Rect::from_min_size(rect.min, egui::Vec2::splat(SIZE));
        if let Some(p) = own {
            egui::Image::new((p.id(), square.size())).corner_radius(8.0).paint_at(ui, square);
        } else if let Some(uv) = place(&t.id) {
            egui::Image::new((pictures.id(), square.size())).uv(uv).corner_radius(8.0).paint_at(ui, square);
        }
        if armed || r.hovered() || r.has_focus() {
            ui.painter().rect_stroke(square, 8.0, egui::Stroke::new(if armed { 4.0 } else { 2.0 }, c.brand), egui::StrokeKind::Inside);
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
