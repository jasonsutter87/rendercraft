//! Saves that wait their turn: set several going, go on working, and see how each is coming on.
//!
//! The drawing thread does one at a time. What a save needs (the view, the light, the size) is taken when it's asked for, so what
//! is changed afterwards is for the next one. A model can't be swapped for another while any is waiting: they are of this one.

use crate::studio::{Ask, Pan, Take, Wish};
use crate::style;
use eframe::egui::{self, RichText};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;
use super::{App, Note};

/// What can be saved.
pub(super) enum Work {
    Picture(Box<Wish>),
    /// several pictures that are one save
    Batch(Vec<Wish>),
    Film(Box<Take>),
    Pano(Box<Pan>),
    Walk(Box<crate::walkthrough::Walk>),
}

/// A save: what to call it, how much work it is (in samples, so the bar can show how far it's come), and what it is.
pub(super) struct Job {
    pub name: String,
    pub of: u32,
    pub work: Work,
}

/// More than this is more than anyone is going to want to watch over.
pub(super) const MOST_WAITING: usize = 20;
/// How many waiting ones are listed; the rest are counted.
const LISTED: usize = 4;

#[derive(Default)]
pub(super) struct Queue {
    /// waiting, the next first. (The one being saved is not here: it's the one `progress` is of.)
    pub waiting: VecDeque<Job>,
    /// the one being saved
    pub running: Option<String>,
    /// what has been saved since the queue was empty, and the first thing that went wrong
    saved: Vec<PathBuf>,
    failed: Option<String>,
}

impl App {
    /// Saves it: now, or when what was asked for before is done.
    pub(super) fn enqueue(&mut self, job: Job) {
        if self.queue.waiting.len() >= MOST_WAITING {
            self.note = Some(Note::Trouble(format!("There are {MOST_WAITING} waiting already. Wait for some to finish, or cancel some.")));
            return;
        }
        self.queue.waiting.push_back(job);
        if !self.saving() {
            (self.note, self.changed) = (None, None);
            (self.queue.saved, self.queue.failed) = (vec![], None);
            self.next_job();
        }
    }

    /// Starts the one that's next, or when there is none, says how it all went.
    pub(super) fn next_job(&mut self) {
        self.stopping = false;
        let Some(Job { name, of, work }) = self.queue.waiting.pop_front() else {
            (self.progress, self.queue.running) = (None, None);
            let q = &mut self.queue;
            let (saved, failed) = (std::mem::take(&mut q.saved), q.failed.take());
            self.note = match (failed, saved.len()) {
                (Some(what), _) => Some(Note::Trouble(what)),
                (None, 0) => self.note.take(),
                (None, 1) => saved.into_iter().next().map(Note::Saved),
                _ => Some(Note::SavedMany(saved)),
            };
            // (what was changed while it was saved is drawn now)
            self.touch(false);
            return;
        };
        (self.progress, self.queue.running) = (Some((0, of, Instant::now())), Some(name));
        let _ = self.ask.send(match work {
            Work::Picture(w) => Ask::Draw(w),
            Work::Batch(w) => Ask::Batch(w),
            Work::Film(t) => Ask::Film(t),
            Work::Pano(p) => Ask::Pano(p),
            Work::Walk(w) => Ask::Walk(w),
        });
    }

    /// The one being saved is done, and what it made (if it did).
    pub(super) fn job_over(&mut self, made: impl IntoIterator<Item = PathBuf>, trouble: Option<String>) {
        let made: Vec<PathBuf> = made.into_iter().collect();
        self.tell_sketchcraft(&made);
        self.queue.saved.extend(made);
        if let Some(what) = trouble {
            // (it is said now, and again when the others are done)
            self.queue.failed.get_or_insert_with(|| what.clone());
            self.note = Some(Note::Trouble(what));
        }
        self.next_job();
    }

    /// Takes one that's waiting off the list.
    fn cancel(&mut self, at: usize) {
        self.queue.waiting.remove(at);
    }

    /// Stops the one being saved, and with `all`, those waiting.
    fn stop_saving(&mut self, all: bool) {
        if all {
            self.queue.waiting.clear();
        }
        self.stopping = true;
        let _ = self.ask.send(Ask::Stop);
    }

