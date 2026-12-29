//! The right pane before anything has run: ways to get a program into the
//! editor.
use super::button::{self, Look};
use crate::{
    examples::EXAMPLES,
    files::Intent,
    keymap::{keys_for, tip},
    scene::{FontSpec, NodeStyle},
    state::AppState,
    theme::{css_galley, half_leading, Theme as T},
};
use eframe::egui::*;
use layout::shell;

const PAD: f32 = 28.;
const ROW: f32 = 24.;
const LINE: f32 = 18.;
const FONT: FontSpec = FontSpec::mono(12.);
const HEAD: FontSpec = FontSpec::new(12., 700);

/// One line of text, cut with `…` where it does not fit.
fn line(ui: &Ui, at: Pos2, text: &str, font: FontSpec, color: Color32, room: f32) -> Rect {
    let mut fit = (room / (0.6 * font.size) + 0.01).max(0.) as usize;
    let mut shown = text.to_owned();
    if text.chars().count() > fit {
        fit = fit.saturating_sub(1);
        shown = text.chars().take(fit).collect::<String>() + "…";
    }
    let g = css_galley(ui.ctx(), &shown, font, 0., LINE, color, None);
    let r = Rect::from_min_size(at, g.size());
    let lead = half_leading(ui.ctx(), font, LINE);
    ui.painter().galley(at + vec2(0., lead), g, color);
    r
}

/// A row to click: what it is, then more about it in grey, from `column`.
fn row(
    ui: &mut Ui,
    s: &mut AppState,
    id: String,
    r: Rect,
    (name, about, tip): (&str, &str, &str),
    column: f32,
) -> bool {
    let hit = ui
        .interact(r, Id::new(&id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    let fill = hit.hovered().then_some(T::blue_pale());
    if let Some(c) = fill {
        ui.painter().rect_filled(r, 0., c);
    }
    let y = r.top() + (ROW - LINE) / 2.;
    let left = r.left() + 6.;
    let room = r.right() - 6. - left;
    let drawn = line(ui, pos2(left, y), name, FONT, T::ink(), room);
    // An underline says it can be clicked, without colour.
    ui.painter().hline(
        drawn.x_range(),
        drawn.bottom() - 2.5,
        Stroke::new(1., T::ink_soft().gamma_multiply(0.5)),
    );
    let after = (left + column).max(drawn.right() + 14.);
    if r.right() - after > 80. {
        line(
            ui,
            pos2(after, y),
            about,
            FONT,
            T::ink_soft(),
            r.right() - 6. - after,
        );
    }
    let mut style = NodeStyle::new().text(name, FONT, T::ink());
    style.fill = fill;
    s.scene.node(|| id, r, style);
    hit.clicked()
}

pub fn show(ui: &mut Ui, s: &mut AppState, pane: Rect) {
    s.scene
        .node(|| "start".into(), pane, NodeStyle::new().fill(T::panel()));
    let outer = s.scene.clip(pane);
    let mut intent = None;
    ScrollArea::vertical()
        .id_salt("start")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let origin = ui.cursor().min;
            let left = origin.x + PAD;
            let width = (pane.width() - 2. * PAD).clamp(120., 620.);
            let mut y = origin.y + PAD - 4.;
            let first = format!(
                "Write some code, then press Visualize ({}).",
                keys_for("visualize")
            );
            let font = FONT;
            let g = css_galley(ui.ctx(), &first, font, 0., LINE, T::ink(), Some(width));
            let h = g.size().y;
            let at = pos2(left, y);
            ui.painter().galley(at, g, T::ink());
            s.scene.node(
                || "start.hint".into(),
                Rect::from_min_size(at, vec2(width, h)),
                NodeStyle::new().text(&first, font, T::ink()),
            );
            y += h + 14.;
            let mut x = left;
            for (id, label, what, command, look, does) in [
                (
                    "start.open",
                    "Open file",
                    "Open a C or C++ file",
                    "open",
                    Look::SOLID,
                    Intent::Open,
                ),
                (
                    "start.paste",
                    "Paste code",
                    "Put the clipboard's text in the editor",
                    "paste",
                    Look::PLAIN,
                    Intent::Paste,
                ),
            ] {
                let w = shell::button_width(label, 14.);
                let r = Rect::from_min_size(pos2(x, y), vec2(w, 29.));
                if button::show(ui, &mut s.scene, id, r, label, &tip(what, command), look) {
                    intent = Some(does)
                }
                x = r.right() + 8.;
            }
            y += 29. + 20.;
            let heading = |ui: &Ui, s: &mut AppState, text: &'static str, y: &mut f32| {
                let r = line(ui, pos2(left, *y), text, HEAD, T::ink(), width);
                let id = format!("start.{}", text.to_lowercase());
                s.scene
                    .node(|| id, r, NodeStyle::new().text(text, HEAD, T::ink()));
                *y += LINE + 4.
            };
            let place = |y: &mut f32| {
                let r = Rect::from_min_size(pos2(left - 6., *y), vec2(width + 6., ROW));
                *y += ROW;
                r
            };
            heading(ui, s, "Examples", &mut y);
            for (i, e) in EXAMPLES.iter().enumerate() {
                let id = format!("start.example[{i}]");
                let tip = format!("{}: {}\nIt runs when you press Visualize", e.name, e.about);
                let r = place(&mut y);
                if row(ui, s, id, r, (e.name, e.about, &tip), 25. * 7.2) {
                    intent = Some(Intent::Example(i))
                }
            }
            y += 16.;
            heading(ui, s, "Recent", &mut y);
            if s.settings.recent_files.is_empty() {
                let text = "Files you open or save are listed here.";
                let r = line(ui, pos2(left, y), text, FONT, T::ink_soft(), width);
                s.scene.node(
                    || "start.none".into(),
                    r,
                    NodeStyle::new().text(text, FONT, T::ink_soft()),
                );
                y += ROW
            }
            for (i, path) in s.settings.recent_files.clone().iter().enumerate() {
                let name = path.file_name().unwrap_or(path.as_os_str());
                let folder = path.parent().map(home).unwrap_or_default();
                let id = format!("start.recent[{i}]");
                let r = place(&mut y);
                let texts = (
                    &*name.to_string_lossy(),
                    folder.as_str(),
                    &*path.to_string_lossy(),
                );
                if row(ui, s, id, r, texts, 25. * 7.2) {
                    intent = Some(Intent::OpenFile(path.clone()))
                }
            }
            ui.allocate_space(vec2(1., y + PAD - origin.y));
        });
    s.scene.clip(outer);
    if let Some(intent) = intent {
        s.intend(intent)
    }
}

/// A folder as people write it, with `~` for the home folder.
fn home(folder: &std::path::Path) -> String {
    let inside =
        runner::home_dir().and_then(|home| folder.strip_prefix(home).ok().map(|p| p.to_owned()));
    match inside {
        Some(p) if p.as_os_str().is_empty() => "~".into(),
        Some(p) => format!("~/{}", p.display()),
        None => folder.display().to_string(),
    }
}
