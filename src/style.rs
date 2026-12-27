//! How the window looks: the brand's colours (brand/tokens), its type, and the controls egui has no nice ones of.

use eframe::egui::{self, epaint::Shadow, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextStyle, TextureHandle, TextureOptions, Theme, Ui, Vec2, WidgetInfo, Role};
use std::sync::Arc;

/// The controls' width, inside the panel.
pub const WIDE: f32 = 248.0;
pub const SUN: Color32 = Color32::from_rgb(255, 201, 77);
pub const NIGHT: Color32 = Color32::from_rgb(24, 34, 46);
const ROUND: CornerRadius = CornerRadius::same(4);

#[derive(Clone, Copy)]
pub struct Colours {
    pub brand: Color32,
    pub brand_hover: Color32,
    pub on_brand: Color32,
    pub surface: Color32,
    pub bg: Color32,
    pub panel: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub border: Color32,
    pub control: Color32,
    pub good: Color32,
    pub bad: Color32,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub(crate) const LIGHT: Colours = Colours { brand: hex(0x2B55A0), brand_hover: hex(0x214484), on_brand: hex(0xFFFFFF), surface: hex(0xFFFFFF), bg: hex(0xEDF0F3), panel: hex(0xF7F9FA), text: hex(0x18222E), muted: hex(0x516070), border: hex(0xD3DAE1), control: hex(0x7B8998), good: hex(0x1F6B45), bad: hex(0xB3261E) };
pub(crate) const DARK: Colours = Colours { brand: hex(0x8DB2F2), brand_hover: hex(0xA9C5F6), on_brand: hex(0x101720), surface: hex(0x18222E), bg: hex(0x101720), panel: hex(0x1E2A38), text: hex(0xEDF0F3), muted: hex(0xA9B5C2), border: hex(0x324152), control: hex(0x75869A), good: hex(0x7CCBA0), bad: hex(0xFF9C94) };

pub fn colours(ui: &Ui) -> Colours {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}

fn fonts(more: Vec<FontData>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [("regular", include_bytes!("../assets/HankenGrotesk-Regular.ttf").as_slice()), ("strong", include_bytes!("../assets/HankenGrotesk-SemiBold.ttf").as_slice())] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // (names of models can be in any script: what Hanken Grotesk hasn't got comes from the others)
    let mut rest = fonts.families[&FontFamily::Proportional].clone();
    for (i, f) in more.into_iter().enumerate() {
        fonts.font_data.insert(format!("more {i}"), Arc::new(f));
        rest.push(format!("more {i}"));
    }
    let with = |first: &str| std::iter::once(first.to_owned()).chain(rest.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Name("strong".into()), with("strong"));
    fonts.families.insert(FontFamily::Proportional, with("regular"));
    fonts
}

/// Fonts this computer has for what ours can't write (Chinese, Japanese, Korean, Thai, Lao and more): the first of each
/// line that's there.
fn of_this_computer() -> Vec<FontData> {
    let at: &[&[&str]] = if cfg!(target_os = "macos") {
        &[&["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/System/Library/Fonts/Hiragino Sans GB.ttc"], &["/System/Library/Fonts/Supplemental/Lao Sangam MN.ttf"]]
    } else if cfg!(windows) {
        &[&["msyh.ttc", "simsun.ttc"], &["YuGothR.ttc", "msgothic.ttc"], &["malgun.ttf"], &["LeelawUI.ttf", "tahoma.ttf"], &["segoeui.ttf"]]
    } else {
        &[
            &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc", "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf"],
            &["/usr/share/fonts/truetype/noto/NotoSansThai-Regular.ttf", "/usr/share/fonts/noto/NotoSansThai-Regular.ttf", "/usr/share/fonts/truetype/tlwg/Loma.ttf"],
            &["/usr/share/fonts/truetype/noto/NotoSansLao-Regular.ttf", "/usr/share/fonts/noto/NotoSansLao-Regular.ttf"],
        ]
    };
    let folder = std::env::var_os("SystemRoot").map(|r| std::path::PathBuf::from(r).join("Fonts")).unwrap_or_default();
    at.iter().filter_map(|any| any.iter().find_map(|f| std::fs::read(folder.join(f)).ok())).map(FontData::from_owned).collect()
}

/// Makes sure this can be written. The fonts for it are big, so they're only read once something needs them.
pub fn can_write(ctx: &egui::Context, text: &str) {
    let read = egui::Id::unique("more fonts");
    // (ours have Latin, Greek and Cyrillic, and the signs up to the first of the Asian scripts)
    if text.chars().any(|c| ('\u{0530}'..'\u{1E00}').contains(&c) || ('\u{2E80}'..'\u{E000}').contains(&c) || ('\u{F900}'..'\u{FE00}').contains(&c) || ('\u{FF00}'..'\u{FFF0}').contains(&c)) && !ctx.data(|d| d.get_temp::<bool>(read).unwrap_or(false)) {
        ctx.data_mut(|d| d.insert_temp(read, true));
        ctx.set_fonts(fonts(of_this_computer()));
    }
}

/// Follows the computer's light or dark look.
pub fn dress(ctx: &egui::Context) {
    ctx.set_fonts(fonts(vec![]));
    ctx.set_theme(egui::ThemePreference::System);
    for (theme, c) in [(Theme::Light, LIGHT), (Theme::Dark, DARK)] {
        ctx.style_mut_of(theme, |s| {
            s.text_styles = [(TextStyle::Body, 14.0), (TextStyle::Button, 14.0), (TextStyle::Small, 13.0), (TextStyle::Heading, 22.0)].map(|(t, z)| (t, FontId::proportional(z))).into_iter().chain([(TextStyle::Monospace, FontId::monospace(13.0))]).collect();
            s.spacing.item_spacing = egui::vec2(8.0, 8.0);
            s.interaction.selectable_labels = false;
            s.spacing.button_padding = egui::vec2(12.0, 8.0);
            s.spacing.interact_size.y = 32.0;
            s.spacing.slider_rail_height = 4.0;
            let v = &mut s.visuals;
            v.panel_fill = c.panel;
            v.window_fill = c.surface;
            v.extreme_bg_color = c.border;
            v.window_stroke = Stroke::new(1.0, c.border);
            v.menu_corner_radius = CornerRadius::same(8);
            v.popup_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(46) };
            v.selection.bg_fill = c.brand;
            v.selection.stroke = Stroke::new(1.5, c.on_brand);
            v.slider_trailing_fill = true;
            v.weak_text_color = Some(c.muted);
            v.disabled_alpha = 0.45;
            let w = &mut v.widgets;
            for (state, fill, edge) in [(&mut w.noninteractive, c.panel, c.border), (&mut w.inactive, c.surface, c.control), (&mut w.hovered, c.surface, c.text), (&mut w.active, c.bg, c.text), (&mut w.open, c.surface, c.text)] {
                (state.bg_fill, state.weak_bg_fill) = (fill, fill);
                state.bg_stroke = Stroke::new(1.0, edge);
                state.fg_stroke = Stroke::new(1.5, c.text);
                (state.corner_radius, state.expansion) = (ROUND, 0.0);
            }
            // (what a slider runs in)
            w.inactive.bg_fill = c.border;
        });
    }
}

