//! That the window can be used without a mouse, and without seeing it.

use super::*;
use crate::studio::Plain;
use egui::{accesskit, Event, Key, Modifiers, Role};
use std::path::Path;

const SCREEN: egui::Rect = egui::Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(900.0, 900.0) };

fn app(ctx: &egui::Context) -> App {
    style::dress(ctx);
    ctx.enable_accesskit();
    // (nobody is at the other end: what's asked goes nowhere)
    let mut app = App::new(ctx, std::sync::mpsc::channel().0, std::sync::mpsc::channel().1);
    let m = crate::model::open(Path::new("scene/room.sketchcraft")).unwrap();
    app.camera = sketchcraft::render::camera_for(&m, &sketchcraft::render::RenderOpts { view: m.views[0].name.clone(), ..Default::default() }).into();
    (app.views, app.small, app.name) = (vec![("Sofa".into(), app.camera.clone())], vec![None], Some("Room".into()));
    app.model = Some(Plain::of(crate::build::scene(&crate::model::read(&m, app.camera.eye.as_dvec3()))));
    app
}

fn press(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![Event::ModifiersChanged(modifiers), Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
}

/// Shows it, and gives what a screen reader is told.
fn show(ctx: &egui::Context, events: Vec<Event>, what: impl FnMut(&mut egui::Ui)) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() }, what);
    // (nothing is painted here, so nobody takes the textures)
    out.textures_delta.clear();
    out.platform_output.accesskit_update.map(|u| u.nodes).unwrap_or_default()
}

#[test]
fn everything_that_can_be_used_has_a_name() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.roofless = true;
    app.add_own(crate::trace::Own::new(Vec3::ONE, Default::default()));
    let mut seen = 0;
    let mut check = |page: &str, nodes: Vec<(accesskit::NodeId, accesskit::Node)>| {
        for (_, n) in nodes {
            if matches!(n.role(), Role::Button | Role::Switch | Role::RadioButton | Role::CheckBox | Role::Tab | Role::Slider | Role::ComboBox | Role::SpinButton | Role::TextInput | Role::Image | Role::ProgressIndicator) {
                assert!(n.label().is_some_and(|l| !l.trim().is_empty()) || !n.labelled_by().is_empty(), "on the {page} page: {n:?}");
                seen += 1;
            }
        }
    };
    app.coats.props.set.push(crate::props::Prop::new("sofa", Vec3::ONE));
    app.coats.props.lawns.push(crate::props::Lawn::new(Vec3::ZERO, Vec3::ONE));
    app.prop = Some(scene_list::Held::Prop(0));
    app.coats.props.covers.push(crate::cover::Cover::new(Vec3::ZERO, crate::cover::Mix::Lawn));
    app.coats.props.rows.push(crate::rows::Row::new(&["hedge"]));
    app.coats.props.lands.push(crate::land::Land::new(crate::land::Form::Hill, Vec3::X * 90.0));
    for page in ["welcome", "top", "scene", "lights", "props", "film", "timeline", "picture", "saving", "library", "whole"] {
        app.tab = match page { "lights" => 1, "props" => 3, _ => 0 };
        app.reel.on = page == "film" || page == "timeline";
        app.note = match page {
            "scene" => Some(Note::Saved("a.png".into())),
            "welcome" | "lights" => Some(Note::Trouble("no room on the disk".into())),
            _ => None,
        };
        app.progress = (page == "saving").then(|| (3, 10, Instant::now()));
        for _ in 0..2 {
            let nodes = show(&ctx, vec![], |ui| match page {
                "welcome" => app.welcome(ui),
                "top" => app.top(ui),
                "timeline" => app.timeline(ui),
                "picture" => app.stage(ui),
                "saving" => app.finish(ui),
                "library" => app.library(ui),
                "whole" => _ = app.whole(ui),
                _ => app.side(ui),
            });
            check(page, nodes);
        }
    }
    assert!(seen > 80, "{seen}");
}

