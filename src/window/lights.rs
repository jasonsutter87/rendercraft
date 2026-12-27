//! The lights in the picture: finding them, clicking them, dragging them.

use crate::style::{self, strong};
use crate::trace::{shade, Dial, Lamp, Own};
use eframe::egui::{self, Color32, Stroke};
use glam::Vec3;
use super::App;
use super::lens::Lens;
use super::placing::{along, beside, between, bulb_box, fixture_at, handles, hang, on_panel, on_plane, outline, surface, OFF_WALL};

/// How near, in points, a click has to be to the dot of a light added by hand, or to a corner of its box.
const DOT_REACH: f32 = 14.0;
const HANDLE_REACH: f32 = 11.0;
/// How far from the camera, in metres, a light can be dragged.
const FARTHEST_DRAG: f32 = 200.0;
/// How wide a new spotlight's beam is (degrees), and how much haze (percent) is let into the air to show it, if there is none.
const SPOT_BEAM: f32 = 35.0;
const SPOT_HAZE: f32 = 35.0;

/// One of the lights.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Pick {
    /// one that came with the model, by its key
    Found(u64),
    /// one put there by hand
    Own(usize),
}

/// What the next click in the picture is for.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Click {
    Look,
    /// where the light that's picked should shine
    Aim,
    /// what a new spotlight should shine on
    Add,
    /// the shade a new bulb goes in
    Lamp,
    /// what a new bare bulb hangs over
    Bulb,
    /// a panel is dragged out
    Panel,
    /// what's to be sharp in the picture
    Focus,
}

/// The kinds of light to add, and what the next click is for then.
pub(super) const KINDS: [(&str, &str, Click); 4] = [("Lamp", "Lights up the shade you click", Click::Lamp), ("Bulb", "Hangs bare and shines all round", Click::Bulb), ("Spotlight", "A beam on what you click", Click::Add), ("Panel", "A glowing rectangle you drag out", Click::Panel)];

/// What's being dragged in the picture, when it isn't the view.
#[derive(Clone, Copy)]
pub(super) enum Grab {
    /// a light, held so far from its middle
    Move(usize, Vec3),
    /// a bulb by a corner of its box: how big it was, and how far from its middle it was taken
    Size(usize, f32, f32),
    /// a panel by a corner; the one across from it stays
    Corner(usize, Vec3),
    /// a new panel, from here on something that faces so
    New(Vec3, Vec3),
}

pub fn linear(c: [u8; 3]) -> Vec3 {
    crate::build::linear(c.map(|c| f32::from(c) / 255.0))
}

/// The colour of a light, for the screen.
pub(super) fn gel(d: &Dial) -> Color32 {
    if d.colour.is_none() {
        return style::SUN;
    }
    let [r, g, b] = d.colour.and_then(|c| style::GELS.iter().find(|g| linear(g.1) == c)).unwrap_or(&style::GELS[0]).1;
    Color32::from_rgb(r, g, b)
}

/// What a lamp that's on looks like, as bright as a screen is.
pub(super) fn trace_colour(d: &Dial) -> Vec3 {
    let [r, g, b, _] = gel(d).to_normalized_gamma_f32();
    Vec3::new(r, g, b).lerp(Vec3::ONE, 0.45)
}

/// A candle doesn't turn blue with the lamps.
pub(super) fn is_flame(name: &str) -> bool {
    let n = name.to_lowercase();
    ["candle", "flame", "fire"].iter().any(|w| n.contains(w))
}

