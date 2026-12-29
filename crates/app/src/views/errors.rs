//! What the compiler said: every error with its place, its hints and its
//! notes, or the compiler's own output. A click goes to the line.
use super::button::{self, Look};
use crate::{
    run::RunState,
    scene::{FontSpec, Line, NodeStyle},
    state::AppState,
    theme::{css_galley, dotted_in, half_leading, Theme as T},
};
use eframe::egui::*;
use layout::shell;
use std::sync::Arc;

const PAD: f32 = 14.;
const HEAD_H: f32 = 36.;
const LINE: f32 = 18.;
const FONT: FontSpec = FontSpec::mono(12.);
const BOLD: FontSpec = FontSpec::new(12., 700);
/// Above and below the text of a row.
const ROW_PAD: f32 = 3.;

/// `line:column`, as compilers write it.
fn place(line: Option<u32>, column: Option<u32>) -> String {
    match (line, column) {
        (Some(l), Some(c)) => format!("{l}:{c}"),
        (Some(l), None) => l.to_string(),
        _ => String::new(),
    }
}

struct Text {
    id: String,
    text: String,
    font: FontSpec,
    color: Color32,
    /// Where a click goes.
    to: Option<(u32, Option<u32>)>,
    /// The first line of an error, which shows its place.
    place: Option<String>,
}

fn texts(e: &runner::CompileError) -> Vec<Text> {
    let mut out = vec![];
    for (i, d) in e.diagnostics.iter().enumerate() {
        let to = d.line.map(|l| (l, d.column));
        let part = |id: String, text: String, font, color, to| Text {
            id,
            text,
            font,
            color,
            to,
            place: None,
        };
        let mut first = part(
            format!("errors[{i}]"),
            d.message.clone(),
            BOLD,
            T::ink(),
            to,
        );
        first.place = Some(place(d.line, d.column));
        out.push(first);
        for (k, hint) in d.hints.iter().enumerate() {
            let id = format!("errors[{i}].hint[{k}]");
            out.push(part(id, format!("Hint: {hint}"), FONT, T::blue(), to));
        }
        for (k, note) in d.notes.iter().enumerate() {
            let text = match note.line {
                Some(l) => format!("Line {l}: {}", note.text),
                None => note.text.clone(),
            };
            let to = note.line.map(|l| (l, None)).or(to);
            let id = format!("errors[{i}].note[{k}]");
            out.push(part(id, text, FONT, T::ink_soft(), to));
        }
    }
    out
}

/// The compiler's output with the program's own name in it, not that of the
/// copy it compiled.
pub fn own_name(raw: &str, path: Option<&std::path::Path>) -> String {
    let own = path
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy());
    let mut text = raw.replace("/work/usercode", "usercode");
    for ext in ["cpp", "c"] {
        let copy = format!("usercode.{ext}:");
        let name = own
            .as_deref()
            .map_or(format!("your code.{ext}"), str::to_owned);
        text = text.replace(&copy, &format!("{name}:"));
    }
    text
}

