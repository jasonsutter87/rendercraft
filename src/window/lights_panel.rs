//! The page of lights: the list, renaming, and how the one that's picked is set.

use crate::style::{self, button, hint, strong, WIDE};
use crate::trace::{Dial, LightGroup, Profile, MOST_OWN};
use eframe::egui::{self, Align, RichText};
use glam::Vec3;
use super::App;
use super::lights::{gel, is_flame, linear, Click, Pick, KINDS};
use super::stage::stage_id;
use super::widgets::{line_edit, signed, slider};

/// As many groups as there's room for in the list.
const MOST_GROUPS: usize = 8;

/// A list of more lights than this gets a box to search it.
const MOST_UNSEARCHED: usize = 8;
/// How tall the list is when the settings of the light that's picked are under it.
const LIST_WITH_SETTINGS: f32 = 172.0;

impl App {
    /// Every light there is: those of the model, then those added.
    pub(super) fn all_lights(&self) -> Vec<Pick> {
        let found = self.seen().into_iter().flat_map(|s| &s.fixtures).map(|f| Pick::Found(f.key));
        found.chain((0..self.dials.own.len()).map(Pick::Own)).collect()
    }

    /// The list of lights, and under it how the one that's picked is set.
    pub(super) fn lights_page(&mut self, ui: &mut egui::Ui) {
        ui.set_width(WIDE);
        ui.add_space(6.0);
        let all = self.all_lights();
        if style::row(ui, &self.art.lamp, "All lights", |ui| style::switch(ui, &mut self.lamps, "All lights")).changed() {
            self.touch(false);
        }
        if self.baked_mode {
            ui.horizontal(|ui| {
                ui.label("Lightmap:");
                let hi = self.baked_size >= 2048;
                if ui.selectable_label(!hi, "1024").clicked() {
                    self.baked_size = 1024;
                    self.baked_for = None;
                }
                if ui.selectable_label(hi, "2048").clicked() {
                    self.baked_size = 2048;
                    self.baked_for = None;
                }
                if button(ui, None, "Re-bake", false, None).clicked() {
                    self.baked_for = None;
                }
            });
            slider(ui, "Sun LightMix", &mut self.sun_mix, 0.0..=2.0, 0.05, |v| format!("{v:.2}x"));
        }
        self.add_menu(ui);
        if all.len() > MOST_UNSEARCHED {
            let r = ui.add(line_edit(&mut self.find).hint_text("Search lights"));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Search lights"));
            style::focus(ui, &r);
        } else {
            self.find.clear();
        }
        ui.add_space(2.0);
        let find = self.find.to_lowercase();
        let rows: Vec<(Pick, String)> = all.iter().filter_map(|p| Some((*p, self.about(*p)?.0))).filter(|(_, n)| n.to_lowercase().contains(&find)).collect();
        if rows.is_empty() {
            hint(ui, if all.is_empty() { "There are no lamps in this model. Add a light to start." } else { "No light is called that." });
        }
        self.pointed = None;
        let before = self.pick;
        // (with one picked, room is left for its settings)
        let most = if self.pick.is_some() { LIST_WITH_SETTINGS } else { f32::INFINITY };
        self.light_rows(ui, rows, &all, most);
        if self.pick.is_none() && !all.is_empty() {
            ui.add_space(6.0);
            hint(ui, "Click a light to set it. Double-click, or press F2, to rename it.");
            self.group_mix(ui);
            if !self.reel.on && self.setup() != self.came && style::says(button(ui, None, "Put everything back", false, Some(WIDE)), "The lights, the time of day and the haze, as they were when you first opened this model").clicked() {
                self.put(self.came.clone());
                self.touch(false);
            }
        }
        if before.is_some() && self.pick.is_some() {
            ui.add_space(6.0);
            ui.separator();
            self.settings(ui);
        }
    }

    /// The button that puts a kind of light in the picture, from a list.
    fn add_menu(&mut self, ui: &mut egui::Ui) {
        let add = ui.add_enabled_ui(self.dials.own.len() < MOST_OWN, |ui| button(ui, None, "Add a light", false, Some(WIDE))).inner;
        egui::Popup::menu(&add).width(WIDE).show(|ui| {
            for (name, what, click) in KINDS {
                let r = style::choice(ui, name, what);
                if r.clicked() {
                    // (chosen with the keyboard: on to where it goes)
                    if r.has_focus() {
                        ui.memory_mut(|m| m.request_focus(stage_id()));
                    }
                    (self.click, self.pick, self.lamps) = (click, None, true);
                    ui.close();
                }
            }
        });
    }

