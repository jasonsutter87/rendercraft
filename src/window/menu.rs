//! The menu bar: what the buttons do, where people look for it first, with the keys for it.
//!
//! On a Mac and on Windows it's the system's own; on Linux (where that would need GTK) it's drawn at the top of the window.
//! Every item does what a button already does, and is out of use when that button would be.

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers};
use std::sync::mpsc::Receiver;
use super::desk::Desk;
use super::App;

const WEBSITE: &str = "https://tryrendercraft.com/";
const REPORT: &str = "https://github.com/jasonsutter87/rendercraft/issues/new";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Act {
    Open,
    Example,
    Save,
    Pano,
    PanelsBack,
    Bigger,
    Smaller,
    ActualSize,
    Website,
    Updates,
    Report,
    Quit,
}

const ALL: [Act; 12] = [Act::Open, Act::Example, Act::Save, Act::Pano, Act::PanelsBack, Act::Bigger, Act::Smaller, Act::ActualSize, Act::Website, Act::Updates, Act::Report, Act::Quit];

impl Act {
    fn id(self) -> String {
        format!("{self:?}")
    }

    fn from_id(id: &str) -> Option<Act> {
        ALL.into_iter().find(|a| a.id() == id)
    }

    fn name(self) -> &'static str {
        match self {
            Act::Open => "Open a model…",
            Act::Example => "Open the example room",
            Act::Save => "Save picture…",
            Act::Pano => "Save 360° panorama…",
            Act::PanelsBack => "Put the panels back",
            Act::Bigger => "Bigger",
            Act::Smaller => "Smaller",
            Act::ActualSize => "Actual size",
            Act::Website => "RenderCraft website",
            Act::Updates => "Check for updates…",
            Act::Report => "Report a problem…",
            Act::Quit => if cfg!(windows) { "Exit" } else { "Quit RenderCraft" },
        }
    }

    /// With ⌘ (Ctrl off a Mac), and whether with ⇧ too.
    fn keys(self) -> Option<(bool, Key)> {
        match self {
            Act::Open => Some((false, Key::O)),
            Act::Save => Some((false, Key::S)),
            Act::Pano => Some((true, Key::S)),
            Act::Bigger => Some((false, Key::Plus)),
            Act::Smaller => Some((false, Key::Minus)),
            Act::ActualSize => Some((false, Key::Num0)),
            // (Windows closes with Alt+F4, which it does itself)
            Act::Quit if !cfg!(windows) => Some((false, Key::Q)),
            _ => None,
        }
    }

    fn shortcut(self) -> Option<KeyboardShortcut> {
        self.keys().map(|(shift, k)| KeyboardShortcut::new(if shift { Modifiers::COMMAND | Modifiers::SHIFT } else { Modifiers::COMMAND }, k))
    }
}

/// The menus all have, in order: `None` is a line between.
const FILE: &[Option<Act>] = &[Some(Act::Open), Some(Act::Example), None, Some(Act::Save), Some(Act::Pano)];
const VIEW: &[Option<Act>] = &[Some(Act::PanelsBack), None, Some(Act::Bigger), Some(Act::Smaller), Some(Act::ActualSize)];
const HELP: &[Option<Act>] = &[Some(Act::Website), Some(Act::Report)];

#[derive(Default)]
pub(super) struct Bar {
    /// what was chosen in the system's menu
    chosen: Option<Receiver<Act>>,
    #[cfg(any(target_os = "macos", windows))]
    native: Option<native::Native>,
}

impl Bar {
    /// The system's menu, on the systems that have one.
    pub(super) fn new(cc: &eframe::CreationContext) -> Bar {
        #[cfg(any(target_os = "macos", windows))]
        {
            let (tell, chosen) = std::sync::mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            let tell = std::sync::Mutex::new(tell);
            muda::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: muda::MenuEvent| {
                if let Some(a) = Act::from_id(&e.id.0) {
                    let _ = tell.lock().map(|t| t.send(a));
                    ctx.request_repaint();
                }
            })));
            match native::Native::new(cc) {
                Ok(n) => return Bar { chosen: Some(chosen), native: Some(n) },
                Err(e) => eprintln!("rendercraft: there's no menu bar: {e}"),
            }
        }
        let _ = cc;
        Bar::default()
    }

    /// Whether the menu is the system's, which then does the keys too.
    fn is_native(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        return self.native.is_some();
        #[cfg(not(any(target_os = "macos", windows)))]
        false
    }
}

impl App {
    /// Whether it can be done now: what a button would allow.
    fn can(&self, a: Act) -> bool {
        let idle = !self.saving();
        let open = self.name.is_some();
        match a {
            Act::Open | Act::Example => idle,
            Act::Save => open && idle && !self.waiting,
            Act::Pano => open && idle && !self.waiting && !self.reel.on,
            Act::PanelsBack => open,
            _ => true,
        }
    }