#[test]
fn a_package_is_never_offered_to_update_itself() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.update = Update::Packaged("9.0.0".into(), crate::update::Package::Deb);
    let nodes = show(&ctx, vec![], |ui| app.newer(ui));
    let buttons: Vec<_> = nodes.iter().filter(|(_, n)| n.role() == Role::Button).filter_map(|(_, n)| n.label()).collect();
    assert_eq!(buttons, ["Get the new version"]);
}

#[test]
fn the_picture_is_looked_round_and_lit_from_the_keyboard() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let keys = |app: &mut App, e| _ = show(&ctx, e, |ui| app.stage(ui));
    keys(&mut app, vec![]);
    let start = app.camera.clone();
    // the arrows are nothing to it until it's their turn
    keys(&mut app, press(Key::ArrowLeft, Modifiers::NONE));
    assert!(app.camera == start);
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    keys(&mut app, vec![]);
    keys(&mut app, press(Key::ArrowLeft, Modifiers::NONE));
    assert!(app.camera.eye == start.eye && app.camera.target != start.target);
    keys(&mut app, press(Key::ArrowRight, Modifiers::NONE));
    assert!(app.camera.target.distance(start.target) < 1e-3, "and it's still at the picture");
    keys(&mut app, press(Key::ArrowLeft, Modifiers::SHIFT));
    assert!(app.camera.eye.distance(start.eye) > 0.01);
    keys(&mut app, press(Key::ArrowRight, Modifiers::SHIFT));
    keys(&mut app, press(Key::Plus, Modifiers::NONE));
    assert!(app.camera.eye.distance(app.camera.target) < start.eye.distance(start.target));
    // the mouse doesn't bring the keys along with it
    ctx.memory_mut(|m| m.surrender_focus(stage::stage_id()));
    let at = egui::pos2(300.0, 300.0);
    for pressed in [true, false] {
        keys(&mut app, vec![Event::PointerMoved(at), Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
    }
    assert!(!ctx.memory(|m| m.has_focus(stage::stage_id())));
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    keys(&mut app, vec![]);
    // a new light goes where the middle of the picture is
    app.click = lights::Click::Add;
    keys(&mut app, press(Key::Enter, Modifiers::NONE));
    assert!(app.dials.own.len() == 1 && app.click == lights::Click::Look);
}

#[test]
fn a_prop_is_put_down_picked_and_dragged() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.tab = 3;
    let look = |app: &mut App, e| _ = show(&ctx, e, |ui| app.stage(ui));
    look(&mut app, vec![]);
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    look(&mut app, vec![]);
    // looking down at the floor, from the keyboard: it goes where the middle of the picture is
    let (from, way) = (app.camera.eye, (app.camera.target - app.camera.eye).with_z(0.0).normalize());
    app.camera.target = from + way * 1.5 - Vec3::Z * from.z.max(0.5);
    app.prop_click = props::PropClick::New("sofa".into());
    look(&mut app, press(Key::Enter, Modifiers::NONE));
    assert!(app.coats.props.set.len() == 1 && app.prop == Some(scene_list::Held::Prop(0)) && app.prop_click == props::PropClick::Pick, "{:?}", app.coats.props);
    let first = app.coats.props.set[0].clone();
    assert!(first.at.is_finite() && first.at.z < from.z);
    // dragged with the mouse, it moves and the camera doesn't
    let camera = app.camera.clone();
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let middle = SCREEN.center();
    look(&mut app, vec![Event::PointerMoved(middle)]);
    look(&mut app, vec![button(middle, true)]);
    for i in 1..=6 {
        look(&mut app, vec![Event::PointerMoved(middle + egui::vec2(12.0 * i as f32, 0.0))]);
    }
    look(&mut app, vec![button(middle + egui::vec2(72.0, 0.0), false)]);
    look(&mut app, vec![]);
    assert!(app.coats.props.set[0].at.distance(first.at) > 0.02, "it wasn't moved");
    assert!(app.camera == camera, "the camera moved too");
    assert!(app.prop_click == props::PropClick::Pick);
    // and it's kept with the model's other settings
    assert!(app.setup().coats.props == app.coats.props);
}

