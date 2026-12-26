//! The views a person saved, and what's sharp: both are about where the camera is and how it looks.

use crate::{setup, style, views};
use crate::style::{button, WIDE};
use eframe::egui;
use super::App;
use super::lens::Lens;
use super::lights::Click;
use super::reel::Track;
use super::widgets::{line_edit, slider};

/// How blurred things out of focus are made when a place is clicked to be sharp and there's no blur yet.
const FIRST_BLUR: f32 = 0.4;

impl App {
    /// Keeps the saved views for next time, if they changed.
    pub(super) fn keep_views(&mut self) {
        let Some(at) = self.keep.as_deref().map(views::beside).filter(|_| self.name.is_some() && !self.waiting && self.mine != self.mine_kept) else { return };
        if let Err(e) = setup::write(&at, &views::Mine { list: self.mine.clone() }) {
            eprintln!("the views couldn't be kept in {}: {e}", at.display());
        }
        self.mine_kept = self.mine.clone();
    }

    /// Saves where the camera is, as it is looked through now, with a name: the one typed, or else the next free "View 3".
    pub(super) fn save_view(&mut self) {
        let typed = views::clean(&self.mine_name);
        let name = if typed.is_empty() { views::next_name(&[&self.views, &self.mine]) } else { typed };
        if views::taken(&name, &[&self.views, &self.mine]) {
            self.mine_trouble = Some(format!("There is a view called {name} already."));
            return;
        }
        self.mine.push((name, self.camera.clone()));
        (self.mine_name, self.mine_trouble) = (String::new(), None);
        self.keep_views();
    }

    /// Goes to a saved view; the time of day stays what it is.
    pub(super) fn go_to_view(&mut self, i: usize) {
        if let Some((_, c)) = self.mine.get(i) {
            (self.camera, self.view) = (c.clone(), None);
            self.touch(false);
        }
    }

