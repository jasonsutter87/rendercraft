//! Where the panels are, the bar along the top, and keeping the layout.

use crate::setup::{self, usual, Sane};
use crate::style::{self, button, colours, strong, WIDE};
use eframe::egui::{self, Align, Layout, RichText};
use serde::{Deserialize, Serialize};
use super::{icon, App, EDGE, EXAMPLE_NAME};
use super::widgets::image_of;

/// Where a panel is.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
enum Place {
    /// on the left, or at the top
    First,
    /// on the right, or at the bottom
    Last,
    Window,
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
        self.panels.iter().all(|p| p.at.is_none_or(|a| a.into_iter().all(usual))) && (0.2..=5.0).contains(&self.zoom) && (1..=MOST_SAMPLES).contains(&self.live_samples) && self.live_seconds <= MOST_SECONDS && self.gpu.as_ref().is_none_or(|g| g.len() < 200)
    }
}

impl Default for Desk {
    fn default() -> Desk {
        Desk { panels: [Panel { place: Place::Last, at: None }; 2], zoom: as_it_is(), live_samples: most_samples(), live_seconds: 0, follow: true, gpu: None }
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
        self.desk_kept = self.desk.clone();
    }

    /// Where a panel can go, for a menu.
    fn places(&mut self, ui: &mut egui::Ui, which: usize) {
        let now = self.desk.panels[which].place;
        let [first, last] = PANELS[which].1;
        for (place, name) in [(Place::First, first), (Place::Last, last), (Place::Window, "In its own window"), (Place::Hidden, "Hidden")] {
            let r = ui.selectable_label(now == place, name);
            style::focus(ui, &r);
            if r.clicked() && now != place {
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
            _ => _ = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| app.timeline(ui)),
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
            ui.add(image_of(&self.art.logo, 30.0, "RenderCraft"));
            ui.label(RichText::new(self.name.as_deref().unwrap_or("RenderCraft")).font(strong(if self.name.is_some() { 15.0 } else { 18.0 })));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.name.is_some() && self.when_idle(ui, |ui| button(ui, Some(&self.art.open), "Open a model", false, None)).inner.clicked() {
                    self.pick();
                }
                if self.name.as_deref().is_some_and(|n| n != EXAMPLE_NAME) && self.when_idle(ui, |ui| button(ui, None, "Example room", false, None)).inner.clicked() {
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
                            (self.desk.panels, self.opened) = (Desk::default().panels, [None; 2]);
                            ui.close();
                        }
                    });
                }
                // (here, so that it's in the same place whichever page is open, and doesn't scroll away)
                if self.name.is_some() && self.when_idle(ui, |ui| style::says(button(ui, None, "Library", false, None), "Everything you can put in a scene, with a picture of each")).inner.clicked() {
                    self.open_library();
                }
                self.newer(ui);
                self.assistant_sign(ui);
            });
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
        // and a new one comes back as it was kept
        let mine = Desk { live_samples: 15, live_seconds: 8, follow: false, ..d };
        assert_eq!(serde_json::from_str::<Desk>(&serde_json::to_string(&mine).unwrap()).unwrap(), mine);
    }

    #[test]
    fn limits_nobody_could_mean_are_not_kept() {
        let ok = Desk::default();
        assert!(ok.sane());
        assert!(!Desk { live_samples: 0, ..ok.clone() }.sane() && !Desk { live_samples: MOST_SAMPLES + 1, ..ok.clone() }.sane() && !Desk { live_seconds: MOST_SECONDS + 1, ..ok.clone() }.sane());
    }
}
