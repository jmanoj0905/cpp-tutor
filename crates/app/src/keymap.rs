/// The keys of a Mac. Elsewhere Ctrl does what ⌘ does there, and Shift is
/// written out.
pub const MAC: bool = cfg!(target_os = "macos");

/// Names a key for this computer.
const fn on(mac: &'static str, other: &'static str) -> &'static str {
    if MAC {
        mac
    } else {
        other
    }
}

/// Whether the key that commands are given with is held (⌘ on a Mac, Ctrl
/// elsewhere), and whether a Mac's own Ctrl is.
pub fn held(m: &eframe::egui::Modifiers, mac: bool) -> (bool, bool) {
    if mac {
        (m.mac_cmd || m.command, m.ctrl)
    } else {
        (m.ctrl || m.command || m.mac_cmd, false)
    }
}

/// A command only the menus have a key for, where the window draws them
/// itself: a Mac's menu bar listens for its own.
pub fn menu_key(key: eframe::egui::Key, m: &eframe::egui::Modifiers) -> Option<&'static str> {
    use eframe::egui::Key;
    if !held(m, false).0 || m.alt {
        return None;
    }
    match (key, m.shift) {
        (Key::O, false) => Some("open"),
        (Key::S, false) => Some("save"),
        (Key::S, true) => Some("save-as"),
        (Key::Q, false) => Some("quit"),
        _ => None,
    }
}

