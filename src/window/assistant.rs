//! An assistant that works in the open window (#91), if the person switches it on: it sees the scene, changes it and looks at
//! the picture. Every change shows straight away and is a step in Edit › Undo. It writes no files and opens no models.

use crate::commands::{self, Here};
use crate::link::Host;
use crate::setup::Setup;
use crate::style::{self, button, hint, strong};
use crate::trace::Camera;
use eframe::egui::{self, RichText};
use image::RgbImage;
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};
use super::widgets::trouble;
use super::App;

const WIDTH: f32 = 440.0;
/// How long the window may take to answer, and how long a picture may.
const SOON: Duration = Duration::from_secs(10);
const DRAWN: Duration = Duration::from_secs(40);

/// What's asked of the window, by the thread that talks with the assistant.
enum Want {
    Scene(Sender<Result<Here, String>>),
    /// the scene as it was when the change was worked out, and as it's to be
    Put(Box<[(Setup, Camera); 2]>, Sender<Put>),
    Picture(Sender<Seen>),
}

enum Put {
    Done,
    /// it isn't as it was any more
    Changed,
    No(String),
}

enum Seen {
    Yes(RgbImage),
    NotYet,
    No(String),
}

#[derive(Default)]
pub(super) struct Assistant {
    on: Option<(Host, Receiver<Want>)>,
    /// the window that explains it is open, and what went wrong
    asking: bool,
    trouble: Option<String>,
    /// the picture as it was last drawn, and how far it had come
    last: Option<(RgbImage, bool)>,
    /// what it did last, and when
    did: Option<Instant>,
}

/// Asks the window something and waits for the answer.
fn ask<T>(to: &Sender<Want>, ctx: &egui::Context, want: impl FnOnce(Sender<T>) -> Want) -> Result<T, String> {
    let (tell, told) = std::sync::mpsc::channel();
    to.send(want(tell)).map_err(|_| "the window was closed".to_string())?;
    ctx.request_repaint();
    told.recv_timeout(SOON).map_err(|_| "the window doesn't answer: it may be busy, or hidden".into())
}

fn answer(to: &Sender<Want>, ctx: &egui::Context, want: &str, args: Value) -> Result<Value, String> {
    let words = |t: Value| json!([{ "type": "text", "text": t.as_str().map_or_else(|| serde_json::to_string_pretty(&t).unwrap_or_default(), str::to_string) }]);
    match want {
        "window_scene" => Ok(words(commands::window_scene(&ask(to, ctx, Want::Scene)??))),
        "change_window" => {
            // (the person may be working in it too: then it's worked out again, on top of what they did)
            for _ in 0..4 {
                let here = ask(to, ctx, Want::Scene)??;
                let new = commands::window_change(&here, args.clone()).map_err(|e| format!("{e:#}"))?;
                let both = Box::new([(here.setup, here.camera), new]);
                match ask(to, ctx, |t| Want::Put(both, t))? {
                    Put::Done => return Ok(words("Done: it shows in the window. see_window shows you how it looks.".into())),
                    Put::Changed => {}
                    Put::No(why) => return Err(why),
                }
            }
            Err("the person is changing the scene right now: try again in a moment".into())
        }
        "see_window" => {
            let by = Instant::now() + DRAWN;
            loop {
                match ask(to, ctx, Want::Picture)? {
                    Seen::Yes(p) => return commands::picture(&p).map(|p| json!([p])).map_err(|e| format!("{e:#}")),
                    Seen::No(why) => return Err(why),
                    Seen::NotYet if Instant::now() > by => return Err("the picture isn't ready yet: try again in a moment".into()),
                    Seen::NotYet => std::thread::sleep(Duration::from_millis(150)),
                }
            }
        }
        _ => Err(format!("the window can't do {want}")),
    }
}

impl Assistant {
    /// One is let in, or waited for.
    pub(super) fn is_on(&self) -> bool {
        self.on.is_some()
    }
}

impl App {
    pub(super) fn ask_about_assistant(&mut self) {
        self.assistant.asking = true;
    }