#[test]
fn a_row_is_planted_with_clicks_from_place_to_place() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.tab = 3;
    let look = |app: &mut App, e| _ = show(&ctx, e, |ui| app.stage(ui));
    look(&mut app, vec![]);
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    look(&mut app, vec![]);
    app.coats.props.rows.push(crate::rows::Row { spacing: 0.4, size: 0.2, ..crate::rows::Row::new(&["shrub"]) });
    app.prop_click = props::PropClick::Path(0);
    let (from, way) = (app.camera.eye, (app.camera.target - app.camera.eye).with_z(0.0).normalize());
    for far in [1.0, 2.0, 2.6] {
        app.camera.target = from + way * far - Vec3::Z * from.z.max(0.5);
        look(&mut app, press(Key::Enter, Modifiers::NONE));
    }
    let row = app.coats.props.rows[0].clone();
    assert!(row.path.len() == 3 && row.path[0] != row.path[2] && app.prop_click == props::PropClick::Path(0));
    assert!(row.copies(app.seen().unwrap(), &[]).len() > 1);
    look(&mut app, press(Key::Escape, Modifiers::NONE));
    assert!(app.prop_click == props::PropClick::Pick, "Esc didn't stop it");
    // and it's kept with the model's other settings
    assert!(app.setup().coats.props.rows == [row]);
}

#[test]
fn a_hill_is_put_down_and_what_stood_there_stands_on_it() {
    use crate::land::Form;
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.tab = 3;
    let look = |app: &mut App, e| _ = show(&ctx, e, |ui| app.stage(ui));
    look(&mut app, vec![]);
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    look(&mut app, vec![]);
    // (out on the open ground, beside the model)
    let (_, hi) = app.seen().unwrap().extent();
    app.camera.eye = hi + Vec3::new(30.0, 30.0, 20.0);
    app.camera.target = app.camera.eye + Vec3::new(0.2, 0.1, -1.0);
    for click in [props::PropClick::New("shrub".into()), props::PropClick::Land(Form::Hill)] {
        app.prop_click = click;
        look(&mut app, press(Key::Enter, Modifiers::NONE));
    }
    let (props, ground) = (app.coats.props.clone(), app.coats.props.lands[0].at.z);
    assert!(props.lands.len() == 1 && app.prop_click == props::PropClick::Pick);
    assert!(props.set[0].at.z > ground + 5.0, "the shrub is in the hill: {props:?}");
    // and it's kept with the model's other settings
    assert!(app.setup().coats.props == props);
}

/// Words typed in the library, Enter, and Enter again in the picture: it's there, and no mouse was needed.
#[test]
fn anything_in_the_library_is_found_and_put_down_from_the_keyboard() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let (from, way) = (app.camera.eye, (app.camera.target - app.camera.eye).with_z(0.0).normalize());
    app.camera.target = from + way * 1.5 - Vec3::Z * from.z.max(0.5);
    let both = |app: &mut App, e| show(&ctx, e, |ui| {
        app.stage(ui);
        app.shelf_keys(ui.ctx());
        let at = egui::Rect::from_min_max(egui::pos2(0.0, 700.0), SCREEN.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(at), |ui| app.library(ui));
    });
    both(&mut app, vec![]);
    let pick = |app: &mut App, words: &str| {
        app.open_library();
        both(app, vec![]);
        let nodes = both(app, vec![]);
        assert!(nodes.iter().filter(|(_, n)| n.role() == Role::Button).all(|(_, n)| n.label().is_some_and(|l| !l.is_empty())));
        both(app, vec![Event::Text(words.into())]);
        both(app, press(Key::Enter, Modifiers::NONE));
        for _ in 0..2 {
            both(app, vec![]);
        }
        both(app, press(Key::Enter, Modifiers::NONE));
        both(app, vec![]);
    };
    pick(&mut app, "sofa");
    assert!(app.coats.props.set.len() == 1 && app.coats.props.set[0].kind == "sofa" && app.tab == 3);
    pick(&mut app, "meadow");
    assert!(app.coats.props.covers.len() == 1);
    pick(&mut app, "volc");
    assert!(app.coats.props.lands.len() == 1);
    pick(&mut app, "walnut");
    assert!(app.tab == 2 && app.mat_put.is_none() && app.coats.set.len() == 1, "{:?}", app.coats.set);
    // nothing by that name: nothing is taken, and Esc goes back to the picture
    let before = app.prop_click.clone();
    app.open_library();
    both(&mut app, vec![]);
    both(&mut app, vec![Event::Text("zzz".into())]);
    both(&mut app, press(Key::Escape, Modifiers::NONE));
    for _ in 0..3 {
        both(&mut app, vec![]);
    }
    assert!(app.prop_click == before && ctx.memory(|m| m.has_focus(stage::stage_id())));
}