/// The small pictures in the window.
pub struct Art {
    pub raccoon: TextureHandle,
    pub logo: TextureHandle,
    pub open: TextureHandle,
    pub save: TextureHandle,
    pub lamp: TextureHandle,
    pub ceiling: TextureHandle,
    pub size: TextureHandle,
    pub sun: TextureHandle,
    pub done: TextureHandle,
    pub warning: TextureHandle,
}

impl Art {
    pub fn load(ctx: &egui::Context) -> Art {
        let get = |name: &str, bytes: &[u8]| {
            let i = image::load_from_memory(bytes).map(|i| i.to_rgba8()).unwrap_or_default();
            let i = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
            ctx.load_texture(name, i, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)))
        };
        macro_rules! icon {
            ($n:literal) => {
                get($n, include_bytes!(concat!("../assets/icons/", $n, ".png")))
            };
        }
        Art { raccoon: get("raccoon", include_bytes!("../assets/raccoon.png")), logo: get("logo", include_bytes!("../brand/logo/png/mark-128.png")), open: icon!("open"), save: icon!("save"), lamp: icon!("lamp"), ceiling: icon!("inside"), size: icon!("size"), sun: icon!("sun"), done: icon!("check"), warning: icon!("warning") }
    }
}

pub const WHOLE: Rect = Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(1.0, 1.0) };

