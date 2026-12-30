//! In the picture itself (#119): clicking anything to change it, seeing something before it's put down, and the handles that
//! turn a thing and make it bigger.

use crate::cover::Cover;
use crate::land;
use crate::props::{Prop, SIZES};
use crate::style;
use crate::trace::placed;
use eframe::egui::{self, Color32, Stroke};
use glam::Vec3;
use super::lens::Lens;
use super::lights::{Click, Pick};
use super::props::{meets, PropClick};
use super::scene_list::Held;
use super::App;

/// How near a handle the pointer has to be, and how far from its foot the one to turn it is at least (points).
const REACH: f32 = 13.0;
const LEAST_RING: f32 = 46.0;

/// Where a thing that's picked can be taken hold of.
pub(super) struct Handles {
    /// how far round its foot the ring is (metres)
    pub(super) ring: f32,
    foot: egui::Pos2,
    turn: Option<egui::Pos2>,
    size: egui::Pos2,
}

/// Which way its front is, from above.
fn front(turn: f32) -> Vec3 {
    let (s, c) = turn.to_radians().sin_cos();
    Vec3::new(s, -c, 0.0)
}

impl App {
    /// Something in the scene is being dragged about, turned or sized: then it's the sketch that's shown, which keeps up.
    pub(super) fn arranging(&self) -> bool {
        matches!(self.prop_click, PropClick::Drag(..) | PropClick::Turn(_) | PropClick::Size(..))
    }

    /// The next click in the picture puts something there, and doesn't pick.
    pub(super) fn armed_for_click(&self) -> bool {
        !(self.prop_click == PropClick::Pick || self.arranging()) || self.mat_put.is_some() || self.decal_click.is_some()
    }

    /// The scene isn't as the picture shows it any more: the sketch is there until the next one comes.
    pub(super) fn rearranged(&mut self, moving: bool) {
        self.shown = None;
        self.touch(moving);
    }

    /// Where the picture was clicked, or something from the library was let go. (The keyboard clicks in the middle.)
    pub(super) fn clicked(&self, r: &egui::Response, space: egui::Rect) -> Option<egui::Pos2> {
        if r.clicked() { Some(r.interact_pointer_pos().unwrap_or(space.center())) } else { self.dropped }
    }

    /// Where the pointer is over the picture, also with something from the library.
    pub(super) fn over(&self, r: &egui::Response) -> Option<egui::Pos2> {
        r.hover_pos().or(self.carried)
    }

