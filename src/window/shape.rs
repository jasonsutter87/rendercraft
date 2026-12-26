//! How big and what shape a picture or film is made, how it prints, and how clean it is: what is picked, and what it comes to.

use crate::output::{self, Sized, CUSTOM, FILM_QUALITIES, MOST_DPI, MOST_SAMPLES, MOST_SIDE, OWN, PAPERS, PRINT, QUALITIES};
use crate::style::{self, hint};
use eframe::egui::{self, Align, Layout};
use super::controls::plain_row;
use super::{App, SIZES};

/// A film is many pictures, so it isn't made as big as a picture can be.
const MOST_FILM_SIDE: u32 = 4096;

/// What a place in the list of sizes is called.
fn called(at: usize) -> String {
    match at {
        CUSTOM => "Custom size…".into(),
        PRINT => "Print size…".into(),
        i => SIZES[i].0.into(),
    }
}

/// What a place in the list of sizes says when it's what was picked (the list has room for more than the box).
fn short(at: usize, now: [u32; 2]) -> String {
    match at {
        CUSTOM => "Custom".into(),
        PRINT => "Print".into(),
        _ => format!("{} × {}", now[0], now[1]),
    }
}

impl App {
    /// The size picked at `at` (a place in the list of sizes), within what can be made: a film isn't as big, and isn't for print.
    pub(super) fn shape(&self, at: usize, film: bool) -> Sized {
        match at {
            PRINT if !film => self.print.sized(),
            CUSTOM | PRINT => {
                let (size, limited) = output::fit(self.custom.map(|s| s.min(if film { MOST_FILM_SIDE } else { MOST_SIDE })));
                Sized { size, dpi: None, limited }
            }
            i => Sized { size: SIZES[i.min(SIZES.len() - 1)].1, dpi: None, limited: false },
        }
    }

    /// The samples to clean a picture (or a film) up with: a level that was picked, or one of the person's own.
    pub(super) fn samples(&self, film: bool) -> u32 {
        let (at, all) = if film { (self.reel.quality, &FILM_QUALITIES) } else { (self.quality, &QUALITIES) };
        all.get(at).map_or(self.own[usize::from(film)].clamp(1, MOST_SAMPLES), |q| q.1)
    }

    /// The dots an inch a picture is saved with, if it's to print.
    pub(super) fn dpi(&self) -> Option<u32> {
        if self.reel.on || self.size != PRINT { None } else { self.print.sized().dpi }
    }

