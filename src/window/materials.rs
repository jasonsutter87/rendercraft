//! The page of materials: the list of what the model is made of, and how the one that's picked is changed. It works the
//! way the lights do — click a surface in the picture, or pick it here, then nudge a slider and watch the picture change.

use crate::style::{self, button, hint, strong, WIDE};
use crate::trace::{Coat, Decal, Kind, Mat, Group, GRAIN_TOP, MOST_DECALS, READY, Ready};
use eframe::egui::{self, Align, Color32, RichText};
use glam::Vec3;
use super::App;
use super::lens::Lens;
use super::lights::linear;
use super::widgets::{line_edit, slider};
use std::path::PathBuf;

/// What a click in the picture does with a decal.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum DecalClick {
    /// puts this picture there
    New(PathBuf),
    /// moves this one there
    Move(usize),
}

/// A list of more materials than this gets a box to search it.
const MOST_UNSEARCHED: usize = 8;
/// How tall the list is when the settings of the one that's picked are under it.
const LIST_WITH_SETTINGS: f32 = 150.0;
/// The brightest a material can be made to glow.
const MOST_GLOW: f32 = 20.0;

/// The colour a material is, to show in a chip: its coat's, or else its own (a grain's picture is kept dark, so brought back up).
fn swatch(base: &Mat, coat: Option<&Coat>) -> Vec3 {
    coat.and_then(|c| c.color).unwrap_or(if base.picture.is_some() { base.color / GRAIN_TOP } else { base.color })
}

/// A linear colour as a screen one.
fn chip(c: Vec3) -> Color32 {
    Color32::from(egui::Rgba::from_rgb(c.x, c.y, c.z))
}

impl App {
    /// Every material a person can change: its name in the scene, the name to show, its colour chip, and whether it's been changed.
    pub(super) fn all_paints(&self) -> Vec<(String, String, Color32, bool)> {
        let Some(s) = self.seen() else { return vec![] };
        let paints = s.paints();
        // a name of one's own, else the material's own name, else a word for what it is (so two "#bfd1d4"s aren't both blank)
        let label = |id: &str, m: &Mat| match self.coats.get(id).and_then(|c| c.name.clone()) {
            Some(n) => n,
            None if !id.starts_with('#') => id.to_string(),
            None if m.kind == Kind::Glass => "Glass".into(),
            None if m.metal > 0.5 => "Metal".into(),
            None => "Color".into(),
        };
        let mut labels: Vec<String> = paints.iter().map(|(id, m)| label(id, m)).collect();
        // (several the same get a number, as lights do)
        let count = |all: &[String]| all.iter().fold(std::collections::HashMap::new(), |mut c: std::collections::HashMap<String, usize>, n| { *c.entry(n.clone()).or_default() += 1; c });
        let (many, mut so_far) = (count(&labels), std::collections::HashMap::new());
        for n in &mut labels {
            if many[n] > 1 {
                let i: &mut usize = so_far.entry(n.clone()).or_default();
                *i += 1;
                *n = format!("{n} {i}");
            }
        }
        paints.into_iter().zip(labels).map(|((id, m), label)| {
            let coat = self.coats.get(id);
            (id.to_string(), label, chip(swatch(m, coat)), coat.is_some())
        }).collect()
    }

