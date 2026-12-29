//! "Save the changes first?", over the window, before unsaved changes would
//! be lost.
use super::button::{self, Look};
use crate::{
    files::{Answer, Intent},
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_text, Theme as T},
};
use eframe::egui::*;
use layout::shell;

const Z: i32 = 60;
const W: f32 = 420.;
const PAD: f32 = 18.;
const LINE: f32 = 19.5;
const BUTTON_H: f32 = 29.;

/// Enter saves and Esc cancels, wherever the focus is.
pub fn keys(ctx: &Context, s: &mut AppState) {
    let (enter, escape) = ctx.input_mut(|i| {
        // A key held down since before the question is not an answer.
        i.events
            .retain(|e| !matches!(e, Event::Key { repeat: true, .. }));
        let hit = |i: &mut InputState, k| i.consume_key(Modifiers::NONE, k);
        let keys = (hit(i, Key::Enter), hit(i, Key::Escape));
        // Nothing typed reaches the editor behind it.
        i.events
            .retain(|e| !matches!(e, Event::Text(_) | Event::Paste(_) | Event::Key { .. }));
        keys
    });
    if escape {
        s.answer(Answer::Cancel)
    } else if enter {
        s.answer(Answer::Save)
    }
}

pub fn show(ctx: &Context, s: &mut AppState) {
    let Some(intent) = &s.ask else { return };
    let why = match intent {
        Intent::Quit => "Quitting",
        Intent::Open | Intent::OpenFile(_) => "Opening another file",
        Intent::Example(_) => "Opening an example",
        Intent::Paste => "Pasting other code",
        Intent::Replace(..) => "",
    };
    let changed = matches!(intent, Intent::Replace(..));
    let name = s.file_name();
    let name = if name.chars().count() > 26 {
        name.chars().take(25).collect::<String>() + "…"
    } else {
        name
    };
    let (title, body) = if changed {
        (
            format!("Replace {name}?"),
            "Another app changed the file since it was opened.".to_owned(),
        )
    } else {
        (
            format!("Save the changes to {name}?"),
            format!("{why} loses them otherwise."),
        )
    };
    // Only what replaces the file on purpose does.
    let (save, save_tip, other, other_tip) = if changed {
        (
            "Save as…",
            "Keep both: save under another name  (Enter)",
            "Replace",
            "Save over the other changes",
        )
    } else {
        (
            "Save",
            "Save, then go on  (Enter)",
            "Discard",
            "Go on without saving",
        )
    };
    let screen = ctx.content_rect();
    let h = 2. * PAD + 2. * LINE + 8. + 14. + BUTTON_H;
    let at = (screen.center() - vec2(W, h) / 2.).floor();
    let panel = Rect::from_min_size(at, vec2(W, h));
    let mut answer = None;
    Area::new(Id::new("ask"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.interact(screen, Id::new("ask-backdrop"), Sense::click());
            let p = ui.painter();
            p.rect_filled(screen, 0., T::backdrop());
            p.rect_filled(panel, 0., T::panel());
            p.rect_stroke(panel, 0., Stroke::new(2., T::ink()), StrokeKind::Inside);
            s.scene.node(
                || "ask".into(),
                panel,
                NodeStyle::new()
                    .fill(T::panel())
                    .border(Line::solid(2., T::ink()))
                    .z(Z),
            );
            let mut y = panel.top() + PAD;
            for (id, text, weight) in [("ask.title", &title, 700), ("ask.body", &body, 400)] {
                let font = FontSpec::new(13., weight);
                let at = pos2(panel.left() + PAD, y);
                let drawn = css_text(p, at, text, font, 0., LINE, T::ink(), None);
                let style = NodeStyle::new().text(text, font, T::ink()).z(Z);
                s.scene.node(|| id.into(), drawn, style);
                y += LINE + 8.;
            }
            let top = panel.bottom() - PAD - BUTTON_H;
            let mut right = panel.right() - PAD;
            for (id, label, tip, look, means) in [
                ("ask.save", save, save_tip, Look::SOLID, Answer::Save),
                (
                    "ask.discard",
                    other,
                    other_tip,
                    Look::PLAIN,
                    Answer::Discard,
                ),
                (
                    "ask.cancel",
                    "Cancel",
                    "Keep editing  (Esc)",
                    Look::PLAIN,
                    Answer::Cancel,
                ),
            ] {
                let w = shell::button_width(label, 14.);
                let r = Rect::from_min_size(pos2(right - w, top), vec2(w, BUTTON_H));
                right = r.left() - 8.;
                if button::show(ui, &mut s.scene, id, r, label, tip, look) {
                    answer = Some(means)
                }
            }
        });
    if let Some(answer) = answer {
        s.answer(answer)
    }
}