/// A ring round what the keyboard is at. (egui's own controls hardly show it.)
pub fn focus(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.expand(3.0), 6.0, Stroke::new(2.0, colours(ui).brand), StrokeKind::Middle);
    }
}

/// More about a control, when the pointer rests on it or the keyboard is at it.
pub fn says(r: Response, text: impl Into<String>) -> Response {
    let text = text.into();
    if r.has_focus() && !r.hovered() {
        r.show_tooltip_text(text.as_str());
    }
    r.on_hover_text(text)
}

/// Words that a screen reader says when they appear, without being asked.
pub fn aloud(ui: &Ui, r: &Response) {
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_live(egui::accesskit::Live::Polite));
}

/// A button with a picture beside its words. `main`: the one thing to do here.
pub fn button(ui: &mut Ui, icon: Option<&TextureHandle>, text: &str, main: bool, wide: Option<f32>) -> Response {
    let c = colours(ui);
    let words = ui.painter().layout_no_wrap(text.into(), strong(if main { 15.0 } else { 14.0 }), Color32::PLACEHOLDER);
    let gap = if icon.is_some() { 26.0 } else { 0.0 };
    let size = egui::vec2(wide.unwrap_or(words.size().x + gap + 28.0), if main { 44.0 } else { 34.0 });
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    let over = r.hovered() || r.has_focus();
    let (fill, ink, edge) = if main { (if over { c.brand_hover } else { c.brand }, c.on_brand, Color32::TRANSPARENT) } else { (if r.is_pointer_button_down_on() { c.bg } else { c.surface }, c.text, if over { c.text } else { c.control }) };
    ui.painter().rect(rect, ROUND, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    let left = rect.center().x - (words.size().x + gap) * 0.5;
    if let Some(i) = icon {
        ui.painter().image(i.id(), Rect::from_center_size(egui::pos2(left + 9.0, rect.center().y), Vec2::splat(18.0)), WHOLE, ink);
    }
    ui.painter().galley(egui::pos2(left + gap, rect.center().y - words.size().y * 0.5), words, ink);
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The one thing to do here, as tall as the buttons beside it.
pub fn primary(ui: &mut Ui, text: &str) -> Response {
    let c = colours(ui);
    let words = ui.painter().layout_no_wrap(text.into(), strong(14.0), Color32::PLACEHOLDER);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(words.size().x + 28.0, 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    ui.painter().rect_filled(rect, ROUND, if r.hovered() || r.has_focus() { c.brand_hover } else { c.brand });
    ui.painter().galley(rect.center() - words.size() * 0.5, words, c.on_brand);
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Small drawings for buttons, made of lines.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    Undo,
    Redo,
    /// a window with a strip along its bottom, and one with a panel at its side
    Strip,
    Side,
    Down,
    Up,
    Right,
}

fn draw_sign(p: &egui::Painter, sign: Sign, middle: egui::Pos2, ink: Color32) {
    let line = Stroke::new(1.6, ink);
    let to = |x: f32, y: f32| middle + egui::vec2(x, y);
    let way = |all: &[(f32, f32)]| _ = p.add(egui::Shape::line(all.iter().map(|(x, y)| to(*x, *y)).collect(), line));
    match sign {
        Sign::Undo | Sign::Redo => {
            let s = if sign == Sign::Undo { 1.0 } else { -1.0 };
            way(&[(-3.0 * s, -5.5), (-6.5 * s, -2.0), (-3.0 * s, 1.5)]);
            let round = (0..=10).map(|i| (i as f32 / 10.0 - 0.5) * std::f32::consts::PI).map(|a| (s * (2.0 + 4.0 * a.cos()), 2.0 + 4.0 * a.sin()));
            way(&std::iter::once((-6.0 * s, -2.0)).chain(round).chain([(-2.0 * s, 6.0)]).collect::<Vec<_>>());
        }
        Sign::Strip | Sign::Side => {
            p.rect_stroke(Rect::from_center_size(middle, egui::vec2(14.0, 12.0)), 2.5, line, StrokeKind::Middle);
            if sign == Sign::Strip { way(&[(-7.0, 2.0), (7.0, 2.0)]) } else { way(&[(2.5, -6.0), (2.5, 6.0)]) }
        }
        Sign::Down => way(&[(-4.0, -2.0), (0.0, 2.0), (4.0, -2.0)]),
        Sign::Up => way(&[(-4.0, 2.0), (0.0, -2.0), (4.0, 2.0)]),
        Sign::Right => way(&[(-2.0, -4.0), (2.0, 0.0), (-2.0, 4.0)]),
    }
}

/// A button that is only a sign. `name` is what it does.
pub fn sign(ui: &mut Ui, which: Sign, name: &str) -> Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, c.border);
    }
    draw_sign(ui.painter(), which, rect.center(), c.text);
    focus(ui, &r);
    says(r.on_hover_cursor(egui::CursorIcon::PointingHand), name)
}

