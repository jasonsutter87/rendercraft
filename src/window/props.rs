//! The page of props: people, plants, furniture and grass, to put in the picture beside the model. Pick one here, click where
//! it goes, and drag it about in the picture after that.

use crate::cover::{Cover, Mix};
use crate::land::{self, Form, Land, HEIGHTS, MOST_LANDS, WIDTHS};
use crate::props::{Lawn, Prop, MOST_LAWNS, MOST_PROPS, MOST_STEPS, PACES, SIZES};
use crate::rows::{self, Row, ASIDE, MOST_PLACES, SPACINGS};
use crate::shapes;
use crate::style::{self, button, hint, strong, WIDE};
use crate::trace::placed::{self, Copy};
use crate::trace::Scene;
use crate::woods::{Growth, Layer, Wood, WOOD_SIZES};
use eframe::egui::{self, RichText, Stroke};
use glam::Vec3;
use super::lens::Lens;
use super::widgets::slider;
use super::scene_list::Held;
use super::App;

/// What a click in the picture does with a prop, and which is held.
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) enum PropClick {
    #[default]
    Pick,
    /// puts one of these there
    New(String),
    /// moves this one there
    Move(usize),
    /// the next place this one walks to
    Walk(usize),
    /// the next place on this row's path
    Path(usize),
    /// covers the surface there
    Cover(Mix),
    /// puts a hill there
    Land(Form),
    /// moves this hill there
    MoveLand(usize),
    /// this one is being dragged; how far from the pointer its foot is
    Drag(usize, [f32; 2]),
    /// it's being turned by its handle, or sized: how big it was, and how far from its foot it was taken hold of
    Turn(usize),
    Size(usize, [f32; 2]),
}

/// How far grass goes past the model when it's first put round it (metres).
const ROUND: f32 = 8.0;

/// Where something stands that's put where a ray goes: on what the ray meets, or, on a wall, on the floor at the foot of it.
pub(super) fn standing(s: &Scene, lands: &[Copy], o: Vec3, d: Vec3) -> Option<Vec3> {
    let (p, faces) = meets(s, lands, o, d)?;
    if faces.z > 0.5 {
        return Some(p);
    }
    let beside = p + faces * 0.3;
    let floor = s.bvh.hit(beside, -Vec3::Z).map(|h| h.0);
    // (however steep a hill is, one can stand on it)
    let hill = placed::hit(lands, beside + Vec3::Z * 0.5, -Vec3::Z).map(|h| h.0 - 0.5);
    floor.into_iter().chain(hill).reduce(f32::min).map(|t| beside - Vec3::Z * t)
}

/// What a ray meets first, of the model and the hills, and which way that faces.
pub(super) fn meets(s: &Scene, lands: &[Copy], o: Vec3, d: Vec3) -> Option<(Vec3, Vec3)> {
    let model = super::placing::surface(s, o, d);
    match placed::hit(lands, o, d) {
        Some((t, n, ..)) if model.is_none_or(|m| t < m.0.distance(o)) => Some((o + d * t, n)),
        _ => model,
    }
}

impl App {
    /// The coats as they are now: at a moment of a video, people are on their way and plants lean.
    pub(super) fn coats_now(&self) -> crate::trace::Coats {
        let mut coats = self.coats.clone();
        if self.reel.on {
            coats.props = coats.props.at_time(self.reel.at);
        }
        coats
    }

    fn props(&mut self) -> &mut crate::props::Props {
        &mut self.coats.props
    }

    /// Which of the props is seen at a point of the picture, if nothing of the model is in front of it.
    fn prop_at(&self, lens: &Lens, p: egui::Pos2) -> Option<usize> {
        let (o, d) = lens.ray_from(p);
        let wall = meets(self.seen()?, &land::copies(&self.coats.props.lands), o, d).map_or(f32::MAX, |m| m.0.distance(o));
        self.coats_now().props.hit(o, d).filter(|h| h.0 < wall).map(|h| h.1)
    }

