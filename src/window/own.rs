//! Adding a model of one's own to the library (#94): it's read out of the way, shown, stood up, given a size and a name.

use crate::own::{self, Which, PICTURE, UNITS, UPS};
use crate::style::{self, button, hint, strong, WIDE};
use eframe::egui::{self, RichText, TextureHandle, TextureOptions};
use glam::Vec3;
use image::RgbImage;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use super::props::PropClick;
use super::widgets::{line_edit, trouble};
use super::App;

const WIDTH: f32 = 380.0;

/// One that's being added.
struct Draft {
    which: Which,
    name: String,
    /// as big as it is in its own numbers, the way up it is now
    size: Vec3,
    picture: RgbImage,
    seen: Option<TextureHandle>,
}

type Looked = Result<(Which, Vec3, RgbImage), String>;

#[derive(Default)]
pub(super) struct Own {
    draft: Option<Draft>,
    /// one being read (what to call it, if it's new), or stood up another way
    work: Option<(String, Receiver<Looked>)>,
    trouble: Option<String>,
    /// one that's getting another name
    renaming: Option<(String, String)>,
    pictures: HashMap<String, Option<TextureHandle>>,
}

fn texture(ctx: &egui::Context, name: &str, p: &RgbImage) -> TextureHandle {
    ctx.load_texture(name, egui::ColorImage::from_rgb([p.width() as usize, p.height() as usize], p.as_raw()), TextureOptions::LINEAR)
}

impl App {
    /// What a prop of this kind is called.
    pub(super) fn kind_name(kind: &str) -> String {
        own::name(kind).or_else(|| crate::shapes::LIBRARY.iter().find(|e| e.id == kind).map(|e| e.name.into())).unwrap_or_else(|| format!("{kind} (not known here)"))
    }

    pub(super) fn own_picture(&mut self, ctx: &egui::Context, kind: &str) -> Option<TextureHandle> {
        self.own_things.pictures.entry(kind.into()).or_insert_with(|| own::read_picture(kind).map(|p| texture(ctx, kind, &p))).clone()
    }

    pub(super) fn pick_own(&mut self) {
        if let Some(p) = rfd::FileDialog::new().add_filter("Models", &crate::model::OPENS).pick_file() {
            self.bring_own(p);
        }
    }

    fn bring_own(&mut self, from: PathBuf) {
        let name = sketchcraft::library::nice_name(&from.file_stem().unwrap_or_default().to_string_lossy());
        self.own_work(name, move || {
            let hash = own::bring(&from)?;
            // (a file is as often lying down as not, but which it is can't be told: it's shown as it is)
            let (size, picture) = own::look(&hash, 0)?;
            Ok((Which { hash, up: 0, unit: own::guess(size) }, size, picture))
        });
    }

