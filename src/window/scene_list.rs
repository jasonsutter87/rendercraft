//! What has been put in the scene (#89): a list of all of it, on the Props page. Look for one by name, pick it, hide it, make
//! another of it, or say exactly where it is.

use crate::land::{Land, HEIGHTS, MOST_LANDS, WIDTHS};
use crate::props::{Prop, MOST_LAWNS, MOST_PROPS, SIZES};
use crate::rows::MOST_ROWS;
use crate::style::{self, button, hint, strong, WIDE};
use crate::trace::{Own, MOST_OWN};
use eframe::egui::{self, Align, Layout, RichText};
use glam::Vec3;
use super::lights::Pick;
use super::props::PropClick;
use super::widgets::line_edit;
use super::App;

/// One of the things that were put there, by its place in its own list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Held {
    Prop(usize),
    Row(usize),
    Cover(usize),
    Lawn(usize),
    Land(usize),
    Wood(usize),
    /// a light added by hand
    Lamp(usize),
}

/// A list of more than this gets a box to search it.
const MOST_UNSEARCHED: usize = 6;
/// How far from it another one is put (metres).
const BESIDE: f32 = 1.0;
/// As far off as something can be put by hand (metres).
const FARTHEST: f32 = 100_000.0;

impl App {
    /// All of it, each with a name; several of a kind are numbered.
    pub(super) fn all_held(&self) -> Vec<(Held, String)> {
        let p = &self.coats.props;
        let kind = App::kind_name;
        let mut all: Vec<(Held, String)> = p.set.iter().enumerate().map(|(i, p)| (Held::Prop(i), kind(&p.kind))).collect();
        all.extend(p.rows.iter().enumerate().map(|(i, r)| (Held::Row(i), match &r.kinds[..] {
            [] => "Row of nothing".into(),
            [one] => format!("Row: {}", kind(one)),
            [one, ..] => format!("Row: {} and others", kind(one)),
        })));
        all.extend(p.covers.iter().enumerate().map(|(i, c)| (Held::Cover(i), format!("Cover: {}", c.mix.name()))));
        all.extend(p.lawns.iter().enumerate().map(|(i, _)| (Held::Lawn(i), "Grass".into())));
        all.extend(p.lands.iter().enumerate().map(|(i, l)| (Held::Land(i), l.form.name())));
        all.extend(p.woods.iter().enumerate().map(|(i, w)| (Held::Wood(i), w.name())));
        let count = |n: &str| all.iter().filter(|a| a.1 == n).count();
        let mut names: Vec<String> = all.iter().enumerate().map(|(i, (_, n))| if count(n) > 1 { format!("{n} {}", all[..=i].iter().filter(|a| a.1 == *n).count()) } else { n.clone() }).collect();
        let mut out: Vec<(Held, String)> = all.iter().map(|a| a.0).zip(names.drain(..)).collect();
        // (lights have their own names, and numbers)
        out.extend((0..self.dials.own.len()).filter_map(|i| Some((Held::Lamp(i), self.about(Pick::Own(i))?.0))));
        out
    }

    /// Is it hidden? (A light: is it off.)
    fn hidden(&self, h: Held) -> bool {
        let p = &self.coats.props;
        match h {
            Held::Prop(i) => p.set.get(i).is_some_and(|x| x.hidden),
            Held::Row(i) => p.rows.get(i).is_some_and(|x| x.hidden),
            Held::Cover(i) => p.covers.get(i).is_some_and(|x| x.hidden),
            Held::Lawn(i) => p.lawns.get(i).is_some_and(|x| x.hidden),
            Held::Land(i) => p.lands.get(i).is_some_and(|x| x.hidden),
            Held::Wood(i) => p.woods.get(i).is_some_and(|x| x.hidden),
            Held::Lamp(i) => self.dials.own.get(i).is_some_and(|o| !o.dial.on),
        }
    }

    pub(super) fn hide(&mut self, h: Held, to: bool) {
        let was = self.coats.props.lands.clone();
        let p = &mut self.coats.props;
        let flag = match h {
            Held::Prop(i) => p.set.get_mut(i).map(|x| &mut x.hidden),
            Held::Row(i) => p.rows.get_mut(i).map(|x| &mut x.hidden),
            Held::Cover(i) => p.covers.get_mut(i).map(|x| &mut x.hidden),
            Held::Lawn(i) => p.lawns.get_mut(i).map(|x| &mut x.hidden),
            Held::Land(i) => p.lands.get_mut(i).map(|x| &mut x.hidden),
            Held::Wood(i) => p.woods.get_mut(i).map(|x| &mut x.hidden),
            Held::Lamp(i) => {
                if let Some(o) = self.dials.own.get_mut(i) {
                    o.dial.on = !to;
                }
                None
            }
        };
        if let Some(f) = flag {
            *f = to;
        }
        self.lands_changed(&was, false);
    }