/// What's picked goes with Delete or Backspace, but not while something is typed, and not when one doesn't see that it's picked.
#[test]
fn what_is_picked_is_taken_away_by_key() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let whole = |app: &mut App, e: Vec<Event>| _ = show(&ctx, e, |ui| {
        app.panel_keys(ui.ctx());
        app.whole(ui);
    });
    for x in 0..3 {
        app.coats.props.set.push(crate::props::Prop::new("shrub", Vec3::X * x as f32));
    }
    let left = |app: &App| app.coats.props.set.iter().map(|p| p.at.x).collect::<Vec<_>>();
    whole(&mut app, vec![]);
    // nothing picked
    app.tab = 3;
    whole(&mut app, press(Key::Backspace, Modifiers::NONE));
    assert_eq!(left(&app), [0.0, 1.0, 2.0]);
    app.prop = Some(scene_list::Held::Prop(1));
    // on another page
    app.tab = 0;
    whole(&mut app, press(Key::Backspace, Modifiers::NONE));
    assert_eq!(left(&app), [0.0, 1.0, 2.0]);
    app.tab = 3;
    // typing in the library
    app.open_library();
    whole(&mut app, vec![]);
    whole(&mut app, vec![Event::Text("ab".into())]);
    whole(&mut app, press(Key::Backspace, Modifiers::NONE));
    assert_eq!(left(&app), [0.0, 1.0, 2.0]);
    ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
    whole(&mut app, vec![]);
    whole(&mut app, press(Key::Backspace, Modifiers::NONE));
    assert_eq!((left(&app), app.prop), (vec![0.0, 2.0], None));
    app.prop = Some(scene_list::Held::Prop(0));
    whole(&mut app, press(Key::Delete, Modifiers::NONE));
    assert_eq!(left(&app), [2.0]);
}

