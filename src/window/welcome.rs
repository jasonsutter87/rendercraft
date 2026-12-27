//! What is shown before there is a model.

use crate::style::{self, button, colours, hint, strong};
use eframe::egui::{self, Color32, RichText, Stroke};
use super::{App, Note};
use super::widgets::trouble;

/// Beside the main one.
fn tall_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let font = strong(15.0);
    let r = ui.add(egui::Button::new(RichText::new(text).font(font)).min_size(egui::vec2(0.0, 44.0)));
    style::focus(ui, &r);
    r
}

impl App {
    /// Before there's a model.
    pub(super) fn welcome(&mut self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let space = ui.available_rect_before_wrap();
        let dropping = ui.input(|i| !i.raw.hovered_files.is_empty());
        if dropping {
            ui.painter().rect_stroke(space.shrink(16.0), 8.0, Stroke::new(3.0, c.brand), egui::StrokeKind::Inside);
        }
        // he stands on the bottom edge
        let tall = (space.height() * 0.52).min(380.0);
        if space.width() > 700.0 {
            let him = egui::Rect::from_min_size(egui::pos2(space.right() - tall - space.width() * 0.06, space.bottom() - tall), egui::Vec2::splat(tall));
            // in a beam of light, slanting as it does in the logo
            let (from, wide, down) = (him.center().x - space.height() * 0.62, tall * 1.15, space.height());
            let beam = [[from - wide * 0.5, 0.0], [from + wide * 0.5, 0.0], [from + wide * 0.5 + down, down], [from - wide * 0.5 + down, down]].map(|[x, y]| egui::pos2(x, space.top() + y));
            ui.painter().with_clip_rect(space).add(egui::Shape::convex_polygon(beam.to_vec(), if ui.visuals().dark_mode { Color32::from_rgb(33, 62, 116) } else { c.surface }, Stroke::NONE));
            ui.painter().image(self.art.raccoon.id(), him, style::WHOLE, Color32::WHITE);
        }
        let left = space.left() + (space.width() * 0.08).clamp(24.0, 110.0);
        let body = egui::Rect::from_min_max(egui::pos2(left, space.top() + (space.height() * 0.5 - 190.0).max(24.0)), egui::pos2((left + 560.0).min(space.right() - 24.0), space.bottom()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            let title = if self.opening { "Opening your model…" } else if dropping { "Drop it here." } else { "Your model,\nin good light." };
            let r = ui.label(RichText::new(title).font(strong(60.0)).color(c.text).line_height(Some(60.0)).extra_letter_spacing(-2.4));
            style::aloud(ui, &r);
            ui.add_space(12.0);
            if self.opening {
                ui.label(RichText::new("A big one can take a minute.").size(18.0).color(c.muted));
                return;
            }
            ui.label(RichText::new("Open a model from SketchCraft or SketchUp, and see it the way it would really look.").size(18.0).color(c.muted));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if button(ui, Some(&self.art.open), "Open a model", true, None).clicked() {
                    self.pick();
                }
                ui.add_space(4.0);
                for (name, which) in [("Example house", super::HOUSE), ("Example room", super::ROOM)] {
                    if ui.scope_builder(egui::UiBuilder::new(), |ui| tall_button(ui, name)).inner.clicked() {
                        self.example(which);
                    }
                }
            });
            ui.add_space(8.0);
            hint(ui, "Or drop a file here: .sketchcraft, .skp, .fbx, .obj, .glb, .dxf or .rendercraft");
            if let Some(Note::Trouble(what)) = &self.note {
                ui.add_space(10.0);
                trouble(ui, &self.art, what);
            }
        });
    }
}
