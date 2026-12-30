//! Where the panels are, which float over the picture; the bar along the top; and keeping the layout.

use crate::setup::{self, usual, Sane};
use crate::style::{self, colours, strong, Sign, WIDE};
use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Sense, Stroke};
use serde::{Deserialize, Serialize};
use super::stage::VIEWS;
use super::{icon, App, EDGE};
use super::widgets::image_of;

/// Where a panel is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Place {
    /// on the left (or, before 0.3.4, at the top)
    First,
    /// on the right, or at the bottom
    Last,
    Window,
    /// (before 0.3.4: now `side` and `strip` say so)
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(super) struct Panel {
    place: Place,
    /// where its window is on the desk, and how big
    pub(super) at: Option<[f32; 4]>,
}

/// The controls, and the timeline.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub(super) struct Desk {
    pub(super) panels: [Panel; 2],
    /// how big everything in the window is (Ctrl or Cmd with + and -); 1 is as the computer has it
    #[serde(default = "as_it_is")]
    pub(super) zoom: f32,
    /// the picture on the screen stops getting better at this many samples, and after this many seconds (0: no limit)
    #[serde(default = "most_samples")]
    pub(super) live_samples: u32,
    #[serde(default)]
    pub(super) live_seconds: u32,
    /// a model that's open is taken in again whenever its file is saved
    #[serde(default = "yes")]
    pub(super) follow: bool,
    /// the graphics card to draw with, by name; none is the fastest. It's used from the next time RenderCraft opens.
    #[serde(default)]
    pub(super) gpu: Option<String>,
    /// the settings are shown, and the strip along the bottom
    #[serde(default = "yes")]
    pub(super) side: bool,
    #[serde(default = "yes")]
    pub(super) strip: bool,
    /// the parts of the settings that are folded, by name
    #[serde(default = "folded")]
    pub(super) folded: Vec<String>,
    /// lines over the picture at a third and two thirds of it, to compose by
    #[serde(default)]
    pub(super) thirds: bool,
}

/// To begin with: what's hardly ever changed.
fn folded() -> Vec<String> {
    vec!["Live picture".into()]
}

fn as_it_is() -> f32 {
    1.0
}

fn most_samples() -> u32 {
    super::stage::SAMPLES_AT_REST
}

fn yes() -> bool {
    true
}

/// The most samples, and the most seconds, that can be asked for.
pub(super) const MOST_SAMPLES: u32 = 4096;
pub(super) const MOST_SECONDS: u32 = 3600;

impl Sane for Desk {
    fn sane(&self) -> bool {
        self.panels.iter().all(|p| p.at.is_none_or(|a| a.into_iter().all(usual))) && (0.2..=5.0).contains(&self.zoom) && (1..=MOST_SAMPLES).contains(&self.live_samples) && self.live_seconds <= MOST_SECONDS && self.gpu.as_ref().is_none_or(|g| g.len() < 200) && self.folded.len() < 50 && self.folded.iter().all(|f| f.len() < 100)
    }
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { panels: [Panel { place: Place::Last, at: None }; 2], zoom: as_it_is(), live_samples: most_samples(), live_seconds: 0, follow: true, gpu: None, side: true, strip: true, folded: folded(), thirds: false }
    }
}

pub(super) const CONTROLS: usize = 0;
pub(super) const TIMELINE: usize = 1;
/// What they're called, where they can be, and how big a window of their own is.
const PANELS: [(&str, &[(Place, &str)], [f32; 2]); 2] = [
    ("Settings", &[(Place::First, "On the left"), (Place::Last, "On the right"), (Place::Window, "In its own window")], [WIDE + 2.0 * EDGE, 760.0]),
    ("Timeline", &[(Place::Last, "At the bottom"), (Place::Window, "In its own window")], [1000.0, 160.0]),
];

/// Between what floats over the picture, and round it.
const GAP: f32 = 12.0;
const TOP: f32 = 50.0;
const STRIP: f32 = 170.0;
/// How wide the settings are.
const SIDE: f32 = WIDE + 2.0 * EDGE;
/// With less height than this for the settings above the strip, they go down beside it.
const LEAST_SIDE: f32 = 330.0;
/// The button that brings the strip back, at the foot of the picture.
const BACK: f32 = 34.0;

