//! The timeline under the picture.

use crate::film::{self, MOVES};
use crate::style::{self, button, colours, strong, WIDE};
use eframe::egui::{self, Align, Layout, RichText, Sense, Stroke};
use super::App;
use super::desk::TIMELINE;
use super::reel::Track;
use super::widgets::slider;

/// Where the names of the tracks end, and how tall the ruler and each track are.
const NAMES: f32 = 96.0;
const RULER: f32 = 18.0;
const ROW: f32 = 34.0;
/// How close, in points, the pointer has to be to take hold of a moment.
const GRIP: f32 = 12.0;
/// The least time between two moments of a track.
const APART: f32 = 0.1;

/// How long a beat can be held (seconds).
const HOLDS: [(f32, &str); 3] = [(0.5, "0.5 s"), (1.0, "1 s"), (2.0, "2 s")];

/// How far an arrow key goes along it, in seconds.
const A_PRESS: f32 = 0.1;

/// A moment of a track: which track, which of its moments, and when.
type Moment = (Track, usize, f32);

/// The part of the timeline that time is drawn along.
struct Lane {
    rect: egui::Rect,
    length: f32,
}

impl Lane {
    fn x(&self, t: f32) -> f32 {
        egui::lerp(self.rect.x_range(), t / self.length)
    }

    fn middle(&self, track: Track) -> f32 {
        self.rect.top() + RULER + ROW * (if track == Track::Camera { 0.5 } else { 1.5 })
    }

    fn at(&self, x: f32) -> f32 {
        ((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0) * self.length
    }
}

impl App {
    /// Under the picture: the film, from its beginning to its end.
    pub(super) fn timeline(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let length = self.reel.film.length;
        ui.horizontal(|ui| self.transport(ui, &c, length));
        ui.add_space(2.0);
        let all = ui.available_rect_before_wrap();
        self.add_buttons(ui, &c, all);
        let rect = egui::Rect::from_min_max(all.min + egui::vec2(NAMES + 10.0, 0.0), egui::pos2(all.right() - 10.0, all.top() + RULER + 2.0 * ROW));
        let lane = Lane { rect, length };
        let r = ui.interact(lane.rect.expand2(egui::vec2(10.0, 0.0)), ui.scope_id().with("film"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let points: Vec<Moment> = self.reel.film.camera.iter().enumerate().map(|(i, k)| (Track::Camera, i, k.0)).chain(self.reel.film.light.iter().enumerate().map(|(i, k)| (Track::Light, i, k.0))).collect();
        self.draw_lane(ui, &c, &lane, &points);
        r.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(self.reel.at), "Where in the film, in seconds"));
        style::focus(ui, &r);
        self.scrub(ui, &r, &lane, &points);
        if r.has_focus() {
            self.scrub_by_keys(ui, &r, &points);
        }
    }