/// The whole window: the keys for the panels, which aren't for when something is typed; and what floats keeps clicks to itself.
#[test]
fn panels_are_hidden_by_key_and_what_floats_is_not_the_picture() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let whole = |app: &mut App, e: Vec<Event>| _ = show(&ctx, e, |ui| {
        app.panel_keys(ui.ctx());
        app.whole(ui);
    });
    let at = |app: &App| (app.desk.strip, app.desk.side);
    whole(&mut app, vec![]);
    assert_eq!(at(&app), (true, true));
    for (key, then) in [(Key::L, (false, true)), (Key::S, (false, false)), (Key::H, (true, true)), (Key::H, (false, false)), (Key::L, (true, false)), (Key::S, (true, true))] {
        whole(&mut app, press(key, Modifiers::NONE));
        assert_eq!(at(&app), then, "{key:?}");
        whole(&mut app, press(key, Modifiers::COMMAND));
        assert_eq!(at(&app), then, "with ⌘ it's something else");
    }
    // R goes round what one can look at, and what's saved is painted or not
    let mut seen = vec![(app.looks_at(), app.post.watercolor)];
    for _ in 0..3 {
        whole(&mut app, press(Key::R, Modifiers::NONE));
        seen.push((app.looks_at(), app.post.watercolor));
    }
    assert_eq!(seen, [(0, false), (1, true), (2, true), (0, false)]);
    // typed in the library, they are letters
    whole(&mut app, press(Key::Slash, Modifiers::NONE));
    whole(&mut app, vec![]);
    whole(&mut app, press(Key::S, Modifiers::NONE));
    assert_eq!(at(&app), (true, true));
    whole(&mut app, press(Key::Escape, Modifiers::NONE));
    // a drag over the settings or the strip doesn't turn the camera, and one over the picture does
    let spots = app.spots(SCREEN);
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for (r, turns) in [(spots.side.unwrap(), false), (spots.strip.unwrap(), false), (spots.top, false), (spots.free, true)] {
        let (camera, from) = (app.camera.clone(), if turns { r.center() } else { r.left_center() + egui::vec2(6.0, 0.0) });
        whole(&mut app, vec![Event::PointerMoved(from)]);
        whole(&mut app, vec![button(from, true)]);
        for i in 1..5 {
            whole(&mut app, vec![Event::PointerMoved(from + egui::vec2(0.0, 9.0 * i as f32))]);
        }
        whole(&mut app, vec![button(from + egui::vec2(0.0, 36.0), false)]);
        whole(&mut app, vec![]);
        assert_eq!(app.camera != camera, turns, "{r:?}");
    }
}

