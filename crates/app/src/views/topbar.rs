//! The top strip, which is the window's title bar too: the app's name and the
//! button that runs the program or goes back to it.
use super::{
    button::{self, Look},
    window_menu,
};
use crate::{
    keymap::{keys_for, tip, Action},
    player::Until,
    run::RunState,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, Theme as T},
};
use eframe::egui::*;
use layout::shell;
use std::time::Instant;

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
        .hline(r.x_range(), bar.bottom() - 0.5, Stroke::new(1., T::ink()));
    // On a Mac there is no other title bar to take hold of the window by.
    let sense = if s.window_menus {
        Sense::hover()
    } else {
        Sense::click_and_drag()
    };
    let hold = ui.interact(bar, Id::new("topbar"), sense);
    if hold.double_clicked() {
        let full = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!full))
    } else if hold.drag_started() {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag)
    }
    let none = Line::NONE;
    s.scene.node(
        || "topbar".into(),
        bar,
        NodeStyle::new()
            .fill(T::panel())
            .sides(none, none, Line::solid(1., T::ink()), none),
    );
    let er = |b: layout::Rect| {
        Rect::from_min_max(pos2(b.left, b.top), pos2(b.right, b.bottom)).translate(r.min.to_vec2())
    };
    let stopping = matches!(s.run, RunState::Streaming { stopping: true, .. });
    let finishing;
    let (label, what, id, look) = if stopping {
        finishing = format!(
            "Finishing. {} drops the steps recorded so far",
            keys_for("stop")
        );
        (
            "Stopping…",
            finishing.as_str(),
            "",
            Look::SOLID.enabled(false),
        )
    } else if s.run.live() {
        let why = "Stop recording and keep the steps so far";
        ("Stop", why, "dismiss", Look::SOLID)
    } else if s.run.running() {
        ("Stop", "Stop, and edit the code", "dismiss", Look::SOLID)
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
    let (b, menus) = if s.window_menus {
        shell::top_bar_with_menus(r.width(), label, &window_menu::titles())
    } else {
        (shell::top_bar(r.width(), label), vec![])
    };

    let font = FontSpec::new(13., 700);
    let at = er(b.name);
    let line = at.center().y - 13. * shell::LINE / 2.;
    let line_h = 13. * shell::LINE;
    let from = pos2(at.left(), line);
    css_text(
        ui.painter(),
        from,
        shell::APP_NAME,
        font,
        0.,
        line_h,
        T::ink(),
        None,
    );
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
    ui.interact(at, Id::new("topbar.name"), Sense::hover())
        .on_hover_text(whole + &state);
    s.scene.node(
        || "topbar.name".into(),
        at,
        NodeStyle::new().text(shell::APP_NAME, font, T::ink()),
    );

    if let Some(hint) = hint(s) {
        let font = FontSpec::mono(12.);
        let room = er(b.hint);
        let shown = cut(&hint, (room.width() / 7.2) as usize);
        let w = shell::text_width(shown.chars().count(), 12., 0.);
        let h = 12. * shell::LINE;
        let at = Rect::from_min_size(pos2(room.right() - w, room.center().y - h / 2.), vec2(w, h));
        css_text(
            ui.painter(),
            at.min,
            &shown,
            font,
            0.,
            h,
            T::ink_soft(),
            None,
        );
        ui.interact(at, Id::new("topbar.hint"), Sense::hover())
            .on_hover_text(hint);
        s.scene.node(
            || "topbar.hint".into(),
            at,
            NodeStyle::new().text(&shown, font, T::ink_soft()),
        );
    }

    if s.window_menus {
        let at: Vec<Rect> = menus.into_iter().map(er).collect();
        window_menu::show(ui, s, &at)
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
