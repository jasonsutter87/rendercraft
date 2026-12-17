//! Where the panels are, the bar along the top, and keeping the layout.

use eframe::egui;
use crate::style;
use crate::setup;
use crate::style::{button, colours, strong, WIDE};
use crate::setup::{usual, Sane};
use eframe::egui::{Align, Layout, RichText};
use serde::{Deserialize, Serialize};
use super::{App, EDGE, EXAMPLE_NAME, icon};

/// Where a panel is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(super) enum Place {
    /// on the left, or at the top
    First,
    /// on the right, or at the bottom
    Last,
    Window,
    Hidden,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(super) struct Panel {
    pub(super) place: Place,
    /// where its window is on the desk, and how big
    pub(super) at: Option<[f32; 4]>,
}

/// The controls, and the timeline.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub(super) struct Desk {
    pub(super) panels: [Panel; 2],
}

impl Sane for Desk {
    fn sane(&self) -> bool {
        self.panels.iter().all(|p| p.at.is_none_or(|a| a.into_iter().all(usual)))
    }
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { panels: [Panel { place: Place::Last, at: None }; 2] }
    }
}

pub(super) const CONTROLS: usize = 0;
pub(super) const TIMELINE: usize = 1;
/// What they're called, where they can be, and how big a window of their own is.
const PANELS: [(&str, [&str; 2], [f32; 2]); 2] = [("Controls", ["On the left", "On the right"], [WIDE + 2.0 * EDGE, 760.0]), ("Timeline", ["At the top", "At the bottom"], [1000.0, 160.0])];

impl App {
    /// Puts a panel somewhere else.
    fn put_panel(&mut self, which: usize, place: Place) {
        self.desk.panels[which].place = place;
        self.opened[which] = self.desk.panels[which].at;
    }

    pub(super) fn keep_desk(&mut self) {
        if self.desk == self.desk_kept {
            return;
        }
        if let Some(Err(e)) = setup::layout().map(|l| setup::write(&l, &self.desk)) {
            eprintln!("the layout couldn't be kept: {e}");
        }
        self.desk_kept = self.desk;
    }

    /// Where a panel can go, for a menu.
    fn places(&mut self, ui: &mut egui::Ui, which: usize) {
        let now = self.desk.panels[which].place;
        let [first, last] = PANELS[which].1;
        for (place, name) in [(Place::First, first), (Place::Last, last), (Place::Window, "In its own window"), (Place::Hidden, "Hidden")] {
            if ui.selectable_label(now == place, name).clicked() && now != place {
                self.put_panel(which, place);
            }
        }
    }

    /// The dots on a panel.
    pub(super) fn panel_menu(&mut self, ui: &mut egui::Ui, which: usize) {
        let dots = style::dots(ui, "Move or hide this panel");
        egui::Popup::menu(&dots).show(|ui| self.places(ui, which));
    }

    /// A panel, if it's in its place: at a side, or in a window. (The middle comes after, and fills what's left.)
    pub(super) fn panel(&mut self, ui: &mut egui::Ui, which: usize) {
        let Panel { place, .. } = self.desk.panels[which];
        let (name, _, size) = PANELS[which];
        let fill = egui::Frame::NONE.fill(colours(ui).panel);
        let inside = |app: &mut App, ui: &mut egui::Ui| match which {
            CONTROLS => app.side(ui),
            _ => _ = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| ui.add_enabled_ui(!app.saving(), |ui| app.timeline(ui))),
        };
        match place {
            Place::Hidden => {}
            Place::First | Place::Last => {
                let first = place == Place::First;
                let id = (name, first);
                let p = match (which, first) {
                    (CONTROLS, true) => egui::Panel::left(id),
                    (CONTROLS, false) => egui::Panel::right(id),
                    (_, true) => egui::Panel::top(id),
                    (_, false) => egui::Panel::bottom(id),
                };
                p.resizable(false).exact_size(size[usize::from(which != CONTROLS)]).frame(fill).show(ui, |ui| inside(self, ui));
            }
            Place::Window => {
                let mut w = egui::ViewportBuilder::default().with_title(format!("{name} · RenderCraft")).with_icon(icon()).with_min_inner_size(if which == CONTROLS { [size[0], 420.0] } else { [640.0, size[1]] }).with_inner_size(size);
                if let Some([x, y, wide, high]) = self.opened[which] {
                    w = w.with_position([x, y]).with_inner_size([wide, high]);
                }
                let ctx = ui.ctx().clone();
                ctx.show_viewport_immediate(egui::ViewportId::from_hash_of(name), w, |ui, _| {
                    let (closed, outer, inner) = ui.input(|i| (i.viewport().close_requested(), i.viewport().outer_rect, i.viewport().inner_rect));
                    if let (Some(o), Some(i)) = (outer, inner) {
                        self.desk.panels[which].at = Some([o.left(), o.top(), i.width(), i.height()]);
                    }
                    if closed {
                        self.put_panel(which, Place::Last);
                    }
                    egui::CentralPanel::default().frame(fill).show(ui, |ui| inside(self, ui));
                });
            }
        }
    }

    pub(super) fn top(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.add(egui::Image::new((self.art.logo.id(), egui::Vec2::splat(30.0))));
            ui.label(RichText::new(self.name.as_deref().unwrap_or("RenderCraft")).font(strong(if self.name.is_some() { 15.0 } else { 18.0 })));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.name.is_some() && ui.add_enabled_ui(!self.saving(), |ui| button(ui, Some(&self.art.open), "Open a model", false, None)).inner.clicked() {
                    self.pick();
                }
                if self.name.as_deref().is_some_and(|n| n != EXAMPLE_NAME) && ui.add_enabled_ui(!self.saving(), |ui| button(ui, None, "Example room", false, None)).inner.clicked() {
                    self.example();
                }
                if self.name.is_some() {
                    let all = button(ui, None, "Panels", false, None);
                    egui::Popup::menu(&all).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                        for (which, p) in PANELS.iter().enumerate() {
                            if which == TIMELINE && !self.reel.on {
                                continue;
                            }
                            ui.label(RichText::new(p.0).font(strong(14.0)));
                            self.places(ui, which);
                            ui.separator();
                        }
                        if ui.button("Put them all back").clicked() {
                            (self.desk, self.opened) = (Desk::default(), [None; 2]);
                            ui.close();
                        }
                    });
                }
                self.newer(ui);
            });
        });
    }
}