    fn own_work(&mut self, name: String, work: impl FnOnce() -> anyhow::Result<(Which, Vec3, RgbImage)> + Send + 'static) {
        let (tell, told) = std::sync::mpsc::channel();
        (self.own_things.work, self.own_things.trouble) = (Some((name, told)), None);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tell.send(work().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// Is what was being read here?
    pub(super) fn own_come(&mut self) {
        let Some((name, told)) = &self.own_things.work else { return };
        let done = match told.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("The model couldn't be read.".into()),
            Ok(d) => d,
        };
        match done {
            Ok((which, size, picture)) => {
                let name = self.own_things.draft.take().map_or(name.clone(), |d| d.name);
                self.own_things.draft = Some(Draft { which, name, size, picture, seen: None });
            }
            Err(e) => self.own_things.trouble = Some(e),
        }
        self.own_things.work = None;
    }

    /// Puts what was shown in the library, and on the pointer, to be put down.
    fn put_on_shelf(&mut self) {
        let Some(d) = self.own_things.draft.take() else { return };
        let kind = d.which.kind();
        if let Err(e) = own::keep_picture(&kind, &d.picture).and_then(|()| own::add(&kind, &d.name)) {
            self.own_things.trouble = Some(format!("{e:#}"));
            return;
        }
        style::can_write(&self.ctx, &d.name);
        self.own_things.pictures.remove(&kind);
        self.tab = 3;
        (self.prop_click, self.prop) = (PropClick::New(kind), None);
    }

    /// On the Props page: what's there already, and a way to add to it.
    pub(super) fn own_list(&mut self, ui: &mut egui::Ui, room: bool) {
        ui.add_space(8.0);
        ui.label(RichText::new("Yours").font(strong(15.0)));
        let all = own::list();
        ui.horizontal_wrapped(|ui| {
            for e in &all {
                let on = self.prop_click == PropClick::New(e.kind.clone());
                let r = ui.add_enabled(room, egui::Button::selectable(on, e.name.as_str()).truncate());
                if r.clicked() {
                    if r.has_focus() {
                        ui.memory_mut(|m| m.request_focus(super::stage::stage_id()));
                    }
                    (self.prop_click, self.prop) = (if on { PropClick::Pick } else { PropClick::New(e.kind.clone()) }, None);
                }
            }
        });
        let picked = all.iter().find(|e| self.prop_click == PropClick::New(e.kind.clone()));
        if let Some((kind, text)) = &mut self.own_things.renaming {
            let r = ui.add(line_edit(text).char_limit(60));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("The new name of this model"));
            style::focus(ui, &r);
            r.request_focus();
            if ui.input(|k| k.key_pressed(egui::Key::Escape)) {
                self.own_things.renaming = None;
            } else if r.lost_focus() || ui.input(|k| k.key_pressed(egui::Key::Enter)) {
                style::can_write(ui.ctx(), text);
                self.own_things.trouble = own::add(kind, text).err().map(|e| format!("{e:#}"));
                self.own_things.renaming = None;
            }
        } else if let Some(e) = picked {
            ui.horizontal(|ui| {
                if button(ui, None, "Rename", false, None).clicked() {
                    self.own_things.renaming = Some((e.kind.clone(), e.name.clone()));
                }
                if style::says(button(ui, None, "Take out", false, None), "Takes it out of the library. Scenes that have it keep it.").clicked() {
                    self.own_things.trouble = own::remove(&e.kind).err().map(|e| format!("{e:#}"));
                    self.prop_click = PropClick::Pick;
                }
            });
        }
        let busy = self.own_things.work.is_some();
        if ui.add_enabled_ui(!busy, |ui| style::says(button(ui, None, if busy { "Reading it…" } else { "Add your own…" }, false, Some(WIDE)), "Pick a model file: a chair, a car, a tree. It stays in the library.")).inner.clicked() {
            self.pick_own();
        }
        if let Some(t) = self.own_things.trouble.as_ref().filter(|_| self.own_things.draft.is_none()) {
            trouble(ui, &self.art, t);
        }
    }