/// Shows or hides a panel: filled while it's there. Without room for words it's only the sign.
pub fn toggle(ui: &mut Ui, which: Sign, name: &str, on: bool, words: bool) -> Response {
    let c = colours(ui);
    let text = ui.painter().layout_no_wrap(name.into(), FontId::proportional(14.0), Color32::PLACEHOLDER);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(if words { text.size().x + 46.0 } else { 36.0 }, 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), on, name));
    if on || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, if on { c.border } else { c.border.gamma_multiply(0.5) });
    }
    let ink = if on { c.text } else { c.muted };
    draw_sign(ui.painter(), which, if words { egui::pos2(rect.left() + 18.0, rect.center().y) } else { rect.center() }, ink);
    if words {
        ui.painter().galley(egui::pos2(rect.left() + 33.0, rect.center().y - text.size().y * 0.5), text, ink);
    }
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The top of a part of the settings that folds: its name, and which way it is. Gives true when it was pressed.
pub fn fold(ui: &mut Ui, name: &str, open: bool) -> bool {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(WIDE, 38.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    ui.ctx().accesskit_node_builder(r.id, |n| n.set_expanded(open));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect.expand2(egui::vec2(6.0, 0.0)), ROUND, c.border.gamma_multiply(0.6));
    }
    ui.painter().text(egui::pos2(rect.left(), rect.center().y), egui::Align2::LEFT_CENTER, name, strong(15.0), c.text);
    draw_sign(ui.painter(), if open { Sign::Down } else { Sign::Right }, egui::pos2(rect.right() - 8.0, rect.center().y), c.muted);
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Three dots, for what can be done with a panel.
pub fn dots(ui: &mut Ui, name: &str) -> Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(26.0, 30.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, c.border);
    }
    for x in [-6.0, 0.0, 6.0] {
        ui.painter().circle_filled(rect.center() + egui::vec2(x, 0.0), 1.8, c.text);
    }
    focus(ui, &r);
    says(r.on_hover_cursor(egui::CursorIcon::PointingHand), name)
}

/// A few choices side by side.
pub fn choose(ui: &mut Ui, at: &mut usize, names: &[&str]) -> bool {
    choose_in(ui, at, names, WIDE)
}

