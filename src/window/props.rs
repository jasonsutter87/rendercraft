//! The page of props: people, plants, furniture and grass, to put in the picture beside the model. Pick one here, click where
//! it goes, and drag it about in the picture after that.

use crate::cover::{Cover, Mix, MOST_COVERS};
use crate::land::{self, Form, Land, HEIGHTS, MOST_LANDS, WIDTHS};
use crate::props::{Lawn, Prop, MOST_LAWNS, MOST_PROPS, MOST_STEPS, PACES, SIZES};
use crate::rows::{self, Row, ASIDE, MOST_PLACES, MOST_ROWS, SPACINGS};
use crate::shapes::{self, Group};
use crate::style::{self, button, hint, strong, WIDE};
use crate::trace::placed::{self, Copy};
use crate::trace::Scene;
use eframe::egui::{self, RichText, Stroke};
use glam::Vec3;
use super::lens::Lens;
use super::stage::stage_id;
use super::widgets::slider;
use super::App;

/// What a click in the picture does with a prop, and which is held.
#[derive(Clone, PartialEq, Debug, Default)]
pub(super) enum PropClick {
    #[default]
    Pick,
    /// puts one of these there
    New(&'static str),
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
    /// this one is being dragged
    Drag(usize),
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
fn meets(s: &Scene, lands: &[Copy], o: Vec3, d: Vec3) -> Option<(Vec3, Vec3)> {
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
            (self.prop_click, self.prop) = (PropClick::Pick, None);
        }
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let at = r.interact_pointer_pos().or(r.hover_pos());
        let to = |app: &App, p: egui::Pos2| { let (o, d) = lens.ray_from(p); standing(app.seen()?, &land::copies(&app.coats.props.lands), o, d) };
        match self.prop_click.clone() {
            PropClick::Cover(mix) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                if r.clicked() {
                    self.cover(&lens, r.interact_pointer_pos().unwrap_or(space.center()), mix);
                }
                r.clicked()
            }
            PropClick::New(_) | PropClick::Move(_) | PropClick::Walk(_) | PropClick::Path(_) | PropClick::Land(_) | PropClick::MoveLand(_) => {
                if let Some(p) = r.hover_pos() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    if let Some(q) = to(self, p).and_then(|w| lens.shows(w)) {
                        ui.painter().circle_stroke(q, 9.0, Stroke::new(2.0, style::SUN));
                    }
                }
                if r.clicked() {
                    let p = r.interact_pointer_pos().unwrap_or(space.center());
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
                            // (facing whoever is looking)
                            let to = (self.camera.eye - w).truncate();
                            let turn = to.x.atan2(-to.y).to_degrees().rem_euclid(360.0).round();
                            self.props().set.push(Prop { turn, ..Prop::new(kind, w) });
                            self.prop = Some(self.coats.props.set.len() - 1);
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
                    self.touch(false);
                    return true;
                }
                // (dragging still looks round, to find the place)
                false
            }
            PropClick::Drag(i) => {
                if !r.dragged() {
                    self.prop_click = PropClick::Pick;
                    self.touch(false);
                    return true;
                }
                if let Some(w) = at.and_then(|p| to(self, p)) {
                    if self.coats.props.set.get(i).is_some_and(|p| p.at != w) {
                        self.props().set[i].at = w;
                        self.touch(true);
                    }
                }
                true
            }
            PropClick::Pick => {
                let under = at.and_then(|p| self.prop_at(&lens, p));
                if under.is_some() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if r.drag_started_by(egui::PointerButton::Primary) {
                    let from = ui.input(|i| i.pointer.press_origin()).and_then(|p| self.prop_at(&lens, p));
                    if let Some(i) = from {
                        (self.prop, self.prop_click) = (Some(i), PropClick::Drag(i));
                        return true;
                    }
                }
                if r.clicked() {
                    self.prop = self.prop_at(&lens, r.interact_pointer_pos().unwrap_or(space.center()));
                }
                false
            }
        }
    }

    /// Covers the surface seen at a point of the picture.
    fn cover(&mut self, lens: &Lens, p: egui::Pos2, mix: Mix) {
        let (o, d) = lens.ray_from(p);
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
            Some(i) => self.props().covers[i].mix = mix,
            None => self.props().covers.push(new),
        }
        (self.prop_click, self.cover_trouble) = (PropClick::Pick, None);
        self.touch(false);
    }

    /// Surfaces of the model with something growing on them.
    fn cover_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Cover a surface").font(strong(15.0)));
        let room = self.coats.props.covers.len() < MOST_COVERS;
        ui.horizontal_wrapped(|ui| {
            for mix in Mix::ALL {
                let on = self.prop_click == PropClick::Cover(mix);
                let r = ui.add_enabled(room, egui::Button::selectable(on, mix.name()));
                if style::says(r, "Then click a surface of the model. It's covered to its edges, up and down slopes.").clicked() {
                    (self.prop_click, self.prop, self.cover_trouble) = (if on { PropClick::Pick } else { PropClick::Cover(mix) }, None, None);
                }
            }
        });
        if let Some(t) = self.cover_trouble {
            super::widgets::trouble(ui, &self.art, t);
        }
        let (mut moving, mut gone) = (false, None);
        for (i, c) in self.coats.props.covers.iter_mut().enumerate() {
            ui.push_id(("cover", i), |ui| {
                ui.add_space(4.0);
                ui.label(format!("{} {}", c.mix.name(), i + 1));
                moving |= slider(ui, "Thickness", &mut c.thick, 0.0..=1.0, 0.05, |v| format!("{:.0}%", v * 100.0));
                moving |= slider(ui, "Height", &mut c.tall, 0.3..=4.0, 0.1, |v| format!("{:.0}%", v * 100.0));
                ui.horizontal(|ui| {
                    if style::says(button(ui, None, "Another way", false, None), "The same planting, arranged differently").clicked() {
                        c.seed = c.seed.wrapping_add(1);
                        moving = true;
                    }
                    if button(ui, None, "Remove", false, None).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            self.props().covers.remove(i);
        }
        if moving || gone.is_some() {
            self.touch(moving);
        }
    }

    /// Puts the hill that's being placed, or moved, at a place on the ground.
    fn put_land(&mut self, at: Vec3) {
        let was = self.coats.props.lands.clone();
        match std::mem::take(&mut self.prop_click) {
            PropClick::Land(form) if was.len() < MOST_LANDS => self.props().lands.push(Land::new(form, at)),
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
    fn lands_changed(&mut self, was: &[Land], moving: bool) {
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
        ui.horizontal_wrapped(|ui| {
            for form in Form::MADE {
                let on = self.prop_click == PropClick::Land(form.clone());
                let r = ui.add_enabled(room, egui::Button::selectable(on, form.name()));
                if style::says(r, "Then click the ground where the middle of it goes").clicked() {
                    (self.prop_click, self.prop, self.land_trouble) = (if on { PropClick::Pick } else { PropClick::Land(form) }, None, None);
                }
            }
        });
        if room && style::says(button(ui, None, "Your own height map…", false, Some(WIDE)), "A greyscale picture: black is low, white is high, and north is at its top").clicked() {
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
        let was = self.coats.props.lands.clone();
        let (mut moving, mut gone) = (false, None);
        for i in 0..was.len() {
            ui.push_id(("land", i), |ui| {
                let l = &mut self.coats.props.lands[i];
                ui.add_space(4.0);
                ui.label(format!("{} {}", l.form.name(), i + 1));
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
                    if button(ui, None, "Remove", false, None).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            self.props().lands.remove(i);
            self.prop_click = PropClick::Pick;
        }
        if moving || gone.is_some() {
            self.lands_changed(&was, moving);
        }
    }

    /// Trees and hedges along paths.
    fn row_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.label(RichText::new("Plant along a path").font(strong(15.0)));
        let (mut moving, mut gone) = (false, None);
        for i in 0..self.coats.props.rows.len() {
            ui.push_id(("row", i), |ui| {
                ui.add_space(4.0);
                let at_it = self.prop_click == PropClick::Path(i);
                let r = &mut self.coats.props.rows[i];
                ui.label(format!("Row {}: {}", i + 1, match r.path.len() { 0 => "click where it begins".into(), 1 => "click where it goes".into(), n => format!("{n} places") }));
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
                    if button(ui, None, "Remove", false, None).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            self.props().rows.remove(i);
            self.prop_click = PropClick::Pick;
        }
        if moving || gone.is_some() {
            self.touch(moving);
        }
        let room = self.coats.props.rows.len() < MOST_ROWS;
        for (name, says, row) in [
            ("A row of trees", "Pines to begin with; choose others here. Click the places it goes past, and Esc when done.", Row::new(&["tree-pine", "tree-pine-young"])),
            ("A hedge", "Click the corners it goes round, and Esc when done.", Row::new(&["hedge"])),
        ] {
            if room && style::says(button(ui, None, name, false, Some(WIDE)), says).clicked() {
                self.new_row(row);
            }
        }
    }

    /// A row that has no places yet: the next clicks say where it goes.
    pub(super) fn new_row(&mut self, row: Row) {
        self.props().rows.push(row);
        (self.prop, self.prop_click) = (None, PropClick::Path(self.coats.props.rows.len() - 1));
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
        let Some(p) = self.prop.and_then(|i| self.coats.props.set.get(i)) else { return };
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let wide = (0.35 * p.scale).max(0.15);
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
    }

    pub(super) fn props_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        ui.add_space(6.0);
        self.browse(ui);
        match self.prop_click {
            PropClick::Walk(_) => hint(ui, "Click in the picture where to walk, one place after the other. Esc when done."),
            PropClick::Path(_) => hint(ui, "Click in the picture where the row goes, one place after the other. Esc when done."),
            PropClick::Land(_) | PropClick::MoveLand(_) => hint(ui, "Click the ground where the middle of it goes: far off for a mountain. Esc stops."),
            PropClick::Cover(_) => hint(ui, "Click a surface of the model to cover it. Esc stops."),
            PropClick::New(_) | PropClick::Move(_) => hint(ui, "Click in the picture where it goes. Esc stops."),
            _ => hint(ui, "Pick something, then click where it goes. Drag it in the picture to move it."),
        }
        let room = self.coats.props.set.len() < MOST_PROPS;
        for (group, title) in [(Group::People, "People"), (Group::Plants, "Plants"), (Group::Furniture, "Furniture")] {
            ui.add_space(8.0);
            ui.label(RichText::new(title).font(strong(15.0)));
            ui.horizontal_wrapped(|ui| {
                for e in shapes::LIBRARY.iter().filter(|e| e.group == group) {
                    let on = self.prop_click == PropClick::New(e.id);
                    let r = ui.add_enabled(room, egui::Button::selectable(on, e.name));
                    if r.clicked() {
                        if r.has_focus() {
                            ui.memory_mut(|m| m.request_focus(stage_id()));
                        }
                        (self.prop_click, self.prop) = (if on { PropClick::Pick } else { PropClick::New(e.id) }, None);
                    }
                }
            });
        }
        self.placed_list(ui);
        self.row_list(ui);
        self.cover_list(ui);
        self.lawn_list(ui);
        self.land_list(ui);
        if !self.coats.props.covers.is_empty() || !self.coats.props.rows.is_empty() || !self.coats.props.lawns.is_empty() || self.coats.props.set.iter().any(Prop::grows) {
            ui.add_space(12.0);
            if slider(ui, "Breeze in the video", &mut self.coats.props.breeze, 0.0..=1.0, 0.05, |v| if v == 0.0 { "None".into() } else { format!("{:.0}%", v * 100.0) }) {
                self.touch(true);
            }
        }
    }

    /// Those that were put down, and how the one that's picked is set.
    fn placed_list(&mut self, ui: &mut egui::Ui) {
        if self.coats.props.set.is_empty() {
            return;
        }
        ui.add_space(12.0);
        ui.label(RichText::new("In the picture").font(strong(15.0)));
        let names: Vec<String> = self.coats.props.set.iter().map(|p| shapes::LIBRARY.iter().find(|e| e.id == p.kind).map_or_else(|| format!("{} (not known here)", p.kind), |e| e.name.to_string())).collect();
        egui::ScrollArea::vertical().id_salt("placed").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
            for (i, name) in names.iter().enumerate() {
                let many = names.iter().filter(|n| *n == name).count() > 1;
                let name = if many { format!("{name} {}", names[..=i].iter().filter(|n| *n == name).count()) } else { name.clone() };
                if ui.selectable_label(self.prop == Some(i), name).clicked() {
                    self.prop = if self.prop == Some(i) { None } else { Some(i) };
                }
            }
        });
        let Some(i) = self.prop.filter(|i| *i < names.len()) else { return };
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
                let p = &self.coats.props.set[i];
                if let Some(e) = shapes::LIBRARY.iter().find(|e| e.id == p.kind) {
                    self.prop_click = PropClick::New(e.id);
                }
            }
            if button(ui, None, "Remove", false, None).clicked() {
                self.props().set.remove(i);
                (self.prop, self.prop_click) = (None, PropClick::Pick);
                self.touch(false);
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
        let (mut moving, mut gone) = (false, None);
        for (i, l) in self.coats.props.lawns.iter_mut().enumerate() {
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
                if button(ui, None, "Remove the grass", false, Some(WIDE)).clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            self.props().lawns.remove(i);
        }
        if moving || gone.is_some() {
            self.touch(moving);
        }
        let room = self.coats.props.lawns.len() < MOST_LAWNS && self.coats.props.lawns.is_empty();
        if room && style::says(button(ui, None, "Grass round the model", false, Some(WIDE)), "A lawn on the ground the model stands on. It doesn't come up through floors.").clicked() {
            if let Some((lo, hi)) = self.seen().map(Scene::extent).filter(|e| e.0.is_finite()) {
                let out = Vec3::new(ROUND, ROUND, 0.0);
                self.props().lawns.push(Lawn::new((lo - out).with_z(lo.z), (hi + out).with_z(lo.z)));
                self.touch(false);
            }
        }
    }

    /// What the picture says on this page.
    pub(super) fn props_say(&self) -> &'static str {
        match self.prop_click {
            PropClick::Walk(_) => "Click where to walk next, and press Esc when done",
            PropClick::Path(_) => "Click where the row goes next, and press Esc when done",
            PropClick::Land(_) | PropClick::MoveLand(_) => "Click the ground where the middle of it goes",
            PropClick::Cover(_) => "Click a surface to cover it",
            PropClick::New(_) | PropClick::Move(_) => "Click where it goes",
            _ if self.coats.props.set.is_empty() => "Pick something on the right to put in the picture",
            _ => "Drag a thing to move it, click it to change it",
        }
    }
}