    /// Over the picture, on the Materials page: the name of the surface under the pointer, and a click to pick it.
    pub(super) fn pick_material(&mut self, ui: &egui::Ui, r: &egui::Response, space: egui::Rect) {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            (self.paint, self.decal_click, self.mat_put) = (None, None, None);
        }
        let lens = Lens::of(&self.camera, space, self.taller(space));
        if let Some(how) = self.decal_click.clone() {
            if let Some(p) = r.hover_pos() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                let words = ui.painter().layout_no_wrap("Click where it goes".into(), strong(13.0), Color32::WHITE);
                let tag = egui::Rect::from_center_size(p - egui::vec2(0.0, 24.0), words.size() + egui::vec2(16.0, 8.0));
                ui.painter().rect_filled(tag, 4.0, style::NIGHT);
                ui.painter().galley(tag.min + egui::vec2(8.0, 4.0), words, Color32::WHITE);
            }
            let on = r.clicked().then(|| r.interact_pointer_pos()).flatten().and_then(|p| {
                let (from, d) = lens.ray_from(p);
                super::placing::surface(self.seen()?, from, d)
            });
            if let Some((at, facing)) = on {
                match how {
                    DecalClick::New(picture) => self.coats.decals.push(Decal::new(picture, at, facing)),
                    DecalClick::Move(i) => {
                        if let Some(d) = self.coats.decals.get_mut(i) {
                            (d.at, d.facing) = (at, facing);
                        }
                    }
                }
                self.decal_click = None;
                self.touch(false);
            }
            return;
        }
        let at = |p: egui::Pos2| self.seen().and_then(|s| { let (from, d) = lens.ray_from(p); s.material_at(from, d) }.map(str::to_string));
        if let Some(p) = r.hover_pos().filter(|_| !r.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            // the name of what's under the pointer, in a little tag above it
            let name = at(p).and_then(|id| self.paint_label(&id)).map(|n| self.mat_put.map_or(n.clone(), |m| format!("{} on {n}", m.name)));
            if let Some(name) = name {
                let words = ui.painter().layout_no_wrap(name, strong(13.0), Color32::WHITE);
                let tag = egui::Rect::from_center_size(p - egui::vec2(0.0, 24.0), words.size() + egui::vec2(16.0, 8.0));
                ui.painter().rect_filled(tag, 4.0, style::NIGHT);
                ui.painter().galley(tag.min + egui::vec2(8.0, 4.0), words, Color32::WHITE);
            }
        }
        if r.clicked() {
            if let Some(id) = at(r.interact_pointer_pos().unwrap_or(space.center())) {
                if let Some(m) = self.mat_put.take() {
                    self.put_ready(&id, m);
                }
                (self.paint, self.mat_reveal) = (Some(id), true);
                self.mat_find.clear();
            }
        }
    }

    /// The material the picture is drawn with, for the one that's picked.
    fn base_mat(&self, id: &str) -> Option<Mat> {
        self.seen()?.paints().into_iter().find(|(n, _)| *n == id).map(|(_, m)| m.clone())
    }

    /// The list of materials, and under it how the one that's picked is changed.
    pub(super) fn materials_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        ui.add_space(6.0);
        self.browse(ui);
        if let Some(m) = self.mat_put {
            hint(ui, &format!("Click the surface that's to be {}. Esc stops.", m.name.to_lowercase()));
        }
        let all = self.all_paints();
        if all.is_empty() {
            hint(ui, "There's nothing here to change.");
            return;
        }
        if all.len() > MOST_UNSEARCHED {
            let r = ui.add(line_edit(&mut self.mat_find).hint_text("Search materials"));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Search materials"));
            style::focus(ui, &r);
        } else {
            self.mat_find.clear();
        }
        ui.add_space(2.0);
        let find = self.mat_find.to_lowercase();
        let rows: Vec<_> = all.iter().filter(|(_, label, ..)| label.to_lowercase().contains(&find)).cloned().collect();
        if rows.is_empty() {
            hint(ui, "Nothing here is called that.");
        }
        let before = self.paint.clone();
        let most = if self.paint.is_some() { LIST_WITH_SETTINGS } else { f32::INFINITY };
        self.material_rows(ui, rows, most);
        if self.paint.is_none() {
            ui.add_space(6.0);
            hint(ui, "Click a surface in the picture, or a material here, to change it. Double-click to rename it.");
            self.decal_list(ui);
        }
        if before.is_some() && self.paint.is_some() {
            ui.add_space(6.0);
            ui.separator();
            self.coat_settings(ui);
        }
    }

    /// Pictures laid on surfaces: a sign, a logo, a poster. Each can be made bigger, turned, moved or taken away.
    fn decal_list(&mut self, ui: &mut egui::Ui) {
        ui.add_space(10.0);
        ui.label(RichText::new("Decals").font(strong(15.0)));
        if self.decal_click.is_some() {
            hint(ui, "Click the surface it goes on. Esc stops.");
        }
        let room = self.coats.decals.len() < MOST_DECALS && self.decal_click.is_none();
        let add = ui.add_enabled_ui(room, |ui| style::says(button(ui, None, "Add a decal", false, Some(WIDE)), "A picture laid on a surface, like a sign, a logo or a poster. Where a PNG is see-through, the surface shows.")).inner;
        if add.clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("Picture", &["png", "jpg", "jpeg", "webp"]).pick_file() {
                match image::image_dimensions(&path) {
                    Ok(_) => self.decal_click = Some(DecalClick::New(path)),
                    Err(e) => self.note = Some(super::Note::Trouble(format!("{} couldn't be used: {e}", path.display()))),
                }
            }
        }
        let (mut moving, mut changed, mut gone) = (false, false, None);
        for (i, d) in self.coats.decals.iter_mut().enumerate() {
            ui.push_id(("decal", i), |ui| {
                ui.add_space(6.0);
                let name = d.picture.file_stem().map_or_else(|| "A picture".to_string(), |s| s.to_string_lossy().into_owned());
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                moving |= slider(ui, "Width", &mut d.width, 0.05..=10.0, 0.05, |v| format!("{v:.2} m"));
                moving |= slider(ui, "Turn", &mut d.turn, -180.0..=180.0, 1.0, |v| format!("{v:.0}°"));
                ui.horizontal(|ui| {
                    if button(ui, None, "Move it", false, None).clicked() {
                        self.decal_click = Some(DecalClick::Move(i));
                    }
                    if button(ui, None, "Remove", false, None).clicked() {
                        (gone, changed) = (Some(i), true);
                    }
                });
            });
        }
        if let Some(i) = gone {
            self.coats.decals.remove(i);
        }
        if changed || moving {
            self.touch(moving && !changed);
        }
    }

    /// A row for each material shown: a click picks it, a double-click renames it.
    fn material_rows(&mut self, ui: &mut egui::Ui, rows: Vec<(String, String, Color32, bool)>, most: f32) {
        egui::ScrollArea::vertical().id_salt("materials").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (id, label, colour, changed) in rows {
                if self.mat_naming.as_ref().is_some_and(|n| n.0 == id) {
                    self.mat_name_box(ui);
                    continue;
                }
                let picked = self.paint.as_deref() == Some(&id);
                let r = style::material(ui, &label, colour, changed, picked, false);
                if r.double_clicked() || r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::F2)) {
                    (self.paint, self.mat_naming) = (Some(id.clone()), Some((id, label)));
                } else if r.clicked() {
                    self.paint = if picked { None } else { Some(id) };
                }
                if picked && self.mat_reveal {
                    r.scroll_to_me(Some(Align::Center));
                    self.mat_reveal = false;
                }
            }
        });
    }

    /// Where a name is typed, in place of the material's.
    fn mat_name_box(&mut self, ui: &mut egui::Ui) {
        let Some((_, name)) = &mut self.mat_naming else { return };
        let id = egui::Id::unique("a material's name");
        let first = ui.ctx().memory(|m| !m.has_focus(id)) && !ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        let out = line_edit(name).id(id).char_limit(60).show(ui);
        ui.ctx().accesskit_node_builder(id, |n| n.set_label("A name for this material"));
        style::focus(ui, &out.response.response);
        if first {
            out.response.response.request_focus();
            let mut state = out.state;
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
            state.store(ui.ctx(), id);
            ui.ctx().data_mut(|d| d.insert_temp(id, true));
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.mat_naming = None;
        } else if out.response.response.lost_focus() {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.mat_rename();
        }
    }

    /// Gives a material the name that was typed; nothing typed gives it its own back.
    fn mat_rename(&mut self) {
        let Some((id, name)) = self.mat_naming.take() else { return };
        let name = name.trim().to_string();
        self.change_coat(&id, |c| c.name = (!name.is_empty()).then(|| name.clone()));
    }

    /// Reads the coat on a material, changes it, and keeps it — or forgets it if it now says nothing.
    fn change_coat(&mut self, id: &str, how: impl FnOnce(&mut Coat)) {
        let mut coat = self.coats.set.get(id).cloned().unwrap_or_default();
        how(&mut coat);
        if coat.bare() {
            self.coats.set.remove(id);
        } else {
            self.coats.set.insert(id.to_string(), coat);
        }
        self.touch(false);
    }

    /// How the material that's picked is changed: matte to glossy, metal, glass, a colour, a glow.
    fn coat_settings(&mut self, ui: &mut egui::Ui) {
        let Some((id, label, base)) = self.paint.clone().and_then(|id| Some((id.clone(), self.paint_label(&id)?, self.base_mat(&id)?))) else {
            self.paint = None;
            return;
        };
        ui.add(egui::Label::new(RichText::new(&label).font(strong(15.0))).truncate());
        self.ready_shelf(ui, &id);
        let coat = self.coats.set.get(&id).cloned().unwrap_or_default();
        let glass = coat.glass.unwrap_or(base.kind == Kind::Glass);
        let glow = coat.glow.unwrap_or(if base.kind == Kind::Light { base.glow } else { 0.0 });

        // matte to glossy (people needn't know the word roughness)
        let mut gloss = 1.0 - coat.rough.unwrap_or(base.rough);
        if slider(ui, "Finish", &mut gloss, 0.0..=1.0, 0.01, |v| if v > 0.66 { "Glossy".into() } else if v > 0.33 { "Satin".into() } else { "Matte".into() }) {
            self.change_coat(&id, |c| c.rough = Some(1.0 - gloss));
        }
        let mut metal = coat.metal.unwrap_or(base.metal);
        if slider(ui, "Metal", &mut metal, 0.0..=1.0, 0.01, |v| format!("{:.0}%", v * 100.0)) {
            self.change_coat(&id, |c| c.metal = Some(metal));
        }
        ui.add_space(6.0);

        // a colour of one's own
        let rgba = chip(swatch(&base, self.coats.get(&id))).to_srgba_unmultiplied();
        let mut srgb = [rgba[0], rgba[1], rgba[2]];
        labelled(ui, "Color", |ui| {
            ui.color_edit_button_srgb(&mut srgb);
            if self.coats.get(&id).is_some_and(|c| c.color.is_some()) && button(ui, None, "Model's", false, None).clicked() {
                self.change_coat(&id, |c| c.color = None);
            }
        });
        if [rgba[0], rgba[1], rgba[2]] != srgb {
            let c = linear(srgb);
            self.change_coat(&id, |co| co.color = Some(c));
        }

        ui.add_space(2.0);
        // water takes over see-through, so only one of the two shows at a time
        let is_water = coat.ripple.is_some();
        let mut water = is_water;
        if labelled(ui, "Water", |ui| style::says(style::switch(ui, &mut water, "Water"), "Makes it water — see-through, reflective and gently moving. The color tints its depth.")).changed() {
            self.change_coat(&id, |c| c.ripple = water.then_some(0.35));
        }
        if is_water {
            let mut choppy = coat.ripple.unwrap_or(0.35);
            if slider(ui, "Ripples", &mut choppy, 0.0..=1.0, 0.01, |v| if v < 0.02 { "Still".into() } else if v < 0.4 { "Calm".into() } else if v < 0.75 { "Lapping".into() } else { "Choppy".into() }) {
                self.change_coat(&id, |c| c.ripple = Some(choppy));
            }
            let mut gathers = coat.caustics.unwrap_or(1.0);
            let r = ui.scope(|ui| slider(ui, "Caustics", &mut gathers, 0.0..=2.0, 0.05, |v| if v < 0.02 { "Off".into() } else { format!("{:.0}%", v * 100.0) }));
            style::says(r.response, "The net of bright lines that ripples throw on what's under the water, as they bend the sun and the lamps. 100% is as real water does it.");
            if r.inner {
                self.change_coat(&id, |c| c.caustics = ((gathers - 1.0).abs() > 0.01).then_some(gathers));
            }
        } else {
            let mut see_through = glass;
            if labelled(ui, "See-through", |ui| style::says(style::switch(ui, &mut see_through, "See-through"), "Glass, like a window. The color tints it — white is clearest.")).changed() {
                let base_glass = base.kind == Kind::Glass;
                self.change_coat(&id, |c| c.glass = (see_through != base_glass).then_some(see_through));
            }
            if see_through {
                let shape = self.seen().is_some_and(|s| s.paint.iter().zip(&s.mats).any(|(p, m)| p.as_deref() == Some(&*id) && m.solid));
                let mut solid = coat.solid.unwrap_or(shape);
                if labelled(ui, "Solid glass", |ui| style::says(style::switch(ui, &mut solid, "Solid glass"), "Light bends in it, and the color deepens with how thick it is: a vase, a bottle. Off is a thin pane, like a window.")).changed() {
                    self.change_coat(&id, |c| c.solid = (solid != shape).then_some(solid));
                }
            }
        }
        ui.add_space(2.0);
        let mut shine = glow;
        if slider(ui, "Glow", &mut shine, 0.0..=MOST_GLOW, 0.1, |v| if v < 0.05 { "Off".into() } else { format!("{v:.0}") }) {
            self.change_coat(&id, |c| c.glow = (shine > 0.05).then_some(shine));
        }

        ui.add_space(6.0);
        if self.coats.get(&id).is_some() && button(ui, None, "Use the model's own", false, Some(WIDE)).clicked() {
            self.coats.set.remove(&id);
            self.touch(false);
        }
        ui.add_space(12.0);
    }

    /// A shelf of ready-made materials, by kind: a click puts one on the picked material, and the sliders below tweak it.
    fn ready_shelf(&mut self, ui: &mut egui::Ui, id: &str) {
        let mut chosen = None;
        egui::CollapsingHeader::new(RichText::new("Ready-made").font(strong(13.0))).id_salt("ready-made").show_unindented(ui, |ui| {
            for group in Group::ALL {
                ui.label(RichText::new(group.name()).font(strong(12.0)));
                ui.horizontal_wrapped(|ui| {
                    for r in READY.iter().filter(|r| r.group == group) {
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), r.name));
                        let [red, green, blue] = r.chip();
                        ui.painter().rect(rect, 4.0, Color32::from_rgb(red, green, blue), egui::Stroke::new(if resp.hovered() || resp.has_focus() { 2.0 } else { 1.0 }, style::NIGHT), egui::StrokeKind::Inside);
                        style::focus(ui, &resp);
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(r.name).clicked() {
                            chosen = Some(r);
                        }
                    }
                });
            }
        });
        if let Some(r) = chosen {
            self.put_ready(id, r);
        }
        ui.add_space(4.0);
    }

    /// Puts a ready-made material on one of the model's. It keeps a name of their own; everything else is the ready-made one's.
    fn put_ready(&mut self, id: &str, r: &Ready) {
        let name = self.coats.set.get(id).and_then(|c| c.name.clone());
        self.change_coat(id, |c| *c = Coat { name, ..r.coat() });
    }

    /// The name shown for a material, if it's one there is.
    fn paint_label(&self, id: &str) -> Option<String> {
        self.all_paints().into_iter().find(|(i, ..)| i == id).map(|(_, label, ..)| label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::Plain;
    use std::path::Path;

    /// In the list: a click picks a material, its settings appear, a double-click and typing renames it, and it can be put back.
    #[test]
    fn a_material_is_picked_renamed_and_put_back() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, glam::DVec3::ZERO))));
        let frame = |app: &mut App, events: Vec<egui::Event>, words: &str| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 900.0))), events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.materials_page(ui));
            let found = out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(egui::pos2(t.pos.x + 40.0, t.pos.y + t.galley.size().y * 0.5)),
                _ => None,
            });
            // the colour button makes textures nobody here applies; let them go so dropping the context doesn't complain
            out.textures_delta.clear();
            found
        };
        let click_on = |app: &mut App, p: egui::Pos2| {
            for pressed in [true, false] {
                frame(app, vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], "");
            }
            frame(app, vec![], "");
        };
        frame(&mut app, vec![], "");
        // the window glass is in the list; click it
        let row = frame(&mut app, vec![], "glass").expect("the glass row");
        click_on(&mut app, row);
        assert_eq!(app.paint.as_deref(), Some("glass"));
        // its settings show
        assert!(frame(&mut app, vec![], "Finish").is_some(), "the finish slider");
        // make it see-through and check a coat is kept
        app.change_coat("glass", |c| c.glass = Some(true));
        assert_eq!(app.coats.get("glass").and_then(|c| c.glass), Some(true));
        // twice on the name, type a new one, and press Enter
        let twice = |app: &mut App| {
            for _ in 0..60 {
                frame(app, vec![], "");
            }
            let row = frame(app, vec![], &app.paint_label("glass").unwrap()).unwrap();
            click_on(app, row);
            click_on(app, row);
            assert!(app.mat_naming.is_some());
            frame(app, vec![], "");
        };
        twice(&mut app);
        frame(&mut app, vec![egui::Event::Text("Picture window".into())], "");
        frame(&mut app, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], "");
        frame(&mut app, vec![], "");
        assert!(app.mat_naming.is_none());
        assert_eq!(app.coats.get("glass").and_then(|c| c.name.clone()).as_deref(), Some("Picture window"));
        assert_eq!(app.paint_label("glass").as_deref(), Some("Picture window"));
        // a ready-made material goes on whole, keeps the name, and comes off again
        app.change_coat("glass", |c| *c = Coat { name: Some("Picture window".into()), ..crate::trace::READY[0].coat() });
        let c = app.coats.get("glass").unwrap();
        assert!(c.name.as_deref() == Some("Picture window") && c.glass == Some(false) && c.color.is_some());
        // put it all back
        app.coats.set.remove("glass");
        assert!(app.coats.get("glass").is_none() && app.paint_label("glass").as_deref() == Some("glass"));
    }
}

/// A fixed-width name, then whatever is put beside it: like `slider`'s layout, for a colour button or a switch.
fn labelled<R>(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 26.0), egui::Layout::left_to_right(Align::Center), |ui| {
        ui.allocate_ui_with_layout(egui::vec2(78.0, 20.0), egui::Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(78.0);
            ui.label(name);
        });
        add(ui)
    })
    .inner
}