    /// Gives a saved view the name that was typed, if it's one that's free.
    fn rename_view(&mut self, i: usize, to: &str) {
        let to = views::clean(to);
        let others: Vec<_> = self.mine.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, v)| v.clone()).collect();
        if to.is_empty() || views::taken(&to, &[&self.views, &others]) {
            self.mine_trouble = Some(if to.is_empty() { "A view needs a name.".into() } else { format!("There is a view called {to} already.") });
            return;
        }
        self.mine_trouble = None;
        if let Some(v) = self.mine.get_mut(i) {
            v.0 = to;
        }
        self.keep_views();
    }

    /// The point in the film where the camera is at a saved view, here.
    fn put_view_in_film(&mut self, i: usize) {
        self.go_to_view(i);
        self.add_point(Track::Camera);
    }

    /// Under the views of the model: those that were saved here.
    pub(super) fn my_views(&mut self, ui: &mut egui::Ui) {
        egui::CollapsingHeader::new("My views").id_salt("my views").default_open(true).show_unindented(ui, |ui| {
            let r = ui.add(line_edit(&mut self.mine_name).hint_text("Name this view").char_limit(60));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("A name for this view"));
            style::focus(ui, &r);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if style::says(button(ui, None, "Save this view", false, Some(WIDE)), "Keeps where the camera is, and how it is focused, so you can come back to it.").clicked() || enter {
                self.save_view();
            }
            if let Some(t) = self.mine_trouble.clone() {
                super::widgets::trouble(ui, &self.art, &t);
            }
            ui.add_space(4.0);
            if self.mine.is_empty() {
                style::hint(ui, "Look round, then save the view to come back to it.");
            }
            let mut gone = None;
            for i in 0..self.mine.len() {
                if let Some((_, text)) = self.mine_renaming.as_mut().filter(|n| n.0 == i).map(|n| (n.0, &mut n.1)) {
                    let r = ui.add(line_edit(text).char_limit(60));
                    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("The new name of this view"));
                    style::focus(ui, &r);
                    r.request_focus();
                    if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                        self.mine_renaming = None;
                    } else if r.lost_focus() || ui.input(|k| k.key_pressed(egui::Key::Enter)) {
                        if let Some((_, to)) = self.mine_renaming.take() {
                            self.rename_view(i, &to);
                        }
                    }
                    continue;
                }
                ui.horizontal(|ui| {
                    let here = self.mine[i].1 == self.camera;
                    let name = self.mine[i].0.clone();
                    let go = button(ui, None, &name, here, Some(WIDE - 34.0));
                    if style::says(go, "Go to this view.").clicked() {
                        self.go_to_view(i);
                    }
                    let dots = style::dots(ui, "Rename, delete or put in the film");
                    egui::Popup::menu(&dots).width(WIDE).show(|ui| {
                        if style::choice(ui, "Rename", "Give it another name").clicked() {
                            self.mine_renaming = Some((i, name.clone()));
                            ui.close();
                        }
                        if self.reel.on && style::choice(ui, "Put in the film", "The camera is here at this moment").clicked() {
                            self.put_view_in_film(i);
                            ui.close();
                        }
                        if style::choice(ui, "Delete", "Forget this view").clicked() {
                            gone = Some(i);
                            ui.close();
                        }
                    });
                });
            }
            if let Some(i) = gone {
                self.mine.remove(i);
                self.mine_renaming = None;
                self.keep_views();
            }
        });
    }

    /// What's sharp, and how blurred the rest is.
    pub(super) fn focus_controls(&mut self, ui: &mut egui::Ui) {
        let mut blur = self.camera.blur();
        if slider(ui, "Blur", &mut blur, 0.0..=1.0, 0.01, |v| if v < 0.005 { "Off".into() } else { format!("{:.0}%", v * 100.0) }) {
            self.camera.set_blur(blur);
            self.touch(true);
        }
        let on = self.click == Click::Focus;
        ui.horizontal(|ui| {
            let said = if on { "Click the picture…" } else { "Click what's sharp" };
            if style::says(button(ui, None, said, on, Some(if self.camera.focus.is_some() { WIDE - 78.0 } else { WIDE })), "Then click in the picture on what should be sharp. The rest falls out of focus.").clicked() {
                (self.click, self.pick) = (if on { Click::Look } else { Click::Focus }, None);
            }
            if self.camera.focus.is_some() && style::says(button(ui, None, "Reset", false, Some(72.0)), "Sharp where the camera looks again").clicked() {
                self.camera.focus = None;
                self.touch(false);
            }
        });
    }

    /// Over the picture, while a place is to be clicked to be sharp.
    pub(super) fn pick_focus(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.click = Click::Look;
            return;
        }
        if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if r.clicked() {
            let lens = Lens::of(&self.camera, space, self.taller(space));
            let (from, ray) = lens.ray_from(r.interact_pointer_pos().unwrap_or(space.center()));
            self.focus_along(&lens, from, ray);
        }
    }

    /// Sharp where a ray from the camera first meets something. (How far it is along where the camera looks, which is what the
    /// lens is focused by, and not along the ray.)
    pub(super) fn focus_along(&mut self, lens: &Lens, from: glam::Vec3, ray: glam::Vec3) {
        let Some(t) = self.seen().filter(|_| ray.dot(lens.fwd) > 0.05).and_then(|s| s.bvh.hit(from, ray)).map(|h| h.0) else { return };
        let was = self.camera.blur();
        self.camera.focus_on(lens.depth(from + ray * t));
        if was == 0.0 {
            self.camera.set_blur(FIRST_BLUR);
        }
        self.click = Click::Look;
        self.touch(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::Plain;
    use eframe::egui::TextureOptions;
    use std::path::Path;

    fn app(ctx: &egui::Context) -> App {
        style::dress(ctx);
        let mut app = App::new(ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
        (app.views, app.small, app.name) = (vec![("Sofa".into(), app.camera.clone())], vec![None], Some("Room".into()));
        app
    }

    /// A person clicks what should be sharp, slides the blur, saves the view, goes elsewhere, and comes back to it; and it is kept.
    #[test]
    fn a_click_sets_what_is_sharp_and_views_are_saved_and_come_back() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.picture = Some(ctx.load_texture("t", egui::ColorImage::filled([160, 90], egui::Color32::GRAY), TextureOptions::LINEAR));
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 700.0));
        let frame = |app: &mut App, events: Vec<egui::Event>| {
            let _ = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| app.stage(ui));
        };
        frame(&mut app, vec![]);
        let before = app.camera.clone();
        assert!(before.focus.is_none() && before.lens == 0.0);
        // a click in the middle: sharp as far as what's there, and some blur so that it shows
        app.click = Click::Focus;
        let p = screen.center();
        let press = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&mut app, vec![egui::Event::PointerMoved(p)]);
        frame(&mut app, vec![press(true)]);
        frame(&mut app, vec![press(false)]);
        frame(&mut app, vec![]);
        let lens = Lens::of(&app.camera, screen, app.taller(screen));
        let (t, _) = app.seen().unwrap().bvh.hit(app.camera.eye, lens.ray(p)).expect("something in the middle");
        let sharp = app.camera.focus.expect("focus was set");
        assert!((sharp - t * lens.ray(p).dot(lens.fwd)).abs() < 1e-3 && app.click == Click::Look, "{sharp} {t}");
        assert!((app.camera.blur() - FIRST_BLUR).abs() < 1e-3 && app.camera.lens > 0.0);
        // blur is set from 0 to 1, and focusing somewhere else keeps how blurred it is
        app.camera.set_blur(0.8);
        app.camera.focus_on(sharp * 2.0);
        assert!((app.camera.blur() - 0.8).abs() < 1e-3);
        app.camera.set_blur(0.0);
        assert!(app.camera.lens == 0.0);
        app.camera.set_blur(0.5);
        // behind the camera is nothing to be sharp
        let held = app.camera.clone();
        app.focus_along(&lens, app.camera.eye, -lens.fwd);
        assert!(app.camera == held);

        // saved with a name, and the camera moved away
        let me = app.camera.clone();
        app.mine_name = "  By the sofa ".into();
        app.save_view();
        assert_eq!(app.mine, vec![("By the sofa".to_string(), me.clone())]);
        // (the same name, or one the model has, is refused; no name gets the next free one)
        app.mine_name = "by the SOFA".into();
        app.save_view();
        app.mine_name = "sofa".into();
        app.save_view();
        assert!(app.mine.len() == 1 && app.mine_trouble.is_some());
        app.mine_name.clear();
        app.save_view();
        assert!(app.mine[1].0 == "View 1" && app.mine_trouble.is_none());
        super::super::lens::turn(&mut app.camera, [0.3, 0.0]);
        assert!(app.camera != me);
        app.go_to_view(0);
        assert!(app.camera == me && app.view.is_none());
        // renamed, and deleted
        app.rename_view(1, "Hall");
        assert_eq!(app.mine[1].0, "Hall");
        app.rename_view(1, "By the sofa");
        assert!(app.mine[1].0 == "Hall" && app.mine_trouble.is_some());
        app.rename_view(1, "Hall");
        assert!(app.mine_trouble.is_none());

        // used as a point of a film
        app.turn_film(true);
        app.go_to(2.0, false);
        app.put_view_in_film(0);
        assert!(app.reel.film.camera.iter().any(|k| (k.0 - 2.0).abs() < 1e-3 && k.1 == me));

        // kept, and there when the model is opened again
        let at = std::env::temp_dir().join(format!("rendercraft-mine-{}", crate::safe::fresh())).join("room.sketchcraft");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, b"x").unwrap();
        app.keep = setup::file(&at);
        app.keep_views();
        assert_eq!(views::load(&at), app.mine);
        let _ = std::fs::remove_file(views::file(&at).unwrap());
        let _ = std::fs::remove_dir_all(at.parent().unwrap());
    }
}
