//! Help › About RenderCraft: the name, the promise, the links, and a thank-you to the people who wrote the code.
//!
//! The thank-you is read from git history when the app is built, with a few named by hand (`build.rs`, `src/contributors.rs`).

use crate::style::{button, strong};
use eframe::egui::{self, Align, Layout, RichText};
use super::App;

mod baked {
    include!(concat!(env!("OUT_DIR"), "/contributors.rs"));
}
pub(super) use baked::CONTRIBUTORS;

/// "Version 0.3.0", and for a build that isn't a release, "development" and its commit after it.
fn version() -> String {
    match env!("RENDERCRAFT_BUILD") {
        "" => format!("Version {}", env!("CARGO_PKG_VERSION")),
        build => format!("Version {} + {build}", env!("CARGO_PKG_VERSION")),
    }
}

/// Who pays for the code signing that all our apps share (GitHub Sponsors), kept by hand. SketchCraft, BridgeCraft and SCORMCraft
/// have the same list, so change all four together. Those who chose to stay private are counted, and never named.
const SUPPORTERS: [&str; 5] = ["Alvaro Celis", "Clark Wray", "Endi Rabbit", "yangtzu520", "Evan Witek"];
const PRIVATE_SUPPORTERS: usize = 3;

pub(super) const WEBSITE: &str = "https://tryrendercraft.com/";
const LINKS: [(&str, &str); 4] = [
    ("Website: tryrendercraft.com", WEBSITE),
    ("Source code on GitHub", "https://github.com/jasonsutter87/rendercraft"),
    ("MIT license", "https://github.com/jasonsutter87/rendercraft/blob/main/LICENSE"),
    ("Changelog", "https://tryrendercraft.com/changelog/"),
];
const WIDE: f32 = 440.0;
/// What the window needs above and below what scrolls: its edges, and Close.
const AROUND: f32 = 140.0;

impl App {
    /// Over everything while it's open; Escape, a click outside or Close puts it away.
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let c = if ctx.global_style().visuals.dark_mode { crate::style::DARK } else { crate::style::LIGHT };
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.border)).inner_margin(28.0).corner_radius(14.0);
        let shown = egui::Modal::new(egui::Id::new("about")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDE);
            let mut close = false;
            // (in a small window this part scrolls, so Close is always there)
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - AROUND).min_scrolled_height(ctx.content_rect().height() - AROUND).show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(egui::Image::new(&self.art.logo).fit_to_exact_size(egui::vec2(76.0, 76.0)).corner_radius(16.0).alt_text("RenderCraft"));
                    ui.add_space(8.0);
                    ui.label(RichText::new("RenderCraft").font(strong(26.0)));
                    ui.label(RichText::new(version()).color(c.muted));
                    ui.add_space(10.0);
                    ui.label(RichText::new("Always free. Never freemium. Never paid.").font(strong(16.0)));
                    ui.label(RichText::new("It's a promise.").color(c.muted));
                    ui.add_space(12.0);
                    centred(ui, &LINKS.map(|l| l.0), 0.0, 14.0, |ui, i| {
                        ui.hyperlink_to(LINKS[i].0, LINKS[i].1);
                    });
                    if !CONTRIBUTORS.is_empty() {
                        thanks(ui, c, "Thank you", "To everyone who has written code for RenderCraft:", CONTRIBUTORS);
                    }
                    let private = format!("{PRIVATE_SUPPORTERS} private sponsors");
                    let supporters: Vec<&str> = SUPPORTERS.into_iter().chain([private.as_str()]).collect();
                    thanks(ui, c, "Supporters", "Sponsors whose gifts pay for code signing:", &supporters);
                });
            });
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                close = button(ui, None, "Close", true, None).clicked();
            });
            close
        });
        if shown.inner || shown.should_close() {
            self.about_open = false;
        }
    }
}

/// A heading, what it's for, and the names.
fn thanks(ui: &mut egui::Ui, c: crate::style::Colours, heading: &str, what: &str, names: &[&str]) {
    ui.add_space(14.0);
    ui.separator();
    ui.add_space(8.0);
    ui.label(RichText::new(heading).font(strong(16.0)));
    ui.label(RichText::new(what).color(c.muted));
    ui.add_space(6.0);
    centred(ui, names, 26.0, 8.0, |ui, i| {
        egui::Frame::new().fill(c.bg).stroke(egui::Stroke::new(1.0, c.border)).corner_radius(14.0).inner_margin(egui::Margin::symmetric(12, 5)).show(ui, |ui| {
            ui.label(names[i]);
        });
    });
}

/// Side by side, going on to another line when there's no room, each line in the middle. `pad`: how much wider than its
/// words each one is drawn.
fn centred(ui: &mut egui::Ui, words: &[&str], pad: f32, gap: f32, mut add: impl FnMut(&mut egui::Ui, usize)) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let wide: Vec<f32> = words.iter().map(|w| ui.painter().layout_no_wrap((*w).into(), font.clone(), egui::Color32::PLACEHOLDER).size().x + pad).collect();
    for row in rows(&wide, WIDE, gap) {
        let across = row.clone().map(|i| wide[i]).sum::<f32>() + gap * (row.len().saturating_sub(1)) as f32;
        ui.allocate_ui_with_layout(egui::vec2(across + 1.0, 0.0), Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for i in row {
                add(ui, i);
            }
        });
        ui.add_space(gap * 0.5);
    }
}

/// Which go on each line, so that none is wider than `most`.
fn rows(wide: &[f32], most: f32, gap: f32) -> Vec<std::ops::Range<usize>> {
    let (mut all, mut from, mut used) = (vec![], 0, 0.0);
    for (i, w) in wide.iter().enumerate() {
        if i > from && used + gap + w > most {
            all.push(from..i);
            (from, used) = (i, 0.0);
        }
        used += if i > from { gap + w } else { *w };
    }
    if from < wide.len() {
        all.push(from..wide.len());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_that_isnt_a_release_says_so() {
        let v = version();
        assert!(v.starts_with(&format!("Version {}", env!("CARGO_PKG_VERSION"))));
        // (a release, or code without its history, says the version alone)
        match env!("RENDERCRAFT_BUILD") {
            "" => assert_eq!(v, format!("Version {}", env!("CARGO_PKG_VERSION"))),
            b => assert!(b.starts_with("development (") && v.ends_with(&format!(" + {b}")), "{v}"),
        }
    }

    #[test]
    fn names_go_on_as_few_lines_as_fit() {
        assert_eq!(rows(&[100.0, 100.0, 100.0], 330.0, 10.0), [0..3]);
        assert_eq!(rows(&[100.0, 100.0, 100.0, 100.0], 330.0, 10.0), [0..3, 3..4]);
        assert_eq!(rows(&[500.0, 50.0], 330.0, 10.0), [0..1, 1..2]);
        assert!(rows(&[], 330.0, 10.0).is_empty());
    }

    #[test]
    fn the_maker_is_thanked_when_there_is_history() {
        // (a shallow clone has none, and the list is empty: CI fetches it all)
        let shallow = std::process::Command::new("git").args(["rev-parse", "--is-shallow-repository"]).output().map_or(true, |o| String::from_utf8_lossy(&o.stdout).trim() != "false");
        if !shallow {
            assert_eq!(CONTRIBUTORS.first(), Some(&"Jason Sutter"));
            assert!(CONTRIBUTORS.iter().all(|n| !n.to_lowercase().contains("[bot]")));
            assert_eq!(CONTRIBUTORS.iter().filter(|n| **n == "Praveen Duddu").count(), 1);
        }
    }
}