    /// Over the picture, on the Props page: puts one down, picks one, or drags one about. True if the pointer is busy with that,
    /// and not with looking round.
    pub(super) fn handle_props(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) -> bool {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // (what was put down last stays picked)
            self.prop_click = PropClick::Pick;
        }
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let at = r.interact_pointer_pos().or(r.hover_pos());
        let to = |app: &App, p: egui::Pos2| { let (o, d) = lens.ray_from(p); standing(app.seen()?, &land::copies(&app.coats.props.lands), o, d) };
        match self.prop_click.clone() {
            PropClick::Cover(mix) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let p = self.clicked(r, space);
                if let Some(p) = p {
                    self.cover(&lens, p, mix);
                }
                p.is_some()
            }
            PropClick::New(_) | PropClick::Move(_) | PropClick::Walk(_) | PropClick::Path(_) | PropClick::Land(_) | PropClick::MoveLand(_) => {
                // what it will look like there (from the keyboard: in the middle)
                let over = self.over(r).filter(|_| !r.dragged()).or(r.has_focus().then(|| space.center()));
                if let Some((p, w)) = over.and_then(|p| Some((p, to(self, p)?))) {
                    if self.over(r).is_some() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    match &self.prop_click {
                        PropClick::New(kind) => self.ghost(ui, &lens, &self.new_prop(kind, w)),
                        PropClick::Move(i) => {
                            if let Some(one) = self.coats.props.set.get(*i) {
                                self.ghost(ui, &lens, &Prop { at: w, ..one.clone() });
                            }
                        }
                        PropClick::Land(_) | PropClick::MoveLand(_) => {
                            // (on the ground, as it will be; how far it goes)
                            let (o, d) = lens.ray_from(p);
                            let wide = match &self.prop_click {
                                PropClick::Land(form) => Land::new(form.clone(), w).wide,
                                PropClick::MoveLand(i) => self.coats.props.lands.get(*i).map_or(0.0, |l| l.wide),
                                _ => 0.0,
                            };
                            if let Some(w) = self.seen().and_then(|s| standing(s, &[], o, d)) {
                                let ring: Vec<_> = (0..=48).map(|i| lens.shows(w + crate::sun::toward(i as f32 * 7.5, 0.0) * wide * 0.5)).collect();
                                for side in ring.windows(2) {
                                    if let [Some(a), Some(b)] = side {
                                        ui.painter().line_segment([*a, *b], Stroke::new(2.0, style::SUN));
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    if let Some(q) = lens.shows(w) {
                        ui.painter().circle_stroke(q, 9.0, Stroke::new(2.0, style::SUN));
                    }
                }
                if let Some(p) = self.clicked(r, space) {
                    if matches!(self.prop_click, PropClick::Land(_) | PropClick::MoveLand(_)) {
                        // (on the ground, not on top of another hill)
                        let (o, d) = lens.ray_from(p);
                        if let Some(w) = self.seen().and_then(|s| standing(s, &[], o, d)) {
                            self.put_land(w);
                        }
                        return true;
                    }
                    let Some(w) = to(self, p) else { return true };
                    match self.prop_click.clone() {
                        PropClick::New(kind) if self.coats.props.set.len() < MOST_PROPS => {
                            // (each is a step of its own, however fast they follow each other)
                            self.step_now();
                            let new = self.new_prop(&kind, w);
                            self.props().set.push(new);
                            self.prop = Some(Held::Prop(self.coats.props.set.len() - 1));
                            self.rearranged(false);
                            self.step_now();
                            // (and the next one, until that's enough)
                            if self.coats.props.set.len() < MOST_PROPS {
                                return true;
                            }
                        }
                        PropClick::Move(i) => {
                            if let Some(p) = self.props().set.get_mut(i) {
                                p.at = w;
                            }
                        }
                        PropClick::Path(i) => {
                            if let Some(r) = self.props().rows.get_mut(i).filter(|r| r.path.len() < MOST_PLACES) {
                                r.path.push(w);
                            }
                            self.touch(false);
                            return true;
                        }
                        PropClick::Walk(i) => {
                            if let Some(p) = self.props().set.get_mut(i).filter(|p| p.walk.len() < MOST_STEPS) {
                                p.walk.push(w);
                            }
                            // (and on to the next, until it's stopped)
                            self.touch(false);
                            return true;
                        }
                        _ => {}
                    }
                    self.prop_click = PropClick::Pick;
                    self.rearranged(false);
                    return true;
                }
                // (dragging still looks round, to find the place)
                false
            }
            PropClick::Drag(..) | PropClick::Turn(_) | PropClick::Size(..) => {
                if !r.dragged() {
                    self.prop_click = PropClick::Pick;
                    self.rearranged(false);
                    return true;
                }
                let Some(p) = at else { return true };
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let PropClick::Drag(i, grip) = self.prop_click {
                    if let Some(w) = to(self, p + egui::Vec2::from(grip)) {
                        if self.coats.props.set.get(i).is_some_and(|p| p.at != w) {
                            self.props().set[i].at = w;
                            self.touch(true);
                        }
                    }
                } else {
                    self.pull_handle(&lens, p, ui.input(|i| i.modifiers.shift));
                }
                true
            }
            PropClick::Pick => {
                let handle = at.and_then(|p| self.handle_at(&lens, space, p));
                match handle {
                    Some(PropClick::Turn(_)) => ui.ctx().set_cursor_icon(egui::CursorIcon::Alias),
                    Some(_) => ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNeSw),
                    None if at.is_some_and(|p| self.prop_at(&lens, p).is_some()) => ui.ctx().set_cursor_icon(egui::CursorIcon::Grab),
                    None => {}
                }
                if r.drag_started_by(egui::PointerButton::Primary) {
                    let Some(from) = ui.input(|i| i.pointer.press_origin()) else { return false };
                    if let Some(h) = self.handle_at(&lens, space, from) {
                        self.prop_click = h;
                        return true;
                    }
                    if let Some(i) = self.prop_at(&lens, from) {
                        // (it's held where it was taken, also by its top)
                        let grip = lens.shows(self.coats.props.set[i].at).map_or([0.0; 2], |foot| (foot - from).into());
                        (self.prop, self.prop_click) = (Some(Held::Prop(i)), PropClick::Drag(i, grip));
                        return true;
                    }
                }
                false
            }
        }
    }

    /// Covers the surface seen at a point of the picture.
    fn cover(&mut self, lens: &Lens, p: egui::Pos2, mix: Mix) {
        let (o, d) = lens.ray_from(p);
        self.step_now();
        let Some(s) = self.seen() else { return };
        let hills = land::copies(&self.coats.props.lands);
        let Some((at, _)) = meets(s, &hills, o, d) else { return };
        let new = Cover::new(at, mix);
        if !new.fits(s, &hills) {
            self.cover_trouble = Some("That can't be covered. Click a surface of the model that faces up. For the open ground, use Grass round the model.");
            return;
        }
        // (clicked again, it's another mix on the same surface)
        let same = self.coats.props.covers.iter().position(|c| c.same(&new, s, &hills));
        match same {
            Some(i) => (self.coats.props.covers[i].mix, self.coats.props.covers[i].hidden) = (mix, false),
            None => self.props().covers.push(new),
        }
        self.prop = Some(Held::Cover(same.unwrap_or(self.coats.props.covers.len() - 1)));
        // (still there to cover the next one)
        self.cover_trouble = None;
        self.rearranged(false);
        self.step_now();
    }

    /// How a covered surface is set.
    pub(super) fn cover_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut moving = false;
        if let Some(c) = self.coats.props.covers.get_mut(i) {
            ui.push_id(("cover", i), |ui| {
                moving |= slider(ui, "Thickness", &mut c.thick, 0.0..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                moving |= slider(ui, "Height", &mut c.tall, 0.3..=4.0, 0.1, |v| format!("{:.0}%", v * 100.0));
                ui.horizontal(|ui| {
                    if style::says(button(ui, None, "Another way", false, None), "The same planting, arranged differently").clicked() {
                        c.seed = c.seed.wrapping_add(1);
                        moving = true;
                    }
                });
            });
        }
        if moving {
            self.touch(true);
        }
    }

    /// Puts the hill that's being placed, or moved, at a place on the ground.
    fn put_land(&mut self, at: Vec3) {
        let was = self.coats.props.lands.clone();
        match std::mem::take(&mut self.prop_click) {
            PropClick::Land(form) if was.len() < MOST_LANDS => {
                self.props().lands.push(Land::new(form, at));
                self.prop = Some(Held::Land(was.len()));
            }
            PropClick::MoveLand(i) => {
                if let Some(l) = self.props().lands.get_mut(i) {
                    l.at = at;
                }
            }
            _ => return,
        }
        self.lands_changed(&was, false);
    }

    /// The hills aren't as they were: what stands on them goes along.
    pub(super) fn lands_changed(&mut self, was: &[Land], moving: bool) {
        let mut props = self.coats.props.clone();
        if let Some(s) = self.seen() {
            props.follow(s, was);
        }
        self.coats.props = props;
        self.touch(moving);
    }

    /// Hills and mountains round the model.
    fn land_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Hills and mountains").font(strong(15.0)));
        let room = self.coats.props.lands.len() < MOST_LANDS;
        if room && style::says(button(ui, None, "Your own height map…", false, Some(WIDE)), "A grayscale picture: black is low, white is high, and north is at its top").clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("Height maps", &["png", "jpg", "jpeg"]).pick_file() {
                let form = Form::Map(p);
                match form.check() {
                    Ok(()) => (self.prop_click, self.prop, self.land_trouble) = (PropClick::Land(form), None, None),
                    Err(e) => self.land_trouble = Some(format!("{e:#}")),
                }
            }
        }
        if let Some(t) = &self.land_trouble {
            super::widgets::trouble(ui, &self.art, t);
        }
    }