    fn let_assistant_in(&mut self) {
        let (to, wants) = std::sync::mpsc::channel();
        let (ctx, again) = (self.ctx.clone(), self.ctx.clone());
        let host = Host::open(move |want, args| {
            // (something wrong in one answer isn't the end of the others)
            let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(&to, &ctx, want, args))).unwrap_or_else(|_| Err("that went wrong in RenderCraft, and nothing was changed".into()));
            said.map_or_else(|e| json!({ "error": e }), |c| json!({ "content": c }))
        }, move || again.request_repaint());
        match host {
            Ok(h) => (self.assistant.on, self.assistant.trouble) = (Some((h, wants)), None),
            Err(e) => self.assistant.trouble = Some(format!("{e:#}")),
        }
    }

    /// Nothing it asked for and wasn't given yet is done after this.
    pub(super) fn stop_assistant(&mut self) {
        (self.assistant.on, self.assistant.last, self.assistant.did) = (None, None, None);
    }

    /// The picture on the screen, while someone may ask for it.
    pub(super) fn assistant_sees(&mut self, p: &RgbImage, whole: bool) {
        // (one that comes after a change may still be of how it was before)
        if self.assistant.on.is_some() && self.changed.is_none() {
            self.assistant.last = Some((p.clone(), whole));
        }
    }

    /// Does what the assistant has asked for since.
    pub(super) fn assistant_come(&mut self) {
        while let Some(w) = self.assistant.on.as_ref().and_then(|(_, r)| r.try_recv().ok()) {
            // (whoever asked may have given up)
            match w {
                Want::Scene(t) => _ = t.send(self.as_here()),
                Want::Put(both, t) => {
                    let [was, new] = *both;
                    _ = t.send(self.put_for_assistant(was, new));
                }
                Want::Picture(t) => _ = t.send(self.shown_now()),
            }
        }
    }

    /// Why nothing can be done now, if so.
    fn not_now(&self) -> Option<&'static str> {
        if self.name.is_none() {
            Some("no model is open in the window: ask the person to open one")
        } else if self.opening || self.waiting {
            Some("a model is being opened: try again in a moment")
        } else if self.reel.on {
            Some("the person is making a video: this works when they are back at the picture")
        } else if self.saving() {
            Some("a picture or a video is being saved: try again when it's done")
        } else {
            None
        }
    }

    fn as_here(&self) -> Result<Here, String> {
        if let Some(why) = self.not_now() {
            return Err(why.into());
        }
        let scene = self.model.as_ref().ok_or("no model is open in the window")?.kept(&self.camera, self.ceiling);
        Ok(Here { name: self.name.clone().unwrap_or_default(), scene, views: self.views.clone(), mine: self.mine.clone(), location: self.place.spot().or(self.located), setup: self.setup(), camera: self.camera.clone() })
    }

    fn put_for_assistant(&mut self, was: (Setup, Camera), new: (Setup, Camera)) -> Put {
        if let Some(why) = self.not_now() {
            return Put::No(why.into());
        }
        if self.grab.is_some() || self.ctx.input(|i| i.pointer.any_down()) || self.setup() != was.0 || self.camera != was.1 {
            return Put::Changed;
        }
        // (what the person did just before is a step of its own)
        self.step_now();
        if new.0 != was.0 {
            self.put(new.0);
        }
        if new.1 != was.1 {
            (self.camera, self.view) = (new.1, None);
        }
        (self.assistant.last, self.assistant.did) = (None, Some(Instant::now()));
        self.touch(false);
        self.step_now();
        Put::Done
    }

    fn shown_now(&mut self) -> Seen {
        if let Some(why) = self.not_now() {
            return Seen::No(why.into());
        }
        match &self.assistant.last {
            Some((p, true)) if self.changed.is_none() => Seen::Yes(p.clone()),
            _ if self.sketch => Seen::No("the window shows the sketch and not the picture: ask the person to switch to the picture".into()),
            None if self.changed.is_none() && self.refining.is_none() => {
                // (it was drawn before anybody wanted to see it: once more)
                self.touch(false);
                Seen::NotYet
            }
            _ => Seen::NotYet,
        }
    }

    /// In the top bar, as long as it's on: that it is, and the way to stop it.
    pub(super) fn assistant_sign(&mut self, ui: &mut egui::Ui) {
        let Some((host, _)) = &self.assistant.on else { return };
        let here = host.connected();
        if style::says(button(ui, None, if here { "Stop the assistant" } else { "Stop waiting" }, here, None), "It can't see or change this window after this").clicked() {
            self.stop_assistant();
            return;
        }
        let working = self.assistant.did.is_some_and(|d| d.elapsed() < Duration::from_secs(4));
        if working {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let said = if working { "The assistant changed the scene" } else if here { "An assistant is connected" } else { "Waiting for an assistant" };
        ui.label(RichText::new(said).font(strong(13.0)));
        let c = if ui.visuals().dark_mode { style::DARK } else { style::LIGHT };
        let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(12.0), egui::Sense::hover());
        ui.painter().circle(r.center(), 5.0, if here { egui::Color32::from_rgb(220, 60, 50) } else { egui::Color32::TRANSPARENT }, egui::Stroke::new(1.5, c.muted));
    }

    /// What it is, and the switch.
    pub(super) fn assistant_window(&mut self, ctx: &egui::Context) {
        if !self.assistant.asking {
            return;
        }
        let c = if ctx.global_style().visuals.dark_mode { style::DARK } else { style::LIGHT };
        let frame = egui::Frame::new().fill(c.surface).stroke(egui::Stroke::new(1.0, c.border)).inner_margin(24.0).corner_radius(14.0);
        let mut on = self.assistant.on.is_some();
        let shown = egui::Modal::new(egui::Id::unique("assistant")).frame(frame).show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.label(RichText::new("Work with an assistant").font(strong(18.0)));
            ui.add_space(6.0);
            ui.label("An AI assistant on this computer can see this scene and change it with you: \"make it dusk, and the wall brick\". You see each change as it's made, and Edit › Undo takes it back.");
            ui.add_space(10.0);
            let mut flip = false;
            ui.horizontal(|ui| {
                flip = style::switch(ui, &mut on, "Let an assistant work here").changed();
                ui.label("Let an assistant work here");
            });
            ui.add_space(6.0);
            hint(ui, "Off until you switch it on, and off again when RenderCraft closes. Only programs you run on this computer can connect. What the assistant sees goes to whoever makes it.");
            if let Some(t) = &self.assistant.trouble {
                trouble(ui, &self.art, t);
            }
            ui.add_space(12.0);
            ui.label(RichText::new("The first time, give your assistant RenderCraft").font(strong(14.0)));
            hint(ui, "This also gives it tools that work without this window, and with the switch off: they open models and pictures on this computer, save new pictures, films and scenes, and run your plugins. They can't write over a file they didn't make.");
            ui.add_space(4.0);
            hint(ui, "It's an MCP server. For Claude Code, run this in a terminal:");
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| "rendercraft".into());
            let line = format!("claude mcp add rendercraft -- \"{exe}\" mcp");
            ui.add(egui::Label::new(RichText::new(&line).monospace().size(12.0)).wrap());
            ui.add_space(4.0);
            if button(ui, None, "Copy", false, None).clicked() {
                ui.ctx().copy_text(line);
            }
            ui.add_space(14.0);
            (flip, button(ui, None, "Done", true, None).clicked())
        });
        if shown.inner.0 {
            if on { self.let_assistant_in() } else { self.stop_assistant() }
        }
        if shown.inner.1 || shown.should_close() {
            self.assistant.asking = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::{Ask, Plain, Tell};

    #[test]
    fn an_assistant_makes_it_dusk_and_the_floor_brick_and_it_can_be_undone() {
        let ctx = egui::Context::default();
        let (ask, _asks): (_, Receiver<Ask>) = std::sync::mpsc::channel();
        let (_tell, told): (Sender<Tell>, _) = std::sync::mpsc::channel();
        let mut app = App::new(&ctx, ask, told);
        let m = crate::model::open(std::path::Path::new("scene/room.sketchcraft")).unwrap();
        app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, glam::DVec3::ZERO))));
        (app.name, app.camera) = (Some("room".into()), Camera { eye: glam::Vec3::new(3.0, 2.0, 1.6), target: glam::Vec3::new(1.0, 1.0, 1.0), ..app.camera.clone() });
        app.start_history();
        let (to, wants) = std::sync::mpsc::channel();
        let asked = std::thread::spawn({
            let ctx = ctx.clone();
            move || {
                let mut said = vec![answer(&to, &ctx, "window_scene", json!({}))];
                said.push(answer(&to, &ctx, "change_window", json!({ "time": "dusk", "materials": [{ "name": "oak floor", "ready": "Red brick" }], "props": [{ "kind": "sofa", "at": [2, 2, 0] }] })));
                said.push(answer(&to, &ctx, "change_window", json!({ "remove_props": [{ "kind": "sofa", "at": [2.1, 2, 0] }] })));
                for bad in [json!({ "time": "noonish" }), json!({ "save_to": "/tmp/a.png" }), json!({ "decals": [{ "picture": "/tmp/a.png", "at": [0, 0, 0], "width": 1 }] }), json!({ "props": [{ "file": "/tmp/a.obj", "at": [2, 2, 0] }] }), json!({ "sky": "/tmp/a.hdr" }), json!({ "terrain": [{ "form": "hills", "file": "/tmp/a.tif", "at": [0, 0, 0] }] }), json!({ "backdrop": "/tmp/a.png" }), json!({ "add_lights": [{ "kind": "spotlight", "at": [2, 2, 2], "profile": "/tmp/a.ies" }] }), json!({ "remove_props": [{ "kind": "bed", "at": [0, 0, 0] }] }), json!({})] {
                    said.push(answer(&to, &ctx, "change_window", bad));
                }
                said.push(answer(&to, &ctx, "open_model", json!({ "model": "scene/room.sketchcraft" })));
                said
            }
        });
        // (as the window does, with a real door that nobody uses)
        let at = crate::setup::own_place().unwrap();
        std::fs::create_dir_all(&at).unwrap();
        app.assistant.on = Some((Host::open(|_, _| Value::Null, || ()).unwrap(), wants));
        while !asked.is_finished() {
            app.assistant_come();
            std::thread::sleep(Duration::from_millis(2));
        }
        let said = asked.join().unwrap();
        let first = said[0].as_ref().unwrap()[0]["text"].as_str().unwrap();
        assert!(first.contains("oak floor") && first.contains("\"camera\""), "{first}");
        assert!(said[1].is_ok() && said[2].is_ok(), "{:?} {:?}", said[1], said[2]);
        assert!(said[3..].iter().all(|s| s.is_err()), "{:?}", &said[3..]);
        // (each file is refused for being one, and not only for not being there; decals aren't known here at all)
        assert_eq!(said.iter().filter(|s| s.as_ref().is_err_and(|e| e.contains("file"))).count(), 5);
        assert!(app.sun[1] == crate::sun::DUSK && app.coats.set.contains_key("oak floor") && app.coats.props.set.is_empty());
        // each change is one step back
        app.step_back(false);
        assert_eq!(app.coats.props.set.len(), 1);
        app.step_back(false);
        assert!(app.sun[1] != crate::sun::DUSK && app.coats.set.is_empty() && app.coats.props.set.is_empty());
        // and once it's stopped, nothing it asked for before is done
        let (to, wants) = std::sync::mpsc::channel();
        app.assistant.on = Some((Host::open(|_, _| Value::Null, || ()).unwrap(), wants));
        let (t, r) = std::sync::mpsc::channel();
        let now = (app.setup(), app.camera.clone());
        to.send(Want::Put(Box::new([now.clone(), (Setup { haze: 50.0, ..now.0 }, now.1)]), t)).unwrap();
        app.stop_assistant();
        app.assistant_come();
        assert!(app.haze == 0.0 && r.recv().is_err());
    }
}
