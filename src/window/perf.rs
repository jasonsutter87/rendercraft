//! Windows Task Manager-style CPU, GPU, and Memory resource graphs inside the app.

use crate::style::{self, colours, hint, strong, WIDE};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, RichText, Role, Sense, Stroke, StrokeKind, Vec2};
use std::collections::VecDeque;

use super::App;

impl App {
    /// Collapsible Performance section in the Scene tab with 60-second scrolling CPU, GPU, and Memory graphs.
    pub(super) fn perf_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new("Performance").font(strong(15.0))).default_open(false).show(ui, |ui| {
            let c = colours(ui);
            graph(ui, "CPU", &format!("{:.0}%", self.perf.cpu_pct), &self.perf.cpu, c.brand);
            ui.add_space(4.0);
            let gpu_label = if self.active_gpu.as_deref().is_some_and(|n| n.to_lowercase().contains("llvmpipe")) { "GPU (CPU)" } else { "GPU" };
            graph(ui, gpu_label, &format!("{:.0}%", self.perf.gpu_pct), &self.perf.gpu, c.good);
            ui.add_space(4.0);
            let mem_val = if self.perf.mem_total_gb > 0.0 {
                format!("{:.1} / {:.1} GB ({:.0}%)", self.perf.mem_used_gb, self.perf.mem_total_gb, self.perf.mem_pct)
            } else {
                format!("{:.0}%", self.perf.mem_pct)
            };
            graph(ui, "Memory", &mem_val, &self.perf.mem, style::SUN);
            if self.perf.app_mb > 0.0 {
                hint(ui, &format!("RenderCraft memory: {:.0} MB · 60 s window", self.perf.app_mb));
            }
        });
    }

    /// Compact CPU / GPU utilization readout for the top bar.
    pub(super) fn perf_pill(&self, ui: &mut egui::Ui) {
        let c = colours(ui);
        let text = format!("CPU {:>2.0}% · GPU {:>2.0}%", self.perf.cpu_pct, self.perf.gpu_pct);
        let words = ui.painter().layout_no_wrap(text.clone(), FontId::proportional(12.5), c.muted);
        let (rect, r) = ui.allocate_exact_size(words.size() + Vec2::new(16.0, 10.0), Sense::hover());
        ui.painter().rect(rect, CornerRadius::same(4), c.panel, Stroke::new(1.0, c.border), StrokeKind::Inside);
        ui.painter().galley(rect.min + Vec2::new(8.0, 5.0), words, c.muted);
        ui.ctx().accesskit_node_builder(r.id, |n| {
            n.set_role(Role::Label);
            n.set_label(text.clone());
        });
        let tip = format!("System CPU: {:.0}%\nGPU / Render: {:.0}%\nMemory: {:.1} / {:.1} GB (RenderCraft: {:.0} MB)", self.perf.cpu_pct, self.perf.gpu_pct, self.perf.mem_used_gb, self.perf.mem_total_gb, self.perf.app_mb);
        style::says(r, tip);
    }
}

/// Draws a single 60-second Task Manager-style area graph (0–100%).
fn graph(ui: &mut egui::Ui, title: &str, value: &str, samples: &VecDeque<f32>, accent: Color32) {
    let c = colours(ui);
    ui.horizontal(|ui| {
        ui.set_width(WIDE);
        ui.label(RichText::new(title).font(strong(13.0)));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).small().color(c.muted));
        });
    });
    let (rect, r) = ui.allocate_exact_size(Vec2::new(WIDE, 44.0), Sense::hover());
    ui.ctx().accesskit_node_builder(r.id, |n| {
        n.set_role(Role::Image);
        n.set_label(format!("{title}: {value}"));
    });
    ui.painter().rect(rect, CornerRadius::same(3), c.surface, Stroke::new(1.0, c.border), StrokeKind::Inside);

    let inner = rect.shrink(1.0);
    for frac in [0.25, 0.5, 0.75] {
        let y = inner.bottom() - inner.height() * frac;
        ui.painter().line_segment([Pos2::new(inner.left(), y), Pos2::new(inner.right(), y)], Stroke::new(0.5, c.border.gamma_multiply(0.7)));
    }

    let n = samples.len();
    if n < 2 {
        return;
    }
    let pts: Vec<Pos2> = samples
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = inner.left() + inner.width() * (i as f32 / (n - 1) as f32);
            let y = inner.bottom() - inner.height() * (v.clamp(0.0, 100.0) / 100.0);
            Pos2::new(x, y)
        })
        .collect();

    let mut mesh = egui::Mesh::default();
    let fill = accent.gamma_multiply(0.22);
    for (i, &p) in pts.iter().enumerate() {
        mesh.colored_vertex(p, fill);
        mesh.colored_vertex(Pos2::new(p.x, inner.bottom()), fill);
        if i > 0 {
            let b = (i as u32 - 1) * 2;
            mesh.add_triangle(b, b + 1, b + 2);
            mesh.add_triangle(b + 1, b + 3, b + 2);
        }
    }
    ui.painter().add(mesh);
    ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, accent)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style;

    #[test]
    fn perf_graphs_draw_and_have_accesskit_labels() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        ctx.enable_accesskit();
        let mut app = App::new(&ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
        app.perf.cpu_pct = 37.0;
        app.perf.gpu_pct = 82.0;
        app.perf.mem_used_gb = 6.4;
        app.perf.mem_total_gb = 16.0;
        app.perf.mem_pct = 40.0;
        let mut labels = vec![];
        for _ in 0..2 {
            let out = ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0))), ..Default::default() }, |ui| {
                app.perf_pill(ui);
                app.perf_section(ui);
            });
            labels = out.platform_output.accesskit_update.map(|u| u.nodes.into_iter().filter_map(|(_, n)| n.label().map(str::to_string)).collect()).unwrap_or_default();
        }
        assert!(labels.iter().any(|l| l.contains("CPU 37%")), "{labels:?}");
    }
}
