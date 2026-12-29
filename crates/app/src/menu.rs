//! The macOS menu bar: files, the language and the text size. Every item runs [`AppState::menu`] with a palette command id, so a menu item
//! and its palette command are one action.
use crate::{keymap::keys_for, settings::ThemeChoice, state::AppState};

/// One menu item: the palette command id it runs and its title. Its
/// shortcut is the command's ([`accelerator`]). A `check` item shows a tick when its
/// setting is the current one.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    pub id: &'static str,
    pub title: &'static str,
    pub check: bool,
}
const fn item(id: &'static str, title: &'static str) -> Item {
    Item {
        id,
        title,
        check: false,
    }
}
const fn check(id: &'static str, title: &'static str) -> Item {
    Item {
        id,
        title,
        check: true,
    }
}

/// The menus after the application menu, in order. `None` is a separator.
pub const MENUS: &[(&str, &[Option<Item>])] = &[
    (
        "File",
        &[
            Some(item("open", "Open…")),
            None,
            Some(item("save", "Save")),
            Some(item("save-as", "Save As…")),
        ],
    ),
    (
        "Language",
        &[Some(check("lang-c", "C")), Some(check("lang-cpp", "C++"))],
    ),
    (
        "View",
        &[
            Some(item("palette", "Commands…")),
            Some(item("help", "Keyboard Shortcuts")),
            None,
            Some(item("font-bigger", "Bigger Text")),
            Some(item("font-smaller", "Smaller Text")),
            Some(item("font-reset", "Actual Size")),
            None,
            Some(check("theme-dark", "Dark Theme")),
            Some(check("theme-light", "Light Theme")),
            Some(check("theme-system", "Same Theme as the System")),
        ],
    ),
];

/// A command's ⌘ shortcut as the menu bar takes it: whether with Shift, and
/// the key.
pub fn accelerator(id: &str) -> Option<(bool, String)> {
    let keys = keys_for(id);
    let (shift, keys) = match keys.strip_prefix('⇧') {
        Some(rest) => (true, rest),
        None => (false, keys),
    };
    Some((shift, keys.strip_prefix('⌘')?.to_lowercase()))
}

/// Whether a menu item applies now: another file not while recording, and the
/// language only while the source is editable.
pub fn enabled(id: &str, s: &AppState) -> bool {
    match id {
        "open" => s.replaceable(),
        "lang-c" | "lang-cpp" => s.editable(),
        _ => true,
    }
}

/// Whether a check item is ticked.
pub fn checked(id: &str, s: &AppState) -> bool {
    match id {
        "lang-c" => s.lang == runner::Lang::C,
        "lang-cpp" => s.lang == runner::Lang::Cpp,
        "theme-dark" => s.settings.theme == ThemeChoice::Dark,
        "theme-light" => s.settings.theme == ThemeChoice::Light,
        "theme-system" => s.settings.theme == ThemeChoice::System,
        _ => false,
    }
}

#[cfg(target_os = "macos")]
pub use native::MenuBar;

#[cfg(target_os = "macos")]
mod native {
    use super::{accelerator, checked, enabled, MENUS};
    use crate::{settings::ThemeChoice, state::AppState};
    use muda::{
        accelerator::{Key, KeyAccelerator, Modifiers},
        AboutMetadata, CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    };
    use std::sync::mpsc;

    fn key_of(id: &str) -> Option<KeyAccelerator> {
        let (shift, key) = accelerator(id)?;
        let mods = if shift {
            Modifiers::META | Modifiers::SHIFT
        } else {
            Modifiers::META
        };
        Some(KeyAccelerator::new(mods, Key::Character(key)))
    }

    enum Entry {
        Plain(MenuItem),
        Check(CheckMenuItem),
    }
    /// The installed menu bar. Lives on the main thread for the app's life.
    pub struct MenuBar {
        _menu: Menu,
        items: Vec<(&'static str, Entry)>,
        rx: mpsc::Receiver<String>,
        /// The (editable, replaceable, language, theme) the items last showed.
        shown: Option<(bool, bool, runner::Lang, ThemeChoice)>,
    }
    impl MenuBar {
        /// Builds the menu bar and makes it the application's. A menu click
        /// wakes the UI, which runs it on its next frame ([`MenuBar::poll`]).
        pub fn install(ctx: &eframe::egui::Context) -> Self {
            let menu = Menu::new();
            let name = "cpp-tutor";
            let app = Submenu::new(name, true);
            // Not the system's own Quit, which would end the app at once:
            // this one asks about unsaved changes.
            let quit = MenuItem::with_id("quit", "Quit cpp-tutor", true, None);
            let _ = quit.set_key_accelerator(key_of("quit"));
            let _ = app.append_items(&[
                &PredefinedMenuItem::about(
                    Some("About cpp-tutor"),
                    Some(AboutMetadata {
                        name: Some(name.into()),
                        ..Default::default()
                    }),
                ),
                &PredefinedMenuItem::separator(),
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::show_all(None),
                &PredefinedMenuItem::separator(),
                &quit,
            ]);
            let _ = menu.append(&app);
            let mut items = vec![];
            for (title, entries) in MENUS {
                let sub = Submenu::new(*title, true);
                for entry in *entries {
                    let Some(e) = entry else {
                        let _ = sub.append(&PredefinedMenuItem::separator());
                        continue;
                    };
                    let accel = key_of(e.id);
                    if e.check {
                        let c = CheckMenuItem::with_id(e.id, e.title, true, false, None);
                        let _ = c.set_key_accelerator(accel);
                        let _ = sub.append(&c);
                        items.push((e.id, Entry::Check(c)));
                    } else {
                        let m = MenuItem::with_id(e.id, e.title, true, None);
                        let _ = m.set_key_accelerator(accel);
                        let _ = sub.append(&m);
                        items.push((e.id, Entry::Plain(m)));
                    }
                }
                let _ = menu.append(&sub);
            }
            let window = Submenu::new("Window", true);
            let _ = window.append_items(&[
                &PredefinedMenuItem::minimize(None),
                &PredefinedMenuItem::maximize(None),
            ]);
            let _ = menu.append(&window);
            window.set_as_windows_menu_for_nsapp();
            menu.init_for_nsapp();
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
                let _ = tx.send(e.id.0);
                ctx.request_repaint();
            })));
            Self {
                _menu: menu,
                items,
                rx,
                shown: None,
            }
        }
        /// Runs the clicked items, then brings the ticks and the enabled
        /// states up to date (only when they changed).
        pub fn poll(&mut self, s: &mut AppState) {
            while let Ok(id) = self.rx.try_recv() {
                s.menu(&id)
            }
            let now = (s.editable(), s.replaceable(), s.lang, s.settings.theme);
            if self.shown == Some(now) {
                return;
            }
            self.shown = Some(now);
            for (id, entry) in &self.items {
                match entry {
                    Entry::Plain(m) => m.set_enabled(enabled(id, s)),
                    Entry::Check(c) => {
                        c.set_enabled(enabled(id, s));
                        c.set_checked(checked(id, s));
                    }
                }
            }
        }
    }
}
