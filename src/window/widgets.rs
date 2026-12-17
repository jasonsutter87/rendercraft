//! Small pieces of window used in more than one place.

use eframe::egui;
use crate::style::{colours, hint, Art, WIDE};
use eframe::egui::{Align, Layout, RichText};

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
        ui.add(egui::Image::new((art.warning.id(), egui::Vec2::splat(18.0))).tint(c.bad));
        ui.add(egui::Label::new(RichText::new(what).color(c.bad)).wrap());
    });
}