/// Where everything is that floats over the picture, and what's left of the picture to see.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) struct Spots {
    pub(super) top: Rect,
    pub(super) side: Option<Rect>,
    pub(super) strip: Option<Rect>,
    pub(super) free: Rect,
}

/// `side`: the settings are there, and whether on the left. `strip`: so is the strip along the bottom.
pub(super) fn spots(all: Rect, side: Option<bool>, strip: bool) -> Spots {
    let all = all.shrink(GAP);
    let top = all.with_max_y(all.top() + TOP);
    let below = all.with_min_y(top.bottom() + GAP);
    let beside = |r: Rect, left: bool| if left { r.with_min_x(r.left() + SIDE + GAP) } else { r.with_max_x(r.right() - SIDE - GAP) };
    let tall = below.height() - STRIP - GAP < LEAST_SIDE;
    let mut low = below.with_min_y(below.bottom() - STRIP);
    if let Some(left) = side.filter(|_| tall) {
        low = beside(low, left);
    }
    let mut free = below.with_max_y(below.bottom() - if strip { STRIP + GAP } else { BACK + GAP });
    let at_side = side.map(|left| {
        let high = if strip && !tall { free } else { below };
        free = beside(free, left);
        if left { high.with_max_x(high.left() + SIDE) } else { high.with_min_x(high.right() - SIDE) }
    });
    Spots { top, side: at_side, strip: strip.then_some(low), free }
}

/// Something that floats over the picture, there. What's inside keeps `margin` from its edges.
pub(super) fn float<R>(ctx: &egui::Context, name: &str, at: Rect, fill: Color32, margin: egui::Vec2, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Area::new(egui::Id::unique(name)).order(egui::Order::Middle).fixed_pos(at.min).default_size(at.size()).constrain(false).fade_in(false).show(ctx, |ui| {
        let c = colours(ui);
        // (what's pressed between its buttons doesn't reach the picture)
        ui.allocate_rect(at, Sense::click_and_drag());
        ui.painter().rect(at, 10.0, fill, Stroke::new(1.0, c.border), egui::StrokeKind::Inside);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at.shrink2(margin)), |ui| {
            ui.shrink_clip_rect(at.shrink(1.0));
            add(ui)
        }).inner
    }).inner
}

impl Desk {
    /// One that was kept by an earlier version, in the places there are now.
    pub(super) fn renewed(mut self) -> Desk {
        if self.panels[CONTROLS].place == Place::Hidden {
            (self.panels[CONTROLS].place, self.side) = (Place::Last, false);
        }
        if matches!(self.panels[TIMELINE].place, Place::Hidden | Place::First) {
            self.panels[TIMELINE].place = Place::Last;
        }
        self
    }
}

impl App {
    /// Where things float in a window this big.
    pub(super) fn spots(&self, all: Rect) -> Spots {
        let place = self.desk.panels[CONTROLS].place;
        spots(all, (self.desk.side && place != Place::Window).then_some(place == Place::First), self.desk.strip)
    }

    /// Puts a panel somewhere else.
    fn put_panel(&mut self, which: usize, place: Place) {
        self.desk.panels[which].place = place;
        self.opened[which] = self.desk.panels[which].at;
    }

    /// Everything where it was to begin with.
    pub(super) fn panels_back(&mut self) {
        let new = Desk::default();
        (self.desk.panels, self.desk.side, self.desk.strip, self.opened) = (new.panels, true, true, [None; 2]);
    }

    pub(super) fn keep_desk(&mut self) {
        if self.desk == self.desk_kept {
            return;
        }
        if let Some(Err(e)) = setup::layout().map(|l| setup::write(&l, &self.desk)) {
            eprintln!("the layout couldn't be kept: {e}");
        }
        self.desk_kept = self.desk.clone();
    }

