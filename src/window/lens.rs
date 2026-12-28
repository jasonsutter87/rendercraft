//! Where things are in the picture on the screen, and moving the camera by hand.

use crate::trace::{Camera, Frame};
use eframe::egui;
use glam::{Quat, Vec3};

/// Where things are in the picture on the screen.
pub(super) struct Lens {
    pub(super) eye: Vec3,
    pub(super) fwd: Vec3,
    /// across and up, as far as half the picture's height is
    pub(super) right: Vec3,
    pub(super) up: Vec3,
    pub(super) flat: bool,
    middle: egui::Pos2,
    half: f32,
}

impl Lens {
    pub(super) fn of(c: &Camera, space: egui::Rect, taller: f32) -> Lens {
        let f = c.frame(1.0);
        Lens { eye: f.eye, fwd: f.fwd, right: f.right * taller, up: f.up * taller, flat: f.flat, middle: space.center(), half: (space.height() * 0.5).max(1.0) }
    }

    fn frame(&self) -> Frame {
        Frame { eye: self.eye, fwd: self.fwd, right: self.right, up: self.up, flat: self.flat }
    }

    /// Where the ray through a point on the screen starts, and which way it goes.
    pub(super) fn ray_from(&self, p: egui::Pos2) -> (Vec3, Vec3) {
        let d = (p - self.middle) / self.half;
        self.frame().ray(d.x, -d.y)
    }

    /// How far in front a point is, as the lens is focused.
    pub(super) fn depth(&self, p: Vec3) -> f32 {
        self.frame().depth(p)
    }

    pub(super) fn ray(&self, p: egui::Pos2) -> Vec3 {
        self.ray_from(p).1
    }

    /// None behind the camera.
    pub(super) fn shows(&self, p: Vec3) -> Option<egui::Pos2> {
        let (x, y, far) = self.frame().place(p)?;
        (far > 0.05).then(|| self.middle + egui::vec2(x, -y) * self.half)
    }

    pub(super) fn covers(&self, lo: Vec3, hi: Vec3) -> Option<egui::Rect> {
        let mut r = egui::Rect::NOTHING;
        for i in 0..8 {
            r.extend_with(self.shows(Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z }))?);
        }
        Some(r)
    }
}

/// The largest picture of shape `aspect` in a space, and how many times taller than it the space is.
pub(super) fn framed(space: egui::Vec2, aspect: f32) -> (egui::Vec2, f32) {
    let w = space.x.min(space.y * aspect).max(1.0);
    (egui::vec2(w, w / aspect), (space.y * aspect / w).max(1.0))
}

/// The lines at a third and two thirds of what will be saved: two down and two across.
pub(super) fn thirds(frame: egui::Rect) -> [[egui::Pos2; 2]; 4] {
    let at = |part: f32| frame.min + frame.size() * part;
    let (a, b) = (at(1.0 / 3.0), at(2.0 / 3.0));
    let down = |x: f32| [egui::pos2(x, frame.top()), egui::pos2(x, frame.bottom())];
    let across = |y: f32| [egui::pos2(frame.left(), y), egui::pos2(frame.right(), y)];
    [down(a.x), down(b.x), across(a.y), across(b.y)]
}

/// Closer than this to what it looks at, the camera is a person in a room, who turns their head; further off, it goes round.
const IN_A_ROOM: f32 = 6.0;
/// What a press of a key is worth, as a part of the picture's height dragged.
const A_PRESS: f32 = 0.08;

/// `drag`: across and down, in heights of the picture. What's under the pointer follows it.
pub(super) fn turn(c: &mut Camera, drag: [f32; 2]) {
    let away = c.eye.distance(c.target);
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    let right = fwd.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let head = away < IN_A_ROOM;
    let (across, up) = if head { (drag[0], drag[1]) } else { (-drag[0] * 4.0, -drag[1] * 4.0) };
    let by = c.fov.to_radians();
    // (not past straight up or down)
    let now = fwd.z.clamp(-1.0, 1.0).asin();
    let pitch = (now + up * by).clamp(-1.5, 1.5) - now;
    let to = Quat::from_rotation_z(across * by) * (Quat::from_axis_angle(right, pitch) * fwd);
    if head {
        c.target = c.eye + to * away;
    } else {
        c.eye = c.target - to * away;
    }
}

pub(super) fn step(c: &mut Camera, drag: [f32; 2]) {
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    let right = fwd.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    let tall = c.eye.distance(c.target) * 2.0 * (c.fov.to_radians() * 0.5).tan();
    let by = (right * -drag[0] + right.cross(fwd) * drag[1]) * tall;
    (c.eye, c.target) = (c.eye + by, c.target + by);
}