/// Something too wide moves the whole panel over, and its margin is gone (as "Save this view" did).
#[test]
fn everything_beside_the_picture_keeps_to_the_margins() {
    let mut out = vec![];
    for tab in 0..4 {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        app.tab = tab;
        app.mine = vec![("Mine".into(), app.camera.clone()), ("A view with a very long name that goes on and on and on".into(), app.camera.clone())];
        app.coats.props.set = vec![crate::props::Prop::new("woman", Vec3::ONE); 9];
        app.coats.props.lands.push(crate::land::Land::new(crate::land::Form::Hill, Vec3::X * 200.0));
        app.prop = Some(scene_list::Held::Prop(0));
        app.loc_open = Some(true);
        ctx.all_styles_mut(|s| s.animation_time = 0.0);
        let side = |app: &mut App, e: Vec<Event>| show(&ctx, e, |ui| _ = egui::Panel::right("side").resizable(false).exact_size(style::WIDE + 2.0 * EDGE).frame(egui::Frame::NONE).show(ui, |ui| app.side(ui)));
        side(&mut app, vec![]);
        // (what's folded is unfolded)
        for name in ["Save several views", "Ready-made"] {
            let nodes = side(&mut app, vec![]);
            if let Some((id, _)) = nodes.iter().find(|(_, n)| n.label() == Some(name)) {
                side(&mut app, vec![Event::AccessKitActionRequest(accesskit::ActionRequest { action: accesskit::Action::Click, target_tree: accesskit::TreeId::ROOT, target_node: *id, data: None })]);
            }
        }
        side(&mut app, vec![]);
        let (left, right) = (f64::from(SCREEN.right() - EDGE - style::WIDE), f64::from(SCREEN.right() - EDGE));
        let mut seen = 0;
        for (_, n) in side(&mut app, vec![]) {
            let Some(b) = n.bounds().filter(|_| matches!(n.role(), Role::Button | Role::Switch | Role::RadioButton | Role::CheckBox | Role::Tab | Role::Slider | Role::ComboBox | Role::SpinButton | Role::TextInput | Role::Label)) else { continue };
            // (a word that can be pressed has some air round it: 1 is for rounding)
            if b.x0 < left - 1.0 || b.x1 > right + 1.0 {
                out.push(format!("tab {tab}: {:?} {:?} is at {}..{}, not in {left}..{right}", n.role(), n.label().or(n.value()), b.x0, b.x1));
            }
            seen += 1;
        }
        assert!(seen > 10, "tab {tab}: only {seen}");
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// One tree among fifty: found by typing, picked, hidden, moved, made another of and taken away, all from the list.
#[test]
fn one_among_many_is_found_hidden_and_moved_from_the_list() {
    use scene_list::Held;
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.coats.props.set = (0..50).map(|i| crate::props::Prop::new("tree-pine", Vec3::X * i as f32 * 3.0)).collect();
    app.tab = 3;
    let page = |app: &mut App, e: Vec<Event>| show(&ctx, e, |ui| app.props_page(ui));
    // presses the one that's called this, as a screen reader does
    let press_on = |app: &mut App, name: &str| {
        let nodes = page(app, vec![]);
        let id = nodes.iter().find(|(_, n)| n.label() == Some(name)).unwrap_or_else(|| panic!("no {name}")).0;
        page(app, vec![Event::AccessKitActionRequest(accesskit::ActionRequest { action: accesskit::Action::Click, target_tree: accesskit::TreeId::ROOT, target_node: id, data: None })]);
        page(app, vec![]);
    };
    app.scene_find = "pine 37".into();
    let nodes = page(&mut app, vec![]);
    assert!(nodes.iter().filter(|(_, n)| n.label().is_some_and(|l| l.starts_with("Hide "))).count() == 1);
    press_on(&mut app, "Pine 37");
    assert!(app.prop == Some(Held::Prop(36)));
    press_on(&mut app, "Hide Pine 37");
    assert!(app.coats.props.set[36].hidden && app.coats.props.copies(app.seen().unwrap()).len() == 49);
    press_on(&mut app, "Show Pine 37");
    assert!(app.coats.props.copies(app.seen().unwrap()).len() == 50);
    // its place is there to be typed
    let nodes = page(&mut app, vec![]);
    assert!(["x", "y", "z", "Turn", "Size"].iter().all(|l| nodes.iter().any(|(_, n)| n.role() == Role::SpinButton && n.label() == Some(l))));
    press_on(&mut app, "Duplicate");
    assert!(app.coats.props.set.len() == 51 && app.prop == Some(Held::Prop(50)) && app.coats.props.set[50].at.x == 109.0);
    app.scene_find.clear();
    press_on(&mut app, "Remove");
    assert!(app.coats.props.set.len() == 50 && app.prop.is_none());
}

#[test]
fn every_kind_of_thing_in_the_list_is_hidden_doubled_and_removed() {
    use scene_list::Held;
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let p = &mut app.coats.props;
    p.set.push(crate::props::Prop::new("sofa", Vec3::ONE));
    p.rows.push(crate::rows::Row { path: vec![Vec3::ZERO, Vec3::X * 4.0], ..crate::rows::Row::new(&["hedge"]) });
    p.lawns.push(crate::props::Lawn::new(Vec3::new(50.0, 50.0, 0.0), Vec3::new(60.0, 60.0, 0.0)));
    p.lands.push(crate::land::Land::new(crate::land::Form::Hill, Vec3::X * 200.0));
    app.add_own(crate::trace::Own::new(Vec3::ONE, Default::default()));
    let kinds = [Held::Prop(0), Held::Row(0), Held::Lawn(0), Held::Land(0), Held::Lamp(0)];
    assert!(app.all_held().iter().map(|h| h.0).eq(kinds));
    let drawn = |app: &App| app.coats.props.copies(app.seen().unwrap()).len();
    for h in kinds {
        app.prop = Some(h);
        app.tab = 3;
        for (_, n) in show(&ctx, vec![], |ui| app.props_page(ui)) {
            if matches!(n.role(), Role::Button | Role::CheckBox | Role::Slider | Role::SpinButton | Role::TextInput) {
                assert!(n.label().is_some_and(|l| !l.trim().is_empty()) || !n.labelled_by().is_empty(), "{h:?}: {n:?}");
            }
        }
        let before = drawn(&app);
        app.hide(h, true);
        assert!(if h == Held::Lamp(0) { !app.dials.own[0].dial.on } else { drawn(&app) < before }, "{h:?} isn't hidden");
        app.hide(h, false);
        assert_eq!(drawn(&app), before);
        app.duplicate(h);
        assert!(app.all_held().len() == 6 && app.prop != Some(h) && app.setup().coats.props.sane());
        let new = app.prop.unwrap();
        app.remove_held(new);
        assert!(app.all_held().len() == 5 && app.prop.is_none());
    }
    kinds.into_iter().for_each(|h| app.remove_held(h));
    assert!(app.all_held().is_empty() && app.coats.props == crate::props::Props::default());
}

#[test]
fn a_surface_is_covered_with_a_click_and_a_wall_is_not() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.tab = 3;
    let look = |app: &mut App, e| _ = show(&ctx, e, |ui| app.stage(ui));
    let click = |app: &mut App| {
        look(app, vec![]);
        ctx.memory_mut(|m| m.request_focus(stage::stage_id()));
        look(app, vec![]);
        look(app, press(Key::Enter, Modifiers::NONE));
    };
    use crate::cover::Mix;
    let (from, way) = (app.camera.eye, (app.camera.target - app.camera.eye).with_z(0.0).normalize());
    let (floor, wall) = (from + way * 1.5 - Vec3::Z * from.z.max(0.5), from + way);
    for (at, mix, some) in [(floor, Mix::Lawn, 1), (floor, Mix::Forest, 1), (wall, Mix::Lawn, 1)] {
        (app.camera.target, app.prop_click) = (at, props::PropClick::Cover(mix));
        click(&mut app);
        assert_eq!(app.coats.props.covers.len(), some);
        // (clicked again it's another mix; a wall is refused, and says so)
        assert!(app.coats.props.covers[0].mix == if at == floor { mix } else { Mix::Forest });
        assert_eq!(app.cover_trouble.is_some(), at == wall);
    }
}

#[test]
fn the_film_is_gone_along_from_the_keyboard() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    app.turn_film(true);
    let frame = |app: &mut App, e: Vec<Event>| show(&ctx, e, |ui| app.timeline(ui));
    let all = frame(&mut app, vec![]);
    let lane = all.iter().find(|n| n.1.label().is_some_and(|l| l.starts_with("Where in the film"))).unwrap().0;
    // (there with tab, as anyone would)
    let at_it = (0..20).any(|_| {
        frame(&mut app, press(Key::Tab, Modifiers::NONE));
        frame(&mut app, vec![]);
        ctx.memory(|m| m.focused()).is_some_and(|id| id.accesskit_id() == lane)
    });
    assert!(at_it);
    for _ in 0..3 {
        frame(&mut app, press(Key::ArrowRight, Modifiers::NONE));
    }
    assert!((app.reel.at - 0.3).abs() < 1e-3, "{}", app.reel.at);
    app.add_point(reel::Track::Camera);
    frame(&mut app, press(Key::End, Modifiers::NONE));
    assert_eq!(app.reel.at, app.reel.film.length);
    frame(&mut app, press(Key::ArrowDown, Modifiers::NONE));
    assert!((app.reel.at - 0.3).abs() < 1e-3, "{}", app.reel.at);
}