    /// Something is brought from the library with the pointer: where it is, or that it was let go. True if it was.
    pub(super) fn carry(&mut self, ui: &egui::Ui, space: egui::Rect) -> bool {
        (self.carried, self.dropped) = (None, None);
        if !self.shelf.carry {
            return false;
        }
        let (at, down, never) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down(), i.key_pressed(egui::Key::Escape)));
        let at = at.filter(|p| self.clear(space).contains(*p));
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if down && !never {
            self.carried = at;
            return false;
        }
        self.dropped = at.filter(|_| !never);
        true
    }

    pub(super) fn put_away(&mut self) {
        self.shelf.carry = false;
        (self.carried, self.dropped, self.prop_click, self.mat_put) = (None, None, PropClick::Pick, None);
    }

    /// Whatever is at a point of the picture, to change it: the page of its settings comes up. Nothing there: the picture's own.
    pub(super) fn choose(&mut self, lens: &Lens, p: egui::Pos2) {
        (self.prop, self.pick, self.paint) = (None, None, None);
        let light = self.light_at(lens, p);
        // (the dot of a light that was added is over everything)
        if !matches!(light, Some(Pick::Own(_))) {
            self.prop = self.thing_at(lens, p);
        }
        if self.prop.is_some() {
            self.tab = 3;
        } else if light.is_some() {
            self.pick = light;
            self.show_picked();
        } else {
            let (o, d) = lens.ray_from(p);
            let surface = self.seen().and_then(|s| s.material_at(o, d).map(str::to_string));
            self.tab = if surface.is_some() { 2 } else { 0 };
            if surface.is_some() {
                (self.paint, self.mat_reveal) = (surface, true);
                self.mat_find.clear();
            }
        }
    }

    /// Which of the things that were put in the scene is seen there. Through the gaps of a tree it's what's behind it.
    fn thing_at(&self, lens: &Lens, p: egui::Pos2) -> Option<Held> {
        let (o, d) = lens.ray_from(p);
        let s = self.seen()?;
        let props = &self.coats.props;
        let hills = land::copies(&props.lands);
        let on = meets(s, &hills, o, d);
        let wall = on.map_or(f32::MAX, |m| m.0.distance(o));
        let one = self.coats_now().props.hit(o, d).map(|h| (h.0, Held::Prop(h.1)));
        let rows = props.rows.iter().enumerate().filter(|(_, r)| !r.hidden).filter_map(|(i, r)| Some((placed::hit(&r.copies(s, &hills), o, d)?.0, Held::Row(i))));
        let woods = props.woods.iter().enumerate().filter(|(_, w)| !w.hidden).filter_map(|(i, w)| Some((placed::hit(&w.copies(s, &hills), o, d)?.0, Held::Wood(i))));
        if let Some((_, h)) = one.into_iter().chain(rows).chain(woods).filter(|h| h.0 < wall).min_by(|a, b| a.0.total_cmp(&b.0)) {
            return Some(h);
        }
        let (at, _) = on?;
        if let Some(i) = props.covers.iter().position(|c| !c.hidden && c.same(&Cover::new(at, c.mix), s, &hills)) {
            return Some(Held::Cover(i));
        }
        let (which, all): (Vec<usize>, Vec<placed::Copy>) = land::each(&props.lands).into_iter().unzip();
        let hill = placed::hit(&all, o, d).filter(|h| h.0 <= wall + 1e-3)?;
        Some(Held::Land(which[hill.2]))
    }

    /// Esc: nothing is picked any more, and the settings are the picture's.
    pub(super) fn let_go(&mut self) {
        if self.prop.is_some() || self.pick.is_some() || self.paint.is_some() {
            (self.prop, self.pick, self.paint, self.tab) = (None, None, None, 0);
        }
    }

    /// One to put there. A plant is turned some way or other, so that no two beside each other are the same; anything else
    /// faces whoever is looking.
    pub(super) fn new_prop(&self, kind: &str, at: Vec3) -> Prop {
        let new = Prop::new(kind, at);
        let to = (self.camera.eye - at).truncate();
        let turn = if new.grows() { self.coats.props.set.len() as f32 * 137.5 } else { to.x.atan2(-to.y).to_degrees() };
        Prop { turn: turn.rem_euclid(360.0).round(), ..new }
    }

    /// Something as it would stand there, before it's put down.
    pub(super) fn ghost(&self, ui: &egui::Ui, lens: &Lens, new: &Prop) {
        let at = new.stands();
        let mut all: Vec<(f32, [egui::Pos2; 3], Color32)> = crate::props::rough(&new.kind).into_iter().filter_map(|(t, c)| {
            let t = t.map(|v| at.transform_point3(v));
            let [a, b, d] = t.map(|v| lens.shows(v));
            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or(Vec3::Z);
            let light = 0.7 + 0.3 * n.dot(Vec3::new(0.35, -0.5, 0.8).normalize()).abs();
            let [r, g, b2] = c.map(|c| (c * light * 255.0).clamp(0.0, 255.0) as u8);
            Some((lens.depth((t[0] + t[1] + t[2]) / 3.0), [a?, b?, d?], Color32::from_rgb(r, g, b2)))
        }).collect();
        // (the furthest first: the nearer ones go over them)
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut mesh = egui::Mesh::default();
        for (_, corners, colour) in all {
            let first = mesh.vertices.len() as u32;
            corners.into_iter().for_each(|p| mesh.colored_vertex(p, colour));
            mesh.add_triangle(first, first + 1, first + 2);
        }
        ui.painter().add(mesh);
    }

    /// The handles of the prop that's picked.
    pub(super) fn handles_of(&self, lens: &Lens, space: egui::Rect, i: usize) -> Option<Handles> {
        let p = self.coats.props.set.get(i).filter(|p| !p.hidden)?;
        let foot = lens.shows(p.at)?;
        // how many points a metre is there
        let metre = lens.shows(p.at + lens.right.normalize_or(Vec3::X))?.distance(foot).max(1e-3);
        let ring = (0.35 * p.scale).max(LEAST_RING / metre);
        let at = p.stands();
        let mut all = egui::Rect::NOTHING;
        for v in crate::props::rough(&p.kind).iter().flat_map(|t| t.0) {
            if let Some(q) = lens.shows(at.transform_point3(v)) {
                all.extend_with(q);
            }
        }
        let all = if all.is_positive() { all } else { egui::Rect::from_center_size(foot, egui::Vec2::splat(20.0)) };
        // (always where it can be got at, however near one stands)
        let clear = self.clear(space).shrink(18.0);
        let size = clear.clamp(all.right_top() + egui::vec2(10.0, -10.0));
        Some(Handles { ring, foot, turn: lens.shows(p.at + front(p.turn) * ring).filter(|q| clear.contains(*q)), size })
    }

    /// What would be taken hold of there.
    pub(super) fn handle_at(&self, lens: &Lens, space: egui::Rect, p: egui::Pos2) -> Option<PropClick> {
        let Some(Held::Prop(i)) = self.prop else { return None };
        let h = self.handles_of(lens, space, i)?;
        if h.size.distance(p) < REACH {
            return Some(PropClick::Size(i, [self.coats.props.set[i].scale, h.size.distance(h.foot).max(1.0)]));
        }
        h.turn.filter(|t| t.distance(p) < REACH).map(|_| PropClick::Turn(i))
    }

    /// The handle that's held follows the pointer. (Shift: by 15 degrees, or tenths of its size.)
    pub(super) fn pull_handle(&mut self, lens: &Lens, p: egui::Pos2, even: bool) {
        let to = |v: f32, step: f32| if even { (v / step).round() * step } else { v };
        let was = match self.prop_click {
            PropClick::Turn(i) | PropClick::Size(i, _) => self.coats.props.set.get(i).cloned().map(|p| (i, p)),
            _ => None,
        };
        let Some((i, was)) = was else { return };
        let mut new = was.clone();
        match self.prop_click {
            PropClick::Turn(_) => {
                let (o, d) = lens.ray_from(p);
                let t = (was.at.z - o.z) / d.z;
                // (looking along the ground there's no telling: it stays as it is)
                if d.z.abs() > 1e-3 && t > 0.0 {
                    let way = (o + d * t - was.at).truncate();
                    if way.length() > 1e-3 {
                        new.turn = to(way.x.atan2(-way.y).to_degrees(), 15.0).round().rem_euclid(360.0);
                    }
                }
            }
            PropClick::Size(_, [scale, far]) => {
                if let Some(foot) = lens.shows(was.at) {
                    new.scale = to(scale * foot.distance(p) / far, 0.1).clamp(*SIZES.start(), *SIZES.end());
                }
            }
            _ => {}
        }
        if new != was {
            self.coats.props.set[i] = new;
            self.touch(true);
        }
    }

    pub(super) fn draw_handles(&self, ui: &egui::Ui, h: &Handles) {
        let knob = |p: egui::Pos2| ui.painter().circle(p, 8.0, style::SUN, Stroke::new(2.0, style::NIGHT));
        if let Some(t) = h.turn {
            knob(t);
            // (an arrow going round)
            let arc: Vec<_> = (0..=8).map(|i| (i as f32 * 0.55 - 0.6).sin_cos()).map(|(s, c)| t + egui::vec2(c, s) * 3.6).collect();
            ui.painter().add(egui::Shape::line(arc, Stroke::new(1.5, style::NIGHT)));
        }
        let square = egui::Rect::from_center_size(h.size, egui::Vec2::splat(15.0));
        ui.painter().rect(square, 3.0, style::SUN, Stroke::new(2.0, style::NIGHT), egui::StrokeKind::Middle);
        ui.painter().line_segment([h.size + egui::vec2(-3.5, 3.5), h.size + egui::vec2(3.5, -3.5)], Stroke::new(1.5, style::NIGHT));
    }

    /// Is a click for picking something now?
    pub(super) fn choosing(&self) -> bool {
        self.click == Click::Look && !self.armed_for_click() && !self.arranging()
    }
}
