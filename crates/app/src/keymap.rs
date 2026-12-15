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
    pub heap: bool,
    pub loading: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Prev,
    Next,
    First,
    Last,
    PrevHit,
    NextHit,
    Visualize,
    Stop,
    ToggleHelp,
    CloseHelp,
    CloseHeap,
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
/// The help overlay's rows, verbatim from the site's `SHORTCUT_TABLE`
/// (`legacy-web:frontend/src/shortcuts/keymap.ts`). The desktop's own keys
/// (Shift+←/→ between breakpoints, Cmd +/−/0 for the font size) are shown
/// in the palette's hints and the View menu instead.
pub const SHORTCUT_TABLE: &[(&str, &str)] = &[
    ("Ctrl/Cmd+Enter", "Visualize execution"),
    ("← / →", "Previous / next step"),
    ("Home / End", "First / last step"),
    ("Esc", "Stop trace (or close an open popup)"),
    ("T", "Toggle Memory / Call Tree panel"),
    ("?", "Toggle this help"),
    ("Cmd/Ctrl+Shift+K", "Open command palette"),
];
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
        } else if c.heap {
            Some(CloseHeap)
        } else if c.trace || c.loading {
            Some(Stop)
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
    if e.key == "?" && !c.editable && !e.meta && !e.ctrl && !e.repeat {
        return Some(ToggleHelp);
    }
    if c.help || c.heap {
        return None;
    }
    if e.key == "Enter" && (e.ctrl ^ e.meta) && !e.shift && !e.repeat && !c.trace && !c.loading {
        return Some(Visualize);
    }
    if !c.trace || c.editable || !plain {
        return None;
    }
    match e.key {
        "ArrowLeft" => Some(Prev),
        "ArrowRight" => Some(Next),
        "Home" if !e.repeat => Some(First),
        "End" if !e.repeat => Some(Last),
        "t" if !e.repeat => Some(ToggleTree),
        _ => None,
    }
}