    /// How a hill is set.
    pub(super) fn land_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let was = self.coats.props.lands.clone();
        let mut moving = false;
        if let Some(l) = self.coats.props.lands.get_mut(i) {
            ui.push_id(("land", i), |ui| {
                if matches!(&l.form, Form::Map(p) if !p.is_file()) {
                    hint(ui, "Its picture isn't there any more, so it isn't drawn.");
                }
                moving |= slider(ui, "Turn", &mut l.turn, 0.0..=360.0, 1.0, |v| format!("{v:.0}°"));
                // (from a mound to a mountain: fine steps for small ones)
                for (name, v, most) in [("Width", &mut l.wide, WIDTHS), ("Height", &mut l.tall, HEIGHTS)] {
                    let mut root = v.cbrt();
                    if slider(ui, name, &mut root, most.start().cbrt()..=most.end().cbrt(), 0.0, |r| { let v = r.powi(3); if v < 10.0 { format!("{v:.1} m") } else { format!("{v:.0} m") } }) {
                        *v = root.powi(3).clamp(*most.start(), *most.end());
                        moving = true;
                    }
                }
                moving |= slider(ui, "Soft edge", &mut l.soft, 0.0..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                moving |= ui.checkbox(&mut l.earth, "Bare earth, not grass").changed();
                ui.horizontal(|ui| {
                    if button(ui, None, "Move it", false, None).clicked() {
                        self.prop_click = PropClick::MoveLand(i);
                    }
                    if !matches!(l.form, Form::Map(_)) && style::says(button(ui, None, "Another", false, None), "Another one of its kind, as wide and high").clicked() {
                        l.seed = l.seed.wrapping_add(1);
                        moving = true;
                    }
                });
            });
        }
        if moving {
            self.lands_changed(&was, true);
        }
    }

