//! The timeline under the picture.

use eframe::egui;
use crate::film;
use crate::style;
use crate::film::MOVES;
use crate::style::{button, colours, strong, WIDE};
use eframe::egui::{Align, Layout, RichText, Sense, Stroke};
use super::desk::TIMELINE;
use super::App;
use super::reel::Track;

impl App {
    /// Under the picture: the film, from its beginning to its end.
    pub(super) fn timeline(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let length = self.reel.film.length;
        ui.horizontal(|ui| {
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
            if r.on_hover_text("A quick look at how it moves (space)").clicked() || space {
                self.play(!on);
            }
            ui.add_sized([86.0, 20.0], egui::Label::new(RichText::new(format!("{:.1} / {length:.0} s", self.reel.at)).font(strong(14.0))));
            let moves = button(ui, None, "Camera move", false, None);
            egui::Popup::menu(&moves).width(WIDE).show(|ui| {
                for (how, name, what) in MOVES {
                    if style::choice(ui, name, what).clicked() {
                        self.give_move(how);
                        ui.close();
                    }
                }
            });
            if button(ui, None, "Sunrise to night", false, None).on_hover_text("A whole day goes by, and the lamps come on at dusk").clicked() {
                self.give_day();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.panel_menu(ui, TIMELINE);
                let mut long = length;
                let r = ui.add(egui::DragValue::new(&mut long).range(film::SHORTEST..=film::LONGEST).speed(0.1).max_decimals(0).suffix(" s"));
                if r.on_hover_text("How long the film is").changed() && long != length {
                    self.reel.film.stretch(long);
                    self.reel.at *= self.reel.film.length / length;
                    self.snap();
                }
                ui.label("Length");
                let here = self.on_point(Track::Camera).is_some() || self.on_point(Track::Light).is_some();
                if here && self.reel.playing.is_none() && button(ui, None, "Remove point", false, None).clicked() {
                    self.remove_points();
                }
            });
        });
        ui.add_space(2.0);
        let all = ui.available_rect_before_wrap();
        let names = 96.0;
        let (ruler, row) = (18.0, 34.0);
        for (i, (track, name, what)) in [(Track::Camera, "+ Camera", "Be here, at this moment"), (Track::Light, "+ Light", "Be lit like this, at this moment")].into_iter().enumerate() {
            let at = egui::Rect::from_min_size(all.min + egui::vec2(0.0, ruler + row * i as f32 + 2.0), egui::vec2(names - 12.0, 30.0));
            let loose = self.loose(track);
            ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
                let r = ui.add(egui::Button::new(RichText::new(name).font(strong(13.0)).color(if loose { c.on_brand } else { c.text })).fill(if loose { c.brand } else { c.surface }).min_size(at.size()));
                if r.on_hover_text(what).clicked() {
                    self.add_point(track);
                }
            });
        }
        let lane = egui::Rect::from_min_max(all.min + egui::vec2(names + 10.0, 0.0), egui::pos2(all.right() - 10.0, all.top() + ruler + 2.0 * row));
        let x = |t: f32| egui::lerp(lane.x_range(), t / length);
        let r = ui.interact(lane.expand2(egui::vec2(10.0, 0.0)), ui.scope_id().with("film"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let p = ui.painter();
        let every = [1.0, 2.0, 5.0, 10.0].into_iter().find(|e| lane.width() / length * e > 44.0).unwrap_or(10.0);
        for s in (0..).map(|i| i as f32 * every).take_while(|s| *s <= length + 1e-3) {
            p.text(egui::pos2(x(s), lane.top()), egui::Align2::CENTER_TOP, format!("{s:.0}"), egui::FontId::proportional(12.0), c.muted);
        }
        let middle = |track: Track| lane.top() + ruler + row * (if track == Track::Camera { 0.5 } else { 1.5 });
        let points: Vec<(Track, usize, f32)> = self.reel.film.camera.iter().enumerate().map(|(i, k)| (Track::Camera, i, k.0)).chain(self.reel.film.light.iter().enumerate().map(|(i, k)| (Track::Light, i, k.0))).collect();
        for (track, words) in [(Track::Camera, "The camera stays where it is"), (Track::Light, "The light stays as it is")] {
            let y = middle(track);
            p.rect_filled(egui::Rect::from_x_y_ranges(lane.x_range().expand(10.0), y - 13.0..=y + 13.0), 4.0, c.bg);
            let of: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
            if let (Some(a), Some(b)) = (of.first(), of.last()) {
                p.line_segment([egui::pos2(x(*a), y), egui::pos2(x(*b), y)], Stroke::new(2.0, c.control));
            } else {
                p.text(egui::pos2(lane.left() + 8.0, y), egui::Align2::LEFT_CENTER, words, egui::FontId::proportional(13.0), c.muted);
            }
        }
        let now = x(self.reel.at);
        p.line_segment([egui::pos2(now, lane.top() + ruler - 4.0), egui::pos2(now, lane.bottom())], Stroke::new(2.0, c.brand));
        p.add(egui::Shape::convex_polygon(vec![egui::pos2(now - 6.0, lane.top() + 8.0), egui::pos2(now + 6.0, lane.top() + 8.0), egui::pos2(now, lane.top() + ruler - 1.0)], c.brand, Stroke::NONE));
        for (track, _, t) in &points {
            let m = egui::pos2(x(*t), middle(*track));
            let here = (t - self.reel.at).abs() < 1e-4;
            let big = if here { 8.0 } else { 6.5 };
            p.add(egui::Shape::convex_polygon([[0.0, -big], [big, 0.0], [0.0, big], [-big, 0.0]].map(|[a, b]| m + egui::vec2(a, b)).to_vec(), if *track == Track::Light { style::SUN } else { c.brand }, Stroke::new(1.5, if here { c.text } else { c.surface })));
        }

        // what the pointer does in it: takes a point along, or goes there
        let Some(at) = r.interact_pointer_pos() else {
            self.reel.hold = None;
            return;
        };
        if ui.input(|i| i.pointer.primary_pressed()) {
            self.settle();
            self.reel.playing = None;
            let near = points.iter().map(|q| (q, at.distance(egui::pos2(x(q.2), middle(q.0))))).filter(|q| q.1 < 12.0).min_by(|a, b| a.1.total_cmp(&b.1));
            self.reel.hold = near.map(|(q, _)| (q.0, q.1));
            if let Some((q, _)) = near {
                self.go_to(q.2, false);
            }
        }
        let t = ((at.x - lane.left()) / lane.width()).clamp(0.0, 1.0) * length;
        match self.reel.hold {
            Some((track, i)) if r.dragged() && r.drag_delta().x != 0.0 => {
                // (never past the ones beside it)
                let times: Vec<f32> = points.iter().filter(|q| q.0 == track).map(|q| q.2).collect();
                let low = i.checked_sub(1).map_or(0.0, |j| times[j] + 0.1);
                let high = times.get(i + 1).map_or(length, |n| n - 0.1);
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
                let near = points.iter().map(|q| q.2).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())).filter(|n| (x(*n) - x(t)).abs() < 6.0);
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