#[derive(Clone, Copy, Default)]
pub struct KeyDescriptor<'a> {
    pub key: &'a str,
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub alt: bool,
    pub repeat: bool,
    pub prevented: bool,
}
#[derive(Clone, Copy, Default)]
pub struct ShortcutContext {
    pub trace: bool,
    pub editable: bool,
    pub palette: bool,
    pub help: bool,
    /// Recording, with or without steps to show.
    pub loading: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Prev,
    Next,
    /// To the next step in this or an outer invocation.
    Over,
    /// To the first step after this invocation returned.
    Out,
    First,
    Last,
    PrevHit,
    NextHit,
    Visualize,
    /// Stops the recording, or goes back to the editor.
    Stop,
    /// Closes what is open over the run, never the run itself.
    Dismiss,
    ToggleHelp,
    CloseHelp,
    TogglePalette,
    ClosePalette,
    ToggleTree,
    /// Cmd/Ctrl + (`=`, `+` or the keypad plus): the font size one step up.
    FontBigger,
    /// Cmd/Ctrl −: one step down.
    FontSmaller,
    /// Cmd/Ctrl 0: back to M.
    FontReset,
}
/// One row of the help: what its keys do, and each key with the id of the
/// command it runs.
pub struct Shortcut {
    pub does: &'static str,
    pub keys: &'static [(&'static str, &'static str)],
}
/// Every shortcut, once. The help lists the rows; tooltips, the palette and
/// the menu bar look their keys up by command id ([`keys_for`]).
pub const SHORTCUTS: &[Shortcut] = &[
    Shortcut {
        does: "Visualize",
        keys: &[("visualize", on("⌘Enter", "Ctrl+Enter"))],
    },
    Shortcut {
        does: "Step forward / back",
        keys: &[("next", "→"), ("prev", "←")],
    },
    Shortcut {
        does: "Step over / out of a call",
        keys: &[("over", "↓"), ("out", "↑")],
    },
    Shortcut {
        does: "Next / previous breakpoint",
        keys: &[
            ("next-hit", on("⇧→", "Shift+→")),
            ("prev-hit", on("⇧←", "Shift+←")),
        ],
    },
    Shortcut {
        does: "First / last step",
        keys: &[("first", "Home"), ("last", "End")],
    },
    Shortcut {
        does: "Back to the code",
        keys: &[("stop", on("⌘E", "Ctrl+E"))],
    },
    Shortcut {
        does: "Close a popup, or stop recording",
        keys: &[("dismiss", "Esc")],
    },
    Shortcut {
        does: "Memory / Call Tree",
        keys: &[("toggle-tree", "T")],
    },
    Shortcut {
        does: "Open / save / save as",
        keys: &[
            ("open", on("⌘O", "Ctrl+O")),
            ("save", on("⌘S", "Ctrl+S")),
            ("save-as", on("⇧⌘S", "Ctrl+Shift+S")),
        ],
    },
    Shortcut {
        does: "All commands / this help",
        keys: &[("palette", on("⌘K", "Ctrl+K")), ("help", "?")],
    },
    Shortcut {
        does: "Bigger / smaller / normal text",
        keys: &[
            ("font-bigger", on("⌘+", "Ctrl++")),
            ("font-smaller", on("⌘-", "Ctrl+-")),
            ("font-reset", on("⌘0", "Ctrl+0")),
        ],
    },
    Shortcut {
        does: "Quit",
        keys: &[("quit", on("⌘Q", "Ctrl+Q"))],
    },
];
/// The keys of a command, as shown (empty: it has none).
pub fn keys_for(id: &str) -> &'static str {
    SHORTCUTS
        .iter()
        .flat_map(|s| s.keys)
        .find(|(of, _)| *of == id)
        .map_or("", |(_, keys)| keys)
}
/// A tooltip: what a control does, then its command's keys.
pub fn tip(what: &str, id: &str) -> String {
    match keys_for(id) {
        "" => what.to_owned(),
        keys => format!("{what}  ({keys})"),
    }
}
pub fn resolve_shortcut(e: &KeyDescriptor<'_>, c: &ShortcutContext) -> Option<Action> {
    use Action::*;
    if e.prevented || e.alt {
        return None;
    }
    let plain = !(e.meta || e.ctrl || e.shift);
    if e.key == "Escape" && plain && !e.repeat {
        return if c.palette {
            Some(ClosePalette)
        } else if c.help {
            Some(CloseHelp)
        } else if c.loading {
            Some(Stop)
        } else if c.trace {
            Some(Dismiss)
        } else {
            None
        };
    }
    if e.key.eq_ignore_ascii_case("k") && !e.repeat && (e.meta ^ e.ctrl) && (e.meta || e.shift) {
        return Some(TogglePalette);
    }
    // Font size, from anywhere (the editor has no use for these chords).
    // Shift is whatever produced "+" on this layout.
    if e.meta ^ e.ctrl {
        match e.key {
            "+" | "=" => return Some(FontBigger),
            "-" if !e.shift => return Some(FontSmaller),
            "0" if !e.shift => return Some(FontReset),
            _ => {}
        }
    }
    if c.palette {
        return None;
    }
    if e.key.eq_ignore_ascii_case("e") && e.meta && !e.ctrl && !e.shift && !e.repeat {
        return (c.trace || c.loading).then_some(Stop);
    }
    if e.key == "?" && !c.editable && !e.meta && !e.ctrl && !e.repeat {
        return Some(ToggleHelp);
    }
    if c.help {
        return None;
    }
    if e.key == "Enter" && (e.ctrl ^ e.meta) && !e.shift && !e.repeat && !c.trace && !c.loading {
        return Some(Visualize);
    }
    if !c.trace || c.editable || e.meta || e.ctrl {
        return None;
    }
    if e.shift {
        return match e.key {
            "ArrowLeft" => Some(PrevHit),
            "ArrowRight" => Some(NextHit),
            _ => None,
        };
    }
    match e.key {
        "ArrowLeft" => Some(Prev),
        "ArrowRight" => Some(Next),
        "ArrowDown" => Some(Over),
        // Held down, it would leave every call at once.
        "ArrowUp" if !e.repeat => Some(Out),
        "Home" if !e.repeat => Some(First),
        "End" if !e.repeat => Some(Last),
        "t" if !e.repeat => Some(ToggleTree),
        _ => None,
    }
}