    /// A row for each light that's shown: a click picks it, a double click renames it, and its switch turns it on or off.
    fn light_rows(&mut self, ui: &mut egui::Ui, rows: Vec<(Pick, String)>, all: &[Pick], most: f32) {
        egui::ScrollArea::vertical().id_salt("lights").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (p, name) in rows {
                if self.naming.as_ref().is_some_and(|n| n.0 == p) {
                    self.name_box(ui);
                    continue;
                }
                let Some(mut d) = self.dial(p) else { continue };
                let shines = self.lamps && d.on;
                let mut on = shines;
                let (r, turned) = style::light(ui, &name, gel(&d), &mut on, self.pick == Some(p), self.under == Some(p));
                if r.hovered() {
                    self.pointed = Some(p);
                }
                if turned {
                    if !self.lamps {
                        // only this one, out of the dark
                        for other in all {
                            if let Some(o) = self.dial(*other).filter(|_| *other != p) {
                                self.set_dial(*other, Dial { on: false, ..o });
                            }
                        }
                        self.lamps = true;
                    }
                    d.on = on;
                    self.set_dial(p, d);
                    self.touch(false);
                } else if r.double_clicked() || r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::F2)) {
                    (self.pick, self.naming) = (Some(p), Some((p, name)));
                } else if r.clicked() {
                    self.pick = if self.pick == Some(p) { None } else { Some(p) };
                    self.click = Click::Look;
                }
                // (picked in the picture: show where it is in the list)
                if self.pick == Some(p) && self.reveal {
                    r.scroll_to_me(Some(Align::Center));
                    self.reveal = false;
                }
            }
        });
    }

    /// Gives a light the name that was typed; nothing typed gives it its own back.
    fn rename(&mut self) {
        let Some((p, name)) = self.naming.take() else { return };
        let name = name.trim().to_string();
        match p {
            Pick::Own(i) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    o.name = name.clone();
                    let id = o.id;
                    let others = self.reel.film.light.iter_mut().map(|l| &mut l.1).chain(self.reel.still.as_mut().map(|s| &mut s.1));
                    others.flat_map(|s| &mut s.dials.own).filter(|o| id != 0 && o.id == id).for_each(|o| o.name = name.clone());
                }
            }
            Pick::Found(key) => {
                let same = self.seen().is_some_and(|s| s.fixtures.iter().any(|f| f.key == key && f.name == name));
                if name.is_empty() || same {
                    self.names.remove(&key);
                } else {
                    self.names.insert(key, name);
                }
            }
        }
        self.keep_setup();
    }

    /// Where a name is typed, in place of the name.
    fn name_box(&mut self, ui: &mut egui::Ui) {
        let Some((_, name)) = &mut self.naming else { return };
        let id = egui::Id::unique("a light's name");
        let first = ui.ctx().memory(|m| !m.has_focus(id)) && !ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        let out = line_edit(name).id(id).char_limit(60).show(ui);
        ui.ctx().accesskit_node_builder(id, |n| n.set_label("A name for this light"));
        style::focus(ui, &out.response.response);
        if first {
            // all of it, to type over
            out.response.response.request_focus();
            let mut state = out.state;
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(name.chars().count()))));
            state.store(ui.ctx(), id);
            ui.ctx().data_mut(|d| d.insert_temp(id, true));
        } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.naming = None;
        } else if out.response.response.lost_focus() {
            ui.ctx().data_mut(|d| d.remove::<bool>(id));
            self.rename();
        }
    }

    /// How the light that's picked is set.
    fn settings(&mut self, ui: &mut egui::Ui) {
        let Some((pick, (name, _), mut d)) = self.pick.and_then(|p| Some((p, self.about(p)?, self.dial(p)?))) else {
            self.pick = None;
            return;
        };
        let was = d;
        let (mut moving, mut sized) = (false, false);
        ui.add(egui::Label::new(RichText::new(name).font(strong(15.0))).truncate());
        ui.add_enabled_ui(d.on && self.lamps, |ui| (moving, sized) = self.light_sliders(ui, pick, &mut d));
        if sized {
            self.touch(true);
        }
        if d != was {
            self.turn_dial(d);
            self.touch(moving);
        }
        if self.group_choice(ui, &mut d) {
            self.turn_dial(d);
            self.touch(false);
        }
        ui.add_space(2.0);
        self.light_buttons(ui, pick, d);
        ui.add_space(12.0);
    }

    /// Which group the picked light is in; or a new one, to start one.
    fn group_choice(&mut self, ui: &mut egui::Ui, d: &mut Dial) -> bool {
        let names: Vec<String> = self.dials.groups.iter().map(|g| g.name.clone()).collect();
        let shown = (d.group as usize).checked_sub(1).and_then(|i| names.get(i)).map_or("None", |n| n.as_str()).to_string();
        let mut changed = false;
        super::controls::plain_row(ui, "Group", |ui| {
            let r = egui::ComboBox::from_id_salt("light group").width(150.0).selected_text(shown).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut d.group, 0, "None").changed();
                for (i, n) in names.iter().enumerate() {
                    changed |= ui.selectable_value(&mut d.group, i as u8 + 1, n).changed();
                }
                if names.len() < MOST_GROUPS && ui.selectable_label(false, "New group").clicked() {
                    self.dials.groups.push(LightGroup { name: format!("Group {}", names.len() + 1), ..Default::default() });
                    (d.group, changed) = (self.dials.groups.len() as u8, true);
                }
            });
            style::says(r.response, "Lights in a group are turned up, down or to another colour together. The groups are set under the list of lights, with none picked.");
        });
        changed
    }

    /// Each group of lights, to turn up, down, off, or to another colour together: a light mix.
    fn group_mix(&mut self, ui: &mut egui::Ui) {
        if self.dials.groups.is_empty() {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Groups").font(strong(15.0)));
        let (mut changed, mut moving, mut gone) = (false, false, None);
        for (i, g) in self.dials.groups.iter_mut().enumerate() {
            ui.push_id(("group", i), |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    changed |= style::switch(ui, &mut g.on, &g.name.clone()).changed();
                    let r = ui.add(line_edit(&mut g.name).desired_width(WIDE - 90.0).char_limit(40));
                    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("The group's name"));
                    if r.lost_focus() {
                        changed = true;
                    }
                });
                ui.add_enabled_ui(g.on, |ui| {
                    moving |= slider(ui, "Brightness", &mut g.stops, -4.0..=4.0, 0.1, signed);
                    let mut warm = if g.kelvin == Dial::default().kelvin { 3000.0 } else { g.kelvin };
                    if slider(ui, "Warm, cool", &mut warm, 1800.0..=6500.0, 100.0, |v| format!("{v:.0} K")) {
                        (g.kelvin, g.colour, moving) = (warm, None, true);
                    }
                    let gel = g.colour.and_then(|c| style::GELS.iter().position(|x| super::lights::linear(x.1) == c)).unwrap_or(0);
                    if let Some(at) = style::gels(ui, gel) {
                        (g.colour, changed) = ((at > 0).then(|| super::lights::linear(style::GELS[at].1)), true);
                    }
                    if g.kelvin != Dial::default().kelvin || g.colour.is_some() {
                        if button(ui, None, "Each as it's set", false, Some(WIDE)).clicked() {
                            (g.kelvin, g.colour, changed) = (Dial::default().kelvin, None, true);
                        }
                    }
                });
                if button(ui, None, "Take the group away", false, Some(WIDE)).clicked() {
                    gone = Some(i);
                }
            });
        }
        if let Some(i) = gone {
            self.dials.ungroup(i);
            changed = true;
        }
        if changed || moving {
            self.touch(moving && !changed);
        }
    }

    /// Brightness, colour, size and beam of a light. Gives back whether one of them is being dragged, and whether the size changed.
    fn light_sliders(&mut self, ui: &mut egui::Ui, pick: Pick, d: &mut Dial) -> (bool, bool) {
        let (mut moving, mut sized) = (false, false);
        if slider(ui, "Brightness", &mut d.stops, -4.0..=4.0, 0.1, signed) {
            moving = true;
        }
        // (cooler to the right, as people say it)
        if slider(ui, "Warm, cool", &mut d.kelvin, 1800.0..=6500.0, 100.0, |v| format!("{v:.0} K")) {
            (moving, d.colour) = (true, None);
        }
        let gel = d.colour.and_then(|c| style::GELS.iter().position(|g| linear(g.1) == c)).unwrap_or(0);
        if let Some(i) = style::gels(ui, gel) {
            d.colour = (i > 0).then(|| linear(style::GELS[i].1));
        }
        if let Pick::Own(i) = pick {
            let o = &mut self.dials.own[i];
            if let Some([u, v]) = &mut o.panel {
                for (name, side) in [("Width", u), ("Height", v)] {
                    let mut long = side.length() * 2.0;
                    if slider(ui, name, &mut long, 0.1..=5.0, 0.05, |v| format!("{v:.2} m")) {
                        *side = side.normalize_or(Vec3::X) * long * 0.5;
                        sized = true;
                    }
                }
                // (a panel is lit all over: no beam)
                return (moving, sized);
            }
            if o.shade.is_none() {
                let mut wide = o.radius * 200.0;
                if slider(ui, "Size", &mut wide, 2.0..=100.0, 1.0, |v| format!("{v:.0} cm")) {
                    (o.radius, sized) = (wide / 200.0, true);
                }
            }
        }
        ui.add_space(4.0);
        let mut spot = if d.profile.is_some() { 2 } else { usize::from(d.beam.is_some()) };
        if style::choose(ui, &mut spot, &[if self.shaded(pick) { "Fill the shade" } else { "All round" }, "Spotlight", "Fitting"]) {
            d.beam = (spot == 1).then_some(40.0);
            d.profile = (spot == 2).then_some(Profile::Downlight);
        }
        if let Some(b) = &mut d.beam {
            if slider(ui, "Beam", b, 8.0..=120.0, 1.0, |v| format!("{v:.0}°")) {
                moving = true;
            }
        }
        if let Some(p) = &mut d.profile {
            self.profile_choice(ui, p);
        }
        if d.beam.is_some() || d.profile.is_some() {
            let aiming = self.click == Click::Aim;
            if button(ui, None, if aiming { "Now click what to light up" } else { "Aim it" }, false, Some(WIDE)).clicked() {
                self.click = if aiming { Click::Look } else { Click::Aim };
            }
        }
        (moving, sized)
    }

    /// A real fitting's shape of light: one of a few, or read from a maker's IES file.
    fn profile_choice(&mut self, ui: &mut egui::Ui, p: &mut Profile) {
        let mut file = false;
        let r = egui::ComboBox::from_id_salt("light profile").width(WIDE - 90.0).selected_text(p.name()).show_ui(ui, |ui| {
            for b in Profile::BUILT_IN {
                ui.selectable_value(p, b, b.name());
            }
            file = ui.selectable_label(matches!(p, Profile::Measured(_)), "From an IES file…").clicked();
        });
        style::says(r.response, "The shape of light a real fitting throws. Makers publish it as an IES file for each of their lights.");
        if file {
            if let Some(path) = rfd::FileDialog::new().add_filter("IES light profile", &["ies", "IES"]).pick_file() {
                match crate::safe::read_text(&path, 1 << 20).map_err(|e| e.to_string()).and_then(|t| crate::trace::read_ies(&t)) {
                    Ok(read) => *p = read,
                    Err(e) => self.note = Some(super::Note::Trouble(format!("{} couldn't be used: {e}", path.display()))),
                }
            }
        }
    }

    /// Under the settings: for one of the model's, to set all the others like it; for one added, to take it away.
    fn light_buttons(&mut self, ui: &mut egui::Ui, pick: Pick, d: Dial) {
        match pick {
            Pick::Found(_) if button(ui, None, "Set all lamps like this", false, Some(WIDE)).clicked() => {
                // (but each still points its own way)
                let keys: Vec<u64> = self.seen().map(|s| s.fixtures.iter().filter(|f| !is_flame(&f.name)).map(|f| f.key).collect()).unwrap_or_default();
                for p in keys.into_iter().map(Pick::Found).filter(|p| *p != pick) {
                    let aim = self.dial(p).and_then(|d| d.aim);
                    self.set_dial(p, Dial { aim, ..d });
                }
                self.touch(false);
            }
            Pick::Own(i) if button(ui, None, "Remove", false, Some(WIDE)).clicked() => {
                let gone = self.dials.own.remove(i).id;
                if gone != 0 {
                    self.reel.film.forget(gone);
                    if let Some((_, s)) = &mut self.reel.still {
                        s.dials.own.retain(|o| o.id != gone);
                    }
                }
                (self.pick, self.click) = (None, Click::Look);
                self.touch(false);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use crate::studio::Plain;
    use crate::trace::Dials;

    /// One button, and a list to choose a kind from.
    #[test]
    fn a_light_is_added_from_the_list() {
        for (i, (_, _, click)) in KINDS.iter().enumerate() {
            let ctx = egui::Context::default();
            style::dress(&ctx);
            let (ask, _asked) = std::sync::mpsc::channel();
            let (_tell, told) = std::sync::mpsc::channel();
            let mut app = App::new(&ctx, ask, told);
            app.lamps = false;
            let frame = |app: &mut App, events: Vec<egui::Event>| {
                let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 900.0))), events, ..Default::default() };
                let out = ctx.run_ui(input, |ui| app.lights_page(ui));
                // where some words are
                move |words: &str| out.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() * 0.5),
                    _ => None,
                })
            };
            let click_on = |app: &mut App, p: egui::Pos2| {
                for pressed in [true, false] {
                    let _ = frame(app, vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }]);
                }
                let _ = (frame(app, vec![]), frame(app, vec![]));
            };
            let _ = frame(&mut app, vec![]);
            let button = frame(&mut app, vec![])("Add a light").expect("the button");
            assert!(frame(&mut app, vec![])(KINDS[i].1).is_none());
            click_on(&mut app, button);
            let item = frame(&mut app, vec![])(KINDS[i].1).expect("the list");
            click_on(&mut app, item);
            assert!(app.click == *click && app.lamps);
            assert!(frame(&mut app, vec![])(KINDS[i].1).is_none(), "the list closes");
        }
    }

    /// In the list: a click picks, the switch at the end of the row turns off only that one.
    #[test]
    fn the_list_picks_and_switches() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, _asked) = std::sync::mpsc::channel();
        let (_tell, told) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, glam::DVec3::ZERO))));
        let frame = |app: &mut App, events: Vec<egui::Event>, words: &str| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 900.0))), events, ..Default::default() };
            let out = ctx.run_ui(input, |ui| app.lights_page(ui));
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(egui::pos2(t.pos.x + 5.0, t.pos.y + t.galley.size().y * 0.5)),
                _ => None,
            })
        };
        let click_on = |app: &mut App, p: egui::Pos2| {
            for pressed in [true, false] {
                frame(app, vec![egui::Event::PointerMoved(p), egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], "");
            }
            frame(app, vec![], "");
        };
        frame(&mut app, vec![], "");
        let row = frame(&mut app, vec![], "Table lamp").expect("the lamp's row");
        let key = app.seen().unwrap().fixtures.iter().find(|f| f.name == "Table lamp").unwrap().key;
        click_on(&mut app, row);
        assert!(app.pick == Some(Pick::Found(key)) && app.pointed == app.pick);
        assert!(frame(&mut app, vec![], "Fill the shade").is_some(), "its settings");
        click_on(&mut app, egui::pos2(WIDE - 22.0, row.y));
        assert!(app.pick == Some(Pick::Found(key)) && app.dials.set.len() == 1 && !app.dials.set[&key].on);
        click_on(&mut app, egui::pos2(WIDE - 22.0, row.y));
        assert!(app.dials == Dials::default());
        // twice on the name, and type
        app.pick = None;
        let twice = |app: &mut App| {
            for _ in 0..60 {
                frame(app, vec![], "");
            }
            let row = frame(app, vec![], &app.about(Pick::Found(key)).unwrap().0.clone()).unwrap();
            click_on(app, row);
            click_on(app, row);
            assert!(app.naming.is_some() && app.pick == Some(Pick::Found(key)));
            frame(app, vec![], "");
        };
        let enter = |app: &mut App| {
            frame(app, vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }], "");
            frame(app, vec![], "");
            frame(app, vec![], "");
        };
        twice(&mut app);
        frame(&mut app, vec![egui::Event::Text("Reading lamp".into())], "");
        enter(&mut app);
        assert!(app.naming.is_none());
        assert_eq!(app.about(Pick::Found(key)).unwrap().0, "Reading lamp");
        // and its own name back
        app.naming = Some((Pick::Found(key), "  ".into()));
        app.rename();
        assert_eq!(app.about(Pick::Found(key)).unwrap().0, "Table lamp");
    }
}