    /// How the camera goes, all by itself.
    pub(super) fn moves(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("moves").spacing([8.0, 8.0]).show(ui, |ui| {
            for (i, (how, name, what)) in MOVES.into_iter().enumerate() {
                if style::says(button(ui, None, name, false, Some((WIDE - 8.0) * 0.5)), what).clicked() {
                    self.give_move(how);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        style::hint(ui, "Or put the camera somewhere, and press + Camera on the timeline: it goes from one place to the next.");
    }

    /// How long it is, how it starts and stops, and standing still.
    pub(super) fn timing(&mut self, ui: &mut egui::Ui) {
        let was = self.reel.film.length;
        let mut long = was;
        if slider(ui, "Length", &mut long, film::SHORTEST..=film::LONGEST, 1.0, |v| format!("{v:.0} s")) && long != was {
            self.reel.film.stretch(long);
            self.reel.at *= self.reel.film.length / was;
            self.snap();
        }
        ui.label("Start and stop");
        let near = |a: f32| film::EASES.iter().enumerate().min_by(|x, y| (x.1.0 - a).abs().total_cmp(&(y.1.0 - a).abs())).map_or(0, |e| e.0);
        let mut which = near(self.reel.film.ease);
        if style::choose(ui, &mut which, &film::EASES.map(|e| e.1)) {
            self.give_ease(film::EASES[which].0);
        }
        style::hint(ui, film::EASES[which].2);
        ui.label("Hold here");
        ui.horizontal(|ui| {
            for (by, name) in HOLDS {
                let r = button(ui, None, name, false, Some((WIDE - 16.0) / 3.0));
                if style::says(r, "Everything stands still at this moment, and the rest waits").clicked() {
                    self.give_hold(by);
                }
            }
        });
    }

    /// What goes on all the way through.
    pub(super) fn through_the_film(&mut self, ui: &mut egui::Ui) {
        if style::says(button(ui, None, "Sunrise to night", false, Some(WIDE)), "A whole day goes by, and the lamps come on at dusk").clicked() {
            self.give_day();
        }
        if !self.breeze(ui) {
            style::hint(ui, "With plants or grass in the scene, there can be a breeze.");
        }
    }

    /// Play, how far along it is, and taking a moment away.
    fn transport(&mut self, ui: &mut egui::Ui, c: &style::Colours, length: f32) {
        let on = self.reel.playing.is_some();
        let (b, r) = ui.allocate_exact_size(egui::vec2(44.0, 34.0), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), if on { "Pause" } else { "Play" }));
        ui.painter().rect_filled(b, 4.0, if r.hovered() { c.brand_hover } else { c.brand });
        let m = b.center();
        if on {
            for x in [-4.0, 4.0] {
                ui.painter().rect_filled(egui::Rect::from_center_size(m + egui::vec2(x, 0.0), egui::vec2(4.0, 13.0)), 1.0, c.on_brand);
            }
        } else {
            ui.painter().add(egui::Shape::convex_polygon(vec![m + egui::vec2(-5.0, -7.0), m + egui::vec2(7.0, 0.0), m + egui::vec2(-5.0, 7.0)], c.on_brand, Stroke::NONE));
        }
        let space = ui.ctx().memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Space));
        style::focus(ui, &r);
        if style::says(r, "A quick look at how it moves (space)").clicked() || space {
            self.play(!on);
        }
        ui.add_sized([86.0, 20.0], egui::Label::new(RichText::new(format!("{:.1} / {length:.0} s", self.reel.at)).font(strong(14.0))));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if self.strip_is_timeline() && style::sign(ui, style::Sign::Down, "Hide the timeline (L)").clicked() {
                self.desk.strip = false;
            }
            self.panel_menu(ui, TIMELINE);
            let here = self.on_point(Track::Camera).is_some() || self.on_point(Track::Light).is_some();
            if here && self.reel.playing.is_none() && button(ui, None, "Remove point", false, None).clicked() {
                self.remove_points();
            }
        });
    }

    /// At the left of each track: the button that puts the camera, or the light, in the film as it is now.
    fn add_buttons(&mut self, ui: &mut egui::Ui, c: &style::Colours, all: egui::Rect) {
        for (i, (track, name, what)) in [(Track::Camera, "+ Camera", "Be here, at this moment"), (Track::Light, "+ Light", "Be lit like this, at this moment")].into_iter().enumerate() {
            let at = egui::Rect::from_min_size(all.min + egui::vec2(0.0, RULER + ROW * i as f32 + 2.0), egui::vec2(NAMES - 12.0, 30.0));
            let loose = self.loose(track);
            ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                let r = ui.add(egui::Button::new(RichText::new(name).font(strong(13.0)).color(if loose { c.on_brand } else { c.text })).fill(if loose { c.brand } else { c.surface }).min_size(at.size()));
                style::focus(ui, &r);
                if style::says(r, what).clicked() {
                    self.add_point(track);
                }
            });
        }
    }

    /// The ruler, the two tracks with their moments, and where we are.
    fn draw_lane(&self, ui: &egui::Ui, c: &style::Colours, lane: &Lane, points: &[Moment]) {
        let (rect, length) = (lane.rect, lane.length);
        let p = ui.painter();
        let every = [1.0, 2.0, 5.0, 10.0].into_iter().find(|e| rect.width() / length * e > 44.0).unwrap_or(10.0);
        for s in (0..).map(|i| i as f32 * every).take_while(|s| *s <= length + 1e-3) {
            p.text(egui::pos2(lane.x(s), rect.top()), egui::Align2::CENTER_TOP, format!("{s:.0}"), egui::FontId::proportional(12.0), c.muted);
        }
        for (track, words) in [(Track::Camera, "The camera stays where it is"), (Track::Light, "The light stays as it is")] {
            let y = lane.middle(track);
            p.rect_filled(egui::Rect::from_x_y_ranges(rect.x_range().expand(10.0), y - 13.0..=y + 13.0), 4.0, c.bg);
            let of: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
            if let (Some(a), Some(b)) = (of.first(), of.last()) {
                p.line_segment([egui::pos2(lane.x(*a), y), egui::pos2(lane.x(*b), y)], Stroke::new(2.0, c.control));
            } else {
                p.text(egui::pos2(rect.left() + 8.0, y), egui::Align2::LEFT_CENTER, words, egui::FontId::proportional(13.0), c.muted);
            }
        }
        let now = lane.x(self.reel.at);
        p.line_segment([egui::pos2(now, rect.top() + RULER - 4.0), egui::pos2(now, rect.bottom())], Stroke::new(2.0, c.brand));
        p.add(egui::Shape::convex_polygon(vec![egui::pos2(now - 6.0, rect.top() + 8.0), egui::pos2(now + 6.0, rect.top() + 8.0), egui::pos2(now, rect.top() + RULER - 1.0)], c.brand, Stroke::NONE));
        for (track, _, t) in points {
            let m = egui::pos2(lane.x(*t), lane.middle(*track));
            let here = (t - self.reel.at).abs() < 1e-4;
            let big = if here { 8.0 } else { 6.5 };
            p.add(egui::Shape::convex_polygon([[0.0, -big], [big, 0.0], [0.0, big], [-big, 0.0]].map(|[a, b]| m + egui::vec2(a, b)).to_vec(), if *track == Track::Light { style::SUN } else { c.brand }, Stroke::new(1.5, if here { c.text } else { c.surface })));
        }
    }

    /// What the keys do in it: left and right go along it, up and down to the next moment of a track and the one before.
    fn scrub_by_keys(&mut self, ui: &egui::Ui, r: &egui::Response, points: &[Moment]) {
        use egui::Key;
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let now = self.reel.at;
        let to = ui.input(|i| {
            let along = i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32;
            let times = points.iter().map(|p| p.2);
            if along != 0.0 {
                Some(now + along * A_PRESS)
            } else if i.key_pressed(Key::ArrowUp) {
                times.filter(|t| *t > now + 1e-4).min_by(f32::total_cmp)
            } else if i.key_pressed(Key::ArrowDown) {
                times.filter(|t| *t < now - 1e-4).max_by(f32::total_cmp)
            } else if i.key_pressed(Key::Home) {
                Some(0.0)
            } else {
                i.key_pressed(Key::End).then_some(self.reel.film.length)
            }
        });
        if let Some(t) = to {
            self.settle();
            self.reel.playing = None;
            self.go_to(t, false);
        }
    }

    /// What the pointer does in it: takes a moment along, or goes there.
    fn scrub(&mut self, ui: &egui::Ui, r: &egui::Response, lane: &Lane, points: &[Moment]) {
        let Some(at) = r.interact_pointer_pos() else {
            self.reel.hold = None;
            return;
        };
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.settle();
            self.reel.playing = None;
            let near = points.iter().map(|q| (q, at.distance(egui::pos2(lane.x(q.2), lane.middle(q.0))))).filter(|q| q.1 < GRIP).min_by(|a, b| a.1.total_cmp(&b.1));
            self.reel.hold = near.map(|(q, _)| (q.0, q.1));
            if let Some((q, _)) = near {
                self.go_to(q.2, false);
            }
        }
        let t = lane.at(at.x);
        match self.reel.hold {
            Some((track, i)) if r.dragged() && r.drag_delta().x != 0.0 => {
                // (never past the ones beside it)
                let times: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
                let low = i.checked_sub(1).map_or(0.0, |j| times[j] + APART);
                let high = times.get(i + 1).map_or(lane.length, |n| n - APART);
                if low <= high {
                    let t = t.clamp(low, high);
                    match track {
                        Track::Camera => self.reel.film.camera[i].0 = t,
                        Track::Light => self.reel.film.light[i].0 = t,
                    }
                    self.go_to(t, true);
                }
            }
            Some(_) => {}
            None => {
                let was = self.reel.at;
                self.reel.at = t;
                // (onto a point when it's that close)
                let near = points.iter().map(|q| q.2).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|n| (lane.x(*n) - lane.x(t)).abs() < 6.0);
                let t = near.unwrap_or(t);
                if t != was {
                    self.go_to(t, true);
                }
            }
        }
        if r.drag_stopped() || r.clicked() {
            self.touch(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use crate::studio::Plain;
    use crate::window::lens::turn;
    use crate::sun;
    use crate::trace::{Dial, Own};
    use glam::Vec3;
    use crate::film;

    /// A film is made with clicks on its timeline, and the picture is as it was afterwards.
    #[test]
    fn a_film_is_made_on_the_timeline() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(900.0, 122.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.timeline(ui));
        };
        let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let drag = |app: &mut App, from: egui::Pos2, to: egui::Pos2| {
            frame(app, vec![egui::Event::PointerMoved(from)]);
            frame(app, vec![press(from, true)]);
            for i in 1..=6 {
                frame(app, vec![egui::Event::PointerMoved(from + (to - from) * (i as f32 / 6.0))]);
            }
            frame(app, vec![press(to, false)]);
            frame(app, vec![]);
            app.settle();
        };
        let (camera, setup) = (app.camera.clone(), app.setup());
        app.turn_film(true);
        frame(&mut app, vec![]);
        // (as it's laid out: names, then five seconds to the edge)
        let (left, right, top) = (106.0, 890.0, 34.0 + 8.0 + 2.0 + 8.0);
        let x = |t: f32| left + (right - left) * t / 5.0;
        let (cam, lit) = (top + 18.0 + 17.0, top + 18.0 + 51.0);
        let click = |app: &mut App, p| drag(app, p, p);
        // here at the start, somewhere else at four seconds
        click(&mut app, egui::pos2(40.0, cam));
        assert_eq!(app.reel.film.camera.len(), 1);
        click(&mut app, egui::pos2(x(4.0), top + 5.0));
        assert!((app.reel.at - 4.0).abs() < 0.02, "{}", app.reel.at);
        turn(&mut app.camera, [0.3, 0.0]);
        assert!(app.loose(Track::Camera) && !app.loose(Track::Light));
        click(&mut app, egui::pos2(40.0, cam));
        assert!(app.reel.film.camera.len() == 2 && !app.loose(Track::Camera));
        // lit by day, and by night with a light more
        click(&mut app, egui::pos2(40.0, lit));
        click(&mut app, egui::pos2(x(0.0), top + 5.0));
        assert!(app.camera == camera);
        app.sun = [200.0, 40.0];
        click(&mut app, egui::pos2(40.0, lit));
        click(&mut app, egui::pos2(x(4.0), lit));
        app.sun[1] = sun::NIGHT;
        app.add_own(Own::new(Vec3::new(2.0, 2.0, 1.5), Dial::default()));
        app.settle();
        assert!(app.reel.film.light.len() == 2 && app.reel.film.light.iter().all(|l| l.1.dials.own.len() == 1));
        assert!(app.reel.film.light[0].1.sun[1] == 40.0 && app.reel.film.light[1].1.sun[1] == sun::NIGHT);
        // in between, it's in between; just looking changes nothing
        let before = app.reel.film.clone();
        drag(&mut app, egui::pos2(x(4.0), top + 5.0), egui::pos2(x(2.0), top + 5.0));
        assert!(app.sun[1] < 35.0 && app.sun[1] > -10.0 && app.camera != camera && app.reel.film == before);
        // a point is taken along
        drag(&mut app, egui::pos2(x(4.0), cam), egui::pos2(x(3.0), cam));
        assert!((app.reel.film.camera[1].0 - 3.0).abs() < 0.03 && app.reel.film.light == before.light, "{:?}", app.reel.film.camera[1].0);
        app.remove_points();
        assert_eq!(app.reel.film.camera.len(), 1);
        // a move keeps to where it was, however often another is tried
        app.go_to(0.0, false);
        app.give_move(film::Move::PanLeft);
        let pan = app.reel.film.camera.clone();
        app.play(false);
        app.go_to(5.0, false);
        app.settle();
        app.give_move(film::Move::TiltUp);
        app.play(false);
        app.give_move(film::Move::PanLeft);
        app.play(false);
        assert!(pan.iter().zip(&app.reel.film.camera).all(|(a, b)| a.1.target.distance(b.1.target) < 1e-3));
        assert!(app.take_of("a.mp4".into()).frames() == 120);
        // and back to the picture
        app.turn_film(false);
        assert!(app.camera == camera && app.sun == setup.sun && app.dials.own.len() == 1);
    }
}