pub fn choose_in(ui: &mut Ui, at: &mut usize, names: &[&str], wide: f32) -> bool {
    let c = colours(ui);
    let before = *at;
    let (all, _) = ui.allocate_exact_size(egui::vec2(wide, 34.0), Sense::hover());
    ui.painter().rect_filled(all, ROUND, c.surface);
    let w = wide / names.len() as f32;
    for (i, name) in names.iter().enumerate() {
        let rect = Rect::from_min_size(all.min + egui::vec2(w * i as f32, 0.0), egui::vec2(w, all.height()));
        let r = ui.interact(rect, ui.scope_id().with(("choose", *name)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            *at = i;
        }
        let on = *at == i;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, *name));
        if on || r.hovered() {
            ui.painter().rect_filled(rect, if i == 0 { CornerRadius { nw: 4, sw: 4, ..CornerRadius::ZERO } } else if i + 1 == names.len() { CornerRadius { ne: 4, se: 4, ..CornerRadius::ZERO } } else { CornerRadius::ZERO }, if on { c.brand } else { c.bg });
        }
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, *name, if on { strong(14.0) } else { FontId::proportional(14.0) }, if on { c.on_brand } else { c.text });
        focus(ui, &r);
    }
    ui.painter().rect_stroke(all, ROUND, Stroke::new(1.0, c.control), StrokeKind::Inside);
    *at != before
}

/// A line with a picture and a name at one end, and something at the other.
pub fn row<R>(ui: &mut Ui, icon: &TextureHandle, name: &str, end: impl FnOnce(&mut Ui) -> R) -> R {
    let c = colours(ui);
    ui.allocate_ui_with_layout(egui::vec2(WIDE, 34.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        ui.painter().image(icon.id(), r, WHOLE, c.text);
        ui.label(name);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), end).inner
    })
    .inner
}

pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let c = colours(ui);
    let (rect, mut r) = ui.allocate_exact_size(egui::vec2(40.0, 24.0), Sense::click());
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), *on, name));
    let t = ui.ctx().animate_bool(r.id, *on);
    ui.painter().rect_filled(rect, 12.0, egui::lerp(egui::Rgba::from(c.control)..=egui::Rgba::from(c.brand), t));
    ui.painter().circle_filled(egui::pos2(egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t), rect.center().y), 9.0, if *on { c.on_brand } else { c.surface });
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The lowest and highest the sun goes, in degrees, and how far up the picture of the sky the horizon is.
const HEIGHTS: [f32; 2] = [crate::sun::NIGHT, 85.0];
const HORIZON: f32 = 0.3;

/// A height as a part of the way up the picture of the sky, and back: there's as much room to drag in from dusk to night
/// as a few degrees would never have.
fn up(height: f32) -> f32 {
    if height < 0.0 { egui::remap(height, HEIGHTS[0]..=0.0, 0.0..=HORIZON) } else { egui::remap(height, 0.0..=HEIGHTS[1], HORIZON..=1.0) }
}

fn height(up: f32) -> f32 {
    if up < HORIZON { egui::remap(up, 0.0..=HORIZON, HEIGHTS[0]..=0.0) } else { egui::remap(up, HORIZON..=1.0, 0.0..=HEIGHTS[1]) }
}