    /// The dots on a panel: where it can go.
    pub(super) fn panel_menu(&mut self, ui: &mut egui::Ui, which: usize) {
        let (name, places, _) = PANELS[which];
        let dots = style::dots(ui, &format!("Move or hide: {name}"));
        egui::Popup::menu(&dots).show(|ui| {
            let now = self.desk.panels[which].place;
            for (place, name) in places {
                let r = ui.selectable_label(now == *place, *name);
                style::focus(ui, &r);
                if r.clicked() && now != *place {
                    self.put_panel(which, *place);
                }
            }
            if ui.button("Hide").clicked() {
                if which == CONTROLS { self.desk.side = false } else { self.desk.strip = false }
                ui.close();
            }
        });
    }

    /// A panel that has a window of its own.
    fn own_viewport(&mut self, ctx: &egui::Context, which: usize) {
        let (name, _, size) = PANELS[which];
        let mut w = egui::ViewportBuilder::default().with_title(format!("{name} · RenderCraft")).with_icon(icon()).with_min_inner_size(if which == CONTROLS { [size[0], 420.0] } else { [640.0, size[1]] }).with_inner_size(size);
        if let Some([x, y, wide, high]) = self.opened[which] {
            w = w.with_position([x, y]).with_inner_size([wide, high]);
        }
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(name), w, |ui, _| {
            let (closed, outer, inner) = ui.input(|i| (i.viewport().close_requested(), i.viewport().outer_rect, i.viewport().inner_rect));
            if let (Some(o), Some(i)) = (outer, inner) {
                self.desk.panels[which].at = Some([o.left(), o.top(), i.width(), i.height()]);
            }
            if closed {
                self.put_panel(which, Place::Last);
            }
            let fill = egui::Frame::NONE.fill(colours(ui).panel);
            egui::CentralPanel::default().frame(fill).show(ui, |ui| match which {
                CONTROLS => self.side(ui),
                _ => _ = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| self.timeline(ui)),
            });
        });
    }

    fn away(&self, which: usize) -> bool {
        self.desk.panels[which].place == Place::Window
    }

    /// Is the strip the film's timeline now, and not the library?
    pub(super) fn strip_is_timeline(&self) -> bool {
        self.reel.on && !self.shelf.in_film && !self.away(TIMELINE)
    }

    /// Everything that floats over the picture.
    pub(super) fn floats(&mut self, ctx: &egui::Context, at: Spots) {
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        float(ctx, "top", at.top, c.surface, egui::vec2(12.0, 8.0), |ui| self.top(ui));
        if self.desk.side {
            match at.side {
                Some(r) => float(ctx, "settings", r, c.panel, egui::Vec2::ZERO, |ui| self.side(ui)),
                None => self.own_viewport(ctx, CONTROLS),
            }
        }
        if self.reel.on && self.away(TIMELINE) {
            self.own_viewport(ctx, TIMELINE);
        }
        self.shelf_keys(ctx);
        let timeline = self.strip_is_timeline();
        if self.reel.on && !self.away(TIMELINE) && at.strip.is_some() {
            let r = Rect::from_min_size(at.free.left_bottom() - egui::vec2(0.0, 34.0), egui::vec2(170.0, 34.0));
            float(ctx, "timeline or library", r, c.surface, egui::Vec2::ZERO, |ui| {
                let mut which = usize::from(self.shelf.in_film);
                if style::choose_in(ui, &mut which, &["Timeline", "Library"], 170.0) {
                    self.shelf.in_film = which == 1;
                }
            });
        }
        match at.strip {
            Some(r) if timeline => float(ctx, "strip", r, c.panel, egui::vec2(16.0, 10.0), |ui| self.timeline(ui)),
            Some(r) => float(ctx, "strip", r, c.panel, egui::Vec2::ZERO, |ui| self.library(ui)),
            None => {
                let name = if timeline { "Timeline" } else { "Library" };
                let wide = 118.0;
                let r = Rect::from_min_size(egui::pos2(at.free.center().x - wide * 0.5, at.free.bottom() + GAP), egui::vec2(wide, BACK));
                float(ctx, "strip back", r, c.panel, egui::Vec2::ZERO, |ui| {
                    if style::says(style::toggle(ui, Sign::Up, name, false, true), "Show it again (L)").clicked() {
                        self.desk.strip = true;
                    }
                });
            }
        }
        self.saving_card(ctx, at.free, c);
        self.signs(ctx, at.free);
    }

    /// Word of a new version, and that an assistant is at work: only while there is any.
    fn signs(&mut self, ctx: &egui::Context, free: Rect) {
        if !self.assistant.is_on() && matches!(self.update, super::Update::None) {
            return;
        }
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        egui::Area::new(egui::Id::unique("signs")).order(egui::Order::Middle).fixed_pos(free.min + egui::vec2(0.0, 34.0 + GAP)).fade_in(false).show(ctx, |ui| {
            egui::Frame::NONE.fill(c.surface).stroke(Stroke::new(1.0, c.border)).corner_radius(10.0).inner_margin(8.0).show(ui, |ui| ui.horizontal(|ui| {
                self.assistant_sign(ui);
                self.newer(ui);
            }));
        });
    }

    /// Keys for the panels and the view, when nothing is being typed: L, S, H and R, / to search the library, and Delete
    /// or Backspace to take away what's picked.
    pub(super) fn panel_keys(&mut self, ctx: &egui::Context) {
        if ctx.text_edit_focused() || ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) {
            return;
        }
        let pressed = |k: egui::Key| ctx.input(|i| i.modifiers.is_none() && i.key_pressed(k));
        if pressed(egui::Key::L) {
            self.desk.strip = !self.desk.strip;
        }
        if pressed(egui::Key::S) {
            self.desk.side = !self.desk.side;
        }
        if pressed(egui::Key::H) {
            let to = !(self.desk.strip || self.desk.side);
            (self.desk.strip, self.desk.side) = (to, to);
        }
        // (only on the page where one sees what's picked)
        if (pressed(egui::Key::Delete) || pressed(egui::Key::Backspace)) && self.tab == 3 && !self.saving() {
            if let Some(h) = self.prop {
                self.remove_held(h);
            }
        }
        if pressed(egui::Key::R) && !self.saving() {
            self.look_at((self.looks_at() + 1) % VIEWS.len());
        }
        if pressed(egui::Key::Slash) && !self.saving() {
            self.open_library();
        }
    }

    /// The bar while there's no model open yet.
    pub(super) fn plain_top(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add(image_of(&self.art.logo, 30.0, "RenderCraft"));
            ui.label(RichText::new("RenderCraft").font(strong(18.0)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.newer(ui);
                self.assistant_sign(ui);
            });
        });
    }

    /// The bar along the top: what's open, back and forth, a picture or a video, the panels, and saving.
    pub(super) fn top(&mut self, ui: &mut egui::Ui) {
        let all = ui.max_rect();
        // (in a narrow window the panels' buttons are only their signs)
        let roomy = all.width() > 940.0;
        let part = |r: Rect, l: Layout| egui::UiBuilder::new().max_rect(r).layout(l);
        let wide = 150.0;
        let middle = Rect::from_center_size(all.center(), egui::vec2(wide, 34.0));
        ui.scope_builder(part(all.with_max_x(middle.left() - 8.0), Layout::left_to_right(Align::Center)), |ui| {
            ui.add(image_of(&self.art.logo, 30.0, "RenderCraft"));
            let name = self.name.clone().unwrap_or_default();
            ui.scope(|ui| {
                ui.set_max_width((ui.available_width() - 88.0).max(20.0));
                ui.add(egui::Label::new(RichText::new(name).font(strong(15.0))).truncate());
            });
            for (forth, sign, word) in [(false, Sign::Undo, "Undo"), (true, Sign::Redo, "Redo")] {
                let step = if forth { self.redoes() } else { self.undoes() }.map(str::to_string);
                let says = step.as_ref().map_or_else(|| word.to_string(), |s| format!("{word} {s}"));
                if ui.add_enabled_ui(step.is_some() && !self.saving(), |ui| style::sign(ui, sign, &says)).inner.clicked() {
                    self.step_back(forth);
                }
            }
        });
        ui.scope_builder(part(middle, Layout::left_to_right(Align::Center)), |ui| {
            let mut film = usize::from(self.reel.on);
            if self.when_idle(ui, |ui| style::choose_in(ui, &mut film, &["Picture", "Video"], wide)).inner {
                // (its own settings are what one wants to see)
                (self.shelf.in_film, self.tab) = (false, 0);
                self.turn_film(film == 1);
            }
        });
        ui.scope_builder(part(all.with_min_x(middle.right() + 8.0), Layout::right_to_left(Align::Center)), |ui| {
            if ui.add_enabled_ui(!self.waiting, |ui| style::primary(ui, if self.reel.on { "Save video" } else { "Save picture" })).inner.clicked() {
                if self.reel.on { self.save_film() } else { self.save() }
            }
            if style::says(style::toggle(ui, Sign::Side, "Settings", self.desk.side, roomy), "Show or hide the settings (S)").clicked() {
                self.desk.side = !self.desk.side;
            }
            let strip = if self.strip_is_timeline() { "Timeline" } else { "Library" };
            if style::says(style::toggle(ui, Sign::Strip, strip, self.desk.strip, roomy), format!("Show or hide the {} (L)", strip.to_lowercase())).clicked() {
                self.desk.strip = !self.desk.strip;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_layout_file_is_read_with_the_live_picture_as_it_was() {
        let old = r#"{"panels":[{"place":"Last","at":null},{"place":"First","at":[1.0,2.0,800.0,200.0]}],"zoom":1.25}"#;
        let d: Desk = serde_json::from_str(old).unwrap();
        assert!(d.sane() && d.zoom == 1.25 && d.panels[1].place == Place::First);
        assert_eq!((d.live_samples, d.live_seconds, d.follow), (super::super::stage::SAMPLES_AT_REST, 0, true));
        assert_eq!(d, Desk { zoom: 1.25, panels: d.panels, ..Desk::default() });
        // (the timeline was at the top, and the settings hidden: they are where they can be now)
        let r = Desk { panels: [Panel { place: Place::Hidden, at: None }, d.panels[1]], ..d.clone() }.renewed();
        assert!(!r.side && r.strip && r.panels.iter().all(|p| p.place == Place::Last));
        // and a new one comes back as it was kept
        let mine = Desk { live_samples: 15, live_seconds: 8, follow: false, thirds: true, ..d };
        assert_eq!(serde_json::from_str::<Desk>(&serde_json::to_string(&mine).unwrap()).unwrap(), mine);
    }

    #[test]
    fn limits_nobody_could_mean_are_not_kept() {
        let ok = Desk::default();
        assert!(ok.sane());
        assert!(!Desk { live_samples: 0, ..ok.clone() }.sane() && !Desk { live_samples: MOST_SAMPLES + 1, ..ok.clone() }.sane() && !Desk { live_seconds: MOST_SECONDS + 1, ..ok.clone() }.sane());
    }

    #[test]
    fn nothing_floats_over_anything_else_and_some_of_the_picture_is_always_seen() {
        for size in [[760.0, 480.0], [760.0, 450.0], [900.0, 700.0], [1280.0, 840.0], [2560.0, 1400.0]] {
            for side in [None, Some(true), Some(false)] {
                for strip in [true, false] {
                    let all = Rect::from_min_size(egui::pos2(0.0, 30.0), size.into());
                    let s = spots(all, side, strip);
                    let parts: Vec<Rect> = [Some(s.top), s.side, s.strip, Some(s.free)].into_iter().flatten().collect();
                    for (i, a) in parts.iter().enumerate() {
                        assert!(all.contains_rect(*a) && a.is_positive(), "{size:?} {side:?} {strip}: {a:?}");
                        assert!(parts[i + 1..].iter().all(|b| !a.intersects(*b)), "{size:?} {side:?} {strip}: {s:?}");
                    }
                    assert!(s.free.width() >= 420.0 && s.free.height() >= 180.0, "{size:?}: {:?}", s.free);
                    assert!(s.side.is_none_or(|r| r.height() >= LEAST_SIDE));
                }
            }
        }
    }
}
