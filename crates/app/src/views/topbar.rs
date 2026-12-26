//! The top bar: which program this is and whether it is saved, its language,
//! and the buttons that act on all of it.
use super::button::{self, Look};
use crate::{
    keymap::{keys_for, tip, Action},
    player::Until,
    run::RunState,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, dotted_in, Theme as T},
};
use eframe::egui::*;
use layout::shell;
use runner::Lang;
use std::time::Instant;

/// After the name of a program with changes that are not saved.
const UNSAVED: char = '●';

/// What the recording is doing, beside the button that stops it.
fn hint(s: &AppState) -> Option<String> {
    match &s.run {
        RunState::Streaming { stopping: true, .. } => None,
        RunState::Streaming { .. } => Some(match s.player.waiting() {
            Some(Until::Breakpoint) => "Recording… waiting for a breakpoint".into(),
            Some(_) => "Recording… waiting for the call to return".into(),
            None => format!("Recording… {} steps", s.player.len),
        }),
        run if run.busy() => Some(format!(
            "{}… {} s",
            run.stage(),
            s.elapsed.at(Instant::now()).as_secs()
        )),
        _ => None,
    }
}

/// `text` cut to `room` characters, with `…` for what is missing.
fn cut(text: &str, room: usize) -> String {
    if text.chars().count() <= room {
        return text.to_owned();
    }
    let kept: String = text.chars().take(room.saturating_sub(1)).collect();
    kept + "…"
}

pub fn show(ui: &mut Ui, s: &mut AppState, r: Rect) {
    let bar = Rect::from_min_size(r.min, vec2(r.width(), shell::TOPBAR_H));
    ui.painter()
        .hline(r.x_range(), bar.bottom() - 0.5, Stroke::new(1., T::INK));
    let none = Line::NONE;
    s.scene.node(
        || "topbar".into(),
        bar,
        NodeStyle::new()
            .fill(T::PANEL)
            .sides(none, none, Line::solid(1., T::INK), none),
    );
    let er = |b: layout::Rect| {
        Rect::from_min_max(pos2(b.left, b.top), pos2(b.right, b.bottom)).translate(r.min.to_vec2())
    };
    let stopping = matches!(s.run, RunState::Streaming { stopping: true, .. });
    let (label, what, id, look) = if stopping {
        let why = "Finishing. Esc drops the steps recorded so far";
        ("Stopping…", why, "", Look::SOLID.enabled(false))
    } else if s.run.live() {
        let why = "Stop recording and keep the steps so far";
        ("Stop", why, "stop", Look::SOLID)
    } else if s.run.running() {
        ("Stop", "Stop, and edit the code", "stop", Look::SOLID)
    } else if s.trace() {
        ("Edit code", "Back to the editor", "stop", Look::SOLID)
    } else if s.source.trim().is_empty() {
        let why = "There is no code to run yet";
        ("Visualize", why, "", Look::SOLID.enabled(false))
    } else {
        let what = "Run the code and record every step";
        ("Visualize", what, "visualize", Look::SOLID)
    };
    let unsaved = s.unsaved();
    let name = s.file_name();
    let mark = 2 * usize::from(unsaved);
    let b = shell::top_bar(r.width(), name.chars().count() + mark, label);

    let font = FontSpec::new(13., 700);
    let at = er(b.name);
    let mut shown = cut(
        &name,
        ((at.width() / 7.8 + 0.01) as usize).saturating_sub(mark),
    );
    if unsaved {
        shown.extend([' ', UNSAVED])
    }
    let line = at.center().y - 13. * shell::LINE / 2.;
    let line_h = 13. * shell::LINE;
    let from = pos2(at.left(), line);
    css_text(ui.painter(), from, &shown, font, 0., line_h, T::INK, None);
    let whole = match &s.path {
        Some(p) => p.display().to_string(),
        None => "This program is not in a file yet".to_owned(),
    };
    let state = match (unsaved, s.path.is_some()) {
        (true, _) => format!(
            "\nIt has changes that are not saved  ({})",
            keys_for("save")
        ),
        (false, true) => "\nSaved".to_owned(),
        _ => String::new(),
    };
    ui.interact(at, Id::new("topbar.file"), Sense::hover())
        .on_hover_text(whole + &state);
    s.scene.node(
        || "topbar.file".into(),
        at,
        NodeStyle::new().text(&shown, font, T::INK),
    );

    languages(ui, s, b.languages.map(er));

    if let Some(hint) = hint(s) {
        let font = FontSpec::mono(12.);
        let room = er(b.hint);
        let shown = cut(&hint, (room.width() / 7.2) as usize);
        let w = shell::text_width(shown.chars().count(), 12., 0.);
        let h = 12. * shell::LINE;
        let at = Rect::from_min_size(pos2(room.right() - w, room.center().y - h / 2.), vec2(w, h));
        css_text(ui.painter(), at.min, &shown, font, 0., h, T::INK_SOFT, None);
        ui.interact(at, Id::new("topbar.hint"), Sense::hover())
            .on_hover_text(hint);
        s.scene.node(
            || "topbar.hint".into(),
            at,
            NodeStyle::new().text(&shown, font, T::INK_SOFT),
        );
    }

    let free = s.replaceable();
    let why = if free {
        tip("Open a C or C++ file", "open")
    } else {
        "Stop the recording to open a file".to_owned()
    };
    let open = Look::PLAIN.enabled(free);
    if button::show(
        ui,
        &mut s.scene,
        "topbar.open",
        er(b.open),
        "Open",
        &why,
        open,
    ) {
        s.menu("open")
    }
    let why = tip("Keyboard shortcuts", "help");
    if button::show(
        ui,
        &mut s.scene,
        "topbar.help",
        er(b.help),
        "?",
        &why,
        Look::PLAIN,
    ) {
        s.act(Action::ToggleHelp)
    }
    let what = tip(what, id);
    if button::show(
        ui,
        &mut s.scene,
        "topbar.run",
        er(b.run),
        label,
        &what,
        look,
    ) {
        s.act(if s.editable() {
            Action::Visualize
        } else {
            Action::Stop
        })
    }
}