    /// Another of the same, beside it, and that one is picked. (A surface is covered once.)
    pub(super) fn duplicate(&mut self, h: Held) {
        let was = self.coats.props.lands.clone();
        let p = &mut self.coats.props;
        let step = Vec3::X * BESIDE;
        self.prop = Some(match h {
            Held::Prop(i) if p.set.len() < MOST_PROPS => {
                let mut new = p.set[i].clone();
                new.at += step * new.scale.max(1.0);
                new.walk.iter_mut().for_each(|w| *w += step);
                p.set.push(new);
                Held::Prop(p.set.len() - 1)
            }
            Held::Row(i) if p.rows.len() < MOST_ROWS => {
                let mut new = p.rows[i].clone();
                new.path.iter_mut().for_each(|w| *w += step);
                p.rows.push(new);
                Held::Row(p.rows.len() - 1)
            }
            Held::Lawn(i) if p.lawns.len() < MOST_LAWNS => {
                let mut new = p.lawns[i].clone();
                let wide = Vec3::X * (new.to.x - new.from.x).abs();
                (new.from, new.to) = (new.from + wide, new.to + wide);
                p.lawns.push(new);
                Held::Lawn(p.lawns.len() - 1)
            }
            Held::Land(i) if p.lands.len() < MOST_LANDS => {
                let new = p.lands[i].clone();
                p.lands.push(Land { at: new.at + Vec3::X * new.wide * 0.5, ..new });
                Held::Land(p.lands.len() - 1)
            }
            Held::Lamp(i) if self.dials.own.len() < MOST_OWN => {
                // (in a film it's one of its own, and it's not inside of what the first one is in)
                let new = self.dials.own[i].clone();
                self.dials.own.push(Own { at: new.at + step * 0.5, id: 0, shade: None, ..new });
                Held::Lamp(self.dials.own.len() - 1)
            }
            other => other,
        });
        self.lands_changed(&was, false);
    }

    pub(super) fn remove_held(&mut self, h: Held) {
        let was = self.coats.props.lands.clone();
        let p = &mut self.coats.props;
        match h {
            Held::Prop(i) if i < p.set.len() => _ = p.set.remove(i),
            Held::Row(i) if i < p.rows.len() => _ = p.rows.remove(i),
            Held::Cover(i) if i < p.covers.len() => _ = p.covers.remove(i),
            Held::Lawn(i) if i < p.lawns.len() => _ = p.lawns.remove(i),
            Held::Land(i) if i < p.lands.len() => _ = p.lands.remove(i),
            Held::Wood(i) if i < p.woods.len() => _ = p.woods.remove(i),
            Held::Lamp(i) if i < self.dials.own.len() => self.remove_own(i),
            _ => {}
        }
        (self.prop, self.prop_click) = (None, PropClick::Pick);
        self.shown = None;
        self.lands_changed(&was, false);
    }