    /// Asks how a model that was read is to be, over everything else.
    pub(super) fn own_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.own_things.draft.take() else { return };
        let busy = self.own_things.work.is_some();
        let seen = d.seen.get_or_insert_with(|| texture(ctx, "a model of one's own", &d.picture)).clone();
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.border)).inner_margin(24.0).corner_radius(14.0);
        let mut turn = false;
        let shown = egui::Modal::new(egui::Id::unique("a model of one's own")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.label(RichText::new("Add to the library").font(strong(18.0)));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&seen).fit_to_exact_size(egui::Vec2::splat(PICTURE as f32)).corner_radius(8.0).alt_text("The model, from the front"));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut d.name).desired_width(180.0).char_limit(60));
                    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Name"));
                    style::focus(ui, &r);
                    ui.add_space(6.0);
                    turn = ui.add_enabled_ui(!busy, |ui| style::says(button(ui, None, if busy { "Turning it…" } else { "Turn it over" }, false, None), "If it's lying down or upside down. Click until it stands.")).inner.clicked();
                    ui.add_space(6.0);
                    ui.label("Drawn in");
                    let r = egui::ComboBox::from_id_salt("unit").width(180.0).selected_text(UNITS[usize::from(d.which.unit)].1).show_ui(ui, |ui| {
                        for (i, u) in UNITS.iter().enumerate() {
                            ui.selectable_value(&mut d.which.unit, i as u8, u.1);
                        }
                    });
                    ui.ctx().accesskit_node_builder(r.response.id, |n| n.set_label("Drawn in"));
                });
            });
            ui.add_space(8.0);
            let s = d.size * d.which.scale();
            ui.label(format!("{} wide, {} deep, {} high", long(s.x), long(s.y), long(s.z)));
            if !(0.02..=100.0).contains(&s.max_element()) {
                hint(ui, "That's an unusual size. Try another unit.");
            }
            if let Some(t) = &self.own_things.trouble {
                trouble(ui, &self.art, t);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| (ui.add_enabled_ui(!busy, |ui| button(ui, None, "Add", true, None)).inner.clicked(), button(ui, None, "Cancel", false, None).clicked())).inner
        });
        if shown.inner.1 || (shown.should_close() && !shown.inner.0) {
            (self.own_things.trouble, self.own_things.work) = (None, None);
            return;
        }
        if turn {
            let which = Which { up: (d.which.up + 1) % UPS.len() as u8, ..d.which.clone() };
            self.own_work(d.name.clone(), move || {
                let (size, picture) = own::look(&which.hash, which.up)?;
                Ok((which, size, picture))
            });
        }
        self.own_things.draft = Some(d);
        if shown.inner.0 {
            self.put_on_shelf();
        }
    }
}

/// How long something is, as one would say it.
fn long(m: f32) -> String {
    if m < 1.0 { format!("{:.0} cm", m * 100.0) } else if m < 100.0 { format!("{m:.1} m") } else { format!("{m:.0} m") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_added_stood_up_and_ready_to_be_put_down() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let mut app = App::new(&ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
        let wait = |app: &mut App| {
            for _ in 0..2000 {
                app.own_come();
                if app.own_things.work.is_none() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("it never came");
        };
        let at = std::env::temp_dir().join(format!("rendercraft-chair-{}.obj", crate::safe::fresh()));
        std::fs::write(&at, "v 0 0 0\nv 900 0 0\nv 900 0 700\nv 0 800 700\nf 1 2 3\nf 1 3 4\n").unwrap();
        app.bring_own(at.clone());
        wait(&mut app);
        std::fs::remove_file(&at).unwrap();
        let d = app.own_things.draft.as_ref().unwrap();
        assert!((0.1..=40.0).contains(&(d.size.max_element() * d.which.scale())), "{} {:?}", d.size, d.which);
        // the window is drawn, with it in it
        let shown = super::super::paint::painted(&ctx, egui::vec2(900.0, 700.0), 1.0, |ui| app.own_window(ui.ctx()));
        if let Ok(dir) = std::env::var("PAGES_OUT").map(PathBuf::from) {
            shown.save(dir.join("own.png")).unwrap();
        }
        app.own_things.draft.as_mut().unwrap().name = "Chair".into();
        app.put_on_shelf();
        let PropClick::New(kind) = app.prop_click.clone() else { panic!("nothing to put down") };
        assert_eq!((App::kind_name(&kind).as_str(), app.tab), ("Chair", 3));
        assert!(app.own_picture(&ctx, &kind).is_some() && crate::props::shape(&kind).is_some());
        // a file that isn't a model
        std::fs::write(&at, "nothing").unwrap();
        app.bring_own(at.clone());
        wait(&mut app);
        assert!(app.own_things.draft.is_none() && app.own_things.trouble.is_some());
        std::fs::remove_file(&at).unwrap();
        assert_eq!(["0.45", "2.25", "250"].map(|m| long(m.parse().unwrap())), ["45 cm", "2.2 m", "250 m"]);
    }
}