impl App {
    /// The light at a point of the picture: one added by hand, or else what's there if it is part of a lamp.
    pub(super) fn light_at(&self, lens: &Lens, p: egui::Pos2) -> Option<Pick> {
        let (origin, d) = lens.ray_from(p);
        let wall = self.seen().and_then(|s| s.bvh.hit(origin, d)).map_or(f32::MAX, |h| h.0);
        let sheet = self.dials.own.iter().enumerate().filter_map(|(i, o)| Some((i, on_panel(o, origin, d)?))).filter(|s| s.1 < wall + 0.05);
        if let Some((i, _)) = sheet.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(Pick::Own(i));
        }
        let own = self.dials.own.iter().enumerate().filter(|(_, o)| o.shade.is_none() && o.panel.is_none()).filter_map(|(i, o)| Some((i, lens.shows(o.at)?.distance(p)))).filter(|o| o.1 < DOT_REACH);
        if let Some((i, _)) = own.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return Some(Pick::Own(i));
        }
        let s = self.seen()?;
        // in something: that is what's clicked
        let (eye, to) = lens.ray_from(p);
        if let Some((t, _)) = s.bvh.hit(eye, to) {
            let (on, a_bit) = (eye + to * t, Vec3::splat(2e-3));
            let within = |o: &Own| o.shade.as_ref().is_some_and(|w| on.cmpge(w.lo - a_bit).all() && on.cmple(w.hi + a_bit).all());
            if let Some(i) = self.dials.own.iter().position(within) {
                return Some(Pick::Own(i));
            }
        }
        // (a pole is thin: near it will do)
        [[0.0, 0.0], [5.0, 0.0], [-5.0, 0.0], [0.0, 5.0], [0.0, -5.0]].into_iter().find_map(|[x, y]| Some(Pick::Found({ let (origin, d) = lens.ray_from(p + egui::vec2(x, y)); fixture_at(s, origin, d)? }.key)))
    }

    /// What a light is called, and the corners of where it is.
    pub(super) fn about(&self, p: Pick) -> Option<(String, [Vec3; 2])> {
        match p {
            Pick::Found(key) => self.seen()?.fixtures.iter().find(|f| f.key == key).map(|f| (self.names.get(&key).unwrap_or(&f.name).clone(), [f.lo, f.hi])),
            Pick::Own(i) => self.dials.own.get(i).map(|o| {
                let mut place = o.shade.as_ref().map_or([o.at; 2], |w| [w.lo, w.hi]);
                if let Some(c) = o.corners() {
                    place = [c.into_iter().fold(Vec3::INFINITY, Vec3::min), c.into_iter().fold(Vec3::NEG_INFINITY, Vec3::max)];
                }
                if !o.name.is_empty() {
                    return (o.name.clone(), place);
                }
                let name = |o: &Own| if o.panel.is_some() { "Panel" } else if o.shade.is_some() { "Lamp" } else if o.dial.beam.is_some() { "Spotlight" } else { "Bulb" };
                let before = self.dials.own[..i].iter().filter(|b| name(b) == name(o)).count();
                (if before == 0 { name(o).into() } else { format!("{} {}", name(o), before + 1) }, place)
            }),
        }
    }

    /// Is it a bulb in a shade?
    pub(super) fn shaded(&self, p: Pick) -> bool {
        match p {
            Pick::Own(i) => self.dials.own.get(i).is_some_and(|o| o.shade.is_some()),
            Pick::Found(key) => self.seen().is_some_and(|s| s.lamps.iter().zip(&s.lamp_of).any(|(l, of)| matches!(l, Lamp::Ball { .. }) && s.fixtures.get(*of as usize).is_some_and(|f| f.key == key))),
        }
    }

    /// Over the picture: the lights, the one under the pointer, and what a click there does.
    pub(super) fn lights(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) {
        let lens = Lens::of(&self.camera, space, self.taller(space));
        let over = r.hover_pos().filter(|_| !r.dragged());
        if self.naming.is_none() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.click == Click::Look { self.pick = None } else { self.click = Click::Look }
        }
        self.draw_added(ui, &lens);
        let under = over.filter(|_| self.click == Click::Look).and_then(|p| self.light_at(&lens, p));
        self.under = under;
        self.draw_marked(ui, &lens, under);
        if self.grab.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if self.click != Click::Look {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if under.is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // (a click of the keyboard's is in the middle)
        if r.clicked() {
            self.click_at(&lens, r.interact_pointer_pos().unwrap_or(space.center()));
        }
    }

    /// The lights that were added by hand can't be seen otherwise.
    fn draw_added(&self, ui: &egui::Ui, lens: &Lens) {
        for (i, Own { at, dial: d, .. }) in self.dials.own.iter().enumerate().filter(|(_, o)| o.shade.is_none() && o.panel.is_none()) {
            if let Some(p) = lens.shows(*at) {
                let c = if d.on && self.lamps { gel(d) } else { Color32::GRAY };
                ui.painter().circle(p, if self.pick == Some(Pick::Own(i)) { 8.0 } else { 6.0 }, c, Stroke::new(2.0, Color32::WHITE));
            }
        }
        // a panel that's off isn't in the picture
        for c in self.dials.own.iter().filter(|o| !(o.dial.on && self.lamps)).filter_map(Own::corners) {
            outline(ui, lens, &c, Stroke::new(1.0, Color32::GRAY));
        }
    }

    /// A box round the light that's picked, and a lighter one round the one under the pointer or in the list, with its name.
    fn draw_marked(&self, ui: &egui::Ui, lens: &Lens, under: Option<Pick>) {
        for (p, strong_) in [(self.pick, true), (under.or(self.pointed).filter(|u| Some(*u) != self.pick), false)] {
            let Some((name, [lo, hi])) = p.and_then(|p| self.about(p)) else { continue };
            let line = Stroke::new(if strong_ { 2.5 } else { 1.5 }, style::SUN);
            let own = p.and_then(|p| if let Pick::Own(i) = p { self.dials.own.get(i) } else { None }).filter(|o| o.shade.is_none());
            let Some(mut b) = lens.covers(lo, hi) else { continue };
            b = b.expand(8.0);
            if let Some(c) = own.and_then(Own::corners) {
                outline(ui, lens, &c, line);
            } else {
                if let Some(o) = own {
                    b = bulb_box(lens, o).unwrap_or(b);
                }
                ui.painter().rect_stroke(b, if own.is_some() { 0.0 } else { 6.0 }, line, egui::StrokeKind::Middle);
            }
            if let Some(o) = own.filter(|_| strong_) {
                for h in handles(lens, o) {
                    ui.painter().rect(egui::Rect::from_center_size(h, egui::Vec2::splat(9.0)), 1.0, Color32::WHITE, Stroke::new(1.5, style::NIGHT), egui::StrokeKind::Middle);
                }
            }
            if !strong_ {
                let words = ui.painter().layout_no_wrap(name, strong(13.0), Color32::WHITE);
                let at = egui::Rect::from_center_size(egui::pos2(b.center().x, b.top() - 18.0), words.size() + egui::vec2(16.0, 8.0));
                ui.painter().rect_filled(at, 4.0, style::NIGHT);
                ui.painter().galley(at.min + egui::vec2(8.0, 4.0), words, Color32::WHITE);
            }
        }
    }

    /// What a click in the picture does, by what the next click is for.
    fn click_at(&mut self, lens: &Lens, p: egui::Pos2) {
        if self.click == Click::Look {
            self.pick = self.light_at(lens, p);
            self.show_picked();
            return;
        }
        let (eye, to) = lens.ray_from(p);
        if self.click == Click::Lamp && self.click_lamp(lens, p, (eye, to)) {
            return;
        }
        if self.click == Click::Panel {
            // not dragged: one of an ordinary size
            if let Some((on, faces)) = self.seen().and_then(|s| surface(s, eye, to)) {
                let [u, v] = along(faces);
                self.add_own(Own { panel: Some([u * 0.4, v * 0.3]), ..Own::new(on + faces * OFF_WALL, Dial::default()) });
            }
            return;
        }
        let Some((on, from)) = self.seen().and_then(|s| {
            let on = match s.bvh.hit(eye, to) {
                Some((t, _)) if self.click == Click::Aim => eye + to * t,
                hit => beside(s, eye + to * hit?.0),
            };
            Some((on, hang(s, on, to)))
        }) else { return };
        if self.click == Click::Aim {
            if let Some(d) = self.pick.and_then(|p| self.dial(p)) {
                self.turn_dial(Dial { aim: Some(on), ..d });
            }
        } else {
            let spot = self.click == Click::Add;
            let dial = if spot { Dial { beam: Some(SPOT_BEAM), aim: Some(on), stops: 1.0, ..Default::default() } } else { Dial::default() };
            self.dials.own.push(Own::new(from, dial));
            self.pick = Some(Pick::Own(self.dials.own.len() - 1));
            self.show_picked();
            if spot && self.haze == 0.0 {
                self.haze = SPOT_HAZE;
            }
        }
        self.click = Click::Look;
        self.touch(false);
    }

    /// A click for a lamp to go in a shade: true if that was done. (A lamp that has one is only switched on.)
    fn click_lamp(&mut self, lens: &Lens, p: egui::Pos2, (eye, to): (Vec3, Vec3)) -> bool {
        if let Some(there) = self.light_at(lens, p) {
            (self.pick, self.click) = (Some(there), Click::Look);
            if let Some(d) = self.dial(there) {
                self.turn_dial(Dial { on: true, ..d });
            }
            self.show_picked();
            self.touch(false);
            return true;
        }
        let found = self.seen().and_then(|s| {
            let (t, _) = s.bvh.hit(eye, to)?;
            shade(s, [eye + to * (t - 0.02).max(0.0), to])
        });
        let Some((_, within)) = found else { return false };
        self.add_own(Own { shade: Some(within.clone()), ..Own::new((within.lo + within.hi) * 0.5, Dial::default()) });
        true
    }

    pub(super) fn add_own(&mut self, o: Own) {
        self.dials.own.push(o);
        (self.pick, self.click) = (Some(Pick::Own(self.dials.own.len() - 1)), Click::Look);
        self.show_picked();
        self.touch(false);
    }

    /// Dragging a light, or the corners of its box; true while that goes on, when the view stays still.
    pub(super) fn pull(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) -> bool {
        let lens = Lens::of(&self.camera, space, self.taller(space));
        if r.drag_started_by(egui::PointerButton::Primary) {
            self.grab = ui.input(|i| i.pointer.press_origin()).and_then(|p| self.take(&lens, p));
        }
        let Some(grab) = self.grab else { return false };
        let Some(p) = r.interact_pointer_pos().filter(|_| r.dragged_by(egui::PointerButton::Primary)) else {
            self.grab = None;
            self.touch(false);
            return false;
        };
        let (origin, d) = lens.ray_from(p);
        match grab {
            Grab::New(from, faces) => {
                let Some(to) = on_plane(origin, d, from, faces) else { return true };
                let made = between(from, to, along(faces));
                if self.pick.is_none() {
                    self.dials.own.push(Own { panel: Some(made.1), ..Own::new(made.0, Dial::default()) });
                    (self.pick, self.click) = (Some(Pick::Own(self.dials.own.len() - 1)), Click::Look);
                    self.show_picked();
                } else if let (Some(Pick::Own(i)), o) = (self.pick, made) {
                    if let Some(own) = self.dials.own.get_mut(i) {
                        (own.at, own.panel) = (o.0, Some(o.1));
                    }
                }
            }
            Grab::Corner(i, stays) => {
                let Some(o) = self.dials.own.get_mut(i) else { return true };
                if let Some([u, v]) = o.panel {
                    if let Some(to) = on_plane(origin, d, stays, u.cross(v).normalize_or(Vec3::Z)) {
                        let (at, sides) = between(stays, to, [u.normalize_or(Vec3::X), v.normalize_or(Vec3::Z)]);
                        (o.at, o.panel) = (at, Some(sides));
                    }
                }
            }
            Grab::Size(i, was, far) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    if let Some(m) = lens.shows(o.at) {
                        o.radius = (was * m.distance(p) / far.max(1.0)).clamp(0.01, 0.5);
                    }
                }
            }
            Grab::Move(i, held) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    // a panel stays on its wall, anything else as far away as it is
                    let faces = o.panel.map_or(lens.fwd, |[u, v]| u.cross(v).normalize_or(lens.fwd));
                    if let Some(to) = on_plane(origin, d, o.at, faces).filter(|to| to.distance(origin) < FARTHEST_DRAG) {
                        o.at = to + held;
                    }
                }
            }
        }
        self.touch(true);
        true
    }

    /// What there is to drag at a point of the picture.
    fn take(&mut self, lens: &Lens, p: egui::Pos2) -> Option<Grab> {
        let (origin, d) = lens.ray_from(p);
        if self.click == Click::Panel {
            let (on, faces) = surface(self.seen()?, origin, d)?;
            self.pick = None;
            return Some(Grab::New(on + faces * OFF_WALL, faces));
        }
        let Some(Pick::Own(i)) = self.pick.filter(|_| self.click == Click::Look) else { return None };
        let o = self.dials.own.get(i).filter(|o| o.shade.is_none())?;
        if let Some(h) = handles(lens, o).into_iter().position(|h| h.distance(p) < HANDLE_REACH) {
            return Some(match o.corners() {
                Some(c) => Grab::Corner(i, c[(h + 2) % 4]),
                None => Grab::Size(i, o.radius, lens.shows(o.at)?.distance(p)),
            });
        }
        let faces = o.panel.map_or(lens.fwd, |[u, v]| u.cross(v).normalize_or(lens.fwd));
        let over = if o.panel.is_some() { on_panel(o, origin, d).is_some() } else { bulb_box(lens, o)?.expand(4.0).contains(p) };
        over.then(|| on_plane(origin, d, o.at, faces).map(|on| Grab::Move(i, o.at - on))).flatten()
    }

    pub(super) fn dial(&self, p: Pick) -> Option<Dial> {
        match p {
            Pick::Found(key) => Some(self.dials.set.get(&key).copied().unwrap_or_default()),
            Pick::Own(i) => self.dials.own.get(i).map(|o| o.dial),
        }
    }

    /// After picking one in the picture: its settings are on the page of lights.
    pub(super) fn show_picked(&mut self) {
        if self.pick.is_some() {
            (self.tab, self.reveal) = (1, true);
            self.find.clear();
        }
    }

    /// Sets the light that's picked.
    pub(super) fn turn_dial(&mut self, to: Dial) {
        if let Some(p) = self.pick {
            self.set_dial(p, to);
        }
    }

    pub(super) fn set_dial(&mut self, of: Pick, to: Dial) {
        match Some(of) {
            // (as it came is as if it was never touched)
            Some(Pick::Found(key)) if to == Dial::default() => drop(self.dials.set.remove(&key)),
            Some(Pick::Found(key)) => drop(self.dials.set.insert(key, to)),
            Some(Pick::Own(i)) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    o.dial = to;
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use crate::studio::Plain;
    use crate::trace::Dials;
    use eframe::egui::TextureOptions;

    /// What a person does: click a lamp, then put in a spotlight, aim it, and take it out.
    #[test]
    fn lamps_are_clicked_and_spotlights_added() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        app.picture = Some(ctx.load_texture("t", egui::ColorImage::filled([160, 90], Color32::GRAY), TextureOptions::LINEAR));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 700.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(screen), events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| app.stage(ui));
        };
        let click = |app: &mut App, p: egui::Pos2| {
            let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(app, vec![egui::Event::PointerMoved(p)]);
            frame(app, vec![press(true)]);
            frame(app, vec![press(false)]);
            frame(app, vec![]);
        };
        frame(&mut app, vec![]);
        let lens = Lens::of(&app.camera, screen, app.taller(screen));
        let lamp = app.seen().unwrap().fixtures.iter().find(|f| f.name == "Floor lamp").unwrap().clone();
        click(&mut app, lens.shows((lamp.lo + lamp.hi) * 0.5).unwrap());
        assert!(app.pick == Some(Pick::Found(lamp.key)));
        app.turn_dial(Dial { stops: 1.0, ..Default::default() });
        assert_eq!(app.dials.set.len(), 1);
        app.turn_dial(Dial::default());
        assert!(app.dials == Dials::default());

        (app.click, app.pick) = (Click::Add, None);
        // on the rug
        let rug = egui::pos2(screen.center().x, screen.bottom() - 150.0);
        click(&mut app, rug);
        assert!(app.pick == Some(Pick::Own(0)) && app.click == Click::Look && app.haze > 0.0);
        let Own { at, dial: d, .. } = app.dials.own[0].clone();
        let on = d.aim.unwrap();
        assert!(on.z < 0.7 && at.z > on.z + 1.5 && lens.shows(on).unwrap().distance(rug) < 1.0, "{at} {on}");
        app.click = Click::Aim;
        click(&mut app, egui::pos2(screen.left() + 420.0, screen.center().y + 60.0));
        assert!(app.dials.own[0].dial.aim.unwrap().distance(on) > 0.3 && app.dials.own[0].at == at && app.click == Click::Look);
        // a bulb goes into what is clicked, which is then the lamp; and one that has a bulb gets no second
        let s = app.seen().unwrap();
        let thing = (0..200).map(|i| egui::pos2(380.0 + (i % 20) as f32 * 10.0, 380.0 + (i / 20) as f32 * 12.0)).find(|p| {
            let (o, d) = lens.ray_from(*p);
            fixture_at(s, o, d).is_none() && shade(s, [o, d]).is_some()
        }).expect("something small on the table");
        app.click = Click::Lamp;
        click(&mut app, thing);
        assert!(app.pick == Some(Pick::Own(1)) && app.shaded(Pick::Own(1)) && app.about(Pick::Own(1)).unwrap().0 == "Lamp");
        app.pick = None;
        click(&mut app, thing);
        assert!(app.pick == Some(Pick::Own(1)));
        app.click = Click::Lamp;
        click(&mut app, lens.shows((lamp.lo + lamp.hi) * 0.5).unwrap());
        assert!(app.pick == Some(Pick::Found(lamp.key)) && app.dials.own.len() == 2);
        // what's picked in the picture is shown in the list, which has every light in it
        assert!(app.tab == 1);
        let names: Vec<String> = app.all_lights().into_iter().map(|p| app.about(p).unwrap().0).collect();
        assert_eq!(names.len(), app.seen().unwrap().fixtures.len() + 2);
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "{names:?}");
        for n in ["Floor lamp", "Table lamp", "Candle 1", "Candle 3", "Spotlight", "Lamp"] {
            assert!(names.iter().any(|m| m == n), "{n} in {names:?}");
        }
        // a click far out on the ground is for the model all the same
        let s = app.seen().unwrap();
        let far = beside(s, Vec3::new(400.0, -300.0, 0.0));
        assert!(far.length() < 20.0 && beside(s, on) == on, "{far}");
        // and by its own dot, after looking elsewhere
        app.pick = None;
        if let Some(p) = lens.shows(at).filter(|p| screen.contains(*p)) {
            click(&mut app, p);
            assert!(app.pick == Some(Pick::Own(0)));
        }
    }

    /// Lights are moved and sized by their boxes, panels are dragged out, and the view stays where it was.
    #[test]
    fn boxes_are_dragged() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        app.picture = Some(ctx.load_texture("t", egui::ColorImage::filled([160, 90], Color32::GRAY), TextureOptions::LINEAR));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 700.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.stage(ui));
        };
        let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2| {
            let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(app, vec![egui::Event::PointerMoved(from)]);
            frame(app, vec![press(from, true)]);
            for i in 1..=8 {
                frame(app, vec![egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0))]);
            }
            frame(app, vec![press(to, false)]);
            frame(app, vec![]);
        };
        frame(&mut app, vec![]);
        let (lens, eye, target) = (Lens::of(&app.camera, screen, app.taller(screen)), app.camera.eye, app.camera.target);
        // out on the wall over the sofa
        app.click = Click::Panel;
        let (a, b) = (egui::pos2(520.0, 180.0), egui::pos2(640.0, 250.0));
        drag(&mut app, a, b);
        assert_eq!(app.dials.own.len(), 1);
        let c = app.dials.own[0].corners().unwrap().map(|c| lens.shows(c).unwrap());
        assert!(c.iter().any(|c| c.distance(a) < 3.0) && c.iter().any(|c| c.distance(b) < 3.0), "{c:?}");
        let [u, v] = app.dials.own[0].panel.unwrap();
        assert!(u.cross(v).dot(eye - app.dials.own[0].at) > 0.0, "it shines this way");
        // bigger, by the corner; then along the wall
        let (h, far) = c.iter().enumerate().max_by(|a, b| (a.1.x + a.1.y).total_cmp(&(b.1.x + b.1.y))).unwrap();
        let stays = app.dials.own[0].corners().unwrap()[(h + 2) % 4];
        drag(&mut app, *far, *far + egui::vec2(60.0, 30.0));
        let bigger = app.dials.own[0].clone();
        assert!(bigger.panel.unwrap()[0].length() > u.length() * 1.2 && bigger.corners().unwrap().iter().any(|c| c.distance(stays) < 1e-3));
        let middle = lens.shows(bigger.at).unwrap();
        drag(&mut app, middle, middle + egui::vec2(-40.0, 20.0));
        let moved = &app.dials.own[0];
        assert!(lens.shows(moved.at).unwrap().distance(middle + egui::vec2(-40.0, 20.0)) < 2.0 && moved.panel == bigger.panel);
        assert!((moved.at - bigger.at).dot(u.cross(v).normalize()).abs() < 1e-3, "still on the wall");
        // a bulb: by its middle, and by its corner
        app.add_own(Own::new(Vec3::new(2.6, 2.4, 1.6), Dial::default()));
        let at = lens.shows(app.dials.own[1].at).unwrap();
        drag(&mut app, at, at + egui::vec2(50.0, 0.0));
        let at = lens.shows(app.dials.own[1].at).unwrap() - egui::vec2(50.0, 0.0) - at.to_vec2();
        assert!(at.to_vec2().length() < 2.0);
        let corner = bulb_box(&lens, &app.dials.own[1]).unwrap().right_bottom();
        drag(&mut app, corner, corner + egui::vec2(40.0, 40.0));
        assert!(app.dials.own[1].radius > 0.06, "{}", app.dials.own[1].radius);
        assert!(app.camera.eye == eye && app.camera.target == target);
        // anywhere else it's the view that turns
        drag(&mut app, egui::pos2(300.0, 600.0), egui::pos2(360.0, 600.0));
        assert!(app.camera.target != target && app.dials.own.len() == 2);
    }
}