    /// How the one that's picked is set, and under it the list.
    pub(super) fn scene_list(&mut self, ui: &mut egui::Ui) {
        let all = self.all_held();
        if self.prop.is_some_and(|h| !all.iter().any(|a| a.0 == h)) {
            self.prop = None;
        }
        if all.is_empty() {
            return;
        }
        // (what's picked is what one wants to change: that comes first)
        if let Some((h, name)) = self.prop.and_then(|h| all.iter().find(|a| a.0 == h)) {
            self.held_settings(ui, *h, name);
        }
        ui.add_space(6.0);
        ui.label(RichText::new("In the scene").font(strong(15.0)));
        if all.len() > MOST_UNSEARCHED {
            let r = ui.add(line_edit(&mut self.scene_find).hint_text("Search the scene"));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Search the scene"));
            style::focus(ui, &r);
            ui.add_space(2.0);
        } else {
            self.scene_find.clear();
        }
        let find = self.scene_find.to_lowercase();
        let rows: Vec<&(Held, String)> = all.iter().filter(|(_, n)| find.split_whitespace().all(|w| n.to_lowercase().contains(w))).collect();
        if rows.is_empty() {
            hint(ui, "Nothing here is called that.");
        }
        let mut turn = None;
        egui::ScrollArea::vertical().id_salt("in the scene").max_height(210.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_max_width(WIDE);
            for (h, name) in rows {
                let hidden = self.hidden(*h);
                ui.allocate_ui_with_layout(egui::vec2(WIDE, 30.0), Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.add(egui::Button::new(RichText::new(if hidden { "Show" } else { "Hide" }).small()));
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("{} {name}", if hidden { "Show" } else { "Hide" })));
                    if r.clicked() {
                        turn = Some((*h, !hidden));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center).with_main_justify(true), |ui| {
                        let words = RichText::new(name);
                        let words = if hidden { words.color(style::colours(ui).muted).italics() } else { words };
                        let r = ui.add(egui::Button::selectable(self.prop == Some(*h), (words, egui::Atom::grow())).truncate());
                        if r.clicked() {
                            (self.prop, self.prop_click) = (if self.prop == Some(*h) { None } else { Some(*h) }, PropClick::Pick);
                        }
                    });
                });
            }
        });
        if let Some((h, to)) = turn {
            self.hide(h, to);
        }
    }

    fn held_settings(&mut self, ui: &mut egui::Ui, h: Held, name: &str) {
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(name).font(strong(15.0))).truncate());
        self.exactly(ui, h);
        match h {
            Held::Prop(i) => self.prop_settings(ui, i),
            Held::Row(i) => self.row_settings(ui, i),
            Held::Cover(i) => self.cover_settings(ui, i),
            Held::Lawn(i) => self.lawn_settings(ui, i),
            Held::Land(i) => self.land_settings(ui, i),
            Held::Wood(i) => self.wood_settings(ui, i),
            Held::Lamp(i) => {
                if button(ui, None, "How it shines…", false, Some(WIDE)).clicked() {
                    (self.pick, self.tab, self.reveal) = (Some(Pick::Own(i)), 1, true);
                }
            }
        }
        ui.horizontal(|ui| {
            // (a surface is only covered once, and a layer has one of each)
            if !matches!(h, Held::Cover(_) | Held::Wood(_)) && style::says(button(ui, None, "Duplicate", false, None), "Another of the same, beside it").clicked() {
                self.duplicate(h);
            }
            if style::says(button(ui, None, "Remove", false, None), "Or press Delete").clicked() {
                self.remove_held(h);
            }
        });
        ui.add_space(4.0);
        ui.separator();
    }

    /// Where it is, in numbers; and for one that has them, how it's turned and how big it is.
    fn exactly(&mut self, ui: &mut egui::Ui, h: Held) {
        let was = self.coats.props.lands.clone();
        let p = &mut self.coats.props;
        let first = match h {
            Held::Prop(i) => p.set.get(i).map(|x| x.at),
            Held::Row(i) => p.rows.get(i).and_then(|r| r.path.first().copied()),
            Held::Lawn(i) => p.lawns.get(i).map(|l| (l.from + l.to) * 0.5),
            Held::Land(i) => p.lands.get(i).map(|l| l.at),
            Held::Lamp(i) => self.dials.own.get(i).map(|o| o.at),
            // (it's where its surface is, or its layer)
            Held::Cover(_) | Held::Wood(_) => None,
        };
        let Some(first) = first else { return };
        let mut at = first;
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (v, name, says) in [(&mut at.x, "x", "East, in meters"), (&mut at.y, "y", "North, in meters"), (&mut at.z, "z", "Up, in meters")] {
                changed |= number(ui, v, name, says, 0.01, -FARTHEST..=FARTHEST, " m");
            }
        });
        if at != first && at.is_finite() {
            let by = at - first;
            match h {
                Held::Prop(i) => {
                    let x: &mut Prop = &mut p.set[i];
                    x.at += by;
                    x.walk.iter_mut().for_each(|w| *w += by);
                }
                Held::Row(i) => p.rows[i].path.iter_mut().for_each(|w| *w += by),
                Held::Lawn(i) => (p.lawns[i].from, p.lawns[i].to) = (p.lawns[i].from + by, p.lawns[i].to + by),
                Held::Land(i) => p.lands[i].at += by,
                Held::Lamp(i) => self.dials.own[i].at += by,
                Held::Cover(_) | Held::Wood(_) => {}
            }
        }
        let p = &mut self.coats.props;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            match h {
                Held::Prop(i) => {
                    changed |= number(ui, &mut p.set[i].turn, "Turn", "Degrees, from above and to the left", 0.5, 0.0..=360.0, "°");
                    changed |= number(ui, &mut p.set[i].scale, "Size", "1 is life size", 0.01, SIZES, "×");
                }
                Held::Land(i) => {
                    changed |= number(ui, &mut p.lands[i].turn, "Turn", "Degrees, from above and to the left", 0.5, 0.0..=360.0, "°");
                    changed |= number(ui, &mut p.lands[i].wide, "Width", "Meters across", 1.0, WIDTHS, " m");
                    changed |= number(ui, &mut p.lands[i].tall, "Height", "Meters high", 0.2, HEIGHTS, " m");
                }
                _ => {}
            }
        });
        if changed {
            match h {
                // (one that's put at a height by hand stays there)
                Held::Land(_) => self.lands_changed(&was, true),
                _ => self.touch(true),
            }
        }
        ui.add_space(2.0);
    }
}

/// A number to drag or type.
fn number(ui: &mut egui::Ui, v: &mut f32, name: &str, says: &str, speed: f64, range: std::ops::RangeInclusive<f32>, unit: &str) -> bool {
    let shown = if name.len() == 1 { format!("{name} ") } else { String::new() };
    let r = ui.add(egui::DragValue::new(v).speed(speed).range(range).max_decimals(2).prefix(shown).suffix(unit));
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
    style::says(r, says).changed()
}