/// The sky all round, north to north, and the sun to drag about in it. `sun`: degrees from north, and above the horizon.
pub fn sky(ui: &mut Ui, sun: &mut [f32; 2]) -> bool {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(WIDE, 106.0), Sense::click_and_drag());
    let field = rect.shrink2(egui::vec2(13.0, 13.0));
    let at = |[d, h]: [f32; 2]| egui::pos2(egui::lerp(field.x_range(), d / 360.0), egui::lerp(field.bottom()..=field.top(), up(h)));
    let before = *sun;
    if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.dragged()) {
        let p = field.clamp(p);
        *sun = [egui::remap(p.x, field.x_range(), 0.0..=360.0).round(), height(egui::remap(p.y, field.bottom()..=field.top(), 0.0..=1.0)).round()];
    }
    if r.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        ui.input(|i| {
            let by = |a, b| i.num_presses(a) as f32 - i.num_presses(b) as f32;
            sun[0] = (sun[0] + 5.0 * by(egui::Key::ArrowRight, egui::Key::ArrowLeft)).rem_euclid(360.0);
            sun[1] = (sun[1] + 2.0 * by(egui::Key::ArrowUp, egui::Key::ArrowDown)).clamp(HEIGHTS[0], HEIGHTS[1]);
        });
    }
    let (top, low) = if ui.visuals().dark_mode { (hex(0x2A4568), hex(0x4A4A52)) } else { (hex(0xCFE0F4), hex(0xF6EFDD)) };
    let mut m = egui::Mesh::default();
    for (p, k) in [(rect.left_top(), top), (rect.right_top(), top), (rect.right_bottom(), low), (rect.left_bottom(), low)] {
        m.colored_vertex(p, k);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    ui.painter().add(m);
    // under the horizon: the ground, and the sun on its way to night
    let horizon = at([0.0, 0.0]).y;
    ui.painter().rect_filled(rect.with_min_y(horizon), 0.0, NIGHT);
    ui.painter().text(egui::pos2(rect.left() + 8.0, horizon + 6.0), egui::Align2::LEFT_TOP, "night", FontId::proportional(12.0), hex(0xB9C4D0));
    // a summer's day, to have something to go by
    let day: Vec<_> = (0..=40).map(|i| i as f32 / 40.0).map(|t| at([70.0 + 220.0 * t, 60.0 * (t * std::f32::consts::PI).sin()])).collect();
    ui.painter().extend(egui::Shape::dashed_line(&day, Stroke::new(1.5, c.muted.gamma_multiply(0.7)), 4.0, 5.0));
    let p = at(*sun);
    ui.painter().circle(p, if r.hovered() || r.dragged() { 12.0 } else { 10.5 }, SUN, Stroke::new(1.5, if sun[1] < 0.0 { hex(0xFFE7B0) } else { NIGHT }));
    r.widget_info(|| WidgetInfo::labeled(Role::Slider, ui.is_enabled(), format!("Sun: {} degrees from north, {} high", sun[0], sun[1])));
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::Grab);
    let (line, _) = ui.allocate_exact_size(egui::vec2(WIDE, 14.0), Sense::hover());
    for (i, n) in ["N", "E", "S", "W", "N"].iter().enumerate() {
        ui.painter().text(egui::pos2(at([90.0 * i as f32, 0.0]).x, line.center().y), egui::Align2::CENTER_CENTER, n, FontId::proportional(12.0), c.muted);
    }
    *sun != before
}

/// A view of the model to go to.
pub fn view(ui: &mut Ui, name: &str, picture: Option<&TextureHandle>, on: bool) -> Response {
    let c = colours(ui);
    let w = (WIDE - 10.0) * 0.5;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(w, w * 0.5625 + 24.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, ui.is_enabled(), on, name));
    let frame = Rect::from_min_size(rect.min, egui::vec2(w, w * 0.5625));
    match picture {
        Some(t) => _ = ui.painter().add(egui::epaint::RectShape::filled(frame, 3.0, Color32::WHITE).with_texture(t.id(), WHOLE)),
        None => _ = ui.painter().rect_filled(frame, 3.0, c.border),
    }
    if on || r.hovered() {
        ui.painter().rect_stroke(frame, 3.0, if on { Stroke::new(3.0, c.brand) } else { Stroke::new(1.5, c.control) }, StrokeKind::Outside);
    }
    let mut words = egui::text::LayoutJob::simple_singleline(name.into(), if on { strong(13.0) } else { FontId::proportional(13.0) }, if on { c.text } else { c.muted });
    words.wrap = egui::text::TextWrapping::truncate_at_width(w);
    let words = ui.painter().layout_job(words);
    let cut = words.elided;
    ui.painter().galley(egui::pos2(rect.left(), frame.bottom() + 6.0), words, c.text);
    focus(ui, &r);
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if cut { says(r, name) } else { r }
}

