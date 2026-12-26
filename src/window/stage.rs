//! The picture in the middle: the real one, the sketch, and asking for new ones.

use crate::sketch::{self, Look};
use crate::studio::{Ask, Wish};
use crate::style::{self, strong};
use crate::trace::{lamp_toward, Camera, Dial};
use eframe::egui::{self, Color32, Sense, Stroke, TextureHandle};
use glam::Vec3;
use std::sync::Arc;
use std::time::Duration;
use super::App;
use super::lens::{by_keys, framed, step, turn, walk, Lens};
use super::lights::{gel, is_flame, trace_colour, Click};

/// The most pixels across a picture on the screen is drawn with, however sharp the screen is.
const MOST_ACROSS: f32 = 1280.0;
/// The least pixels along a side of it.
const LEAST_SIDE: u32 = 64;
/// How long the camera has to be still before the picture is drawn to be kept looking at.
const STILL_FOR: Duration = Duration::from_millis(180);
/// While the view changes, pictures are this many times smaller each way and of this many samples; at rest, of these.
const QUICK_SHRINK: u32 = 3;
const SAMPLES_ON_THE_MOVE: u32 = 2;
pub(super) const SAMPLES_AT_REST: u32 = 192;
/// How long to wait before looking whether the view has settled.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// The picture, for the keyboard to go to.
pub(super) fn stage_id() -> egui::Id {
    egui::Id::unique("the picture")
}

impl App {
    /// The camera as the picture on the screen is drawn: it shows a little more than will be saved.
    fn screen_camera(&self, space: egui::Rect) -> Camera {
        let mut camera = self.camera.clone();
        camera.fov = (((camera.fov.to_radians() * 0.5).tan() * self.taller(space)).atan() * 2.0).to_degrees();
        camera
    }

    /// Is the sketch what's shown now? When it's wanted, and while there's no real picture of what one looks at.
    fn sketched(&self, space: egui::Rect) -> bool {
        if !self.pen.works() || self.seen().is_none() {
            return false;
        }
        if self.saving() {
            // (what's on the screen is the picture being saved; once something is changed meanwhile, the sketch shows it)
            return self.picture.is_none() || self.changed.is_some();
        }
        self.sketch || self.baked_mode || self.reel.playing.is_some() || self.picture.is_none() || self.shown.as_ref() != Some(&self.screen_camera(space))
    }