    fn save_name(&self) -> &'static str {
        if self.reel.on { "Save video…" } else { Act::Save.name() }
    }

    /// Draws the menu bar where there's no system one, keeps the system's up to date, and does what was chosen.
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut chosen: Vec<Act> = self.menu.chosen.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        if !self.menu.is_native() {
            self.draw_menu_bar(ui, &mut chosen);
        }
        // the keys: the system's menu does them on a Mac; elsewhere they come here (the size keys egui does itself)
        if !cfg!(target_os = "macos") || !self.menu.is_native() {
            for a in [Act::Pano, Act::Open, Act::Save, Act::Quit] {
                if let Some(k) = a.shortcut() {
                    if ctx.input_mut(|i| i.consume_shortcut(&k)) {
                        chosen.push(a);
                    }
                }
            }
        }
        #[cfg(any(target_os = "macos", windows))]
        if self.menu.native.is_some() {
            let (now, save): (Vec<bool>, _) = (ALL.iter().map(|a| self.can(*a)).collect(), self.save_name());
            if let Some(n) = self.menu.native.as_mut() {
                n.show(&now, save);
            }
        }
        for a in chosen {
            if self.can(a) {
                self.act(&ctx, a);
            }
        }
    }

    fn draw_menu_bar(&mut self, ui: &mut egui::Ui, chosen: &mut Vec<Act>) {
        let ctx = ui.ctx().clone();
        let mut file: Vec<Option<Act>> = FILE.to_vec();
        file.extend([None, Some(Act::Quit)]);
        let mut help: Vec<Option<Act>> = HELP.to_vec();
        help.extend([None, Some(Act::Updates)]);
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                for (title, items) in [("File", &file[..]), ("View", VIEW), ("Help", &help[..])] {
                    ui.menu_button(title, |ui| {
                        for i in items {
                            let Some(a) = *i else {
                                ui.separator();
                                continue;
                            };
                            let name = if a == Act::Save { self.save_name() } else { a.name() };
                            let mut b = egui::Button::new(name);
                            if let Some(k) = a.shortcut() {
                                b = b.shortcut_text(ctx.format_shortcut(&k));
                            }
                            if ui.add_enabled(self.can(a), b).clicked() {
                                chosen.push(a);
                                ui.close();
                            }
                        }
                    });
                }
            });
        });
    }

    fn act(&mut self, ctx: &egui::Context, a: Act) {
        match a {
            Act::Open => self.pick(),
            Act::Example => self.example(),
            Act::Save if self.reel.on => self.save_film(),
            Act::Save => self.save(),
            Act::Pano => self.save_pano(),
            Act::PanelsBack => (self.desk.panels, self.opened) = (Desk::default().panels, [None; 2]),
            Act::Bigger => egui::gui_zoom::zoom_in(ctx),
            Act::Smaller => egui::gui_zoom::zoom_out(ctx),
            Act::ActualSize => ctx.set_zoom_factor(1.0),
            Act::Website => ctx.open_url(egui::OpenUrl::new_tab(WEBSITE)),
            Act::Report => ctx.open_url(egui::OpenUrl::new_tab(REPORT)),
            Act::Updates => self.look_now(ctx),
            Act::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
mod native {
    use super::{Act, ALL, FILE, HELP, VIEW};
    use eframe::egui::Key;
    use muda::accelerator::{Accelerator, Code, Modifiers, CMD_OR_CTRL};
    #[cfg(target_os = "macos")]
    use muda::IsMenuItem;
    use muda::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    pub(super) struct Native {
        /// (kept: the menu goes when this does)
        _menu: Menu,
        items: Vec<(Act, MenuItem)>,
        /// as last shown: whether each in `ALL` could be used, and what saving is called
        shown: Option<(Vec<bool>, &'static str)>,
    }

    fn code(k: Key) -> Code {
        match k {
            Key::O => Code::KeyO,
            Key::S => Code::KeyS,
            Key::Q => Code::KeyQ,
            Key::Plus => Code::Equal,
            Key::Minus => Code::Minus,
            Key::Num0 => Code::Digit0,
            _ => unreachable!("a key with no code: {k:?}"),
        }
    }

    impl Native {
        pub(super) fn new(cc: &eframe::CreationContext) -> muda::Result<Native> {
            let mut items = vec![];
            let mut make = |a: Act| {
                let keys = a.keys().map(|(shift, k)| Accelerator::new(if shift { CMD_OR_CTRL | Modifiers::SHIFT } else { CMD_OR_CTRL }, code(k)));
                let i = MenuItem::with_id(a.id(), a.name(), true, keys);
                items.push((a, i.clone()));
                i
            };
            let mut fill = |s: &Submenu, list: &[Option<Act>]| -> muda::Result<()> {
                for a in list {
                    match a {
                        Some(a) => s.append(&make(*a))?,
                        None => s.append(&PredefinedMenuItem::separator())?,
                    }
                }
                Ok(())
            };
            let (file, view, help) = (Submenu::new("File", true), Submenu::new("View", true), Submenu::new("Help", true));
            fill(&file, FILE)?;
            fill(&view, VIEW)?;
            fill(&help, HELP)?;
            let menu = Menu::new();
            #[cfg(target_os = "macos")]
            {
                let about = muda::AboutMetadata { name: Some("RenderCraft".into()), version: Some(env!("CARGO_PKG_VERSION").into()), website: Some(super::WEBSITE.into()), ..Default::default() };
                let app = Submenu::new("RenderCraft", true);
                app.append(&PredefinedMenuItem::about(Some("About RenderCraft"), Some(about)))?;
                app.append(&PredefinedMenuItem::separator())?;
                fill(&app, &[Some(Act::Updates), None])?;
                let services = PredefinedMenuItem::services(None);
                let sep = || PredefinedMenuItem::separator();
                let rest: [&dyn IsMenuItem; 6] = [&services, &sep(), &PredefinedMenuItem::hide(None), &PredefinedMenuItem::hide_others(None), &PredefinedMenuItem::show_all(None), &sep()];
                app.append_items(&rest)?;
                fill(&app, &[Some(Act::Quit)])?;
                let window = Submenu::new("Window", true);
                let w: [&dyn IsMenuItem; 5] = [&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::maximize(None), &PredefinedMenuItem::fullscreen(None), &sep(), &PredefinedMenuItem::bring_all_to_front(None)];
                window.append_items(&w)?;
                menu.append_items(&[&app, &file, &view, &window, &help])?;
                // (otherwise the system adds tabs to the View menu, and there's one window)
                if let Some(mtm) = objc2::MainThreadMarker::new() {
                    objc2_app_kit::NSWindow::setAllowsAutomaticWindowTabbing(false, mtm);
                }
                menu.init_for_nsapp();
                window.set_as_windows_menu_for_nsapp();
                help.set_as_help_menu_for_nsapp();
                let _ = cc;
            }
            #[cfg(windows)]
            {
                use wgpu::rwh::{HasWindowHandle, RawWindowHandle};
                fill(&file, &[None, Some(Act::Quit)])?;
                fill(&help, &[None, Some(Act::Updates)])?;
                help.append(&PredefinedMenuItem::about(Some("About RenderCraft"), Some(muda::AboutMetadata { name: Some("RenderCraft".into()), version: Some(env!("CARGO_PKG_VERSION").into()), ..Default::default() })))?;
                menu.append_items(&[&file, &view, &help])?;
                let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) else {
                    return Err(muda::Error::NotInitialized);
                };
                // SAFETY: the handle is of the window that's open, and stays so as long as the program runs
                unsafe { menu.init_for_hwnd_with_theme(h.hwnd.get(), muda::MenuTheme::Auto)? };
            }
            debug_assert!(ALL.iter().all(|a| items.iter().any(|(b, _)| a == b)), "every act is in a menu");
            Ok(Native { _menu: menu, items, shown: None })
        }

        /// Puts out of use what can't be done now, and gives saving its name; only what changed.
        pub(super) fn show(&mut self, can: &[bool], save: &'static str) {
            if self.shown.as_ref().is_some_and(|(c, s)| c == can && *s == save) {
                return;
            }
            for (a, i) in &self.items {
                let at = ALL.iter().position(|b| b == a).unwrap_or(0);
                if self.shown.as_ref().is_none_or(|(c, _)| c[at] != can[at]) {
                    i.set_enabled(can[at]);
                }
                if *a == Act::Save && self.shown.as_ref().is_none_or(|(_, s)| *s != save) {
                    i.set_text(save);
                }
            }
            self.shown = Some((can.to_vec(), save));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_act_knows_itself_and_has_one_key() {
        for a in ALL {
            assert_eq!(Act::from_id(&a.id()), Some(a));
        }
        let keys: Vec<_> = ALL.iter().filter_map(|a| a.keys()).collect();
        for (i, k) in keys.iter().enumerate() {
            assert!(!keys[i + 1..].contains(k), "two acts share {k:?}");
        }
        for list in [FILE, VIEW, HELP] {
            assert!(list.first().is_some_and(|i| i.is_some()) && list.last().is_some_and(|i| i.is_some()), "a menu starts and ends with an item");
        }
    }
}