/// What the keys do, as far as a drag would: the arrows look round (with shift they step aside), + and - walk.
pub(super) fn by_keys(c: &mut Camera, i: &egui::InputState) -> bool {
    use egui::Key;
    if i.modifiers.command {
        return false;
    }
    let by = |a, b| i.num_presses(a) as f32 - i.num_presses(b) as f32;
    let way = [by(Key::ArrowLeft, Key::ArrowRight), by(Key::ArrowUp, Key::ArrowDown)].map(|n| n * A_PRESS);
    let on = (by(Key::Plus, Key::Minus) + i.num_presses(Key::Equals) as f32) * A_PRESS;
    if way != [0.0; 2] {
        if i.modifiers.shift { step(c, way) } else { turn(c, way) }
    }
    if on != 0.0 {
        walk(c, on);
    }
    way != [0.0; 2] || on != 0.0
}

/// Toward what it looks at, by a part of the way there.
pub(super) fn walk(c: &mut Camera, part: f32) {
    let fwd = (c.target - c.eye).normalize_or(Vec3::Y);
    c.eye += fwd * c.eye.distance(c.target).max(1.0) * part;
    if (c.target - c.eye).dot(fwd) < 0.5 {
        c.target = c.eye + fwd * 0.5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thirds_are_of_what_will_be_saved_whatever_its_shape() {
        let space = egui::vec2(900.0, 600.0);
        for aspect in [16.0 / 9.0, 1.0, 9.0 / 16.0, 3.0] {
            let frame = egui::Rect::from_center_size(egui::pos2(450.0, 300.0), framed(space, aspect).0);
            let [left, right, top, bottom] = thirds(frame);
            for (line, part) in [(left, 1.0 / 3.0), (right, 2.0 / 3.0)] {
                assert!(line[0].x == line[1].x && (line[0].x - (frame.left() + frame.width() * part)).abs() < 0.01, "{aspect}");
                assert_eq!([line[0].y, line[1].y], [frame.top(), frame.bottom()]);
            }
            for (line, part) in [(top, 1.0 / 3.0), (bottom, 2.0 / 3.0)] {
                assert!(line[0].y == line[1].y && (line[0].y - (frame.top() + frame.height() * part)).abs() < 0.01, "{aspect}");
                assert_eq!([line[0].x, line[1].x], [frame.left(), frame.right()]);
            }
        }
    }

    fn camera(away: f32) -> Camera {
        Camera { eye: Vec3::new(0.0, -away, 1.5), target: Vec3::new(0.0, 0.0, 1.5), fov: 45.0, lens: 0.0, focus: None, shape: Default::default(), cut: None }
    }

    #[test]
    fn dragging_turns_the_head_in_a_room_and_goes_round_a_house() {
        // to the right: what's on the left comes into view
        let mut c = camera(3.0);
        turn(&mut c, [0.5, 0.0]);
        assert!(c.eye == camera(3.0).eye && c.target.x < -0.5 && (c.eye.distance(c.target) - 3.0).abs() < 1e-4);
        let mut c = camera(20.0);
        turn(&mut c, [0.1, 0.0]);
        assert!(c.target == camera(20.0).target && c.eye.x < -1.0 && (c.eye.distance(c.target) - 20.0).abs() < 1e-3);
        for _ in 0..50 {
            turn(&mut c, [0.0, 0.3]);
        }
        assert!(c.eye.is_finite() && (c.eye.distance(c.target) - 20.0).abs() < 1e-2);
    }

    #[test]
    fn the_frame_is_the_picture_that_is_saved() {
        let (f, taller) = framed(egui::vec2(800.0, 900.0), 16.0 / 9.0);
        assert_eq!((f, taller), (egui::vec2(800.0, 450.0), 2.0));
        let (f, taller) = framed(egui::vec2(3200.0, 900.0), 16.0 / 9.0);
        assert_eq!((f, taller), (egui::vec2(1600.0, 900.0), 1.0));
    }

    #[test]
    fn walking_in_never_turns_the_camera_round() {
        let mut c = camera(3.0);
        for _ in 0..200 {
            walk(&mut c, 0.1);
        }
        assert!((c.target - c.eye).normalize().y > 0.999 && c.eye.y > 3.0);
        let mut c = camera(3.0);
        step(&mut c, [0.5, 0.0]);
        assert!(c.eye.x < 0.0 && c.eye.x == c.target.x);
    }
}