/// Pages of the panel: the one that's open is underlined. They're closer together where there's less room (`wide` is all there is).
pub fn tabs(ui: &mut Ui, at: &mut usize, names: &[&str], wide: f32) {
    let c = colours(ui);
    let all: Vec<_> = names.iter().map(|n| ui.painter().layout_no_wrap((*n).into(), strong(14.0), Color32::PLACEHOLDER)).collect();
    let room = wide - all.iter().map(|w| w.size().x).sum::<f32>();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = (room / (names.len().max(2) - 1) as f32).clamp(6.0, 22.0);
        for (i, (name, words)) in names.iter().zip(all).enumerate() {
            let on = *at == i;
            let (rect, r) = ui.allocate_exact_size(egui::vec2(words.size().x, 42.0), Sense::click());
            r.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), on, *name));
            ui.painter().galley(egui::pos2(rect.left(), rect.center().y - words.size().y * 0.5), words, if on || r.hovered() { c.text } else { c.muted });
            if on {
                ui.painter().rect_filled(rect.with_min_y(rect.bottom() - 3.0), 0.0, c.brand);
            }
            focus(ui, &r);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                *at = i;
            }
        }
    });
}

/// A light in the list of them: a dot of its colour, its name, and whether it's on. Gives the row, and if it was switched.
pub fn light(ui: &mut Ui, name: &str, colour: Color32, on: &mut bool, picked: bool, lit: bool) -> (Response, bool) {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), picked, name));
    if picked || lit || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, if picked { c.brand.gamma_multiply(0.22) } else { c.brand.gamma_multiply(0.1) });
    }
    let dot = egui::pos2(rect.left() + 14.0, rect.center().y);
    if *on {
        ui.painter().circle(dot, 6.0, colour, Stroke::new(1.0, c.control));
    } else {
        ui.painter().circle_stroke(dot, 5.5, Stroke::new(1.5, c.control));
    }
    let mut words = egui::text::LayoutJob::simple_singleline(name.into(), if picked { strong(14.0) } else { FontId::proportional(14.0) }, if *on { c.text } else { c.muted });
    words.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 84.0);
    let words = ui.painter().layout_job(words);
    ui.painter().galley(egui::pos2(rect.left() + 30.0, rect.center().y - words.size().y * 0.5), words, c.text);
    focus(ui, &r);
    let end = Rect::from_min_size(egui::pos2(rect.right() - 46.0, rect.center().y - 12.0), egui::vec2(40.0, 24.0));
    let turned = ui.scope_builder(egui::UiBuilder::new().max_rect(end), |ui| switch(ui, on, name)).inner.changed();
    (r.on_hover_cursor(egui::CursorIcon::PointingHand), turned)
}

