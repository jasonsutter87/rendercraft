//! Small pieces of window used in more than one place.

use crate::style::{aloud, colours, focus, hint, Art, WIDE};
use eframe::egui::{self, Align, Layout, RichText};
use super::App;

/// A margin of whole points, from sizes that are given as numbers.
pub(super) fn pad(x: f32, y: f32) -> egui::Margin {
    egui::Margin::symmetric(x as i8, y as i8)
}

/// A one-line box for text, as wide as the controls are.
pub(super) fn line_edit(text: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text).desired_width(WIDE - 12.0).margin(egui::Margin::symmetric(8, 7))
}

/// A little picture, `size` points square, and what it is for who can't see it.
pub(super) fn image_of<'a>(of: &egui::TextureHandle, size: f32, name: &str) -> egui::Image<'a> {
    egui::Image::new((of.id(), egui::Vec2::splat(size))).alt_text(name)
}

impl App {
    /// Whatever is added there, but out of use while a picture or a film is being saved.
    pub(super) fn when_idle<R>(&self, ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        ui.add_enabled_ui(!self.saving(), add)
    }
}

pub(super) fn pixels(p: &image::RgbImage) -> egui::ColorImage {
    egui::ColorImage::from_rgb([p.width() as usize, p.height() as usize], p.as_raw())
}

/// A name, a slider, and the number.
pub(super) fn slider(ui: &mut egui::Ui, name: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, step: f64, shown: impl Fn(f32) -> String) -> bool {
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 26.0), Layout::left_to_right(Align::Center), |ui| {
        ui.allocate_ui_with_layout(egui::vec2(78.0, 20.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(78.0);
            ui.label(name);
        });
        ui.spacing_mut().slider_width = WIDE - 78.0 - 48.0 - 16.0;
        ui.spacing_mut().interact_size.y = 20.0;
        let r = ui.add(egui::Slider::new(value, range).show_value(false).step_by(step));
        r.widget_info(|| egui::WidgetInfo::slider(ui.is_enabled(), f64::from(*value), name));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_value(shown(*value)));
        focus(ui, &r);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| hint(ui, &shown(*value)));
        r.changed()
    })
    .inner
}

pub(super) fn signed(v: f32) -> String {
    if v.abs() < 0.05 { "0".into() } else { format!("{v:+.1}") }
}

pub(super) fn trouble(ui: &mut egui::Ui, art: &Art, what: &str) {
    let c = colours(ui);
    ui.horizontal_top(|ui| {
        ui.add(image_of(&art.warning, 18.0, "Trouble").tint(c.bad));
        let r = ui.add(egui::Label::new(RichText::new(what).color(c.bad)).wrap());
        aloud(ui, &r);
    });
}