    /// The saves under way: the one at work with how far it's come, and those waiting, each to be cancelled.
    pub(super) fn queue_list(&mut self, ui: &mut egui::Ui) {
        let c = style::colours(ui);
        let mut cancel = None;
        for (i, job) in self.queue.waiting.iter().take(LISTED).enumerate() {
            ui.horizontal(|ui| {
                let r = ui.add(egui::Label::new(RichText::new(&job.name).color(c.text)).truncate());
                style::aloud(ui, &r);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.add(egui::Button::new("Cancel").small());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Cancel {}", job.name)));
                    if r.clicked() {
                        cancel = Some(i);
                    }
                    ui.label(RichText::new("Waiting").small().color(c.muted));
                });
            });
        }
        if let Some(more) = self.queue.waiting.len().checked_sub(LISTED).filter(|m| *m > 0) {
            style::hint(ui, &format!("and {more} more waiting"));
        }
        if let Some(i) = cancel {
            self.cancel(i);
        }
    }

    /// The buttons that stop: the one at work, and (when there are more) all.
    pub(super) fn stop_buttons(&mut self, ui: &mut egui::Ui) {
        let many = !self.queue.waiting.is_empty();
        let wide = if many { (style::WIDE - ui.spacing().item_spacing.x) * 0.5 } else { style::WIDE };
        let (mut one, mut all) = (false, false);
        ui.horizontal(|ui| {
            one = ui.add_enabled_ui(!self.stopping, |ui| style::button(ui, None, if many { "Stop this one" } else { "Stop" }, false, Some(wide))).inner.clicked();
            all = many && style::button(ui, None, "Stop all", false, Some(wide)).clicked();
        });
        if one || all {
            self.stop_saving(all);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::Tell;
    use std::sync::mpsc::{channel, Receiver, Sender};

    fn quiet() -> (App, Receiver<Ask>, Sender<Tell>) {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, asks) = channel();
        let (tell, told) = channel();
        (App::new(&ctx, ask, told), asks, tell)
    }

    fn pano(app: &App, name: &str) -> Job {
        let camera = app.camera.clone();
        Job { name: name.into(), of: 4, work: Work::Pano(Box::new(Pan { camera, setup: Default::default(), ceiling: true, height: 8, samples: 4, to: name.into() })) }
    }

    fn sent(asks: &Receiver<Ask>) -> Vec<String> {
        asks.try_iter().map(|a| match a { Ask::Pano(p) => p.to.display().to_string(), Ask::Stop => "stop".into(), _ => "other".into() }).collect()
    }

    #[test]
    fn saves_wait_their_turn_and_can_be_cancelled() {
        let (mut app, asks, tell) = quiet();
        let ctx = egui::Context::default();
        for n in ["a.html", "b.html", "c.html", "d.html"] {
            let job = pano(&app, n);
            app.enqueue(job);
        }
        // only the first is with the drawing thread; the rest wait
        assert_eq!((sent(&asks), app.queue.waiting.len(), app.saving()), (vec!["a.html".into()], 3, true));
        app.cancel(1);
        assert_eq!(app.queue.waiting.iter().map(|j| j.name.as_str()).collect::<Vec<_>>(), ["b.html", "d.html"]);
        // one is done: the next is sent
        tell.send(Tell::Saved("a.html".into())).unwrap();
        app.listen(&ctx);
        assert_eq!((sent(&asks), app.queue.running.as_deref()), (vec!["b.html".into()], Some("b.html")));
        // it goes wrong: said now, and the next goes on
        tell.send(Tell::Trouble("no room".into())).unwrap();
        app.listen(&ctx);
        assert_eq!(sent(&asks), vec!["d.html"]);
        assert!(matches!(&app.note, Some(Note::Trouble(t)) if t == "no room"));
        // stopped: it's over, and the trouble is what's left to say
        tell.send(Tell::Stopped).unwrap();
        app.listen(&ctx);
        assert!(!app.saving() && app.queue.running.is_none() && app.queue.waiting.is_empty());
        assert!(matches!(&app.note, Some(Note::Trouble(_))));
    }

    #[test]
    fn stopping_all_leaves_none_waiting_and_what_was_saved_is_said() {
        let (mut app, asks, tell) = quiet();
        let ctx = egui::Context::default();
        let job = pano(&app, "a.html");
        app.enqueue(job);
        let job = pano(&app, "b.html");
        app.enqueue(job);
        let job = pano(&app, "c.html");
        app.enqueue(job);
        tell.send(Tell::Saved("a.html".into())).unwrap();
        app.listen(&ctx);
        sent(&asks);
        app.stop_saving(true);
        assert_eq!((sent(&asks), app.queue.waiting.len(), app.stopping), (vec!["stop".into()], 0, true));
        tell.send(Tell::Stopped).unwrap();
        app.listen(&ctx);
        assert!(!app.saving() && !app.stopping);
        assert!(matches!(&app.note, Some(Note::Saved(p)) if p.ends_with("a.html")));
        // and a new one starts at once
        let job = pano(&app, "d.html");
        app.enqueue(job);
        assert_eq!(sent(&asks), vec!["d.html"]);
    }

    /// Saved from the window, a picture of SketchCraft's model is listed for SketchCraft; one of any other model isn't.
    #[test]
    fn sketchcraft_is_told_of_a_picture_of_its_model() {
        let (mut app, _asks, tell) = quiet();
        let ctx = egui::Context::default();
        let base = std::env::temp_dir().join(format!("rendercraft-tells-{}", std::process::id()));
        let at = base.join("com.jasonsutter.sketchcraft/rendercraft/0123456789abcdef");
        std::fs::create_dir_all(&at).unwrap();
        app.from = Some(at.join("live.sketchcraft"));
        let save = |app: &mut App, to: &str| {
            let job = pano(app, to);
            app.enqueue(job);
            tell.send(Tell::Saved(base.join(to))).unwrap();
            app.listen(&ctx);
        };
        save(&mut app, "before.png");
        assert!(!at.join("pictures.json").exists());
        app.whose = Some("/me/House.sketchcraft".into());
        save(&mut app, "after.png");
        let said = std::fs::read_to_string(at.join("pictures.json")).unwrap();
        assert!(said.contains("after.png") && said.contains("House.sketchcraft") && !said.contains("before.png"), "{said}");
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn there_is_a_most_that_can_wait() {
        let (mut app, asks, _tell) = quiet();
        for i in 0..=MOST_WAITING + 3 {
            let job = pano(&app, &format!("{i}.html"));
            app.enqueue(job);
        }
        assert_eq!(app.queue.waiting.len(), MOST_WAITING);
        assert_eq!(sent(&asks).len(), 1);
        assert!(matches!(app.note, Some(Note::Trouble(_))));
    }
}
