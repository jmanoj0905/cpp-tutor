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
}
pub const SHORTCUT_TABLE: &[(&str, &str)] = &[
    ("Cmd + Enter", "Visualize or restart execution"),
    ("Left / Right", "Previous step / next step or breakpoint"),
    ("T", "Toggle memory and call tree"),
    ("Home / End", "First / last step"),
    ("Shift + Left / Right", "Previous / next breakpoint"),
    ("Click code line", "Toggle a breakpoint in playback"),
    ("Esc", "Close popup, cancel run or stop playback"),
    ("?", "Keyboard help outside the editor"),
    ("Cmd + Shift + K", "Command palette and settings"),
    ("Cmd + K", "Command palette"),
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