    fn draw_sketch(&self, ui: &egui::Ui, space: egui::Rect) {
        let Some(s) = self.seen() else { return };
        let lens = Lens::of(&self.camera, space, self.taller(space));
        // how light it is outside, near enough
        let up = ((self.sun[1] + 12.0) / 22.0).clamp(0.0, 1.0);
        let day = Vec3::new(0.2, 0.25, 0.4).lerp(Vec3::ONE, up * up * (3.0 - 2.0 * up)) * (self.brighter * 0.5).exp2();
        let dial = |key: u64| self.dials.in_group(&self.dials.set.get(&key).copied().unwrap_or_default());
        let shines = |d: &Dial| self.lamps && d.on;
        let lit = s.fixtures.iter().map(|f| {
            let d = dial(f.key);
            let c = trace_colour(&d);
            [c.x, c.y, c.z, f32::from(shines(&d))]
        });
        let found = s.fixtures.iter().filter(|f| !is_flame(&f.name)).map(|f| ((f.lo + f.hi) * 0.5, dial(f.key)));
        let own = self.dials.own.iter().map(|o| (o.at, self.dials.in_group(&o.dial)));
        let lamps = own.chain(found).filter(|l| shines(&l.1)).map(|(at, d)| lamp_toward(at, &d)).take(sketch::LAMPS).collect();
        let look = Look { eye: lens.eye, fwd: lens.fwd, right: lens.right, up: lens.up, flat: lens.flat, cut: self.camera.cut.map_or([0.0, 0.0, 0.0, 1.0], |c| [c.toward.x, c.toward.y, c.toward.z, c.at]), day, lamps, lit: lit.take(sketch::LIT).collect() };
        let beside = {
            let mut kept = self.stand_ins.borrow_mut();
            let now = self.coats_now().props;
            if kept.0 != now {
                let drawn = Arc::new(sketch::plain(&now.stand_ins()));
                *kept = (now, drawn);
            }
            kept.1.clone()
        };
        let baked = self.baked_mode.then(|| self.baked.as_ref()).flatten().map(|b| {
            let mut channel_mix = [Vec3::ZERO; 5];
            for (slot, (grp, _)) in b.channels.iter().take(5).enumerate() {
                channel_mix[slot] = match *grp {
                    -1 => Vec3::splat(self.sun_mix),
                    99 => if self.lamps { Vec3::ONE } else { Vec3::ZERO },
                    gi if gi >= 0 => {
                        if let Some(g) = self.dials.groups.get(gi as usize) {
                            if self.lamps && g.on {
                                let d = Dial { on: true, stops: g.stops, kelvin: g.kelvin, colour: g.colour, ..Default::default() };
                                trace_colour(&d)
                            } else {
                                Vec3::ZERO
                            }
                        } else {
                            Vec3::ZERO
                        }
                    }
                    _ => Vec3::ZERO,
                };
            }
            let rect_lights: Vec<sketch::RectLight> = self.dials.own.iter().filter(|o| shines(&o.dial)).filter_map(|o| {
                let c = o.corners()?;
                Some(sketch::RectLight {
                    p0: c[0],
                    u: c[1] - c[0],
                    v: c[3] - c[0],
                    color: trace_colour(&o.dial) * 0.5,
                })
            }).take(4).collect();
            sketch::BakedMap {
                size: b.size,
                channels: b.channels.clone(),
                channel_mix,
                probes: b.probes.clone(),
                probe_size: b.probe_size,
                probe_atlas: b.probe_atlas.clone(),
                sun_dir: crate::sun::toward(self.sun[0], self.sun[1]),
                sun_strength: self.light().sun_strength * self.sun_mix,
                rect_lights,
                gain: b.base_gain * self.brighter.exp2() * self.post.tint(),
                contrast: self.post.contrast,
                study_mode: self.study_mode,
                ab_split: self.ab_split,
                post: self.post.clone(),
                time: ui.input(|i| i.time as f32),
            }
        });
        let (pen, mesh, thick) = (self.pen.clone(), s.sketch.clone(), ui.ctx().pixels_per_point() * 1.3);
        let draw = eframe::egui_glow::CallbackFn::new(move |info, painter| {
            use eframe::glow::HasContext;
            let v = info.viewport_in_pixels();
            let gl = painter.gl();
            // SAFETY: only asks what's being drawn into, on the window's own thread.
            let into = unsafe { gl.get_parameter_framebuffer(eframe::glow::DRAW_FRAMEBUFFER_BINDING) };
            pen.draw(gl, into, [v.left_px, v.from_bottom_px, v.width_px, v.height_px], &mesh, &beside, &look, thick, baked.as_ref());
        });
        ui.painter().add(egui::PaintCallback { rect: space, callback: Arc::new(draw) });
        // the panels that shine aren't in the model
        for o in self.dials.own.iter().filter(|o| shines(&o.dial)) {
            let corners = o.corners().and_then(|c| c.iter().map(|c| lens.shows(*c)).collect::<Option<Vec<_>>>());
            if let Some(p) = corners {
                ui.painter().add(egui::Shape::convex_polygon(p, gel(&o.dial).gamma_multiply(0.85), Stroke::new(1.5, style::NIGHT)));
            }
        }
    }