/// A layout that was kept before there was a size in it is still good.
#[test]
fn how_big_things_are_is_kept() {
    let old = r#"{"panels":[{"place":"First","at":null},{"place":"Hidden","at":null}]}"#;
    let mut d: Desk = serde_json::from_str(old).unwrap();
    assert!(d.zoom == 1.0 && crate::setup::Sane::sane(&d));
    d.zoom = 0.0;
    assert!(!crate::setup::Sane::sane(&d));
}

#[test]
#[ignore = "paints pages of the window to look at: set PAGES_OUT to a folder"]
fn pages_to_look_at() {
    let Ok(dir) = std::env::var("PAGES_OUT").map(std::path::PathBuf::from) else { return println!("no folder: not painted") };
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    ctx.set_theme(egui::Theme::Light);
    app.coats.props.set.push(crate::props::Prop::new("tree-pine", Vec3::X * 9.0));
    app.coats.props.lands.push(crate::land::Land::new(crate::land::Form::Mountain, Vec3::Y * 900.0));
    app.coats.props.rows.push(crate::rows::Row { path: vec![Vec3::X * 5.0, Vec3::X * 9.0], ..crate::rows::Row::new(&["hedge"]) });
    app.coats.props.set.extend((1..8).map(|i| crate::props::Prop::new("tree-birch", Vec3::Y * i as f32)));
    app.coats.props.set[3].hidden = true;
    app.prop = Some(scene_list::Held::Prop(2));
    app.tab = 3;
    paint::painted(&ctx, egui::vec2(330.0, 1900.0), 1.0, |ui| {
        egui::CentralPanel::default().show(ui, |ui| app.props_page(ui));
    }).save(dir.join("props.png")).unwrap();
    let ctx = egui::Context::default();
    let mut app = self::app(&ctx);
    ctx.set_theme(egui::Theme::Dark);
    app.mine = vec![("From the door".into(), app.camera.clone())];
    let wide = style::WIDE + 2.0 * EDGE;
    paint::painted(&ctx, egui::vec2(wide + 60.0, 800.0), 2.0, |ui| _ = egui::Panel::right("side").resizable(false).exact_size(wide).show(ui, |ui| app.side(ui))).save(dir.join("side.png")).unwrap();
    // (each painting has to be given all the textures: a new one)
    let ctx = egui::Context::default();
    let mut app = self::app(&ctx);
    ctx.set_theme(egui::Theme::Light);
    paint::painted(&ctx, egui::vec2(1256.0, 170.0), 1.0, |ui| app.library(ui)).save(dir.join("library.png")).unwrap();
    for (name, size, theme, film) in [("whole", [1280.0, 800.0], egui::Theme::Dark, false), ("whole light", [1280.0, 800.0], egui::Theme::Light, false), ("video", [1280.0, 800.0], egui::Theme::Dark, true), ("small", [760.0, 480.0], egui::Theme::Dark, false), ("small video", [760.0, 480.0], egui::Theme::Light, true), ("hidden", [1000.0, 640.0], egui::Theme::Dark, false)] {
        let ctx = egui::Context::default();
        let mut app = self::app(&ctx);
        ctx.set_theme(theme);
        app.coats.props.set.push(crate::props::Prop::new("tree-pine", Vec3::X * 9.0));
        app.coats.props.lands.push(crate::land::Land::new(crate::land::Form::Mountain, Vec3::Y * 900.0));
        app.turn_film(film);
        app.prop_click = props::PropClick::New("tree-birch".into());
        (app.desk.side, app.desk.strip) = (name != "hidden", name != "hidden");
        if name == "whole light" {
            app.note = Some(Note::Saved("house.png".into()));
        }
        paint::painted(&ctx, size.into(), 1.0, |ui| _ = app.whole(ui)).save(dir.join(format!("{name}.png"))).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = self::app(&ctx);
    ctx.set_theme(egui::Theme::Light);
    app.ask_to_save_scene();
    paint::painted(&ctx, egui::vec2(700.0, 460.0), 1.0, |ui| app.scene_windows(ui.ctx())).save(dir.join("scene.png")).unwrap();
    let ctx = egui::Context::default();
    let mut app = self::app(&ctx);
    ctx.set_theme(egui::Theme::Light);
    app.ask_about_assistant();
    paint::painted(&ctx, egui::vec2(700.0, 560.0), 1.0, |ui| app.assistant_window(ui.ctx())).save(dir.join("assistant.png")).unwrap();
}