    /// Trees and shrubs in the layers of the picture: what's in each.
    fn wood_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Woods and borders").font(strong(15.0)));
        let mut new = vec![];
        if self.coats.props.woods.is_empty() && style::says(button(ui, None, "Put it in the woods", false, Some(WIDE)), "Trees behind it, round it and close by, for where the camera is now. Change each layer after that.").clicked() {
            new.extend(Layer::ALL.map(|l| (l, Growth::Forest)));
        }
        for layer in Layer::ALL {
            ui.horizontal(|ui| {
                ui.add_sized(egui::vec2(84.0, 28.0), egui::Label::new(layer.name()).halign(egui::Align::Min));
                for mix in Growth::ALL {
                    let there = self.coats.props.woods.iter().position(|w| (w.layer, w.mix) == (layer, mix));
                    // (a short name: the panel is narrow)
                    let short = if mix == Growth::ShrubBorder { "Shrubs" } else { mix.name() };
                    let r = ui.selectable_label(there.is_some(), short);
                    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), there.is_some(), format!("{}: {}", layer.name(), mix.name())));
                    let says = match layer {
                        Layer::Foreground => "Close to the camera, at the sides of the picture",
                        Layer::Middle => "Round what's in the middle of the picture, leaving it to be seen",
                        Layer::Background => "Behind it",
                    };
                    if style::says(r, says).clicked() {
                        match there {
                            Some(i) => self.remove_held(Held::Wood(i)),
                            None => new.push((layer, mix)),
                        }
                    }
                }
            });
        }
        for (layer, mix) in new {
            let Some(w) = self.seen().map(|s| Wood::new(layer, mix, &self.camera, s)) else { return };
            self.prop = Some(Held::Wood(self.props().plant(w)));
            self.prop_click = PropClick::Pick;
            self.rearranged(false);
        }
    }

    /// How a wood is set.
    pub(super) fn wood_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut moving = false;
        let mut again = false;
        if let Some(w) = self.coats.props.woods.get_mut(i) {
            let percent = |v: f32| format!("{:.0}%", v * 100.0);
            ui.push_id(("wood", i), |ui| {
                moving |= slider(ui, "Density", &mut w.density, 0.0..=1.0, 0.05, percent);
                let r = ui.scope(|ui| slider(ui, "Clumping", &mut w.clumping, 0.0..=1.0, 0.05, percent));
                style::says(r.response, "From evenly spread to natural: in groups, with gaps between, of different sizes.");
                moving |= r.inner;
                moving |= slider(ui, "Size", &mut w.size, WOOD_SIZES, 0.05, percent);
                ui.horizontal(|ui| {
                    if style::says(button(ui, None, "Another way", false, None), "The same planting, arranged differently").clicked() {
                        w.seed = w.seed.wrapping_add(1);
                        moving = true;
                    }
                    again = style::says(button(ui, None, "For this view", false, None), "Set out again for where the camera is now. It stays where it is otherwise.").clicked();
                });
            });
        }
        if again {
            if let Some(w) = self.seen().and_then(|s| Some(self.coats.props.woods.get(i)?.clone().set_out(&self.camera, s))) {
                self.coats.props.woods[i] = w;
                moving = true;
            }
        }
        if moving {
            self.touch(true);
        }
    }

    /// How a row is set.
    pub(super) fn row_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut moving = false;
        let at_it = self.prop_click == PropClick::Path(i);
        if let Some(r) = self.coats.props.rows.get_mut(i) {
            ui.push_id(("row", i), |ui| {
                ui.label(format!("{}", match r.path.len() { 0 => "click where it begins".into(), 1 => "click where it goes".into(), n => format!("{n} places") }));
                ui.horizontal_wrapped(|ui| {
                    for e in shapes::LIBRARY.iter().filter(|e| rows::grows(e.id)) {
                        let on = r.kinds.iter().position(|k| k == e.id);
                        if ui.selectable_label(on.is_some(), e.name).clicked() {
                            match on {
                                Some(k) => _ = r.kinds.remove(k),
                                None => r.kinds.push(e.id.into()),
                            }
                            moving = true;
                        }
                    }
                });
                let percent = |v: f32| format!("{:.0}%", v * 100.0);
                moving |= slider(ui, "Spacing", &mut r.spacing, SPACINGS, 0.1, |v| format!("{v:.1} m"));
                moving |= slider(ui, "Uneven", &mut r.uneven, 0.0..=1.0, 0.05, percent);
                moving |= slider(ui, "To the side", &mut r.aside, ASIDE, 0.1, |v| format!("{v:.1} m"));
                moving |= slider(ui, "Turned", &mut r.turned, 0.0..=1.0, 0.05, percent);
                moving |= slider(ui, "Size", &mut r.size, 0.2..=3.0, 0.05, percent);
                moving |= slider(ui, "Mixed sizes", &mut r.sizes, 0.0..=1.0, 0.05, percent);
                ui.horizontal(|ui| {
                    if button(ui, None, if at_it { "Done" } else { "Go on" }, at_it, None).clicked() {
                        self.prop_click = if at_it { PropClick::Pick } else { PropClick::Path(i) };
                    }
                    if style::says(button(ui, None, "Another way", false, None), "The same plants, arranged differently").clicked() {
                        r.seed = r.seed.wrapping_add(1);
                        moving = true;
                    }
                });
            });
        }
        if moving {
            self.touch(true);
        }
    }

    /// A row that has no places yet: the next clicks say where it goes.
    pub(super) fn new_row(&mut self, row: Row) {
        self.props().rows.push(row);
        let i = self.coats.props.rows.len() - 1;
        (self.prop, self.prop_click) = (Some(Held::Row(i)), PropClick::Path(i));
    }

    /// The path that's being clicked, over the picture.
    fn show_path(&self, ui: &egui::Ui, lens: &Lens) {
        let PropClick::Path(i) = self.prop_click else { return };
        let Some(r) = self.coats.props.rows.get(i) else { return };
        let way: Vec<_> = r.path.iter().map(|w| lens.shows(*w)).collect();
        for p in way.iter().flatten() {
            ui.painter().circle_filled(*p, 4.5, style::SUN);
        }
        for w in way.windows(2) {
            if let [Some(a), Some(b)] = w {
                ui.painter().line_segment([*a, *b], Stroke::new(2.0, style::SUN));
            }
        }
    }

    /// A ring at the foot of the one that's picked.
    pub(super) fn show_picked_prop(&self, ui: &egui::Ui, space: egui::Rect) {
        self.show_path(ui, &Lens::of(&self.camera, space, self.taller(space)));
        let Some(p) = self.prop.and_then(|h| if let Held::Prop(i) = h { self.coats.props.set.get(i) } else { None }) else { return };
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let Some(Held::Prop(i)) = self.prop else { return };
        let handles = self.handles_of(&lens, space, i);
        let wide = handles.as_ref().map_or((0.35 * p.scale).max(0.15), |h| h.ring);
        let ring: Option<Vec<_>> = (0..32).map(|i| lens.shows(p.at + crate::sun::toward(i as f32 * 11.25, 0.0) * wide)).collect();
        // and the way it walks
        let way: Vec<_> = std::iter::once(p.at).chain(p.walk.iter().copied()).map(|w| lens.shows(w)).collect();
        for w in way.windows(2) {
            if let [Some(a), Some(b)] = w {
                ui.painter().line_segment([*a, *b], Stroke::new(2.0, style::SUN));
                ui.painter().circle_filled(*b, 4.5, style::SUN);
            }
        }
        if let Some(ring) = ring {
            ui.painter().add(egui::Shape::closed_line(ring, Stroke::new(2.5, style::SUN)));
        }
        if let Some(h) = handles.filter(|_| !self.armed_for_click()) {
            self.draw_handles(ui, &h);
        }
    }

    pub(super) fn props_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        ui.add_space(6.0);
        match self.prop_click {
            PropClick::Walk(_) => hint(ui, "Click in the picture where to walk, one place after the other. Esc when done."),
            PropClick::Path(_) => hint(ui, "Click in the picture where the row goes, one place after the other. Esc when done."),
            PropClick::Land(_) | PropClick::MoveLand(_) => hint(ui, "Click the ground where the middle of it goes: far off for a mountain. Esc stops."),
            PropClick::Cover(_) => hint(ui, "Click a surface of the model to cover it, and the next. Esc when done."),
            PropClick::New(_) => hint(ui, "Click in the picture where it goes, as many times as you like. Esc when done."),
            PropClick::Move(_) => hint(ui, "Click in the picture where it goes. Esc stops."),
            _ => hint(ui, "Pick something in the library, then click where it goes, or drag it into the picture."),
        }
        self.scene_list(ui);
        self.wood_list(ui);
        let room = self.coats.props.set.len() < MOST_PROPS;
        self.own_list(ui, room);
        if let Some(t) = self.cover_trouble {
            super::widgets::trouble(ui, &self.art, t);
        }
        self.lawn_list(ui);
        self.land_list(ui);
        ui.add_space(12.0);
        self.breeze(ui);
    }

    /// How much the plants move in a video. False if there are none.
    pub(super) fn breeze(&mut self, ui: &mut egui::Ui) -> bool {
        let p = &self.coats.props;
        if p.woods.is_empty() && p.covers.is_empty() && p.rows.is_empty() && p.lawns.is_empty() && !p.set.iter().any(Prop::grows) {
            return false;
        }
        if slider(ui, "Breeze", &mut self.coats.props.breeze, 0.0..=1.0, 0.05, |v| if v == 0.0 { "None".into() } else { format!("{:.0}%", v * 100.0) }) {
            self.touch(true);
        }
        true
    }

    /// How one that was put down is set.
    pub(super) fn prop_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        if i >= self.coats.props.set.len() {
            return;
        }
        let p = &mut self.coats.props.set[i];
        ui.add_space(6.0);
        let mut moving = slider(ui, "Turn", &mut p.turn, 0.0..=360.0, 1.0, |v| format!("{v:.0}°"));
        moving |= slider(ui, "Size", &mut p.scale, SIZES, 0.05, |v| format!("{:.0}%", v * 100.0));
        if moving {
            self.touch(true);
        }
        ui.horizontal(|ui| {
            if button(ui, None, "Move it", false, None).clicked() {
                self.prop_click = PropClick::Move(i);
            }
            if button(ui, None, "Another", false, None).clicked() {
                self.prop_click = PropClick::New(self.coats.props.set[i].kind.clone());
            }
        });
        if self.coats.props.set.get(i).is_some_and(Prop::can_walk) {
            self.walk_of(ui, i);
        }
    }

    /// Where a person walks in a video, and how fast.
    fn walk_of(&mut self, ui: &mut egui::Ui, i: usize) {
        let (at_it, some) = (self.prop_click == PropClick::Walk(i), !self.coats.props.set[i].walk.is_empty());
        ui.add_space(4.0);
        let name = if at_it { "Done" } else if some { "Walk further" } else { "Walk in the video" };
        if style::says(button(ui, None, name, false, Some(WIDE)), "Click the places to walk to. A picture shows them standing where they start.").clicked() {
            self.prop_click = if at_it { PropClick::Pick } else { PropClick::Walk(i) };
        }
        if some {
            if slider(ui, "Pace", &mut self.coats.props.set[i].pace, PACES, 0.1, |v| format!("{v:.1} m/s")) {
                self.touch(true);
            }
            if button(ui, None, "Don't walk", false, Some(WIDE)).clicked() {
                self.coats.props.set[i].walk.clear();
                self.prop_click = PropClick::Pick;
                self.touch(false);
            }
        }
    }

    fn lawn_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Grass").font(strong(15.0)));
        let room = self.coats.props.lawns.len() < MOST_LAWNS && self.coats.props.lawns.is_empty();
        if room && style::says(button(ui, None, "Grass round the model", false, Some(WIDE)), "A lawn on the ground the model stands on. It doesn't come up through floors.").clicked() {
            if let Some((lo, hi)) = self.seen().map(Scene::extent).filter(|e| e.0.is_finite()) {
                let out = Vec3::new(ROUND, ROUND, 0.0);
                self.prop = Some(Held::Lawn(self.coats.props.lawns.len()));
                self.props().lawns.push(Lawn::new((lo - out).with_z(lo.z), (hi + out).with_z(lo.z)));
                self.touch(false);
            }
        }
    }

    /// How a lawn is set.
    pub(super) fn lawn_settings(&mut self, ui: &mut egui::Ui, i: usize) {
        let mut moving = false;
        if let Some(l) = self.coats.props.lawns.get_mut(i) {
            ui.push_id(("lawn", i), |ui| {
                moving |= slider(ui, "Thickness", &mut l.thick, 0.0..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                moving |= slider(ui, "Length", &mut l.tall, 0.3..=4.0, 0.1, |v| format!("{:.0}%", v * 100.0));
                moving |= slider(ui, "Small plants", &mut l.plants, 0.0..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                // (how far it goes, both ways from its middle)
                let (middle, half) = ((l.from + l.to) * 0.5, (l.to - l.from) * 0.5);
                for (name, axis) in [("East to west", Vec3::X), ("North to south", Vec3::Y)] {
                    let mut wide = half.dot(axis) * 2.0;
                    if slider(ui, name, &mut wide, 1.0..=120.0, 1.0, |v| format!("{v:.0} m")) {
                        let half = half * (Vec3::ONE - axis) + axis * wide * 0.5;
                        (l.from, l.to) = (middle - half, middle + half);
                        moving = true;
                    }
                }
            });
        }
        if moving {
            self.touch(true);
        }
    }

    /// What the picture says on this page.
    pub(super) fn props_say(&self) -> &'static str {
        match self.prop_click {
            PropClick::Walk(_) => "Click where to walk next",
            PropClick::Path(_) => "Click where the row goes next",
            PropClick::Land(_) | PropClick::MoveLand(_) => "Click the ground where the middle of it goes",
            PropClick::Cover(_) => "Click a surface to cover it",
            PropClick::New(_) => "Click where it goes, as many times as you like",
            PropClick::Move(_) => "Click where it goes",
            _ if self.coats.props.set.is_empty() => "Pick something in the library to put in the picture",
            _ => "Drag a thing to move it, click anything to change it",
        }
    }
}