/// Draws the panel across the top of `area`; returns its height.
pub fn show(ui: &mut Ui, s: &mut AppState, area: Rect) -> f32 {
    let (error, old) = match (&s.run, &s.old_errors) {
        (RunState::CompileError(e), _) => (Arc::clone(e), false),
        (RunState::Idle, Some(e)) => (Arc::clone(e), true),
        _ => return 0.,
    };
    let raw = s.raw_errors || error.diagnostics.is_empty();
    let texts = if raw { vec![] } else { texts(&error) };
    let place_w = texts
        .iter()
        .filter_map(|t| t.place.as_ref())
        .map(|p| shell::text_width(p.chars().count(), 12., 0.) + 14.)
        .fold(0., f32::max);
    let width = area.width() - 2. * PAD;
    let galley = |ui: &Ui, text: &str, font, color, width| {
        css_galley(ui.ctx(), text, font, 0., LINE, color, Some(width))
    };
    let rows: Vec<_> = texts
        .iter()
        .map(|t| galley(ui, &t.text, t.font, t.color, width - place_w))
        .collect();
    let whole = raw.then(|| {
        let text = if error.raw.trim().is_empty() {
            &error.message
        } else {
            &error.raw
        };
        let text = own_name(text.trim_end(), s.path.as_deref());
        galley(ui, &text, FONT, T::ink(), width)
    });
    let content: f32 = match &whole {
        Some(g) => g.size().y,
        None => rows.iter().map(|g| g.size().y + 2. * ROW_PAD).sum(),
    };
    let height = (HEAD_H + content + 10.).min((area.height() * 0.4).max(HEAD_H + 2. * LINE));
    let panel = Rect::from_min_size(area.min, vec2(area.width(), height.ceil()));
    let p = ui.painter();
    p.rect_filled(panel, 0., T::error_bg());
    dotted_in(p, panel.shrink(0.5), T::red());
    s.scene.node(
        || "errors".into(),
        panel,
        NodeStyle::new()
            .fill(T::error_bg())
            .border(Line::dotted(T::red())),
    );
    let title = match error.diagnostics.len() {
        0 | 1 => "1 error".to_owned(),
        n => format!("{n} errors"),
    };
    let title = if old {
        format!("✖ {title} in the last run")
    } else {
        format!("✖ It does not compile: {title}")
    };
    let g = css_galley(ui.ctx(), &title, BOLD, 0., LINE, T::red(), None);
    let at = Rect::from_min_size(panel.min + vec2(PAD, (HEAD_H - LINE) / 2.), g.size());
    let lead = half_leading(ui.ctx(), BOLD, LINE);
    ui.painter().galley(at.min + vec2(0., lead), g, T::red());
    s.scene.node(
        || "errors.title".into(),
        at,
        NodeStyle::new().text(&title, BOLD, T::red()),
    );
    if !error.diagnostics.is_empty() {
        let (label, tip) = if raw {
            ("List", "Show the errors as a list")
        } else {
            (
                "Compiler output",
                "Show what the compiler printed, word for word",
            )
        };
        let w = shell::button_width(label, 8.);
        let r = Rect::from_min_size(
            pos2(panel.right() - PAD - w, panel.top() + 6.),
            vec2(w, 25.),
        );
        if button::show(ui, &mut s.scene, "errors.raw", r, label, tip, Look::PLAIN) {
            s.raw_errors = !s.raw_errors
        }
    }
    let body = Rect::from_min_max(panel.min + vec2(1., HEAD_H), panel.max - vec2(1., 2.));
    let mut inner = ui.new_child(
        UiBuilder::new()
            .id_salt("errors")
            .max_rect(body)
            .layout(Layout::top_down(Align::Min)),
    );
    inner.set_clip_rect(body.intersect(ui.clip_rect()));
    let outer = s.scene.clip(body);
    let mut go = None;
    ScrollArea::vertical()
        .id_salt(("errors", raw))
        .auto_shrink([false, false])
        .show(&mut inner, |ui| {
            let origin = ui.cursor().min;
            let left = panel.left() + PAD;
            if let Some(g) = whole {
                let r = Rect::from_min_size(pos2(left, origin.y), g.size());
                s.scene.node(
                    || "errors.output".into(),
                    r,
                    NodeStyle::new().text(g.text(), FONT, T::ink()),
                );
                ui.put(r, Label::new(g).selectable(true));
                ui.advance_cursor_after_rect(r);
                return;
            }
            let mut y = origin.y;
            for (t, g) in texts.iter().zip(rows) {
                let h = g.size().y + 2. * ROW_PAD;
                let r = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), h));
                y += h;
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let mut fill = None;
                if let Some(to) = t.to {
                    let hit = ui
                        .interact(r, Id::new(("errors", &t.id)), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(format!("Go to line {}", to.0));
                    if hit.hovered() {
                        fill = Some(T::blue_pale());
                        ui.painter().rect_filled(r, 0., T::blue_pale());
                    }
                    if hit.clicked() {
                        go = Some(to)
                    }
                }
                let at = pos2(left + place_w, r.top() + ROW_PAD + lead);
                if let Some(place) = &t.place {
                    let g = css_galley(ui.ctx(), place, BOLD, 0., LINE, T::red(), None);
                    let from = pos2(left, at.y);
                    let cell = Rect::from_min_size(from, g.size());
                    ui.painter().galley(from, g, T::red());
                    s.scene.node(
                        || format!("{}.place", t.id),
                        cell,
                        NodeStyle::new().text(place, BOLD, T::red()),
                    );
                }
                ui.painter().galley(at, g, t.color);
                let mut style = NodeStyle::new().text(&t.text, t.font, t.color);
                style.fill = fill;
                s.scene.node(|| t.id.clone(), r, style);
            }
            ui.allocate_space(vec2(1., y - origin.y));
        });
    s.scene.clip(outer);
    if go.is_some() {
        s.reveal = go
    }
    panel.height()
}