    /// Over the picture: what one looks at.
    pub(super) fn look_switch(&mut self, ui: &mut egui::Ui, space: egui::Rect) {
        if !self.pen.works() || self.saving() {
            return;
        }
        let at = egui::Rect::from_min_size(space.min + egui::vec2(14.0, 14.0), egui::vec2(255.0, 34.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| {
            let mut which = if self.sketch { 2 } else if self.baked_mode { 1 } else { 0 };
            if style::choose_in(ui, &mut which, &["Realistic", "Baked 3D", "Sketch"], 255.0) {
                self.sketch = which == 2;
                self.baked_mode = which == 1;
                if self.sketch || self.baked_mode {
                    let _ = self.ask.send(Ask::Stop);
                    (self.asked, self.refining) = (None, None);
                }
                self.touch(false);
            }
        });
        // Phase 3 viewport quick pills: Study mode, Walk/Fly, Two-Point/Ortho, Guides, A/B Wipe, Dev Overlay
        let bar_at = egui::Rect::from_min_size(space.min + egui::vec2(14.0, 54.0), egui::vec2(480.0, 28.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar_at), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if self.baked_mode {
                    for (idx, lbl) in [(0, "Lit"), (1, "Clay"), (2, "Lux")] {
                        if ui.selectable_label(self.study_mode == idx, lbl).clicked() {
                            self.study_mode = idx;
                        }
                    }
                }
                if ui.selectable_label(self.walk_mode, "Walk").clicked() {
                    self.walk_mode = !self.walk_mode;
                }
                let two_pt = self.camera.shape == crate::trace::Shape::Upright;
                if ui.selectable_label(two_pt, "2-Pt").clicked() {
                    self.camera.shape = if two_pt { crate::trace::Shape::default() } else { crate::trace::Shape::Upright };
                    self.touch(false);
                }
                let ortho = self.camera.shape == crate::trace::Shape::Flat;
                if ui.selectable_label(ortho, "Ortho").clicked() {
                    self.camera.shape = if ortho { crate::trace::Shape::default() } else { crate::trace::Shape::Flat };
                    self.touch(false);
                }
                if ui.selectable_label(self.guides > 0, "Guides").clicked() {
                    self.guides = (self.guides + 1) % 3;
                }
                if ui.selectable_label(self.ab_split > 0.0, "A/B").clicked() {
                    self.ab_split = if self.ab_split > 0.0 { 0.0 } else { 0.5 };
                }
                if ui.selectable_label(self.dev_overlay, "Dev").clicked() {
                    self.dev_overlay = !self.dev_overlay;
                }
            });
        });
    }

    /// How many times taller than what will be saved the picture on the screen is.
    pub(super) fn taller(&self, space: egui::Rect) -> f32 {
        let [w, h] = self.out();
        framed(space.size(), w as f32 / h as f32).1
    }

    fn look_around(&mut self, ui: &egui::Ui, r: &egui::Response, frame: egui::Rect) {
        let drag = r.drag_delta() / frame.height().max(1.0);
        let drag = [drag.x, drag.y];
        let scroll = if r.hovered() { ui.input(|i| i.smooth_scroll_delta().y) } else { 0.0 };
        if drag != [0.0; 2] && r.dragged_by(egui::PointerButton::Primary) {
            turn(&mut self.camera, drag);
        } else if r.has_focus() && ui.input(|i| by_keys(&mut self.camera, i)) {
            // (done)
        } else if drag != [0.0; 2] && r.dragged_by(egui::PointerButton::Secondary) {
            step(&mut self.camera, drag);
        } else if scroll != 0.0 {
            walk(&mut self.camera, scroll * 0.002);
        } else {
            return;
        }
        // Walk Mode: keep eye at ~1.55m above floor and prevent walking through walls
        if self.walk_mode {
            if let Some(s) = self.seen() {
                if let Some(hit) = s.bvh.hit(self.camera.eye, Vec3::NEG_Z) {
                    if hit.0 > 0.3 && hit.0 < 3.5 {
                        let dz = (self.camera.eye.z - hit.0 + 1.55) - self.camera.eye.z;
                        self.camera.eye.z += dz * 0.35;
                        self.camera.target.z += dz * 0.35;
                    }
                }
            }
        }
        (self.view, self.knows) = (None, true);
        self.touch(true);
    }

    pub(super) fn stage(&mut self, ui: &mut egui::Ui) {
        let space = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(space);
        let r = ui.interact(space, stage_id(), Sense::click_and_drag());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, ui.is_enabled(), "The picture. The arrows look around, with shift they step aside, plus and minus walk, and enter clicks the middle."));
        let sketched = self.pen.works() && self.seen().is_some();
        // the picture, if it's of what one looks at now; until then, the sketch
        let real = !self.sketched(space);
        let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("the real picture"), real, if real { 0.3 } else { 0.0 });
        if sketched && shown < 1.0 {
            self.draw_sketch(ui, space);
        }
        let t = self.picture.clone();
        if t.is_none() && !sketched {
            ui.painter().text(space.center(), egui::Align2::CENTER_CENTER, "Letting the light in…", strong(20.0), Color32::from_rgb(185, 196, 208));
            return;
        }
        let size = t.as_ref().map_or(space.size(), TextureHandle::resolution_vec2);
        let fit = size * (space.width() / size.x).min(space.height() / size.y);
        if let Some(t) = t.filter(|_| real) {
            ui.painter().image(t.id(), egui::Rect::from_center_size(space.center(), fit), egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(if sketched { shown } else { 1.0 }));
        }
        // what will be saved, when there's more than that to see
        let [w, h] = self.out();
        let frame = framed(space.size(), w as f32 / h as f32).0;
        let frame = egui::Rect::from_center_size(space.center(), frame);
        if !self.saving() && (fit - frame.size()).abs().max_elem() > 2.0 {
            let dim = Color32::from_black_alpha(110);
            let (a, b) = (frame.min, frame.max);
            for r in [egui::Rect::from_min_max(space.min, egui::pos2(space.max.x, a.y)), egui::Rect::from_min_max(egui::pos2(space.min.x, b.y), space.max), egui::Rect::from_min_max(egui::pos2(space.min.x, a.y), egui::pos2(a.x, b.y)), egui::Rect::from_min_max(egui::pos2(b.x, a.y), egui::pos2(space.max.x, b.y))] {
                ui.painter().rect_filled(r, 0.0, dim);
            }
        }
        self.rendering(ui, space);
        self.saving_note(ui, space);
        // Composition guides (Rule of Thirds / Golden Ratio)
        if self.guides > 0 {
            let ratios = if self.guides == 1 { [1.0 / 3.0, 2.0 / 3.0] } else { [0.382, 0.618] };
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(95));
            for r in ratios {
                let x = space.left() + space.width() * r;
                let y = space.top() + space.height() * r;
                ui.painter().line_segment([egui::pos2(x, space.top()), egui::pos2(x, space.bottom())], stroke);
                ui.painter().line_segment([egui::pos2(space.left(), y), egui::pos2(space.right(), y)], stroke);
            }
        }
        // Undo / Redo shortcuts (Ctrl+Z / Ctrl+Y)
        let (undo_k, redo_k) = ui.input(|i| (
            i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
            i.modifiers.command && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
        ));
        if undo_k {
            if let Some((setup, cam)) = self.undo_stack.pop() {
                self.redo_stack.push((self.setup(), self.camera.clone()));
                self.put(setup);
                self.camera = cam;
                self.touch(false);
            }
        } else if redo_k {
            if let Some((setup, cam)) = self.redo_stack.pop() {
                self.undo_stack.push((self.setup(), self.camera.clone()));
                self.put(setup);
                self.camera = cam;
                self.touch(false);
            }
        }
        // Developer Diagnostic Overlay
        if self.dev_overlay {
            let dt = ui.input(|i| i.predicted_dt).max(1e-4);
            let fps = 1.0 / dt;
            let gpu = self.active_gpu.as_deref().unwrap_or("Unknown");
            let lm_info = self.baked.as_ref().map_or("None".to_string(), |b| format!("{}px ({} ch, {} probes)", b.size, b.channels.len(), b.probes.len()));
            let msg = format!("DEV | {fps:.0} FPS ({:.1} ms) | {gpu}\nLightmap: {lm_info} | Undo: {}", dt * 1000.0, self.undo_stack.len());
            let box_r = egui::Rect::from_min_size(egui::pos2(space.left() + 14.0, space.bottom() - 56.0), egui::vec2(380.0, 42.0));
            ui.painter().rect_filled(box_r, 6.0, style::NIGHT.gamma_multiply(0.85));
            ui.painter().text(box_r.min + egui::vec2(10.0, 6.0), egui::Align2::LEFT_TOP, msg, egui::FontId::monospace(11.5), Color32::from_rgb(160, 230, 190));
        }
        if !self.saving() && self.reel.playing.is_none() {
            let props = self.tab == 3 && self.click == Click::Look;
            if !(props && self.handle_props(ui, &r, space)) && !self.pull(ui, &r, space) {
                self.look_around(ui, &r, frame);
            }
            // on the Materials page a click picks a surface to change; otherwise it's for the lights
            if self.click == Click::Focus {
                self.pick_focus(ui, &r, space);
            } else if self.tab == 2 {
                self.pick_material(ui, &r, space);
            } else if props {
                self.show_picked_prop(ui, space);
            } else {
                self.lights(ui, &r, space);
            }
            let keys = r.has_focus();
            if keys {
                // (the arrows are for looking round here, not for going on to the next thing)
                ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
                ui.painter().rect_stroke(space.shrink(2.0), 0.0, Stroke::new(3.0, style::SUN), egui::StrokeKind::Inside);
                ui.painter().circle(space.center(), 4.0, Color32::WHITE, Stroke::new(1.5, style::NIGHT));
            }
            let materials = self.tab == 2;
            let say = match self.click {
                Click::Look if props => self.props_say(),
                Click::Look if materials && keys => "Bring a surface to the dot in the middle with the arrows, and press Enter to change it",
                Click::Look if materials => "Click a surface to change what it's made of",
                Click::Look if keys => "Arrows look around (shift: step aside), + and - walk, Enter picks the light in the middle",
                _ if keys => "Bring the place to the dot in the middle with the arrows, and press Enter",
                Click::Look if self.seen().is_some_and(|s| !s.fixtures.is_empty()) => "Drag to look around, scroll to walk, click a lamp to change it",
                Click::Look => "Drag to look around, scroll to walk, right-drag to step sideways",
                Click::Lamp => "Click the lampshade to light up",
                Click::Bulb => "Click what the bulb should hang over",
                Click::Aim => "Click what it should shine on",
                Click::Panel => "Drag out a rectangle on a wall, a ceiling or the floor",
                Click::Add => "Click what the new spotlight should shine on",
                Click::Focus => "Click what should be sharp",
            };
            let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("how to look round"), !self.knows || keys || self.click != Click::Look || materials || props, 0.4);
            if shown > 0.0 {
                let words = ui.painter().layout_no_wrap(say.into(), egui::FontId::proportional(14.0), Color32::WHITE.gamma_multiply(shown));
                let at = egui::Rect::from_center_size(egui::pos2(space.center().x, space.bottom() - 34.0), words.size() + egui::vec2(28.0, 16.0));
                ui.painter().rect_filled(at, 4.0, style::NIGHT.gamma_multiply(0.92 * shown));
                ui.painter().galley(at.min + egui::vec2(14.0, 8.0), words, Color32::WHITE);
            }
        }
    }

    /// In a corner of the picture while the one to look at is still being drawn: that it is, and how far it has come.
    /// Clicked, it stops there: the picture is kept as it is, until something changes.
    fn rendering(&mut self, ui: &mut egui::Ui, space: egui::Rect) {
        let baking = self.baked_mode && self.baking.is_some();
        let on = if baking {
            self.baking.filter(|_| !self.saving() && self.reel.playing.is_none())
        } else {
            self.refining.filter(|_| !self.saving() && !self.sketch && !self.baked_mode && self.reel.playing.is_none())
        };
        let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("rendering"), on.is_some(), 0.25);
        if shown <= 0.0 {
            return;
        }
        let done = on.unwrap_or(1.0);
        // (the same size either way, so it doesn't jump under the pointer)
        let hover = !baking && on.is_some() && ui.rect_contains_pointer(self.rendering_at.unwrap_or(egui::Rect::NOTHING));
        let words = if baking {
            format!("Baking {:.0}%", done * 100.0)
        } else if hover {
            format!("Stop at {:.0}%", done * 100.0)
        } else {
            format!("Rendering {:.0}%", done * 100.0)
        };
        let text = ui.painter().layout_no_wrap(words.clone(), egui::FontId::proportional(14.0), Color32::WHITE.gamma_multiply(shown));
        let size = egui::vec2(text.size().x + 50.0, 34.0);
        let at = egui::Rect::from_min_size(egui::pos2(space.max.x - 14.0 - size.x, space.min.y + 14.0), size);
        self.rendering_at = Some(at);
        ui.painter().rect_filled(at, 17.0, style::NIGHT.gamma_multiply(if hover { shown } else { 0.85 * shown }));
        let spin = egui::Rect::from_center_size(egui::pos2(at.min.x + 20.0, at.center().y), egui::vec2(16.0, 16.0));
        ui.put(spin, egui::Spinner::new().size(16.0).color(style::SUN.gamma_multiply(shown)));
        ui.painter().galley(egui::pos2(at.min.x + 36.0, at.center().y - text.size().y * 0.5), text, Color32::WHITE);
        // (told to a screen reader once, as it starts, and not at every step)
        let r = ui.interact(at, egui::Id::unique("rendering words"), if on.is_some() { Sense::click() } else { Sense::hover() });
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words.as_str()));
        let r = style::says(r.on_hover_cursor(egui::CursorIcon::PointingHand), "Keep the picture as it is now. It starts again when something changes.");
        if r.clicked() && on.is_some() {
            self.stop_refining();
        }
    }

    /// The picture on the screen is good enough: no more samples, and it isn't asked for again until something changes.
    pub(super) fn stop_refining(&mut self) {
        if self.refining.take().is_some() {
            let _ = self.ask.send(Ask::Stop);
        }
    }

    /// While something is being saved, and something was changed meanwhile: where to see it, and when.
    fn saving_note(&self, ui: &mut egui::Ui, space: egui::Rect) {
        let on = self.saving() && self.changed.is_some();
        let shown = ui.ctx().animate_bool_with_time(egui::Id::unique("changed while saving"), on, 0.25);
        if shown <= 0.0 {
            return;
        }
        let words = "Your changes show properly when it's saved";
        let text = ui.painter().layout_no_wrap(words.into(), egui::FontId::proportional(14.0), Color32::WHITE.gamma_multiply(shown));
        let size = egui::vec2(text.size().x + 32.0, 34.0);
        let at = egui::Rect::from_min_size(egui::pos2(space.max.x - 14.0 - size.x, space.min.y + 14.0), size);
        ui.painter().rect_filled(at, 17.0, style::NIGHT.gamma_multiply(0.85 * shown));
        ui.painter().galley(egui::pos2(at.min.x + 16.0, at.center().y - text.size().y * 0.5), text, Color32::WHITE);
        let r = ui.interact(at, egui::Id::unique("changed while saving words"), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words));
    }

    /// How long the picture on the screen may take to get as good as it will, if that's limited.
    pub(super) fn live_seconds(&self) -> Option<f32> {
        (self.desk.live_seconds > 0).then_some(self.desk.live_seconds as f32)
    }

    /// Asks for a new picture when something changed: quick ones while it changes, then one that is left to get better.
    pub(super) fn keep_drawing(&mut self, ctx: &egui::Context, space: egui::Rect) {
        if self.name.is_none() || self.waiting || self.saving() {
            return;
        }
        if self.baked_mode {
            let size = if self.baked_size >= 2048 { 2048 } else { 1024 };
            let key = (self.coats_now(), self.ceiling, size);
            if self.baked_for.as_ref() != Some(&key) {
                if self.baking.is_some() {
                    let _ = self.ask.send(Ask::Stop);
                }
                self.baked_for = Some(key);
                self.baking = Some(0.0);
                let _ = self.ask.send(Ask::Bake { setup: self.setup(), ceiling: self.ceiling, size, samples: 16 });
            }
            self.changed = None;
            return;
        }
        // (as sharp as the screen, up to what keeps up)
        let [w, h] = self.out();
        let scale = ctx.pixels_per_point().min(MOST_ACROSS / framed(space.size(), w as f32 / h as f32).0.x.max(1.0));
        let full = [space.width(), space.height()].map(|s| ((s * scale) as u32).max(LEAST_SIDE));
        let camera = self.screen_camera(space);
        if (full != self.asked_for || !self.sketch && self.asked.as_ref() != Some(&camera)) && self.changed.is_none() {
            self.touch(false);
        }
        let Some(since) = self.changed else { return };
        let playing = self.reel.playing.is_some();
        // while the camera goes about there's the sketch, and nothing to wait for
        let about = self.pen.works() && (self.sketch || playing || self.moving && self.asked.as_ref() != Some(&camera));
        let settled = !playing && (!self.moving || since.elapsed() > STILL_FOR);
        if about && self.asked.take().is_some() {
            let _ = self.ask.send(Ask::Stop);
            self.refining = None;
        }
        if !(about && (!settled || self.sketch)) {
            let size = if settled { full } else { full.map(|s| s.div_ceil(QUICK_SHRINK)) };
            let plain = if self.reel.on { self.reel.film.plain_at(self.reel.at, &self.fixtures()).map(|s| s.dials) } else { None }.unwrap_or_default();
            let w = Wish { camera: camera.clone(), light: self.light(), lamps: self.dials.clone(), plain, coats: self.coats_now(), post: self.post.clone(), ceiling: self.ceiling, gain: self.brighter.exp2(), size, dpi: None, samples: if settled { self.desk.live_samples } else { SAMPLES_ON_THE_MOVE }, seconds: self.live_seconds().filter(|_| settled), moving: !settled, save: None };
            let _ = self.ask.send(Ask::Draw(Box::new(w)));
            (self.asked, self.refining) = (Some(camera), settled.then_some(0.0));
        }
        self.asked_for = full;
        if playing {
            return;
        }
        if settled {
            (self.changed, self.moving) = (None, false);
            self.settle();
            self.keep_setup();
            self.keep_desk();
        } else {
            ctx.request_repaint_after(LOOK_AGAIN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::Tell;
    use crate::style;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    /// An app that isn't connected to a drawing thread: what it asks for is what comes down `asks`.
    fn quiet() -> (App, std::sync::mpsc::Receiver<Ask>, std::sync::mpsc::Sender<Tell>) {
        let ctx = egui::Context::default();
        style::dress(&ctx);
        let (ask, asks) = channel();
        let (tell, told) = channel();
        (App::new(&ctx, ask, told), asks, tell)
    }

    fn wishes(asks: &std::sync::mpsc::Receiver<Ask>) -> Vec<Wish> {
        asks.try_iter().filter_map(|a| if let Ask::Draw(w) = a { Some(*w) } else { None }).collect()
    }

    const SPACE: egui::Rect = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(800.0, 450.0));

    #[test]
    fn the_live_picture_is_asked_for_with_the_limits_that_are_set() {
        let (mut app, asks, _) = quiet();
        let ctx = egui::Context::default();
        app.name = Some("room".into());
        // as it always was
        app.touch(false);
        app.keep_drawing(&ctx, SPACE);
        let w = wishes(&asks);
        assert!(w.len() == 1 && w[0].samples == SAMPLES_AT_REST && w[0].seconds.is_none() && w[0].save.is_none());
        // 15 samples and 8 seconds
        (app.desk.live_samples, app.desk.live_seconds) = (15, 8);
        app.touch(false);
        app.keep_drawing(&ctx, SPACE);
        let w = wishes(&asks);
        assert!(w.len() == 1 && w[0].samples == 15 && w[0].seconds == Some(8.0));
        // while the view is dragged about it's quick, whatever is set
        app.touch(true);
        app.keep_drawing(&ctx, SPACE);
        let w = wishes(&asks);
        assert!(w.len() == 1 && w[0].samples == SAMPLES_ON_THE_MOVE && w[0].seconds.is_none() && w[0].moving);
    }

    #[test]
    fn nothing_is_asked_while_saving_and_what_changed_is_drawn_when_it_is_done() {
        let (mut app, asks, tell) = quiet();
        let ctx = egui::Context::default();
        app.name = Some("room".into());
        app.desk.live_samples = 15;
        app.progress = Some((0, 32, Instant::now()));
        // the panels can be used: things change, and nothing is sent that could stop or replace the save
        app.post.bloom = 0.5;
        app.touch(true);
        app.keep_drawing(&ctx, SPACE);
        assert!(asks.try_recv().is_err() && app.changed.is_some() && app.saving());
        // it's done
        tell.send(Tell::Saved("a.png".into())).unwrap();
        app.listen(&ctx);
        assert!(!app.saving());
        app.keep_drawing(&ctx, SPACE);
        let w = wishes(&asks);
        assert!(w.len() == 1 && w[0].post.bloom == 0.5 && w[0].samples == 15);
        // so it is when the save is stopped
        app.progress = Some((0, 32, Instant::now()));
        app.touch(false);
        app.keep_drawing(&ctx, SPACE);
        assert!(asks.try_recv().is_err());
        tell.send(Tell::Stopped).unwrap();
        app.listen(&ctx);
        app.keep_drawing(&ctx, SPACE);
        assert_eq!(wishes(&asks).len(), 1);
    }

    #[test]
    fn the_live_picture_can_be_stopped_where_it_is() {
        let (mut app, asks, tell) = quiet();
        let ctx = egui::Context::default();
        app.name = Some("room".into());
        app.touch(false);
        app.keep_drawing(&ctx, SPACE);
        let camera = wishes(&asks)[0].camera.clone();
        assert_eq!(app.refining, Some(0.0));
        app.stop_refining();
        assert!(matches!(asks.try_recv(), Ok(Ask::Stop)) && app.refining.is_none());
        // a picture still on its way doesn't bring the sign back, and nothing more is asked for
        tell.send(Tell::Drawn(image::RgbImage::new(2, 2), camera, 0.4)).unwrap();
        app.listen(&ctx);
        app.keep_drawing(&ctx, SPACE);
        assert!(app.refining.is_none() && asks.try_recv().is_err());
        // stopping again does nothing
        app.stop_refining();
        assert!(asks.try_recv().is_err());
        // until something changes
        app.post.bloom = 0.5;
        app.touch(false);
        app.keep_drawing(&ctx, SPACE);
        assert_eq!(wishes(&asks).len(), 1);
        assert_eq!(app.refining, Some(0.0));
    }
}