    /// The size to pick, and what it needs: a width and a height of your own, or a sheet of paper.
    pub(super) fn size_choice(&mut self, ui: &mut egui::Ui) {
        let film = self.reel.on;
        let name = if film { "Video size" } else { "Picture size" };
        let places = if film { PRINT } else { PRINT + 1 };
        let now = self.shape(if film { self.reel.size } else { self.size }, film).size;
        let at = if film { &mut self.reel.size } else { &mut self.size };
        *at = (*at).min(places - 1);
        let r = style::row(ui, &self.art.size, name, |ui| egui::ComboBox::from_id_salt("size").width(124.0).selected_text(short(*at, now)).show_index(ui, at, places, called));
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_label(name));
        style::focus(ui, &r);
        let at = *at;
        if at == CUSTOM || at == PRINT && film {
            let most = if film { MOST_FILM_SIDE } else { MOST_SIDE };
            plain_row(ui, "Across and down", |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let high = ui.add(egui::DragValue::new(&mut self.custom[1]).range(output::LEAST_SIDE..=most).speed(4)).on_hover_text("How many pixels down");
                    ui.label("×");
                    let wide = ui.add(egui::DragValue::new(&mut self.custom[0]).range(output::LEAST_SIDE..=most).speed(4)).on_hover_text("How many pixels across");
                    ui.ctx().accesskit_node_builder(wide.id, |n| n.set_label("Pixels across"));
                    ui.ctx().accesskit_node_builder(high.id, |n| n.set_label("Pixels down"));
                });
            });
            hint(ui, &format!("Up to {most} across{}.", if film { "" } else { " and 36 million pixels in all" }));
        } else if at == PRINT {
            self.print_choice(ui);
        }
        if self.shape(at, film).limited {
            let [w, h] = self.shape(at, film).size;
            hint(ui, &format!("That is more than can be made, so it is {w} × {h}."));
        }
    }

    /// The sheet to print on, which way up, and the dots an inch.
    fn print_choice(&mut self, ui: &mut egui::Ui) {
        let paper = self.print.paper.min(PAPERS.len() - 1);
        plain_row(ui, "Paper", |ui| {
            let r = egui::ComboBox::from_id_salt("paper").width(124.0).selected_text(PAPERS[paper].0).show_index(ui, &mut self.print.paper, PAPERS.len(), |i| PAPERS[i].0);
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Paper"));
        });
        let mut lying = usize::from(self.print.landscape);
        style::choose(ui, &mut lying, &["Tall", "Wide"]);
        self.print.landscape = lying == 1;
        plain_row(ui, "Dots an inch", |ui| {
            let r = ui.add(egui::DragValue::new(&mut self.print.dpi).range(output::LEAST_DPI..=MOST_DPI).speed(2));
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Dots an inch"));
            style::says(r, "300 is right for most prints; 150 for a poster seen from further off");
        });
        let [w, h] = self.print.sized().size;
        hint(ui, &format!("{w} × {h} pixels. The file says its size, so it prints at the size of the paper."));
    }

    /// Which graphics card (or CPU) draws: the fastest, or one of those here. Switching takes effect immediately.
    pub(super) fn gpu_choice(&mut self, ui: &mut egui::Ui) {
        // (asking takes a moment, and the answer doesn't change while the window is open)
        static CARDS: std::sync::OnceLock<Vec<crate::trace::CardChoice>> = std::sync::OnceLock::new();
        let cards = CARDS.get_or_init(crate::trace::card_choices);
        if cards.len() < 2 && self.desk.gpu.is_none() {
            return;
        }
        style::heading(ui, "Graphics card");
        ui.add_space(2.0);
        let mut chosen = self.desk.gpu.clone();
        self.when_idle(ui, |ui| {
            plain_row(ui, "Draw with", |ui| {
                let text = match &chosen {
                    None => "The fastest".to_string(),
                    Some(n) => cards.iter().find(|c| c.id == *n).map_or_else(|| format!("{n} (not here)"), |c| c.label.clone()),
                };
                let r = egui::ComboBox::from_id_salt("gpu").width(190.0).selected_text(text).show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen, None, "The fastest");
                    for c in cards {
                        ui.selectable_value(&mut chosen, Some(c.id.clone()), &c.label);
                    }
                });
                ui.ctx().accesskit_node_builder(r.response.id, |n| n.set_label("Draw with"));
                style::says(r.response, "Which graphics card or CPU draws the pictures. If the one you pick is gone, the fastest is used.");
            });
        });
        if let Some(now) = &self.active_gpu {
            hint(ui, &format!("Using {now}."));
        }
        if chosen != self.desk.gpu {
            self.desk.gpu = chosen.clone();
            self.keep_desk();
            (self.shown, self.asked, self.refining) = (None, None, None);
            if self.name.is_some() {
                self.opening = true;
            }
            let _ = self.ask.send(crate::studio::Ask::Device(chosen));
        }
    }

    /// How clean: a level to pick, or a number of samples of your own.
    pub(super) fn quality_choice(&mut self, ui: &mut egui::Ui) {
        let film = self.reel.on;
        let (at, all) = if film { (&mut self.reel.quality, &FILM_QUALITIES) } else { (&mut self.quality, &QUALITIES) };
        *at = (*at).min(OWN);
        let said = if *at < OWN { all[*at].2 } else { "As many samples as you say" };
        plain_row(ui, "Quality", |ui| {
            let selected = if *at < OWN { all[*at].0 } else { "Custom" };
            let r = egui::ComboBox::from_id_salt("quality").width(124.0).selected_text(selected).show_index(ui, at, OWN + 1, |i| if i < OWN { format!("{} · {} samples", all[i].0, all[i].1) } else { "Custom…".into() });
            ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Quality"));
            style::says(r, said);
        });
        if *at == OWN {
            let own = &mut self.own[usize::from(film)];
            plain_row(ui, "Samples", |ui| {
                let r = ui.add(egui::DragValue::new(own).range(1..=MOST_SAMPLES).speed(1));
                ui.ctx().accesskit_node_builder(r.id, |n| n.set_label("Samples"));
                style::says(r, "More is cleaner, and takes longer, in step with the number");
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::Print;

    fn app() -> App {
        let ctx = egui::Context::default();
        App::new(&ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1)
    }

    #[test]
    fn what_is_picked_comes_to_a_size_a_quality_and_dots_an_inch() {
        let mut a = app();
        assert_eq!((a.out(), a.samples(false), a.dpi()), ([1920, 1080], 32, None));
        a.size = 9;
        assert_eq!(a.out(), [1080, 1920]);
        // a size of your own, held to what can be made
        (a.size, a.custom) = (CUSTOM, [1001, 777]);
        assert_eq!(a.out(), [1001, 777]);
        a.custom = [9000, 9000];
        assert!(a.shape(CUSTOM, false).limited && a.out()[0] <= MOST_SIDE);
        // print
        (a.size, a.print) = (PRINT, Print { paper: 1, landscape: false, dpi: 300 });
        assert_eq!((a.out(), a.dpi()), ([2480, 3508], Some(300)));
        // a film is of an even size, and not for print
        a.reel.on = true;
        (a.reel.size, a.custom) = (CUSTOM, [1001, 777]);
        assert_eq!((a.out(), a.dpi()), ([1000, 776], None));
        a.custom = [9000, 9000];
        assert!(a.out().into_iter().all(|s| s <= MOST_FILM_SIDE));
        a.reel.size = PRINT;
        assert!(a.out().into_iter().all(|s| s <= MOST_FILM_SIDE));
        // how clean
        assert_eq!(a.samples(true), 32);
        a.reel.quality = 4;
        assert_eq!(a.samples(true), 512);
        (a.reel.quality, a.own) = (OWN, [7, 9999]);
        assert_eq!(a.samples(true), MOST_SAMPLES);
        a.quality = OWN;
        assert_eq!(a.samples(false), 7);
    }

    #[test]
    fn every_choice_can_be_drawn_and_has_a_name() {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        ctx.enable_accesskit();
        let mut a = app();
        let mut named = 0;
        for (film, size, quality) in [(false, 1, 1), (false, CUSTOM, OWN), (false, PRINT, 3), (true, CUSTOM, OWN), (true, 2, 0)] {
            a.reel.on = film;
            (a.size, a.reel.size, a.quality, a.reel.quality) = (size, size, quality, quality);
            for _ in 0..2 {
                let out = ctx.run_ui(egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 900.0))), ..Default::default() }, |ui| {
                    a.size_choice(ui);
                    a.quality_choice(ui);
                    a.gpu_choice(ui);
                });
                for (_, n) in out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default() {
                    if matches!(n.role(), egui::Role::ComboBox | egui::Role::SpinButton | egui::Role::Button) {
                        assert!(n.label().is_some_and(|l| !l.trim().is_empty()) || !n.labelled_by().is_empty(), "{n:?}");
                        named += 1;
                    }
                }
            }
        }
        assert!(named > 10, "{named}");
    }
}