/// A material in the list: a chip of the colour it is, and its name. Gives the row. `changed`: it's been taken over.
pub fn material(ui: &mut Ui, name: &str, colour: Color32, changed: bool, picked: bool, under: bool) -> Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), picked, name));
    if picked || under || r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, if picked { c.brand.gamma_multiply(0.22) } else { c.brand.gamma_multiply(0.1) });
    }
    let chip = Rect::from_center_size(egui::pos2(rect.left() + 16.0, rect.center().y), Vec2::splat(16.0));
    ui.painter().rect(chip, 3.0, colour, Stroke::new(1.0, c.control), StrokeKind::Middle);
    let mut words = egui::text::LayoutJob::simple_singleline(name.into(), if picked { strong(14.0) } else { FontId::proportional(14.0) }, c.text);
    words.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 72.0);
    let words = ui.painter().layout_job(words);
    ui.painter().galley(egui::pos2(rect.left() + 34.0, rect.center().y - words.size().y * 0.5), words, c.text);
    // a dot to say a person has changed it from how it came
    if changed {
        ui.painter().circle_filled(egui::pos2(rect.right() - 14.0, rect.center().y), 3.0, c.brand);
    }
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// One of a list that drops down: a name, and what it is.
pub fn choice(ui: &mut Ui, name: &str, what: &str) -> Response {
    let c = colours(ui);
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 46.0), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), format!("{name}: {what}")));
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, ROUND, c.bg);
    }
    ui.painter().text(rect.min + egui::vec2(10.0, 6.0), egui::Align2::LEFT_TOP, name, strong(14.0), c.text);
    ui.painter().text(rect.min + egui::vec2(10.0, 25.0), egui::Align2::LEFT_TOP, what, FontId::proportional(13.0), c.muted);
    focus(ui, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Colours for a light, as small dots to choose from. The first is white, as warm as it's set.
pub const GELS: [(&str, [u8; 3]); 7] = [("White", [255, 244, 224]), ("Red", [255, 40, 30]), ("Amber", [255, 150, 20]), ("Green", [40, 220, 70]), ("Blue", [40, 90, 255]), ("Purple", [150, 50, 255]), ("Pink", [255, 60, 150])];

pub fn gels(ui: &mut Ui, at: usize) -> Option<usize> {
    let c = colours(ui);
    let mut to = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = (WIDE - 24.0 * GELS.len() as f32) / (GELS.len() - 1) as f32;
        for (i, (name, [r, g, b])) in GELS.iter().enumerate() {
            let (rect, r_) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            r_.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), i == at, *name));
            ui.painter().circle(rect.center(), 9.0, Color32::from_rgb(*r, *g, *b), Stroke::new(1.0, c.control));
            if i == at {
                ui.painter().circle_stroke(rect.center(), 11.5, Stroke::new(2.0, c.brand));
            }
            focus(ui, &r_);
            if says(r_.on_hover_cursor(egui::CursorIcon::PointingHand), *name).clicked() {
                to = Some(i);
            }
        }
    });
    to
}

pub fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(strong(15.0)));
}

pub fn hint(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).small().color(colours(ui).muted));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, Event, Modifiers, PointerButton, Pos2, RawInput};

    /// Shows `what` in a window of its own, with the pointer pressed at the first place, moved to the last and let go.
    fn drag(from: Pos2, to: Pos2, mut what: impl FnMut(&mut Ui)) {
        let ctx = egui::Context::default();
        dress(&ctx);
        let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        for events in [vec![], vec![Event::PointerMoved(from)], vec![press(from, true)], vec![Event::PointerMoved(to)], vec![press(to, false)], vec![]] {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 300.0))), events, ..Default::default() };
            let _ = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, &mut what);
            });
        }
    }

    #[test]
    fn the_sun_goes_where_it_is_dragged_and_stays_in_the_sky() {
        let mut sun = [135.0, 35.0];
        drag(pos2(60.0, 60.0), pos2(WIDE * 0.5, 48.0), |ui| _ = sky(ui, &mut sun));
        assert_eq!(sun, [180.0, 32.0]);
        drag(pos2(60.0, 60.0), pos2(390.0, 290.0), |ui| _ = sky(ui, &mut sun));
        assert_eq!(sun, [360.0, HEIGHTS[0]]);
        for h in [-14.0, -5.0, 0.0, 30.0, 85.0] {
            assert!((height(up(h)) - h).abs() < 1e-3);
        }
    }

    #[test]
    fn buttons_switches_and_choices_answer_a_click() {
        let (mut on, mut at, mut clicks) = (true, 1, 0);
        drag(pos2(10.0, 10.0), pos2(10.0, 10.0), |ui| _ = switch(ui, &mut on, "Lamps"));
        drag(pos2(WIDE - 10.0, 10.0), pos2(WIDE - 10.0, 10.0), |ui| _ = choose(ui, &mut at, &["Draft", "Good", "Best"]));
        drag(pos2(10.0, 10.0), pos2(10.0, 10.0), |ui| clicks += button(ui, None, "Stop", false, Some(WIDE)).clicked() as u32);
        assert_eq!((on, at, clicks), (false, 2, 1));
    }
}