/// C or C++: the one in use on pale blue, in bold.
fn languages(ui: &mut Ui, s: &mut AppState, at: [Rect; 2]) {
    let free = s.editable();
    for (i, (id, node, label)) in [
        ("lang-c", "topbar.c", "C"),
        ("lang-cpp", "topbar.cpp", "C++"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = at[i];
        let on = (s.lang == Lang::C) == (i == 0);
        let why = match (free, on) {
            (true, true) => format!("The code is compiled as {label}"),
            (true, false) => format!("Compile the code as {label}"),
            (false, true) => format!("Recorded as {label}"),
            (false, false) => format!("Edit the code to run it as {label}"),
        };
        let response = ui
            .interact(r, Id::new(node), Sense::click())
            .on_hover_cursor(if free {
                CursorIcon::PointingHand
            } else {
                CursorIcon::NotAllowed
            })
            .on_hover_text(why);
        let hot = free && !on && response.hovered();
        let alpha = if free || on { 1. } else { 0.35 };
        let fill = if on || hot { T::BLUE_PALE } else { T::PANEL };
        let font = FontSpec::new(13., if on { 700 } else { 400 });
        let ink = T::INK.gamma_multiply(alpha);
        let p = ui.painter();
        p.rect_filled(r, 0., fill);
        dotted_in(p, r, T::INK);
        let w = shell::text_width(label.len(), 13., 0.);
        let from = r.center() - vec2(w, 17.) / 2.;
        css_text(p, from, label, font, 0., 17., ink, None);
        let mut style = NodeStyle::new()
            .fill(fill)
            .border(Line::dotted(T::INK))
            .text(label, font, T::INK);
        style.opacity = alpha;
        s.scene.node(|| node.into(), r, style);
        if free && !on && response.clicked() {
            s.menu(id)
        }
    }
}
